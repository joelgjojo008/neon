use bevy::prelude::*;

use crate::combat::{DamageEvent, Faction, Health};
use crate::data::enemies::EnemyType;
use crate::data::tuning;
use crate::enemies::{AiState, Blackboard, Enemy, Perception};
use crate::game_state::RunSession;
use crate::hacking::{
    BreachState, ChainKind, ChainTracker, EnergyPool, HackExecuteRequest, HackFailReason,
    HackFailedEvent, HackSucceededEvent, HackTargetKind, HackVariant, Hackable, HackedEnemyState,
    OverloadDetonatedEvent, Staggered, TraceAlertEvent, TraceMeter,
};
use crate::player::Player;
use crate::save::SaveData;
use crate::upgrades::RunModifiers;
use crate::world::objects::{
    CameraHackMode, DoorNode, ElectricPanel, ExplosiveTank, SecurityCamera, Turret, TurretHackMode,
};
use crate::world::{TileKind, TileMap};

/// Computes effective energy cost factoring Trace firewall (`>= 80` adds +50%) and Echo discount.
pub fn compute_effective_cost(base_cost: f32, trace: f32) -> f32 {
    if trace >= tuning::TRACE_THRESHOLD_FIREWALL {
        (base_cost * tuning::TRACE_FIREWALL_COST_MULT).round()
    } else {
        base_cost
    }
}

/// Returns the valid `HackVariant`s for a `HackTargetKind`.
pub fn variants_for_kind(kind: HackTargetKind, door_open: bool) -> Vec<HackVariant> {
    match kind {
        HackTargetKind::Turret => vec![HackVariant::TurretOverride, HackVariant::TurretOverclock],
        HackTargetKind::Camera => vec![HackVariant::CameraReveal, HackVariant::CameraDecoy],
        HackTargetKind::Door => {
            if door_open {
                vec![HackVariant::DoorLock, HackVariant::DoorOpen]
            } else {
                vec![HackVariant::DoorOpen, HackVariant::DoorLock]
            }
        }
        HackTargetKind::Enemy => vec![
            HackVariant::EnemyDisrupt,
            HackVariant::EnemyControl,
            HackVariant::EnemyOverload,
        ],
        HackTargetKind::Environment => vec![HackVariant::EnvTrigger],
    }
}

/// Base energy cost and trace spike for a specific hack variant.
pub fn cost_and_trace_for_variant(variant: HackVariant) -> (f32, f32) {
    match variant {
        HackVariant::TurretOverride | HackVariant::TurretOverclock => {
            (tuning::HACK_COST_TURRET, tuning::TRACE_COST_MED)
        }
        HackVariant::CameraReveal | HackVariant::CameraDecoy => {
            (tuning::HACK_COST_CAMERA, tuning::TRACE_COST_LOW)
        }
        HackVariant::DoorOpen | HackVariant::DoorLock => {
            (tuning::HACK_COST_DOOR, tuning::TRACE_COST_LOW)
        }
        HackVariant::EnemyDisrupt => (tuning::HACK_COST_ENEMY_DISRUPT, tuning::TRACE_COST_MED),
        HackVariant::EnemyControl => (tuning::HACK_COST_ENEMY_CONTROL, tuning::TRACE_COST_HIGH),
        HackVariant::EnemyOverload => (tuning::HACK_COST_ENEMY_OVERLOAD, tuning::TRACE_COST_HIGH),
        HackVariant::EnvTrigger => (tuning::HACK_COST_ENVIRONMENT, tuning::TRACE_COST_MED),
    }
}

/// Checks whether a point is reachable via player LOS or via any hacked active camera relay (§4.1).
pub fn has_los_or_camera_relay<'a>(
    player_pos: Vec2,
    target_pos: Vec2,
    map: &TileMap,
    cameras: impl Iterator<Item = (&'a SecurityCamera, Vec2)>,
) -> Option<Option<Vec2>> {
    if map.has_line_of_sight(player_pos, target_pos) {
        return Some(None);
    }
    for (cam, cam_pos) in cameras {
        if cam.mode.is_some() && cam.covers_point(cam_pos, target_pos, map) {
            return Some(Some(cam_pos));
        }
    }
    None
}

#[derive(SystemParam)]
pub struct HackOutcomeWriters<'w> {
    success_writer: MessageWriter<'w, HackSucceededEvent>,
    fail_writer: MessageWriter<'w, HackFailedEvent>,
    trace_alert_writer: MessageWriter<'w, TraceAlertEvent>,
    damage_writer: MessageWriter<'w, DamageEvent>,
}

/// Executes incoming `HackExecuteRequest`s, validates range/LOS/energy/refusal, and applies effects.
pub fn execute_hack_requests(
    mut commands: Commands,
    mut requests: MessageReader<HackExecuteRequest>,
    mut writers: HackOutcomeWriters,
    mut ctx: HackExecutionResources,
    mut targets: HackTargetsQuery,
) {
    let Ok(p_tf) = ctx.player_q.single() else {
        return;
    };
    let player_pos = p_tf.translation.truncate();
    let max_range = tuning::HACK_RANGE
        + ctx.mods.as_ref().map_or(
            f32::from(ctx.save.meta_upgrades.hack_range_tier) * 25.0,
            |m| m.hack_range_bonus,
        );

    // Snapshot active camera relays first to avoid borrow conflicts while mutating target cameras.
    let active_relays: Vec<(SecurityCamera, Vec2)> = targets
        .cameras
        .iter()
        .filter(|(c, _)| c.mode.is_some())
        .map(|(c, tf)| (c.clone(), tf.translation.truncate()))
        .collect();

    for req in requests.read() {
        let Ok((t_tf, mut hackable)) = targets.hackables.get_mut(req.target) else {
            continue;
        };
        let target_pos = t_tf.translation.truncate();

        if ctx.breach.lockout_remaining > 0.0 {
            emit_hack_fail(
                &mut writers.fail_writer,
                &mut ctx.breach,
                target_pos,
                HackFailReason::BossLockedOut,
            );
            continue;
        }
        if hackable.active_hack {
            emit_hack_fail(
                &mut writers.fail_writer,
                &mut ctx.breach,
                target_pos,
                HackFailReason::AlreadyHacked,
            );
            continue;
        }

        let relay_check = has_los_or_camera_relay(
            player_pos,
            target_pos,
            &ctx.map,
            active_relays.iter().map(|(c, p)| (c, *p)),
        );
        let Some(relay_origin) = relay_check else {
            emit_hack_fail(
                &mut writers.fail_writer,
                &mut ctx.breach,
                target_pos,
                HackFailReason::NoLineOfSight,
            );
            continue;
        };

        // Networked relay targets extend hack reach when viewed through an active camera.
        let in_range = player_pos.distance(target_pos) <= max_range || relay_origin.is_some();
        if !in_range {
            emit_hack_fail(
                &mut writers.fail_writer,
                &mut ctx.breach,
                target_pos,
                HackFailReason::OutOfRange,
            );
            continue;
        }

        let (base_cost, base_trace_add) = cost_and_trace_for_variant(req.variant);
        let cost_mult = ctx.mods.as_ref().map_or(1.0, |m| m.hack_cost_mult);
        let trace_mult = ctx.mods.as_ref().map_or(1.0, |m| m.trace_gain_mult);
        let dur_mult = ctx.mods.as_ref().map_or(1.0, |m| m.hack_duration_mult);
        let effective_cost =
            (compute_effective_cost(base_cost, ctx.trace.current) * cost_mult).round();
        let trace_add = base_trace_add * trace_mult;
        if ctx.energy.current < effective_cost {
            emit_hack_fail(
                &mut writers.fail_writer,
                &mut ctx.breach,
                target_pos,
                HackFailReason::InsufficientEnergy,
            );
            continue;
        }

        // Spend energy, pause regen, increase Trace, and record hack stats.
        ctx.energy.current = (ctx.energy.current - effective_cost).max(0.0);
        ctx.energy.regen_pause = tuning::ENERGY_REGEN_PAUSE_AFTER_HACK;
        let prev_trace = ctx.trace.current;
        ctx.trace.current = (ctx.trace.current + trace_add).min(ctx.trace.max);
        if prev_trace < tuning::TRACE_THRESHOLD_DRONE
            && ctx.trace.current >= tuning::TRACE_THRESHOLD_DRONE
        {
            writers
                .trace_alert_writer
                .write(TraceAlertEvent::DroneDispatch);
        }
        ctx.session.hacks_performed += 1;
        ctx.session.fragments_earned += tuning::FRAG_HACK;

        // Apply specific hack effect.
        match req.variant {
            HackVariant::TurretOverride => {
                if let Ok(mut turret) = targets.turrets.get_mut(req.target) {
                    turret.faction = Faction::Player;
                    turret.mode = Some(TurretHackMode::Override);
                    turret.mode_timer = tuning::HACK_DUR_TURRET * dur_mult;
                    hackable.active_hack = true;
                }
            }
            HackVariant::TurretOverclock => {
                if let Ok(mut turret) = targets.turrets.get_mut(req.target) {
                    turret.mode = Some(TurretHackMode::Overclock);
                    turret.mode_timer = tuning::HACK_DUR_TURRET_OVERCLOCK * dur_mult;
                    hackable.active_hack = true;
                }
            }
            HackVariant::CameraReveal => {
                if let Ok((mut cam, _)) = targets.cameras.get_mut(req.target) {
                    cam.mode = Some(CameraHackMode::Reveal);
                    cam.mode_timer = tuning::HACK_DUR_CAMERA_REVEAL * dur_mult;
                    hackable.active_hack = true;
                }
            }
            HackVariant::CameraDecoy => {
                if let Ok((mut cam, _)) = targets.cameras.get_mut(req.target) {
                    cam.mode = Some(CameraHackMode::Decoy);
                    cam.mode_timer = tuning::HACK_DUR_CAMERA_DECOY * dur_mult;
                    cam.decoy_pulse_timer = 0.0;
                    hackable.active_hack = true;
                }
            }
            HackVariant::DoorOpen => {
                if let Ok(mut door) = targets.doors.get_mut(req.target) {
                    door.is_open = true;
                    door.lock_timer = 0.0;
                    door.backdoor_persistent = ctx.save.unlocks.backdoor;
                    for &(c, r) in &door.tiles {
                        ctx.map.set(c, r, TileKind::DoorOpen);
                    }
                    ctx.map.nav_version += 1;
                }
            }
            HackVariant::DoorLock => {
                if let Ok(mut door) = targets.doors.get_mut(req.target) {
                    door.is_open = false;
                    door.lock_timer = tuning::HACK_DUR_DOOR_LOCK;
                    hackable.active_hack = true;
                    for &(c, r) in &door.tiles {
                        ctx.map.set(c, r, TileKind::DoorClosed);
                    }
                    ctx.map.nav_version += 1;

                    // Chain #4: pursuing enemies whose path to player is now severed become staggered.
                    let mut trapped_any = false;
                    for (e_ent, e_tf, e_enemy, _, mut e_bb, mut e_perc) in &mut targets.enemies {
                        let e_pos = e_tf.translation.truncate();
                        if matches!(
                            e_enemy.state,
                            AiState::Investigate
                                | AiState::Detect
                                | AiState::Chase
                                | AiState::Attack
                        ) && e_pos.distance(target_pos) <= 460.0
                            && !ctx.map.has_walkable_path(e_pos, player_pos)
                        {
                            trapped_any = true;
                            e_bb.target_pos = Some(target_pos);
                            e_perc.last_known_pos = Some(target_pos);
                            commands.entity(e_ent).insert(Staggered { remaining: 2.0 });
                        }
                    }
                    if trapped_any {
                        ctx.chains.trigger(ChainKind::DoorLockTrap, target_pos);
                    }
                }
            }
            HackVariant::EnemyDisrupt => {
                if targets.enemies.get_mut(req.target).is_ok() {
                    hackable.active_hack = true;
                    commands.entity(req.target).insert(HackedEnemyState {
                        mode: crate::hacking::EnemyHackMode::Disrupt,
                        timer: tuning::HACK_DUR_DISRUPT,
                        overload_detonated: false,
                    });
                }
            }
            HackVariant::EnemyControl => {
                if let Ok((_, _, enemy, _, _, _)) = targets.enemies.get_mut(req.target) {
                    hackable.active_hack = true;
                    // Elites resist Control unless Root Access is unlocked (§4.5 / §4.6).
                    if enemy.kind == EnemyType::Elite && !ctx.save.unlocks.root_access {
                        commands.entity(req.target).insert(HackedEnemyState {
                            mode: crate::hacking::EnemyHackMode::Disrupt,
                            timer: 2.0,
                            overload_detonated: false,
                        });
                    } else {
                        let dur = if enemy.kind == EnemyType::Elite {
                            tuning::HACK_DUR_CONTROL * 0.5
                        } else {
                            tuning::HACK_DUR_CONTROL
                        };
                        commands.entity(req.target).insert((
                            Faction::Player,
                            HackedEnemyState {
                                mode: crate::hacking::EnemyHackMode::Control,
                                timer: dur,
                                overload_detonated: false,
                            },
                        ));
                    }
                }
            }
            HackVariant::EnemyOverload => {
                if targets.enemies.get_mut(req.target).is_ok() {
                    hackable.active_hack = true;
                    commands.entity(req.target).insert(HackedEnemyState {
                        mode: crate::hacking::EnemyHackMode::Overload,
                        timer: tuning::HACK_DUR_OVERLOAD_FUSE,
                        overload_detonated: false,
                    });
                }
            }
            HackVariant::EnvTrigger => {
                if let Ok((_, panel)) = targets.panels.get(req.target) {
                    let group = panel.group_id;
                    let mut linked_ents = Vec::new();
                    for (p_ent, mut p) in &mut targets.panels {
                        if p.group_id == group {
                            p.active_timer = 4.0;
                            p.tick_timer = 0.0;
                            if p_ent != req.target {
                                linked_ents.push(p_ent);
                            }
                        }
                    }
                    hackable.active_hack = true;
                    for p_ent in linked_ents {
                        if let Ok((_, mut p_hack)) = targets.hackables.get_mut(p_ent) {
                            p_hack.active_hack = true;
                        }
                    }
                } else if let Ok(mut tank) = targets.tanks.get_mut(req.target)
                    && !tank.detonated
                {
                    tank.detonated = true;
                    for (e_ent, e_tf, e_enemy, e_hp, _, _) in &targets.enemies {
                        if e_hp.is_dead() {
                            continue;
                        }
                        let pos = e_tf.translation.truncate();
                        if pos.distance(target_pos) <= 130.0 {
                            let dmg = if e_enemy.kind == EnemyType::Elite {
                                65.0 * 0.5
                            } else {
                                65.0
                            };
                            writers.damage_writer.write(DamageEvent {
                                target: e_ent,
                                amount: dmg,
                                source_pos: target_pos,
                                knockback: 220.0,
                                is_crit: true,
                                pierce_shield: false,
                                attacker_faction: Faction::Player,
                                cause_label: "Coolant Tank Rupture",
                            });
                        }
                    }
                    writers.damage_writer.write(DamageEvent {
                        target: req.target,
                        amount: 100.0,
                        source_pos: target_pos,
                        knockback: 0.0,
                        is_crit: false,
                        pierce_shield: true,
                        attacker_faction: Faction::Player,
                        cause_label: "Coolant Tank Rupture",
                    });
                }
            }
        }

        // End Breach Mode cleanly after successful execution.
        ctx.breach.active = false;
        ctx.breach.real_timer = 0.0;
        ctx.breach.cooldown_remaining = tuning::BREACH_COOLDOWN;
        ctx.breach.status_banner = Some((format!("{} EXECUTED", req.variant.label()), 1.4));

        writers.success_writer.write(HackSucceededEvent {
            target: req.target,
            target_pos,
            caster_pos: player_pos,
            relay_pos: relay_origin,
            variant: req.variant,
            cost: effective_cost,
        });
    }
}

fn emit_hack_fail(
    fail_writer: &mut MessageWriter<HackFailedEvent>,
    breach: &mut BreachState,
    target_pos: Vec2,
    reason: HackFailReason,
) {
    breach.status_banner = Some((reason.message().to_owned(), 1.4));
    fail_writer.write(HackFailedEvent { target_pos, reason });
}

fn detonate_blast(
    origin: Vec2,
    radius: f32,
    base_damage: f32,
    enemies: &Query<(Entity, &Transform, &Enemy, &Health)>,
    damage_writer: &mut MessageWriter<DamageEvent>,
) {
    for (ent, tf, enemy, hp) in enemies {
        if hp.is_dead() {
            continue;
        }
        let pos = tf.translation.truncate();
        if pos.distance(origin) <= radius {
            let dmg = if enemy.kind == EnemyType::Elite {
                base_damage * 0.5
            } else {
                base_damage
            };
            damage_writer.write(DamageEvent {
                target: ent,
                amount: dmg,
                source_pos: origin,
                knockback: 220.0,
                is_crit: true,
                pierce_shield: false,
                attacker_faction: Faction::Player,
                cause_label: "Overload Detonation",
            });
        }
    }
}

type HackedEnemyTuple<'a> = (
    Entity,
    &'a Transform,
    &'a mut HackedEnemyState,
    &'a mut Hackable,
    &'a mut Faction,
);
type PanelMutTuple<'a> = (&'a mut ElectricPanel, &'a mut Hackable, &'a Transform);

#[derive(SystemParam)]
pub struct OverloadStepCtx<'w, 's> {
    chains: ResMut<'w, ChainTracker>,
    overload_writer: MessageWriter<'w, OverloadDetonatedEvent>,
    damage_writer: MessageWriter<'w, DamageEvent>,
    enemies_ro: Query<'w, 's, (Entity, &'static Transform, &'static Enemy, &'static Health)>,
}

/// Steps active enemy hack timers (Disrupt, Control, Overload fuse + Chain #1 electric panels).
pub fn step_hacked_enemy_effects(
    time: Res<Time>,
    mut commands: Commands,
    mut ctx: OverloadStepCtx,
    mut hacked_q: Query<HackedEnemyTuple>,
    mut panels: Query<PanelMutTuple, Without<HackedEnemyState>>,
) {
    let dt = time.delta_secs();
    for (ent, tf, mut state, mut hackable, mut faction) in &mut hacked_q {
        state.timer -= dt;
        if state.timer <= 0.0 {
            if state.mode == crate::hacking::EnemyHackMode::Overload && !state.overload_detonated {
                state.overload_detonated = true;
                let pos = tf.translation.truncate();
                let chain_mult = ctx.chains.damage_multiplier();
                detonate_blast(
                    pos,
                    tuning::OVERLOAD_BLAST_RADIUS,
                    tuning::OVERLOAD_BLAST_DAMAGE * chain_mult,
                    &ctx.enemies_ro,
                    &mut ctx.damage_writer,
                );
                ctx.overload_writer.write(OverloadDetonatedEvent {
                    pos,
                    radius: tuning::OVERLOAD_BLAST_RADIUS,
                });

                // Chain #1: OVERLOAD near an electric floor panel energizes its linked network.
                let mut hit_groups = Vec::new();
                for (panel, _, p_tf) in &panels {
                    if p_tf.translation.truncate().distance(pos)
                        <= tuning::OVERLOAD_BLAST_RADIUS + 20.0
                        && !hit_groups.contains(&panel.group_id)
                    {
                        hit_groups.push(panel.group_id);
                    }
                }
                if !hit_groups.is_empty() {
                    for (mut panel, mut p_hack, _) in &mut panels {
                        if hit_groups.contains(&panel.group_id) {
                            panel.active_timer = 4.0;
                            panel.tick_timer = 0.0;
                            p_hack.active_hack = true;
                        }
                    }
                    ctx.chains.trigger(ChainKind::OverloadArcPanel, pos);
                }
            }

            if state.mode == crate::hacking::EnemyHackMode::Control {
                *faction = Faction::Enemy;
            }
            hackable.active_hack = false;
            commands.entity(ent).remove::<HackedEnemyState>();
        }
    }
}

use bevy::ecs::system::SystemParam;

#[derive(SystemParam)]
pub struct HackExecutionResources<'w, 's> {
    player_q: Query<'w, 's, &'static Transform, With<Player>>,
    energy: ResMut<'w, EnergyPool>,
    trace: ResMut<'w, TraceMeter>,
    breach: ResMut<'w, BreachState>,
    session: ResMut<'w, RunSession>,
    save: Res<'w, SaveData>,
    map: ResMut<'w, TileMap>,
    chains: ResMut<'w, ChainTracker>,
    mods: Option<Res<'w, RunModifiers>>,
}

#[derive(SystemParam)]
pub struct HackTargetsQuery<'w, 's> {
    hackables: Query<'w, 's, (&'static Transform, &'static mut Hackable)>,
    turrets: Query<'w, 's, &'static mut Turret>,
    cameras: Query<'w, 's, (&'static mut SecurityCamera, &'static Transform)>,
    doors: Query<'w, 's, &'static mut DoorNode>,
    panels: Query<'w, 's, (Entity, &'static mut ElectricPanel)>,
    tanks: Query<'w, 's, &'static mut ExplosiveTank>,
    enemies: Query<
        'w,
        's,
        (
            Entity,
            &'static Transform,
            &'static Enemy,
            &'static Health,
            &'static mut Blackboard,
            &'static mut Perception,
        ),
    >,
}
