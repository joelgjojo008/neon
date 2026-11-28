//! The Architect 3-phase boss encounter, Core Nodes, Lockout Pulse, and 20s extraction collapse (§10).

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::combat::{
    ColliderRadius, DamageEvent, DeathEvent, Faction, Health, SpawnProjectileRequest,
};
use crate::data::enemies::EnemyType;
use crate::data::tuning;
use crate::enemies::spawn_enemy_entity;
use crate::game_state::{ActiveRun, GameState, RunConfig, RunOutcome, RunSession, run_cleanup};
use crate::hacking::{BreachState, HackSucceededEvent, HackTargetKind, Hackable};
use crate::player::Player;
use crate::procedural::{GeneratedFacility, RoomType, find_nearest_walkable};
use crate::world::TileMap;
use crate::world::objects::{ExtractionNode, RoomEntity};

/// Phases of The Architect encounter (§10.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BossPhase {
    #[default]
    Phase1Deployment,
    Phase2Lockdown,
    Phase3Purge,
}

impl BossPhase {
    /// Human-readable phase banner shown in boss HUD.
    pub fn label(self) -> &'static str {
        match self {
            Self::Phase1Deployment => "PHASE I // DEPLOYMENT",
            Self::Phase2Lockdown => "PHASE II // LOCKDOWN",
            Self::Phase3Purge => "PHASE III // PURGE",
        }
    }
}

/// Marker & combat state on The Architect boss entity.
#[derive(Component, Debug, Clone)]
pub struct TheArchitect {
    pub phase: BossPhase,
    pub attack_timer: f32,
    pub telegraph_timer: f32,
    pub pending_attack: BossAttackKind,
    pub area_target: Option<Vec2>,
    pub area_telegraph: f32,
    pub sweep_angle: f32,
    pub summon_cooldown: f32,
}

impl Default for TheArchitect {
    fn default() -> Self {
        Self {
            phase: BossPhase::Phase1Deployment,
            attack_timer: 1.1,
            telegraph_timer: 0.0,
            pending_attack: BossAttackKind::RadialSpread,
            area_target: None,
            area_telegraph: 0.0,
            sweep_angle: 0.0,
            summon_cooldown: 4.5,
        }
    }
}

/// Telegraphed attack archetypes used by The Architect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BossAttackKind {
    RadialSpread,
    LockoutPulse,
    PurgeSweep,
}

/// Hackable Core Node orbiting the Architect arena; hacking deals heavy shield/boss feedback damage (§10.1).
#[derive(Component, Debug, Clone)]
pub struct BossCoreNode {
    pub index: u8,
}

/// Global encounter tracker synced with HUD and BossPlugin.
#[derive(Resource, Debug, Default, Clone)]
pub struct ArchitectEncounterState {
    pub spawned: bool,
    pub defeated: bool,
    pub boss_entity: Option<Entity>,
    pub phase: BossPhase,
    pub hp: f32,
    pub max_hp: f32,
    pub shield: f32,
    pub telegraph_pos: Option<Vec2>,
    pub telegraph_radius: f32,
    pub lockout_telegraph: f32,
    pub collapse_pulse_timer: f32,
}

fn reset_boss_state(mut state: ResMut<ArchitectEncounterState>) {
    *state = ArchitectEncounterState::default();
}

/// Spawns The Architect and its two hackable Core Nodes when entering `RoomType::BossArena`.
pub fn check_spawn_architect(
    cfg: Res<RunConfig>,
    mut commands: Commands,
    facility: Res<GeneratedFacility>,
    map: Res<TileMap>,
    mut boss_state: ResMut<ArchitectEncounterState>,
    mut session: ResMut<RunSession>,
) {
    if !cfg.use_procgen || boss_state.spawned || boss_state.defeated {
        return;
    }
    let Some(room) = facility.current_room() else {
        return;
    };
    if room.room_type != RoomType::BossArena || room.cleared {
        return;
    }

    let center =
        find_nearest_walkable(&map, map.grid_to_world((map.width * 2) / 3, map.height / 2));
    let hp_scale = 1.0 + f32::from(cfg.escalation_level) * 0.15;
    let max_hp = tuning::BOSS_MAX_HP * hp_scale;
    let boss_ent = commands
        .spawn((
            TheArchitect::default(),
            Faction::Enemy,
            Health::new(max_hp, 250.0),
            ColliderRadius(28.0),
            Transform::from_translation(center.extend(9.5)),
            RoomEntity,
            run_cleanup(),
        ))
        .id();

    for (idx, offset) in [Vec2::new(-180.0, 140.0), Vec2::new(-180.0, -140.0)]
        .into_iter()
        .enumerate()
    {
        let node_pos = find_nearest_walkable(&map, center + offset);
        commands.spawn((
            BossCoreNode { index: idx as u8 },
            Hackable::new(HackTargetKind::Turret, tuning::HACK_COST_TURRET),
            Transform::from_translation(node_pos.extend(7.0)),
            RoomEntity,
            run_cleanup(),
        ));
    }

    boss_state.spawned = true;
    boss_state.boss_entity = Some(boss_ent);
    boss_state.phase = BossPhase::Phase1Deployment;
    boss_state.hp = max_hp;
    boss_state.max_hp = max_hp;
    boss_state.shield = 250.0;
    session.objective_text = "SEVER THE ARCHITECT".to_owned();
    session.objective_world_pos = Some(center);
}

#[derive(SystemParam)]
pub struct ArchitectStepCtx<'w, 's> {
    time: Res<'w, Time>,
    map: Res<'w, TileMap>,
    session: ResMut<'w, RunSession>,
    breach: ResMut<'w, BreachState>,
    boss_state: ResMut<'w, ArchitectEncounterState>,
    player_q: Query<'w, 's, (Entity, &'static Transform), With<Player>>,
    enemies_count: Query<'w, 's, &'static crate::enemies::Enemy>,
    damage_writer: MessageWriter<'w, DamageEvent>,
    proj_writer: MessageWriter<'w, SpawnProjectileRequest>,
}

/// Steps The Architect's 3-phase AI, telegraphed attacks, Core Node feedback, and Extraction collapse.
pub fn step_architect_boss(
    mut commands: Commands,
    mut ctx: ArchitectStepCtx,
    mut boss_q: Query<(Entity, &mut TheArchitect, &mut Health, &mut Transform), Without<Player>>,
    mut hack_succ: MessageReader<HackSucceededEvent>,
    core_nodes: Query<Entity, With<BossCoreNode>>,
    mut deaths: MessageReader<DeathEvent>,
    mut next_state: ResMut<NextState<GameState>>,
) {
    let dt = ctx.time.delta_secs();
    let player_info = ctx
        .player_q
        .single()
        .ok()
        .map(|(e, t)| (e, t.translation.truncate()));

    // Check Boss defeat via DeathEvent.
    for ev in deaths.read() {
        if ctx.boss_state.boss_entity == Some(ev.entity) && !ctx.boss_state.defeated {
            ctx.boss_state.defeated = true;
            ctx.boss_state.hp = 0.0;
            ctx.boss_state.boss_entity = None;
            ctx.boss_state.telegraph_pos = None;
            ctx.boss_state.lockout_telegraph = 0.0;
            ctx.session.boss_defeated = true;
            ctx.session.fragments_earned += tuning::FRAG_BOSS;
            ctx.session.extraction_timer = Some(tuning::EXTRACTION_COUNTDOWN_SECS);
            ctx.session.objective_text = "REACH EXTRACTION UPLINK BEFORE COLLAPSE!".to_owned();

            let uplink_pos =
                find_nearest_walkable(&ctx.map, ctx.map.grid_to_world(3, ctx.map.height / 2));
            ctx.session.objective_world_pos = Some(uplink_pos);
            commands.spawn((
                ExtractionNode,
                Transform::from_translation(uplink_pos.extend(7.0)),
                RoomEntity,
                run_cleanup(),
            ));
        }
    }

    // Handle hacking of Boss Core Nodes -> overload Architect shield/HP + interrupt Lockout!
    for ev in hack_succ.read() {
        if core_nodes.get(ev.target).is_ok()
            && let Some(boss_ent) = ctx.boss_state.boss_entity
        {
            ctx.breach.lockout_remaining = 0.0;
            ctx.damage_writer.write(DamageEvent {
                target: boss_ent,
                amount: 180.0,
                source_pos: ev.target_pos,
                knockback: 0.0,
                is_crit: true,
                pierce_shield: false,
                attacker_faction: Faction::Player,
                cause_label: "Core Node Feedback",
            });
        }
    }

    // Step post-boss 20s Extraction network collapse countdown (§3 / §10.2).
    if ctx.boss_state.defeated
        && let Some(ref mut countdown) = ctx.session.extraction_timer
    {
        *countdown = (*countdown - dt).max(0.0);
        ctx.boss_state.collapse_pulse_timer -= dt;
        if ctx.boss_state.collapse_pulse_timer <= 0.0 {
            ctx.boss_state.collapse_pulse_timer = 4.0;
            if ctx.enemies_count.iter().count() < tuning::MAX_CONCURRENT_ENEMIES {
                let spawn_p = find_nearest_walkable(
                    &ctx.map,
                    ctx.map.grid_to_world(ctx.map.width - 3, ctx.map.height / 2),
                );
                spawn_enemy_entity(&mut commands, spawn_p, EnemyType::Drone);
            }
        }
        if *countdown <= 0.0 {
            ctx.session.cause_of_death =
                Some("Facility Collapse Exceeded Extraction Window".to_owned());
            ctx.session.outcome = Some(RunOutcome::Defeat);
            next_state.set_if_different(GameState::GameOver);
            return;
        }
    }

    let Ok((_, mut boss, hp, mut tf)) = boss_q.single_mut() else {
        return;
    };

    let ratio = (hp.current / hp.max.max(1.0)).clamp(0.0, 1.0);
    let new_phase = if ratio > tuning::BOSS_PHASE2_THRESHOLD {
        BossPhase::Phase1Deployment
    } else if ratio > tuning::BOSS_PHASE3_THRESHOLD {
        BossPhase::Phase2Lockdown
    } else {
        BossPhase::Phase3Purge
    };
    if new_phase != boss.phase {
        boss.phase = new_phase;
        boss.attack_timer = 0.7;
        boss.telegraph_timer = 0.0;
        boss.area_telegraph = 0.0;
    }

    ctx.boss_state.phase = boss.phase;
    ctx.boss_state.hp = hp.current;
    ctx.boss_state.max_hp = hp.max;
    ctx.boss_state.shield = hp.shield;

    let b_pos = tf.translation.truncate();
    let Some((p_ent, p_pos)) = player_info else {
        return;
    };

    // Drift gently around arena center while facing player.
    boss.sweep_angle += dt
        * match boss.phase {
            BossPhase::Phase1Deployment => 0.45,
            BossPhase::Phase2Lockdown => 0.7,
            BossPhase::Phase3Purge => 1.05,
        };
    let anchor = ctx
        .map
        .grid_to_world(ctx.map.width / 2 + 2, ctx.map.height / 2)
        + Vec2::new(boss.sweep_angle.cos() * 48.0, boss.sweep_angle.sin() * 90.0);
    let delta = anchor - b_pos;
    if delta.length() > 4.0 {
        let next = ctx
            .map
            .resolve_circle_collision(b_pos + delta.normalize() * (95.0 * dt), 28.0);
        tf.translation.x = next.x;
        tf.translation.y = next.y;
    }

    // Periodic Drone reinforcement summons.
    boss.summon_cooldown -= dt;
    if boss.summon_cooldown <= 0.0 {
        boss.summon_cooldown = match boss.phase {
            BossPhase::Phase1Deployment => 7.5,
            BossPhase::Phase2Lockdown => 6.0,
            BossPhase::Phase3Purge => 4.5,
        };
        if ctx.enemies_count.iter().count() < 6 {
            let dp = find_nearest_walkable(&ctx.map, b_pos + Vec2::new(-52.0, 56.0));
            spawn_enemy_entity(&mut commands, dp, EnemyType::Drone);
        }
    }

    // Telegraphed Area Surge (Phase 2/3).
    if boss.area_telegraph > 0.0 {
        boss.area_telegraph -= dt;
        ctx.boss_state.telegraph_pos = boss.area_target;
        ctx.boss_state.telegraph_radius = 95.0;
        if boss.area_telegraph <= 0.0
            && let Some(zone) = boss.area_target.take()
        {
            ctx.boss_state.telegraph_pos = None;
            if p_pos.distance(zone) <= 95.0 {
                ctx.damage_writer.write(DamageEvent {
                    target: p_ent,
                    amount: 26.0,
                    source_pos: zone,
                    knockback: 220.0,
                    is_crit: true,
                    pierce_shield: false,
                    attacker_faction: Faction::Enemy,
                    cause_label: "Architect Purge Surge",
                });
            }
        }
    }

    // Telegraphed Primary Pattern / Lockout Pulse (§10.1 / §15: 0.65s proj / 1.05s area telegraph).
    if boss.telegraph_timer > 0.0 {
        boss.telegraph_timer -= dt;
        if boss.telegraph_timer <= 0.0 {
            ctx.boss_state.lockout_telegraph = 0.0;
            let to_player = (p_pos - b_pos).normalize_or_zero();
            match boss.pending_attack {
                BossAttackKind::RadialSpread => {
                    let count = 5;
                    for i in 0..count {
                        let ang = (i as f32 - 2.0) * 0.22;
                        let dir = Vec2::from_angle(ang).rotate(to_player);
                        ctx.proj_writer.write(SpawnProjectileRequest {
                            owner_faction: Faction::Enemy,
                            pos: b_pos + dir * 24.0,
                            vel: dir * 390.0,
                            radius: 7.0,
                            damage: 18.0,
                            knockback: 90.0,
                            pierce: 0,
                            lifetime: 2.4,
                            is_crit: false,
                            is_charged: false,
                        });
                    }
                }
                BossAttackKind::LockoutPulse => {
                    ctx.breach.active = false;
                    ctx.breach.lockout_remaining = 3.2;
                    boss.area_target = Some(p_pos);
                    boss.area_telegraph = tuning::BOSS_AREA_TELEGRAPH;
                }
                BossAttackKind::PurgeSweep => {
                    for i in 0..8 {
                        let ang = boss.sweep_angle + (i as f32 * std::f32::consts::TAU / 8.0);
                        let dir = Vec2::from_angle(ang);
                        ctx.proj_writer.write(SpawnProjectileRequest {
                            owner_faction: Faction::Enemy,
                            pos: b_pos + dir * 24.0,
                            vel: dir * 420.0,
                            radius: 7.5,
                            damage: 20.0,
                            knockback: 110.0,
                            pierce: 0,
                            lifetime: 2.6,
                            is_crit: false,
                            is_charged: false,
                        });
                    }
                    boss.area_target = Some(p_pos);
                    boss.area_telegraph = tuning::BOSS_AREA_TELEGRAPH * 0.85;
                }
            }
        }
    } else {
        boss.attack_timer -= dt;
        if boss.attack_timer <= 0.0 {
            match boss.phase {
                BossPhase::Phase1Deployment => {
                    boss.pending_attack = BossAttackKind::RadialSpread;
                    boss.telegraph_timer = tuning::BOSS_PROJECTILE_TELEGRAPH;
                    boss.attack_timer = 1.65;
                }
                BossPhase::Phase2Lockdown => {
                    boss.pending_attack = if boss.area_target.is_none() {
                        BossAttackKind::LockoutPulse
                    } else {
                        BossAttackKind::RadialSpread
                    };
                    boss.telegraph_timer = tuning::BOSS_PROJECTILE_TELEGRAPH;
                    ctx.boss_state.lockout_telegraph =
                        if boss.pending_attack == BossAttackKind::LockoutPulse {
                            tuning::BOSS_PROJECTILE_TELEGRAPH
                        } else {
                            0.0
                        };
                    boss.attack_timer = 1.45;
                }
                BossPhase::Phase3Purge => {
                    boss.pending_attack = BossAttackKind::PurgeSweep;
                    boss.telegraph_timer = tuning::BOSS_PROJECTILE_TELEGRAPH * 0.85;
                    boss.attack_timer = 1.25;
                }
            }
        }
    }
}

/// Boss plugin managing The Architect, Core Nodes, and Extraction Collapse.
pub struct BossPlugin;

impl Plugin for BossPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ArchitectEncounterState>()
            .add_systems(OnEnter(ActiveRun), reset_boss_state)
            .add_systems(
                FixedUpdate,
                (check_spawn_architect, step_architect_boss)
                    .chain()
                    .in_set(crate::app::SimSet::AiPerception),
            );
    }
}
