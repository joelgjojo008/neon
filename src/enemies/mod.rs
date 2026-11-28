use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rand::RngExt;

use crate::app::{CombatRng, SimSet};
use crate::combat::{
    ColliderRadius, DamageEvent, DeathEvent, Faction, Health, RepairPickup, SpawnProjectileRequest,
};
use crate::data::enemies::{EnemyParams, EnemyType};
use crate::data::tuning;
use crate::game_state::{ActiveRun, RunConfig, RunSession, run_cleanup};
use crate::hacking::{
    ChainKind, ChainTracker, EnemyHackMode, HackTargetKind, Hackable, HackedEnemyState, Staggered,
    TraceAlertEvent,
};
use crate::player::Player;
use crate::weapons::WeaponFiredEvent;
use crate::world::TileMap;
use crate::world::objects::{ElectricPanel, RoomEntity};

pub mod nav;
use nav::{NavPath, compute_grid_path};

const MAX_ASTAR_PER_FRAME: usize = 6;

/// Unified FSM states across all 6 enemy archetypes (§6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AiState {
    Idle,
    #[default]
    Patrol,
    Detect,
    Chase,
    Attack,
    Investigate,
    Recover,
    Dead,
}

/// Tactical squad role assigned to coordinate flanking vs pressure (§6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SquadRole {
    #[default]
    Suppressor,
    FlankerLeft,
    FlankerRight,
}

/// Curated tactical wave composition recipes (§7.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncounterRecipe {
    Pincer,
    Fortress,
    Pursuit,
    Gridlock,
    Vanguard,
}

impl EncounterRecipe {
    /// Expands a recipe into a concrete list of enemy archetypes scaled by depth budget.
    pub fn expand(self, budget: u32) -> Vec<EnemyType> {
        let mut out = match self {
            Self::Pincer => vec![EnemyType::Scout, EnemyType::Scout, EnemyType::Drone],
            Self::Fortress => vec![EnemyType::Tank, EnemyType::Sniper],
            Self::Pursuit => vec![EnemyType::Hunter, EnemyType::Hunter, EnemyType::Scout],
            Self::Gridlock => vec![
                EnemyType::Tank,
                EnemyType::Drone,
                EnemyType::Drone,
                EnemyType::Scout,
            ],
            Self::Vanguard => vec![EnemyType::Elite, EnemyType::Scout, EnemyType::Scout],
        };
        let mut spent: u32 = out
            .iter()
            .map(|k| EnemyParams::for_type(*k).threat_cost)
            .sum();
        let extras = [EnemyType::Scout, EnemyType::Drone, EnemyType::Hunter];
        let mut idx = 0;
        while spent + 2 <= budget && out.len() < tuning::MAX_CONCURRENT_ENEMIES {
            let extra = extras[idx % extras.len()];
            out.push(extra);
            spent += EnemyParams::for_type(extra).threat_cost;
            idx += 1;
        }
        out
    }
}

/// Core marker and state data for all 6 enemy archetypes.
#[derive(Component, Debug, Clone)]
pub struct Enemy {
    pub kind: EnemyType,
    pub state: AiState,
    pub role: SquadRole,
    pub state_timer: f32,
    pub attack_windup: f32,
    pub attack_cooldown: f32,
    pub dash_active: f32,
    pub dash_dir: Vec2,
    pub strike_dealt: bool,
    pub burst_left: u8,
    pub burst_timer: f32,
    pub facing: Vec2,
    pub patrol_anchor: Vec2,
    pub patrol_target: Vec2,
    pub search_steps_left: u8,
    pub sniper_laser_end: Option<Vec2>,
    pub phase_toggle: bool,
}

/// Perception state preventing enemy omniscience (§6.2).
#[derive(Component, Debug, Clone, Default)]
pub struct Perception {
    pub sees_player: bool,
    pub last_known_pos: Option<Vec2>,
    pub memory_timer: f32,
    pub heard_noise_pos: Option<Vec2>,
    pub pending_alert_timer: f32,
    pub pending_alert_pos: Option<Vec2>,
}

/// Shared blackboard holding tactical target entity/pos and alert level.
#[derive(Component, Debug, Clone, Default)]
pub struct Blackboard {
    pub alert_level: f32,
    pub target_pos: Option<Vec2>,
    pub target_entity: Option<Entity>,
    pub alerted_allies: bool,
}

/// Audible noise impulse emitted by shots, dashes, decoys, and explosions (§6.2).
#[derive(Message, Debug, Clone)]
pub struct NoiseEvent {
    pub origin: Vec2,
    pub radius: f32,
}

/// Tracks staggered perception frame counter and buffered noises so staggered ticks never miss shots.
#[derive(Resource, Default)]
pub struct AiCoordinator {
    pub tick: u64,
    pub recent_noises: Vec<(Vec2, f32, f32)>,
}

/// Spawns baseline enemies defined in `TileMap.enemy_spawns` on run entry.
pub fn spawn_enemies_from_map(mut commands: Commands, map: Res<TileMap>) {
    for (idx, &(spawn_pos, kind)) in map.enemy_spawns.iter().enumerate() {
        let role = match idx % 3 {
            1 => SquadRole::FlankerLeft,
            2 => SquadRole::FlankerRight,
            _ => SquadRole::Suppressor,
        };
        spawn_enemy_with_role(&mut commands, spawn_pos, kind, role);
    }
}

/// Spawns a single enemy of `kind` at `pos` with `Hackable` and `NavPath`.
pub fn spawn_enemy_entity(commands: &mut Commands, pos: Vec2, kind: EnemyType) -> Entity {
    spawn_enemy_with_role(commands, pos, kind, SquadRole::Suppressor)
}

/// Spawns an enemy with a specific squad role.
pub fn spawn_enemy_with_role(
    commands: &mut Commands,
    pos: Vec2,
    kind: EnemyType,
    role: SquadRole,
) -> Entity {
    let params = EnemyParams::for_type(kind);
    let patrol_target = pos + Vec2::new(-96.0, 0.0);
    commands
        .spawn((
            Enemy {
                kind,
                state: AiState::Patrol,
                role,
                state_timer: 0.0,
                attack_windup: 0.0,
                attack_cooldown: 0.0,
                dash_active: 0.0,
                dash_dir: -Vec2::X,
                strike_dealt: false,
                burst_left: 0,
                burst_timer: 0.0,
                facing: -Vec2::X,
                patrol_anchor: pos,
                patrol_target,
                search_steps_left: 2,
                sniper_laser_end: None,
                phase_toggle: false,
            },
            Perception::default(),
            Blackboard::default(),
            NavPath::default(),
            Hackable::new(HackTargetKind::Enemy, tuning::HACK_COST_ENEMY_DISRUPT),
            Faction::Enemy,
            Health::new(params.max_hp, params.max_shield),
            ColliderRadius(params.radius),
            Transform::from_translation(pos.extend(9.0)),
            RoomEntity,
            run_cleanup(),
        ))
        .id()
}

/// Dispatches reinforcement drones when Security Trace hits threshold 50 (§4.1).
pub fn spawn_trace_reinforcements(
    mut commands: Commands,
    mut alerts: MessageReader<TraceAlertEvent>,
    map: Res<TileMap>,
    existing: Query<&Enemy>,
) {
    for alert in alerts.read() {
        if *alert == TraceAlertEvent::DroneDispatch
            && existing.iter().count() < tuning::MAX_CONCURRENT_ENEMIES
        {
            let spawn_pos =
                map.enemy_spawns.last().map(|(p, _)| *p).unwrap_or_else(|| {
                    map.grid_to_world(map.width.saturating_sub(3), map.height / 2)
                });
            spawn_enemy_entity(&mut commands, spawn_pos, EnemyType::Drone);
        }
    }
}

/// Handles Drone crash damage onto ground enemies and rare repair drops on enemy death (§6.4).
pub fn handle_enemy_death_effects(
    mut commands: Commands,
    mut deaths: MessageReader<DeathEvent>,
    mut rng: ResMut<CombatRng>,
    enemies_ro: Query<(Entity, &Transform, &Enemy, &Health)>,
    mut damage_writer: MessageWriter<DamageEvent>,
) {
    for ev in deaths.read() {
        if ev.faction != Faction::Enemy {
            continue;
        }
        // Destroyed Drones crash and damage ground enemies nearby (§6.4).
        if ev.enemy_type == Some(EnemyType::Drone) {
            for (other_e, o_tf, o_enemy, o_hp) in &enemies_ro {
                if other_e == ev.entity
                    || o_hp.is_dead()
                    || EnemyParams::for_type(o_enemy.kind).hovers
                {
                    continue;
                }
                if o_tf.translation.truncate().distance(ev.pos) <= 75.0 {
                    damage_writer.write(DamageEvent {
                        target: other_e,
                        amount: 25.0,
                        source_pos: ev.pos,
                        knockback: 140.0,
                        is_crit: false,
                        pierce_shield: false,
                        attacker_faction: Faction::Player,
                        cause_label: "Drone Crash",
                    });
                }
            }
        }
        // Rare 12% repair patch drop (+20 HP).
        if rng.0.random_bool(0.12) {
            commands.spawn((
                RepairPickup { heal_amount: 20.0 },
                Transform::from_translation((ev.pos + Vec2::new(10.0, 0.0)).extend(6.0)),
                RoomEntity,
                run_cleanup(),
            ));
        }
    }
}

/// Bridges gunfire into `NoiseEvent`s for enemy hearing.
pub fn emit_weapon_noise(
    mut fired: MessageReader<WeaponFiredEvent>,
    mut noise: MessageWriter<NoiseEvent>,
) {
    for ev in fired.read() {
        noise.write(NoiseEvent {
            origin: ev.pos,
            radius: 360.0,
        });
    }
}

type PerceptionEnemyTuple<'a> = (
    Entity,
    &'a Transform,
    &'a Enemy,
    &'a Faction,
    &'a Health,
    &'a mut Perception,
    &'a mut Blackboard,
    Option<&'a HackedEnemyState>,
);

/// Updates enemy vision cones, LOS, hearing, delayed alert propagation, and aggro swaps (§6.2).
pub fn update_enemy_perception(
    time: Res<Time>,
    map: Res<TileMap>,
    mut coord: ResMut<AiCoordinator>,
    mut noise_reader: MessageReader<NoiseEvent>,
    mut chains: ResMut<ChainTracker>,
    player_q: Query<(Entity, &Transform, &Health), With<Player>>,
    mut enemies: Query<PerceptionEnemyTuple>,
) {
    let dt = time.delta_secs();
    coord.tick = coord.tick.wrapping_add(1);
    for (_, _, ttl) in &mut coord.recent_noises {
        *ttl -= dt;
    }
    coord.recent_noises.retain(|&(_, _, ttl)| ttl > 0.0);
    for n in noise_reader.read() {
        coord.recent_noises.push((n.origin, n.radius, 0.16));
    }

    let player_info = player_q
        .single()
        .ok()
        .filter(|(_, _, hp)| !hp.is_dead())
        .map(|(ent, tf, _)| (ent, tf.translation.truncate()));

    let actor_snapshot: Vec<(Entity, Vec2, Faction, bool)> = enemies
        .iter()
        .filter(|(_, _, _, _, hp, _, _, _)| !hp.is_dead())
        .map(|(e, tf, _, f, _, _, _, h)| {
            let is_ctrl = h.is_some_and(|s| s.mode == EnemyHackMode::Control);
            (e, tf.translation.truncate(), *f, is_ctrl)
        })
        .collect();

    let mut newly_alerted_origins: Vec<(Vec2, Vec2)> = Vec::new();

    for (ent, tf, enemy, &faction, hp, mut perc, mut bb, hacked) in &mut enemies {
        if hp.is_dead() {
            continue;
        }
        let params = EnemyParams::for_type(enemy.kind);
        let pos = tf.translation.truncate();

        // Advance pending delayed comms alert (§6.2: 0.3-0.6s delay, not instant).
        if perc.pending_alert_timer > 0.0 {
            perc.pending_alert_timer -= dt;
            if perc.pending_alert_timer <= 0.0
                && let Some(alert_pos) = perc.pending_alert_pos.take()
            {
                perc.last_known_pos = Some(alert_pos);
                perc.memory_timer = 8.0;
                bb.target_pos = Some(alert_pos);
                bb.alert_level = 0.8;
            }
        }

        // Controlled enemy hunts nearest hostile Faction::Enemy.
        if hacked.is_some_and(|h| h.mode == EnemyHackMode::Control) || faction == Faction::Player {
            perc.sees_player = false;
            let nearest_foe = actor_snapshot
                .iter()
                .filter(|(other_e, _, other_f, _)| *other_e != ent && *other_f == Faction::Enemy)
                .min_by(|(_, a, _, _), (_, b, _, _)| {
                    pos.distance_squared(*a)
                        .total_cmp(&pos.distance_squared(*b))
                });
            if let Some(&(foe_e, foe_pos, _, _)) = nearest_foe {
                perc.sees_player = true;
                perc.last_known_pos = Some(foe_pos);
                perc.memory_timer = 4.0;
                bb.target_pos = Some(foe_pos);
                bb.target_entity = Some(foe_e);
                bb.alert_level = 1.0;
            }
            continue;
        }

        // Chain #3: Controlled ally draws aggro onto itself.
        let nearby_controlled = actor_snapshot
            .iter()
            .filter(|(other_e, other_p, _, is_ctrl)| {
                *other_e != ent
                    && *is_ctrl
                    && pos.distance(*other_p) <= 270.0
                    && map.has_line_of_sight(pos, *other_p)
            })
            .min_by(|(_, a, _, _), (_, b, _, _)| {
                pos.distance_squared(*a)
                    .total_cmp(&pos.distance_squared(*b))
            });

        if let Some(&(ctrl_e, ctrl_pos, _, _)) = nearby_controlled {
            let newly_swapped = bb.target_entity != Some(ctrl_e);
            perc.sees_player = true;
            perc.last_known_pos = Some(ctrl_pos);
            perc.memory_timer = 6.0;
            bb.target_pos = Some(ctrl_pos);
            bb.target_entity = Some(ctrl_e);
            bb.alert_level = 1.0;
            if newly_swapped {
                chains.trigger(ChainKind::ControlledAggroSwap, ctrl_pos);
            }
            continue;
        }

        // Stagger expensive LOS raycasts 1/4 per frame unless already engaged or close.
        let staggered_slot = (ent.index_u32() as u64 + coord.tick).is_multiple_of(4);
        let close_to_player = player_info.is_some_and(|(_, pp)| pos.distance(pp) <= 180.0);
        if staggered_slot || perc.sees_player || close_to_player {
            perc.sees_player = false;
            if let Some((p_ent, p_pos)) = player_info {
                let to_player = p_pos - pos;
                let dist = to_player.length();
                if dist <= params.vision_range && map.has_line_of_sight(pos, p_pos) {
                    let dir = to_player / dist.max(1e-4);
                    let in_cone = enemy.facing.dot(dir) >= params.vision_half_angle.cos();
                    if in_cone || dist <= params.proximity_sense {
                        perc.sees_player = true;
                        perc.last_known_pos = Some(p_pos);
                        perc.memory_timer = 8.0;
                        bb.target_pos = Some(p_pos);
                        bb.target_entity = Some(p_ent);
                        bb.alert_level = 1.0;
                        if !bb.alerted_allies {
                            bb.alerted_allies = true;
                            newly_alerted_origins.push((pos, p_pos));
                        }
                    }
                }
            }
        }

        if !perc.sees_player {
            perc.heard_noise_pos = None;
            for &(n_origin, n_radius, _) in &coord.recent_noises {
                if pos.distance(n_origin) <= n_radius {
                    perc.heard_noise_pos = Some(n_origin);
                    perc.last_known_pos = Some(n_origin);
                    perc.memory_timer = 8.0;
                    bb.target_pos = Some(n_origin);
                    bb.target_entity = None;
                    bb.alert_level = (bb.alert_level + 0.5).min(1.0);
                }
            }
            if perc.memory_timer > 0.0 {
                perc.memory_timer = (perc.memory_timer - dt).max(0.0);
                if perc.memory_timer <= 0.0 {
                    perc.last_known_pos = None;
                    bb.target_pos = None;
                    bb.target_entity = None;
                    bb.alert_level = 0.0;
                    bb.alerted_allies = false;
                }
            }
        }
    }

    // Queue delayed alerts on nearby allies (0.3-0.6s delay, never instant omniscience).
    if !newly_alerted_origins.is_empty() {
        for (ent, tf, _, &fac, hp, mut perc, bb, _) in &mut enemies {
            if hp.is_dead() || fac != Faction::Enemy || perc.sees_player || bb.alert_level > 0.5 {
                continue;
            }
            let pos = tf.translation.truncate();
            for &(src_pos, target_pos) in &newly_alerted_origins {
                if pos.distance(src_pos) <= 280.0
                    && map.has_line_of_sight(pos, src_pos)
                    && perc.pending_alert_pos.is_none()
                {
                    let delay = 0.32 + (ent.index_u32() % 4) as f32 * 0.08;
                    perc.pending_alert_timer = delay;
                    perc.pending_alert_pos = Some(target_pos);
                }
            }
        }
    }
}

/// Inputs driving a single FSM state transition evaluation.
#[derive(Debug, Clone, Copy)]
pub struct FsmInputs {
    pub sees_player: bool,
    pub has_memory: bool,
    pub dist_to_target: f32,
    pub preferred_range: f32,
    pub state_timer: f32,
    pub windup_remaining: f32,
    pub dash_remaining: f32,
    pub cooldown_remaining: f32,
}

/// Pure FSM transition helper (unit-tested for §6.1 / §17.1).
pub fn step_fsm_state(current: AiState, input: &FsmInputs) -> AiState {
    match current {
        AiState::Dead => AiState::Dead,
        AiState::Idle | AiState::Patrol => {
            if input.sees_player {
                AiState::Detect
            } else if input.has_memory {
                AiState::Investigate
            } else {
                AiState::Patrol
            }
        }
        AiState::Detect => {
            if input.state_timer <= 0.0 {
                AiState::Chase
            } else {
                AiState::Detect
            }
        }
        AiState::Investigate => {
            if input.sees_player {
                AiState::Chase
            } else if !input.has_memory {
                AiState::Patrol
            } else {
                AiState::Investigate
            }
        }
        AiState::Chase => {
            if !input.sees_player && !input.has_memory {
                AiState::Patrol
            } else if input.sees_player
                && input.dist_to_target <= input.preferred_range
                && input.cooldown_remaining <= 0.0
            {
                AiState::Attack
            } else {
                AiState::Chase
            }
        }
        AiState::Attack => {
            if input.windup_remaining <= 0.0 && input.dash_remaining <= 0.0 {
                AiState::Recover
            } else {
                AiState::Attack
            }
        }
        AiState::Recover => {
            if input.cooldown_remaining <= 0.0 {
                if input.sees_player || input.has_memory {
                    AiState::Chase
                } else {
                    AiState::Patrol
                }
            } else {
                AiState::Recover
            }
        }
    }
}

type EnemyMoveTuple<'a> = (
    Entity,
    &'a mut Transform,
    &'a mut Enemy,
    &'a Faction,
    &'a mut Perception,
    &'a Blackboard,
    &'a mut NavPath,
    &'a ColliderRadius,
    Option<&'a HackedEnemyState>,
    Option<&'a Staggered>,
);

#[derive(SystemParam)]
pub struct EnemyMoveCtx<'w, 's> {
    time: Res<'w, Time>,
    map: Res<'w, TileMap>,
    player_q: Query<'w, 's, (Entity, &'static Transform, &'static ColliderRadius), With<Player>>,
    panels: Query<'w, 's, (&'static ElectricPanel, &'static Transform), Without<Enemy>>,
    damage_writer: MessageWriter<'w, DamageEvent>,
    proj_writer: MessageWriter<'w, SpawnProjectileRequest>,
}

/// Executes unified FSM transitions, A* navigation (with door invalidation), steering, and per-type attacks.
pub fn step_enemy_fsm_and_movement(
    mut ctx: EnemyMoveCtx,
    mut enemies: Query<EnemyMoveTuple, Without<Player>>,
) {
    let dt = ctx.time.delta_secs();
    let player_opt = ctx.player_q.single().ok();

    let hazard_cells: Vec<(usize, usize)> = ctx
        .panels
        .iter()
        .filter(|(p, _)| p.active_timer > 0.0)
        .filter_map(|(_, tf)| ctx.map.world_to_grid(tf.translation.truncate()))
        .collect();

    let mut overload_threats: Vec<Vec2> = Vec::new();
    let mut actor_positions: Vec<(Entity, Vec2, Faction, f32)> = Vec::new();
    for (ent, tf, _, &fac, _, _, _, rad, hacked, _) in &enemies {
        let p = tf.translation.truncate();
        actor_positions.push((ent, p, fac, rad.0));
        if hacked.is_some_and(|h| h.mode == EnemyHackMode::Overload) {
            overload_threats.push(p);
        }
    }
    if let Some((p_ent, p_tf, p_rad)) = player_opt {
        actor_positions.push((p_ent, p_tf.translation.truncate(), Faction::Player, p_rad.0));
    }

    let mut astar_budget = MAX_ASTAR_PER_FRAME;

    for (ent, mut tf, mut enemy, &faction, mut perc, bb, mut nav, radius, hacked, staggered) in
        &mut enemies
    {
        let params = EnemyParams::for_type(enemy.kind);
        let pos = tf.translation.truncate();
        enemy.state_timer = (enemy.state_timer - dt).max(0.0);
        enemy.attack_cooldown = (enemy.attack_cooldown - dt).max(0.0);
        nav.recalc_cooldown = (nav.recalc_cooldown - dt).max(0.0);
        enemy.sniper_laser_end = None;

        if staggered.is_some() || hacked.is_some_and(|h| h.mode == EnemyHackMode::Disrupt) {
            continue;
        }

        // Enemies flee imminent OVERLOAD blast radii (§6.2).
        if hacked.is_none()
            && let Some(threat_pos) = overload_threats
                .iter()
                .find(|&&tp| pos.distance(tp) <= tuning::OVERLOAD_BLAST_RADIUS + 20.0)
        {
            let away = (pos - *threat_pos).normalize_or_zero();
            let dir = if away.length_squared() > 0.0 {
                away
            } else {
                Vec2::X
            };
            enemy.facing = dir;
            let moved = ctx
                .map
                .resolve_circle_collision(pos + dir * params.speed * dt, radius.0);
            tf.translation.x = moved.x;
            tf.translation.y = moved.y;
            continue;
        }

        let target_pos = bb.target_pos.or(perc.last_known_pos);
        let dist_to_target = target_pos.map_or(f32::MAX, |t| pos.distance(t));

        let next = step_fsm_state(
            enemy.state,
            &FsmInputs {
                sees_player: perc.sees_player,
                has_memory: target_pos.is_some(),
                dist_to_target,
                preferred_range: params.preferred_range,
                state_timer: enemy.state_timer,
                windup_remaining: enemy.attack_windup,
                dash_remaining: enemy.dash_active,
                cooldown_remaining: enemy.attack_cooldown,
            },
        );

        if next != enemy.state {
            enemy.state = next;
            match next {
                AiState::Detect => {
                    enemy.state_timer = 0.14;
                }
                AiState::Investigate => {
                    enemy.search_steps_left = 2;
                }
                AiState::Attack => {
                    enemy.attack_windup = params.windup_secs;
                    enemy.strike_dealt = false;
                    enemy.phase_toggle = !enemy.phase_toggle;
                    match enemy.kind {
                        EnemyType::Scout | EnemyType::Tank => {
                            enemy.dash_active = 0.25;
                            enemy.burst_left = 0;
                        }
                        EnemyType::Drone => {
                            enemy.dash_active = 0.0;
                            enemy.burst_left = 3;
                            enemy.burst_timer = 0.0;
                        }
                        EnemyType::Hunter => {
                            enemy.dash_active = 0.0;
                            enemy.burst_left = 2;
                            enemy.burst_timer = 0.0;
                        }
                        EnemyType::Sniper => {
                            enemy.dash_active = 0.0;
                            enemy.burst_left = 1;
                            enemy.burst_timer = 0.0;
                        }
                        EnemyType::Elite => {
                            enemy.dash_active = if enemy.phase_toggle { 0.22 } else { 0.0 };
                            enemy.burst_left = if enemy.phase_toggle { 1 } else { 3 };
                            enemy.burst_timer = 0.0;
                        }
                    }
                    if let Some(tp) = target_pos {
                        let d = (tp - pos).normalize_or_zero();
                        if d.length_squared() > 0.0 {
                            enemy.dash_dir = d;
                            enemy.facing = d;
                        }
                    }
                }
                AiState::Recover => {
                    enemy.attack_cooldown = params.attack_cooldown;
                }
                _ => {}
            }
        }

        let mut vel = Vec2::ZERO;
        match enemy.state {
            AiState::Patrol => {
                let to_patrol = enemy.patrol_target - pos;
                if to_patrol.length() < 12.0 {
                    let other = if enemy.patrol_target.distance(enemy.patrol_anchor) < 8.0 {
                        enemy.patrol_anchor + Vec2::new(-120.0, 0.0)
                    } else {
                        enemy.patrol_anchor
                    };
                    enemy.patrol_target = other;
                } else {
                    let dir = to_patrol.normalize();
                    enemy.facing = dir;
                    vel = dir * (params.speed * 0.45);
                }
            }
            AiState::Detect => {
                if let Some(tp) = target_pos {
                    let dir = (tp - pos).normalize_or_zero();
                    if dir.length_squared() > 0.0 {
                        enemy.facing = dir;
                    }
                }
            }
            AiState::Chase | AiState::Investigate => {
                if let Some(tp) = target_pos {
                    // Sniper retreats if target gets too close (§6.4).
                    if enemy.kind == EnemyType::Sniper && perc.sees_player && dist_to_target < 190.0
                    {
                        let away = (pos - tp).normalize_or_zero();
                        enemy.facing = -away;
                        vel = away * params.speed;
                    } else {
                        let desired_dest = match enemy.role {
                            SquadRole::FlankerLeft if dist_to_target > 140.0 => {
                                let to_t = (tp - pos).normalize_or_zero();
                                tp + Vec2::new(-to_t.y, to_t.x) * 72.0
                            }
                            SquadRole::FlankerRight if dist_to_target > 140.0 => {
                                let to_t = (tp - pos).normalize_or_zero();
                                tp + Vec2::new(to_t.y, -to_t.x) * 72.0
                            }
                            _ => tp,
                        };
                        let dest_clamped = ctx.map.resolve_circle_collision(desired_dest, radius.0);
                        let move_target = follow_or_recompute_nav(
                            pos,
                            dest_clamped,
                            &ctx.map,
                            params.hovers,
                            &hazard_cells,
                            &mut nav,
                            &mut astar_budget,
                        );
                        let delta = move_target - pos;
                        if delta.length() > 10.0 {
                            let dir = delta.normalize();
                            enemy.facing = dir;
                            vel = dir * params.speed;
                        } else if enemy.state == AiState::Investigate {
                            // Hunter/others search nearby points when LKP reached without sight (§6.2).
                            if enemy.search_steps_left > 0 {
                                enemy.search_steps_left -= 1;
                                let perp = Vec2::new(-enemy.facing.y, enemy.facing.x);
                                let next_search = pos
                                    + perp
                                        * if enemy.search_steps_left % 2 == 0 {
                                            72.0
                                        } else {
                                            -72.0
                                        };
                                perc.last_known_pos =
                                    Some(ctx.map.resolve_circle_collision(next_search, radius.0));
                            } else {
                                perc.memory_timer = 0.0;
                                perc.last_known_pos = None;
                            }
                        }
                    }
                }
            }
            AiState::Attack => {
                if enemy.attack_windup > 0.0 {
                    enemy.attack_windup = (enemy.attack_windup - dt).max(0.0);
                    if let Some(tp) = target_pos {
                        let d = (tp - pos).normalize_or_zero();
                        if d.length_squared() > 0.0 {
                            enemy.dash_dir = d;
                            enemy.facing = d;
                        }
                    }
                    if matches!(enemy.kind, EnemyType::Sniper | EnemyType::Elite) {
                        enemy.sniper_laser_end = Some(pos + enemy.facing * 720.0);
                    }
                    if enemy.kind == EnemyType::Drone {
                        // Drone strafes perpendicular while winding up burst.
                        let strafe = Vec2::new(-enemy.facing.y, enemy.facing.x)
                            * if enemy.phase_toggle { 1.0 } else { -1.0 };
                        vel = strafe * (params.speed * 0.75);
                    }
                } else if enemy.burst_left > 0 {
                    enemy.burst_timer -= dt;
                    if enemy.burst_timer <= 0.0 {
                        enemy.burst_left -= 1;
                        enemy.burst_timer = 0.14;
                        let (proj_speed, proj_rad) = match enemy.kind {
                            EnemyType::Sniper => (1400.0, 6.5),
                            EnemyType::Elite => (980.0, 7.0),
                            _ => (620.0, 5.5),
                        };
                        ctx.proj_writer.write(SpawnProjectileRequest {
                            owner_faction: faction,
                            pos: pos + enemy.facing * (radius.0 + 6.0),
                            vel: enemy.facing * proj_speed,
                            radius: proj_rad,
                            damage: params.attack_damage,
                            knockback: 90.0,
                            pierce: 0,
                            lifetime: 1.5,
                            is_crit: enemy.kind == EnemyType::Sniper,
                            is_charged: false,
                        });
                    }
                } else if enemy.dash_active > 0.0 {
                    enemy.dash_active = (enemy.dash_active - dt).max(0.0);
                    let lunge_mult = if enemy.kind == EnemyType::Tank {
                        2.3
                    } else {
                        1.85
                    };
                    vel = enemy.dash_dir * (params.speed * lunge_mult);
                    if !enemy.strike_dealt {
                        let target_ent = bb.target_entity.or_else(|| player_opt.map(|p| p.0));
                        if let Some(t_ent) = target_ent
                            && let Some(&(_, t_pos, t_fac, t_rad)) =
                                actor_positions.iter().find(|&&(e, _, _, _)| e == t_ent)
                            && t_fac != faction
                        {
                            let reach = radius.0
                                + t_rad
                                + if enemy.kind == EnemyType::Tank {
                                    22.0
                                } else {
                                    8.0
                                };
                            if pos.distance_squared(t_pos) <= reach * reach {
                                enemy.strike_dealt = true;
                                ctx.damage_writer.write(DamageEvent {
                                    target: t_ent,
                                    amount: params.attack_damage,
                                    source_pos: pos,
                                    knockback: 180.0,
                                    is_crit: false,
                                    pierce_shield: false,
                                    attacker_faction: faction,
                                    cause_label: params.label,
                                });
                            }
                        }
                    }
                }
            }
            AiState::Recover | AiState::Idle | AiState::Dead => {}
        }

        // Separation steering so enemies don't stack on top of each other (§6.3).
        let mut sep = Vec2::ZERO;
        for &(other_e, other_p, _, _) in &actor_positions {
            if other_e == ent {
                continue;
            }
            let diff = pos - other_p;
            let d = diff.length();
            if d > 1e-3 && d < 36.0 {
                sep += (diff / d) * ((36.0 - d) / 36.0) * 140.0;
            }
        }

        let next_pos = pos + (vel + sep) * dt;
        let moved = if params.hovers {
            // Hovers over floor obstacles/panels while staying inside perimeter walls.
            let max_x = (ctx.map.width as f32 - 1.0) * ctx.map.tile_size - radius.0;
            let max_y = (ctx.map.height as f32 - 1.0) * ctx.map.tile_size - radius.0;
            Vec2::new(
                next_pos.x.clamp(ctx.map.tile_size + radius.0, max_x),
                next_pos.y.clamp(ctx.map.tile_size + radius.0, max_y),
            )
        } else {
            ctx.map.resolve_circle_collision(next_pos, radius.0)
        };
        tf.translation.x = moved.x;
        tf.translation.y = moved.y;
    }
}

fn follow_or_recompute_nav(
    pos: Vec2,
    dest: Vec2,
    map: &TileMap,
    hovers: bool,
    hazard_cells: &[(usize, usize)],
    nav: &mut NavPath,
    astar_budget: &mut usize,
) -> Vec2 {
    if hovers || (map.has_line_of_sight(pos, dest) && hazard_cells.is_empty()) {
        return dest;
    }
    let goal_cell = map.world_to_grid(dest);
    let stale = nav.nav_version != map.nav_version
        || nav.goal_cell != goal_cell
        || nav.next_idx >= nav.waypoints.len();

    if stale && nav.recalc_cooldown <= 0.0 && *astar_budget > 0 {
        *astar_budget -= 1;
        nav.recalc_cooldown = 0.25;
        nav.nav_version = map.nav_version;
        nav.goal_cell = goal_cell;
        nav.next_idx = 0;
        nav.waypoints = compute_grid_path(map, pos, dest, hovers, hazard_cells).unwrap_or_default();
    }

    while nav.next_idx < nav.waypoints.len() && pos.distance(nav.waypoints[nav.next_idx]) < 18.0 {
        nav.next_idx += 1;
    }
    nav.waypoints.get(nav.next_idx).copied().unwrap_or(dest)
}

/// Updates room objective text when all hostile enemies in the room are defeated (sandbox mode).
pub fn update_m1_room_clear_status(
    cfg: Res<RunConfig>,
    enemies: Query<(&Enemy, &Faction)>,
    mut session: ResMut<RunSession>,
) {
    if cfg.use_procgen {
        return;
    }
    let hostile_count = enemies
        .iter()
        .filter(|(_, f)| **f == Faction::Enemy)
        .count();
    if hostile_count == 0 && session.objective_text == "CLEAR HOSTILES" {
        session.rooms_cleared += 1;
        session.fragments_earned += tuning::FRAG_ROOM_CLEAR;
        session.objective_text = "SECTOR CHAMBER CLEAR - [R] REPLAY".to_owned();
    }
}

/// Enemies plugin registering perception, A* nav, death crash/drops, and FSM systems.
pub struct EnemiesPlugin;

impl Plugin for EnemiesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AiCoordinator>()
            .add_message::<NoiseEvent>()
            .add_systems(
                OnEnter(ActiveRun),
                spawn_enemies_from_map.after(crate::world::setup_world_on_run_enter),
            )
            .add_systems(
                FixedUpdate,
                (
                    emit_weapon_noise,
                    spawn_trace_reinforcements,
                    update_enemy_perception,
                )
                    .chain()
                    .in_set(SimSet::AiPerception),
            )
            .add_systems(
                FixedUpdate,
                step_enemy_fsm_and_movement.in_set(SimSet::Movement),
            )
            .add_systems(
                FixedUpdate,
                (handle_enemy_death_effects, update_m1_room_clear_status)
                    .chain()
                    .in_set(SimSet::StatusCleanup),
            );
    }
}
