use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::app::{PresentationSet, SimSet};
use crate::combat::{ColliderRadius, Faction, Health, Projectile};
use crate::data::tuning;
use crate::game_state::{ActiveRun, GameState, run_cleanup};
use crate::hacking::EnergyPool;
use crate::save::SaveData;
use crate::upgrades::RunModifiers;
use crate::world::TileMap;

/// Marker component for the player entity.
#[derive(Component, Debug, Default)]
pub struct Player;

/// 2D simulation velocity in world pixels per second.
#[derive(Component, Debug, Default, Deref, DerefMut)]
pub struct Velocity(pub Vec2);

/// Normalized world-space aim unit vector.
#[derive(Component, Debug)]
pub struct AimDirection(pub Vec2);

impl Default for AimDirection {
    fn default() -> Self {
        Self(Vec2::X)
    }
}

/// Post-damage invulnerability timer (distinct from dash i-frames).
#[derive(Component, Debug, Default)]
pub struct PostHitGrace {
    pub remaining: f32,
}

/// Dash state and input buffering.
#[derive(Component, Debug, Default)]
pub struct DashState {
    pub active_remaining: f32,
    pub iframe_remaining: f32,
    pub cooldown_remaining: f32,
    pub buffer_remaining: f32,
    pub dir: Vec2,
    pub near_miss_awarded: bool,
}

impl DashState {
    /// Returns true while dash i-frames are active.
    pub fn is_invulnerable(&self) -> bool {
        self.iframe_remaining > 0.0
    }

    /// Returns true while actively dashing.
    pub fn is_dashing(&self) -> bool {
        self.active_remaining > 0.0
    }
}

/// Abstracted player control inputs populated either by hardware devices or bot/tests.
#[derive(Resource, Debug, Clone, Default)]
pub struct PlayerInputState {
    pub move_axis: Vec2,
    pub aim_world: Option<Vec2>,
    pub aim_dir_override: Option<Vec2>,
    pub fire_held: bool,
    pub fire_just_released: bool,
    pub dash_pressed: bool,
    pub reload_pressed: bool,
    pub breach_toggle_pressed: bool,
    pub interact_pressed: bool,
    pub weapon_slot_request: Option<usize>,
    /// When true, hardware polling will not overwrite `PlayerInputState` (for bot & tests).
    pub external_override: bool,
}

/// Spawns the player entity at `TileMap.player_spawn` on entering `ActiveRun`.
pub fn spawn_player_on_run_enter(
    mut commands: Commands,
    map: Res<TileMap>,
    mut input: ResMut<PlayerInputState>,
) {
    let keep_override = input.external_override;
    *input = PlayerInputState {
        external_override: keep_override,
        ..Default::default()
    };

    commands.spawn((
        Player,
        Faction::Player,
        Health::new(tuning::PLAYER_MAX_HP, 0.0),
        ColliderRadius(tuning::PLAYER_RADIUS),
        Velocity::default(),
        AimDirection::default(),
        PostHitGrace::default(),
        DashState::default(),
        Transform::from_translation(map.player_spawn.extend(10.0)),
        run_cleanup(),
    ));
}

/// Polls hardware keyboard and mouse inputs into `PlayerInputState`.
pub fn poll_hardware_input(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mouse: Option<Res<ButtonInput<MouseButton>>>,
    save: Res<SaveData>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    player_q: Query<&Transform, With<Player>>,
    mut input: ResMut<PlayerInputState>,
) {
    if input.external_override {
        return;
    }
    let (Some(keys), Some(mouse)) = (keys, mouse) else {
        return;
    };

    let mut axis = Vec2::ZERO;
    if keys.pressed(KeyCode::KeyW) {
        axis.y += 1.0;
    }
    if keys.pressed(KeyCode::KeyS) {
        axis.y -= 1.0;
    }
    if keys.pressed(KeyCode::KeyD) {
        axis.x += 1.0;
    }
    if keys.pressed(KeyCode::KeyA) {
        axis.x -= 1.0;
    }
    input.move_axis = axis.normalize_or_zero();

    // Arrow-key aiming fallback for trackpad play (§5.1).
    let mut arrow_aim = Vec2::ZERO;
    if keys.pressed(KeyCode::ArrowUp) {
        arrow_aim.y += 1.0;
    }
    if keys.pressed(KeyCode::ArrowDown) {
        arrow_aim.y -= 1.0;
    }
    if keys.pressed(KeyCode::ArrowRight) {
        arrow_aim.x += 1.0;
    }
    if keys.pressed(KeyCode::ArrowLeft) {
        arrow_aim.x -= 1.0;
    }

    if arrow_aim.length_squared() > 0.0 {
        input.aim_dir_override = Some(arrow_aim.normalize());
        input.aim_world = None;
    } else if let (Ok(win), Ok((cam, cam_tf))) = (windows.single(), cameras.single()) {
        if let Some(cursor) = win.cursor_position()
            && let Ok(world_pos) = cam.viewport_to_world_2d(cam_tf, cursor)
        {
            input.aim_world = Some(world_pos);
            input.aim_dir_override = None;
        }
    } else if let Ok(p_tf) = player_q.single() {
        input.aim_world = Some(p_tf.translation.truncate() + Vec2::X * 100.0);
    }

    input.fire_held = mouse.pressed(MouseButton::Left);
    input.fire_just_released = mouse.just_released(MouseButton::Left);
    let kb = &save.settings.key_bindings;
    input.dash_pressed = keys.just_pressed(kb.dash.to_keycode())
        || keys.just_pressed(KeyCode::ShiftLeft)
        || keys.just_pressed(KeyCode::ShiftRight);
    input.reload_pressed = keys.just_pressed(kb.reload.to_keycode());
    input.interact_pressed = keys.just_pressed(kb.interact.to_keycode());
    input.breach_toggle_pressed =
        keys.just_pressed(kb.breach.to_keycode()) || mouse.just_pressed(MouseButton::Right);

    input.weapon_slot_request = if keys.just_pressed(KeyCode::Digit1) {
        Some(0)
    } else if keys.just_pressed(KeyCode::Digit2) {
        Some(1)
    } else if keys.just_pressed(KeyCode::Digit3) {
        Some(2)
    } else if keys.just_pressed(KeyCode::Digit4) {
        Some(3)
    } else {
        None
    };
}

type PlayerMoveTuple<'a> = (
    &'a mut Transform,
    &'a mut Velocity,
    &'a mut AimDirection,
    &'a mut DashState,
    &'a mut PostHitGrace,
    &'a ColliderRadius,
);

/// Applies movement curves, dash state machine, aim updates, and tile wall sliding.
pub fn move_player(
    time: Res<Time>,
    mut input: ResMut<PlayerInputState>,
    map: Res<TileMap>,
    mods: Option<Res<RunModifiers>>,
    mut query: Query<PlayerMoveTuple, With<Player>>,
) {
    let dt = time.delta_secs();
    let Ok((mut tf, mut vel, mut aim, mut dash, mut grace, radius)) = query.single_mut() else {
        return;
    };
    let dash_cd_mult = mods.as_ref().map_or(1.0, |m| m.dash_cd_mult);
    let dash_iframe_bonus = mods.as_ref().map_or(0.0, |m| m.dash_iframe_bonus);
    let speed_mult = mods.as_ref().map_or(1.0, |m| m.move_speed_mult);

    grace.remaining = (grace.remaining - dt).max(0.0);
    dash.cooldown_remaining = (dash.cooldown_remaining - dt).max(0.0);
    dash.iframe_remaining = (dash.iframe_remaining - dt).max(0.0);

    if input.dash_pressed {
        dash.buffer_remaining = tuning::PLAYER_DASH_BUFFER_WINDOW;
        input.dash_pressed = false;
    } else {
        dash.buffer_remaining = (dash.buffer_remaining - dt).max(0.0);
    }

    let pos = tf.translation.truncate();
    if let Some(dir) = input.aim_dir_override {
        aim.0 = dir.normalize_or_zero();
    } else if let Some(world_pos) = input.aim_world {
        let delta = world_pos - pos;
        if delta.length_squared() > 1e-4 {
            aim.0 = delta.normalize();
        }
    }

    if dash.buffer_remaining > 0.0 && dash.cooldown_remaining <= 0.0 && !dash.is_dashing() {
        let dash_dir = if input.move_axis.length_squared() > 1e-4 {
            input.move_axis.normalize()
        } else {
            aim.0
        };
        dash.dir = dash_dir;
        dash.active_remaining = tuning::PLAYER_DASH_DURATION;
        dash.iframe_remaining = tuning::PLAYER_DASH_IFRAMES + dash_iframe_bonus;
        dash.cooldown_remaining = tuning::PLAYER_DASH_COOLDOWN * dash_cd_mult;
        dash.buffer_remaining = 0.0;
        dash.near_miss_awarded = false;
    }

    if dash.is_dashing() {
        dash.active_remaining = (dash.active_remaining - dt).max(0.0);
        vel.0 = dash.dir * tuning::PLAYER_DASH_SPEED;
    } else {
        let target_vel = input.move_axis.normalize_or_zero() * (tuning::PLAYER_SPEED * speed_mult);
        let diff = target_vel - vel.0;
        let rate = if target_vel.length_squared() > 0.0 {
            tuning::PLAYER_ACCEL
        } else {
            tuning::PLAYER_DECEL
        };
        let max_step = rate * dt;
        if diff.length() <= max_step {
            vel.0 = target_vel;
        } else {
            vel.0 += diff.normalize() * max_step;
        }
    }

    let next_pos = map.resolve_circle_collision(pos + vel.0 * dt, radius.0);
    tf.translation.x = next_pos.x;
    tf.translation.y = next_pos.y;
}

/// Handles Escape pause toggling in Playing / Paused states and instant restart on GameOver.
pub fn handle_global_run_keys(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    state: Res<State<GameState>>,
    mut next_state: ResMut<NextState<GameState>>,
) {
    let Some(keys) = keys else {
        return;
    };
    match state.get() {
        GameState::Playing => {
            if keys.just_pressed(KeyCode::Escape) {
                next_state.set_if_different(GameState::Paused);
            }
        }
        GameState::Paused => {
            if keys.just_pressed(KeyCode::Escape) {
                next_state.set_if_different(GameState::Playing);
            } else if keys.just_pressed(KeyCode::KeyR) {
                next_state.set_if_different(GameState::Loading);
            } else if keys.just_pressed(KeyCode::KeyQ) {
                next_state.set_if_different(GameState::Menu);
            }
        }
        GameState::GameOver | GameState::Victory => {
            if keys.just_pressed(KeyCode::KeyR) || keys.just_pressed(KeyCode::Enter) {
                next_state.set_if_different(GameState::Playing);
            } else if keys.just_pressed(KeyCode::KeyC) {
                next_state.set_if_different(GameState::MetaShop);
            } else if keys.just_pressed(KeyCode::Escape) {
                next_state.set_if_different(GameState::Menu);
            }
        }
        GameState::MetaShop | GameState::Settings => {
            if keys.just_pressed(KeyCode::Escape) {
                next_state.set_if_different(GameState::Menu);
            }
        }
        GameState::Loading => {
            // One-frame bounce state used to cleanly reset ActiveRun on restart.
            next_state.set_if_different(GameState::Playing);
        }
        _ => {}
    }
}

/// Awards a small energy refund when dashing near an active hostile projectile (§5.2).
pub fn check_dash_near_miss(
    mut player_q: Query<(&Transform, &mut DashState), With<Player>>,
    projectiles: Query<&Projectile>,
    mut energy: ResMut<EnergyPool>,
) {
    let Ok((tf, mut dash)) = player_q.single_mut() else {
        return;
    };
    if !dash.is_dashing() || dash.near_miss_awarded {
        return;
    }
    let p_pos = tf.translation.truncate();
    for proj in &projectiles {
        if proj.active
            && proj.owner_faction == Faction::Enemy
            && proj.pos.distance(p_pos) <= tuning::PLAYER_DASH_NEAR_MISS_RADIUS
        {
            dash.near_miss_awarded = true;
            energy.current =
                (energy.current + tuning::PLAYER_DASH_NEAR_MISS_ENERGY).min(energy.max);
            break;
        }
    }
}

/// Player plugin registering input, movement, and run-entry spawning.
pub struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlayerInputState>()
            .add_systems(
                OnEnter(ActiveRun),
                spawn_player_on_run_enter.after(crate::world::setup_world_on_run_enter),
            )
            .add_systems(
                Update,
                poll_hardware_input.before(PresentationSet::CameraVfx),
            )
            .add_systems(
                Update,
                handle_global_run_keys.in_set(PresentationSet::UiSync),
            )
            .add_systems(FixedUpdate, move_player.in_set(SimSet::Movement))
            .add_systems(
                FixedUpdate,
                check_dash_near_miss.in_set(SimSet::CombatCollision),
            );
    }
}
