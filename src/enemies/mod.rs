use bevy::prelude::*;

use crate::app::SimSet;
use crate::combat::{ColliderRadius, DamageEvent, Faction, Health};
use crate::data::enemies::{EnemyParams, EnemyType};
use crate::data::tuning;
use crate::game_state::{ActiveRun, RunSession, run_cleanup};
use crate::player::Player;
use crate::weapons::WeaponFiredEvent;
use crate::world::TileMap;

/// Unified FSM states across all enemy archetypes (§6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AiState {
    Idle,
    #[default]
    Patrol,
    Detect,
    Chase,
    Attack,
    Recover,
    Dead,
}

/// Core marker and state data for an enemy actor.
#[derive(Component, Debug, Clone)]
pub struct Enemy {
    pub kind: EnemyType,
    pub state: AiState,
    pub state_timer: f32,
    pub attack_windup: f32,
    pub attack_cooldown: f32,
    pub dash_active: f32,
    pub dash_dir: Vec2,
    pub strike_dealt: bool,
    pub facing: Vec2,
    pub patrol_anchor: Vec2,
    pub patrol_target: Vec2,
}

/// Perception state preventing enemy omniscience (§6.2).
#[derive(Component, Debug, Clone, Default)]
pub struct Perception {
    pub sees_player: bool,
    pub last_known_pos: Option<Vec2>,
    pub memory_timer: f32,
    pub heard_noise_pos: Option<Vec2>,
}

/// Shared blackboard holding tactical target and alert level.
#[derive(Component, Debug, Clone, Default)]
pub struct Blackboard {
    pub alert_level: f32,
    pub target_pos: Option<Vec2>,
}

/// Audible noise impulse emitted by shots, dashes, and explosions (§6.2).
#[derive(Message, Debug, Clone)]
pub struct NoiseEvent {
    pub origin: Vec2,
    pub radius: f32,
}

/// Spawns baseline enemies defined in `TileMap.enemy_spawns` on run entry.
pub fn spawn_enemies_from_map(mut commands: Commands, map: Res<TileMap>) {
    for &(spawn_pos, kind) in &map.enemy_spawns {
        spawn_enemy_entity(&mut commands, spawn_pos, kind);
    }
}

/// Spawns a single enemy of `kind` at `pos`.
pub fn spawn_enemy_entity(commands: &mut Commands, pos: Vec2, kind: EnemyType) -> Entity {
    let params = EnemyParams::for_type(kind);
    let patrol_target = pos + Vec2::new(-96.0, 0.0);
    commands
        .spawn((
            Enemy {
                kind,
                state: AiState::Patrol,
                state_timer: 0.0,
                attack_windup: 0.0,
                attack_cooldown: 0.0,
                dash_active: 0.0,
                dash_dir: -Vec2::X,
                strike_dealt: false,
                facing: -Vec2::X,
                patrol_anchor: pos,
                patrol_target,
            },
            Perception::default(),
            Blackboard::default(),
            Faction::Enemy,
            Health::new(params.max_hp, params.max_shield),
            ColliderRadius(params.radius),
            Transform::from_translation(pos.extend(9.0)),
            run_cleanup(),
        ))
        .id()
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

/// Updates enemy vision cones, line-of-sight checks, hearing, and memory decay (§6.2).
pub fn update_enemy_perception(
    time: Res<Time>,
    map: Res<TileMap>,
    mut noise_reader: MessageReader<NoiseEvent>,
    player_q: Query<(&Transform, &Health), With<Player>>,
    mut enemies: Query<(&Transform, &Enemy, &mut Perception, &mut Blackboard)>,
) {
    let dt = time.delta_secs();
    let noises: Vec<NoiseEvent> = noise_reader.read().cloned().collect();
    let player_info = player_q
        .single()
        .ok()
        .filter(|(_, hp)| !hp.is_dead())
        .map(|(tf, _)| tf.translation.truncate());

    for (tf, enemy, mut perc, mut bb) in &mut enemies {
        let params = EnemyParams::for_type(enemy.kind);
        let pos = tf.translation.truncate();
        perc.sees_player = false;
        perc.heard_noise_pos = None;

        if let Some(p_pos) = player_info {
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
                    bb.alert_level = 1.0;
                }
            }
        }

        if !perc.sees_player {
            for n in &noises {
                if pos.distance(n.origin) <= n.radius {
                    perc.heard_noise_pos = Some(n.origin);
                    perc.last_known_pos = Some(n.origin);
                    perc.memory_timer = 8.0;
                    bb.target_pos = Some(n.origin);
                    bb.alert_level = (bb.alert_level + 0.5).min(1.0);
                }
            }
            if perc.memory_timer > 0.0 {
                perc.memory_timer = (perc.memory_timer - dt).max(0.0);
                if perc.memory_timer <= 0.0 {
                    perc.last_known_pos = None;
                    bb.target_pos = None;
                    bb.alert_level = 0.0;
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
                AiState::Chase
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

/// Executes enemy FSM transitions, movement, and Scout telegraph/dash attacks.
pub fn step_enemy_fsm_and_movement(
    time: Res<Time>,
    map: Res<TileMap>,
    player_q: Query<(Entity, &Transform, &ColliderRadius), With<Player>>,
    mut enemies: Query<(
        &mut Transform,
        &mut Enemy,
        &Perception,
        &Blackboard,
        &ColliderRadius,
    ), Without<Player>>,
    mut damage_writer: MessageWriter<DamageEvent>,
) {
    let dt = time.delta_secs();
    let player_opt = player_q.single().ok();

    for (mut tf, mut enemy, perc, bb, radius) in &mut enemies {
        let params = EnemyParams::for_type(enemy.kind);
        let pos = tf.translation.truncate();
        enemy.state_timer = (enemy.state_timer - dt).max(0.0);
        enemy.attack_cooldown = (enemy.attack_cooldown - dt).max(0.0);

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
                AiState::Attack => {
                    enemy.attack_windup = params.windup_secs;
                    enemy.dash_active = 0.25;
                    enemy.strike_dealt = false;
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
                    // Swap between anchor and patrol point.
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
            AiState::Chase => {
                if let Some(tp) = target_pos {
                    let delta = tp - pos;
                    if delta.length() > 8.0 {
                        let dir = delta.normalize();
                        enemy.facing = dir;
                        vel = dir * params.speed;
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
                } else if enemy.dash_active > 0.0 {
                    enemy.dash_active = (enemy.dash_active - dt).max(0.0);
                    vel = enemy.dash_dir * (params.speed * 1.85);
                    if !enemy.strike_dealt
                        && let Some((p_ent, p_tf, p_rad)) = player_opt
                    {
                        let p_pos = p_tf.translation.truncate();
                        let reach = radius.0 + p_rad.0 + 8.0;
                        if pos.distance_squared(p_pos) <= reach * reach {
                            enemy.strike_dealt = true;
                            damage_writer.write(DamageEvent {
                                target: p_ent,
                                amount: params.attack_damage,
                                source_pos: pos,
                                knockback: 180.0,
                                is_crit: false,
                                pierce_shield: false,
                                attacker_faction: Faction::Enemy,
                                cause_label: "Scout Dash Strike",
                            });
                        }
                    }
                }
            }
            AiState::Recover | AiState::Idle | AiState::Dead => {}
        }

        let moved = map.resolve_circle_collision(pos + vel * dt, radius.0);
        tf.translation.x = moved.x;
        tf.translation.y = moved.y;
    }
}

/// Updates room objective text when all enemies in the M1 arena are defeated.
pub fn update_m1_room_clear_status(
    enemies: Query<&Enemy>,
    mut session: ResMut<RunSession>,
) {
    if enemies.is_empty() && session.objective_text == "CLEAR HOSTILES" {
        session.rooms_cleared += 1;
        session.fragments_earned += tuning::FRAG_ROOM_CLEAR;
        session.objective_text = "SECTOR CHAMBER CLEAR — [R] REPLAY".to_owned();
    }
}

/// Enemies plugin registering perception, FSM, and movement systems.
pub struct EnemiesPlugin;

impl Plugin for EnemiesPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<NoiseEvent>()
            .add_systems(
                OnEnter(ActiveRun),
                spawn_enemies_from_map.after(crate::world::setup_world_on_run_enter),
            )
            .add_systems(
                FixedUpdate,
                (emit_weapon_noise, update_enemy_perception)
                    .chain()
                    .in_set(SimSet::AiPerception),
            )
            .add_systems(
                FixedUpdate,
                step_enemy_fsm_and_movement.in_set(SimSet::Movement),
            )
            .add_systems(
                FixedUpdate,
                update_m1_room_clear_status.in_set(SimSet::StatusCleanup),
            );
    }
}
