//! Debug HUD telemetry (`F3`), frame-time histogram, stuck-rescue safety net, and headless autoplay bot (§13 / §17.2).

use std::time::{Duration, Instant};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;

use crate::GameplayPlugins;
use crate::app::{PresentationSet, SimSet};
use crate::boss::{ArchitectEncounterState, TheArchitect};
use crate::combat::{Faction, Health, Projectile};
use crate::data::tuning;
use crate::enemies::Enemy;
use crate::enemies::nav::compute_grid_path;
use crate::game_state::{GameState, RunConfig, RunSession};
use crate::hacking::{
    BreachState, EnergyPool, HackExecuteRequest, HackTargetKind, HackVariant, Hackable,
};
use crate::player::{DashState, Player, PlayerInputState};
use crate::procedural::{GeneratedFacility, find_nearest_walkable, first_hop_toward};
use crate::upgrades::{UpgradeChosenEvent, UpgradeOfferState};
use crate::world::TileMap;
use crate::world::objects::{
    BreachKeyPickup, ExtractionNode, RepairStation, SectorGateNode, UpgradeCache,
};

/// Tracks live frame durations and debug overlay visibility (`F3`).
#[derive(Resource, Debug, Default)]
pub struct DebugTelemetry {
    pub show_overlay: bool,
    pub frame_ms_history: Vec<f32>,
    pub avg_ms: f32,
    pub p95_ms: f32,
    pub p99_ms: f32,
}

impl DebugTelemetry {
    /// Computes avg / p95 / p99 frame times from recent samples.
    pub fn record_ms(&mut self, ms: f32) {
        if self.frame_ms_history.len() >= 240 {
            self.frame_ms_history.remove(0);
        }
        self.frame_ms_history.push(ms);
        let mut sorted = self.frame_ms_history.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let len = sorted.len();
        if len > 0 {
            self.avg_ms = sorted.iter().sum::<f32>() / len as f32;
            self.p95_ms = sorted[((len * 95) / 100).min(len - 1)];
            self.p99_ms = sorted[((len * 99) / 100).min(len - 1)];
        }
    }
}

/// Keeps the player safely inside walkable tiles if any collision edge case pushes them into Void/Wall (§14 fallback).
pub fn rescue_stuck_player(map: Res<TileMap>, mut player_q: Query<&mut Transform, With<Player>>) {
    let Ok(mut tf) = player_q.single_mut() else {
        return;
    };
    let pos = tf.translation.truncate();
    let invalid = match map.world_to_grid(pos) {
        Some((c, r)) => map.get(c as isize, r as isize).blocks_movement(),
        None => true,
    };
    if invalid {
        let safe = find_nearest_walkable(&map, pos);
        tf.translation.x = safe.x;
        tf.translation.y = safe.y;
    }
}

#[derive(SystemParam)]
pub struct BotTargets<'w, 's> {
    enemies: Query<
        'w,
        's,
        (
            Entity,
            &'static Transform,
            &'static Faction,
            &'static Health,
        ),
        With<Enemy>,
    >,
    boss: Query<'w, 's, (Entity, &'static Transform, &'static Health), With<TheArchitect>>,
    projs: Query<'w, 's, &'static Projectile>,
    hackables: Query<'w, 's, (Entity, &'static Transform, &'static Hackable)>,
    keys: Query<'w, 's, &'static Transform, With<BreachKeyPickup>>,
    caches: Query<'w, 's, &'static Transform, With<UpgradeCache>>,
    repairs: Query<'w, 's, (&'static Transform, &'static RepairStation)>,
    gates: Query<'w, 's, &'static Transform, With<SectorGateNode>>,
    extracts: Query<'w, 's, &'static Transform, With<ExtractionNode>>,
}

#[derive(SystemParam)]
pub struct BotContext<'w, 's> {
    cfg: Res<'w, RunConfig>,
    map: Res<'w, TileMap>,
    facility: Res<'w, GeneratedFacility>,
    session: Res<'w, RunSession>,
    energy: Res<'w, EnergyPool>,
    breach: Res<'w, BreachState>,
    boss_state: Res<'w, ArchitectEncounterState>,
    input: ResMut<'w, PlayerInputState>,
    player_q: Query<'w, 's, (&'static Transform, &'static DashState), With<Player>>,
    hack_writer: MessageWriter<'w, HackExecuteRequest>,
}

/// Autonomous gameplay controller driving movement, dodging, shooting, tactical Breach hacking, and sector clearing.
pub fn step_autoplay_bot(mut ctx: BotContext, targets: BotTargets) {
    if !ctx.cfg.headless_bot {
        return;
    }
    ctx.input.external_override = true;
    ctx.input.interact_pressed = false;
    ctx.input.fire_held = false;
    ctx.input.dash_pressed = false;

    let Ok((p_tf, dash)) = ctx.player_q.single() else {
        return;
    };
    let p_pos = p_tf.translation.truncate();

    // Pick closest active hostile enemy or Architect boss.
    let nearest_enemy = targets
        .enemies
        .iter()
        .filter(|(_, _, fac, hp)| **fac == Faction::Enemy && !hp.is_dead())
        .map(|(e, t, _, _)| (e, t.translation.truncate()))
        .chain(
            targets
                .boss
                .iter()
                .filter(|(_, _, hp)| !hp.is_dead())
                .map(|(e, t, _)| (e, t.translation.truncate())),
        )
        .min_by(|(_, a), (_, b)| {
            a.distance_squared(p_pos)
                .total_cmp(&b.distance_squared(p_pos))
        });

    // Dodge nearby incoming enemy projectile when dash ready.
    let incoming = targets
        .projs
        .iter()
        .find(|p| p.active && p.owner_faction == Faction::Enemy && p.pos.distance(p_pos) <= 58.0);
    if let Some(proj) = incoming
        && dash.cooldown_remaining <= 0.0
    {
        let perp = Vec2::new(-proj.vel.y, proj.vel.x).normalize_or_zero();
        ctx.input.move_axis = if perp.length_squared() > 0.0 {
            perp
        } else {
            Vec2::Y
        };
        ctx.input.dash_pressed = true;
    } else if let Some((_, enemy_pos)) = nearest_enemy {
        // Aim & fire at nearest target; use SMG slot if unlocked, else Pulse Pistol!
        let to_enemy = enemy_pos - p_pos;
        let dist = to_enemy.length();
        let dir = to_enemy / dist.max(1e-4);
        ctx.input.aim_dir_override = Some(dir);
        ctx.input.fire_held = true;

        // Maintain tactical distance (kite away if close, advance around corners via A* if occluded).
        let desired = if dist < 130.0 {
            let away = -dir;
            let strafe = Vec2::new(-dir.y, dir.x);
            (away * 0.7 + strafe * 0.5).normalize_or_zero()
        } else if dist > 230.0 || !ctx.map.has_line_of_sight(p_pos, enemy_pos) {
            if let Some(path) = compute_grid_path(&ctx.map, p_pos, enemy_pos, false, &[])
                && let Some(&next_wp) = path.first()
            {
                (next_wp - p_pos).normalize_or_zero()
            } else {
                dir
            }
        } else {
            // Orbit strafe cleanly in clear sightlines.
            Vec2::new(-dir.y, dir.x)
        };
        ctx.input.move_axis = desired;
        if ctx
            .boss_state
            .telegraph_pos
            .is_some_and(|tp| p_pos.distance(tp) < 110.0)
            && dash.cooldown_remaining <= 0.0
        {
            ctx.input.dash_pressed = true;
        }
    } else {
        // Navigate toward objective (Key -> Gate -> Extraction -> Next Room Portal).
        let mut dest: Option<Vec2> = None;
        if let Some(kt) = targets.keys.iter().next() {
            dest = Some(kt.translation.truncate());
        } else if let Some(ct) = targets.caches.iter().next() {
            dest = Some(ct.translation.truncate());
        } else if let Some((rt, _st)) = targets.repairs.iter().find(|(_, s)| !s.used) {
            let rp = rt.translation.truncate();
            dest = Some(rp);
            if p_pos.distance(rp) <= 50.0 {
                ctx.input.interact_pressed = true;
            }
        } else if ctx.session.boss_defeated
            && let Some(et) = targets.extracts.iter().next()
        {
            let ep = et.translation.truncate();
            dest = Some(ep);
            if p_pos.distance(ep) <= 52.0 {
                ctx.input.interact_pressed = true;
            }
        } else if let Some(gt) = targets.gates.iter().next()
            && ctx.session.has_breach_key
        {
            let gp = gt.translation.truncate();
            dest = Some(gp);
            if p_pos.distance(gp) <= 56.0 {
                ctx.input.interact_pressed = true;
            }
        } else if let Some(sec) = ctx.facility.current_sector()
            && let Some(room) = ctx.facility.current_room()
        {
            let goal_room = if ctx.session.has_breach_key || sec.sector >= 4 {
                sec.gate_room
            } else {
                sec.elite_room
            };
            if let Some(next_hop) = first_hop_toward(sec, room.id, goal_room)
                && let Some(portal) = room.portals.iter().find(|p| p.target_room == next_hop)
                && let Some(&(c, r)) = portal.tiles.first()
            {
                dest = Some(ctx.map.grid_to_world(c, r));
            } else if let Some(portal) = room.portals.first()
                && let Some(&(c, r)) = portal.tiles.first()
            {
                dest = Some(ctx.map.grid_to_world(c, r));
            }
        }

        if let Some(goal) = dest {
            if let Some(path) = compute_grid_path(&ctx.map, p_pos, goal, false, &[])
                && let Some(&next_wp) = path.first()
            {
                ctx.input.move_axis = (next_wp - p_pos).normalize_or_zero();
            } else {
                ctx.input.move_axis = (goal - p_pos).normalize_or_zero();
            }
        } else {
            ctx.input.move_axis = Vec2::ZERO;
        }
    }

    // Tactical auto-hack: exploit Turrets, Boss Core Nodes, Cameras, and Enemies when energy >= 45.
    if ctx.breach.lockout_remaining <= 0.0 && ctx.energy.current >= 45.0 {
        for (ent, h_tf, h) in &targets.hackables {
            let h_pos = h_tf.translation.truncate();
            if h.active_hack
                || h_pos.distance(p_pos) > tuning::HACK_RANGE
                || !ctx.map.has_line_of_sight(p_pos, h_pos)
            {
                continue;
            }
            let variant = match h.kind {
                HackTargetKind::Turret => HackVariant::TurretOverride,
                HackTargetKind::Camera => HackVariant::CameraReveal,
                HackTargetKind::Enemy => HackVariant::EnemyOverload,
                HackTargetKind::Environment => HackVariant::EnvTrigger,
                HackTargetKind::Door => continue,
            };
            ctx.hack_writer.write(HackExecuteRequest {
                target: ent,
                variant,
            });
            break;
        }
    }
}

/// Automatically picks an upgrade card when running headless simulation.
pub fn bot_auto_pick_upgrade(
    cfg: Res<RunConfig>,
    offer: Res<UpgradeOfferState>,
    mut chosen: MessageWriter<UpgradeChosenEvent>,
) {
    if !cfg.headless_bot {
        return;
    }
    if let Some(&first) = offer.choices.first() {
        chosen.write(UpgradeChosenEvent { id: first });
    }
}

#[derive(Component)]
struct DebugOverlayText;

fn toggle_debug_overlay(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut telemetry: ResMut<DebugTelemetry>,
) {
    if let Some(keys) = keys
        && keys.just_pressed(KeyCode::F3)
    {
        telemetry.show_overlay = !telemetry.show_overlay;
    }
}

fn spawn_debug_overlay(mut commands: Commands) {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(12.0),
                bottom: Val::Px(74.0),
                padding: UiRect::all(Val::Px(8.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.03, 0.05, 0.80)),
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .with_children(|root| {
            root.spawn((
                DebugOverlayText,
                Text::new(""),
                TextFont::from_font_size(FontSize::Px(11.5)),
                TextColor(Color::srgb(0.55, 0.95, 0.70)),
            ));
        });
}

fn update_debug_overlay(
    real_time: Res<Time<Real>>,
    mut telemetry: ResMut<DebugTelemetry>,
    session: Res<RunSession>,
    facility: Res<GeneratedFacility>,
    enemies: Query<&Enemy>,
    mut text_q: Query<(&ChildOf, &mut Text), With<DebugOverlayText>>,
    mut vis_q: Query<&mut Visibility, Without<DebugOverlayText>>,
) {
    let ms = real_time.delta_secs() * 1000.0;
    if ms > 0.001 && ms < 250.0 {
        telemetry.record_ms(ms);
    }
    let show = telemetry.show_overlay;
    if let Ok((parent, mut txt)) = text_q.single_mut() {
        if let Ok(mut vis) = vis_q.get_mut(parent.parent()) {
            *vis = if show {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
        if show {
            let fps = if telemetry.avg_ms > 0.01 {
                1000.0 / telemetry.avg_ms
            } else {
                60.0
            };
            txt.0 = format!(
                "F3 TELEMETRY // FPS {:.1} (avg {:.2}ms / p95 {:.2}ms / p99 {:.2}ms)\nSEC {} ROOM {} HASH {:#X} | ENEMIES {} | FALLBACKS {}",
                fps,
                telemetry.avg_ms,
                telemetry.p95_ms,
                telemetry.p99_ms,
                session.sector,
                session.room_id,
                facility.structural_hash & 0xFFFF_FFFF,
                enemies.iter().count(),
                facility.fallback_count
            );
        }
    }
}

/// Summary printed by `--sim` headless campaign sweeps (§17.2).
#[derive(Debug, Clone)]
pub struct SimReport {
    pub runs: usize,
    pub victories: usize,
    pub defeats: usize,
    pub max_sector_reached: u8,
    pub avg_sector: f32,
    pub avg_kills: f32,
    pub avg_hacks: f32,
    pub avg_elapsed_s: f32,
    pub avg_step_us: f32,
    pub p99_step_us: f32,
}

/// Executes `runs` deterministic headless full-gameplay bot simulations and returns telemetry metrics.
pub fn run_headless_bot_sim(runs: usize, seed_start: u64, max_ticks_per_run: usize) -> SimReport {
    let mut victories = 0usize;
    let mut defeats = 0usize;
    let mut max_sec = 1u8;
    let mut total_sec = 0usize;
    let mut total_kills = 0usize;
    let mut total_hacks = 0usize;
    let mut total_elapsed = 0.0f32;
    let mut step_us_samples: Vec<f32> = Vec::new();

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, GameplayPlugins))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / 60.0,
        )));
    app.update();
    app.update();

    for i in 0..runs {
        let seed = seed_start + i as u64;
        {
            let mut cfg = app.world_mut().resource_mut::<RunConfig>();
            cfg.seed = seed;
            cfg.seed_label = format!("SIM-{seed}");
            cfg.use_procgen = true;
            cfg.headless_bot = true;
        }
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();

        for _ in 0..max_ticks_per_run {
            let t0 = Instant::now();
            app.update();
            step_us_samples.push(t0.elapsed().as_secs_f32() * 1_000_000.0);

            let state = *app.world().resource::<State<GameState>>().get();
            if matches!(state, GameState::GameOver | GameState::Victory) {
                if state == GameState::Victory {
                    victories += 1;
                } else {
                    defeats += 1;
                }
                break;
            }
        }

        let s = app.world().resource::<RunSession>().clone();
        max_sec = max_sec.max(s.sector);
        total_sec += usize::from(s.sector);
        total_kills += s.kills as usize;
        total_hacks += s.hacks_performed as usize;
        total_elapsed += s.elapsed_secs;

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Menu);
        app.update();
        app.update();
    }

    step_us_samples.sort_by(|a, b| a.total_cmp(b));
    let n = runs.max(1) as f32;
    let avg_step_us = if step_us_samples.is_empty() {
        0.0
    } else {
        step_us_samples.iter().sum::<f32>() / step_us_samples.len() as f32
    };
    let p99_step_us = if step_us_samples.is_empty() {
        0.0
    } else {
        step_us_samples[((step_us_samples.len() * 99) / 100).min(step_us_samples.len() - 1)]
    };

    SimReport {
        runs,
        victories,
        defeats,
        max_sector_reached: max_sec,
        avg_sector: total_sec as f32 / n,
        avg_kills: total_kills as f32 / n,
        avg_hacks: total_hacks as f32 / n,
        avg_elapsed_s: total_elapsed / n,
        avg_step_us,
        p99_step_us,
    }
}

/// Debug & QA harness plugin registering F3 overlay, stuck rescue, and headless autoplay bot.
pub struct DebugPlugin;

impl Plugin for DebugPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DebugTelemetry>()
            .add_systems(Startup, spawn_debug_overlay)
            .add_systems(
                FixedUpdate,
                (step_autoplay_bot, rescue_stuck_player)
                    .chain()
                    .in_set(SimSet::Input),
            )
            .add_systems(
                Update,
                (
                    bot_auto_pick_upgrade.run_if(in_state(GameState::UpgradeSelect)),
                    toggle_debug_overlay,
                    update_debug_overlay,
                )
                    .in_set(PresentationSet::UiSync),
            );
    }
}
