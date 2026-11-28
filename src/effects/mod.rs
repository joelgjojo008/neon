use bevy::asset::uuid_handle;
use bevy::camera::Hdr;
use bevy::post_process::bloom::Bloom;
use bevy::post_process::effect_stack::ChromaticAberration;
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use bevy::sprite_render::{AlphaMode2d, Material2d, Material2dPlugin, MeshMaterial2d};
use rand::RngExt;

use crate::app::{CosmeticRng, PresentationSet};
use crate::combat::{DeathEvent, Faction, HitEvent, Projectile};
use crate::data::palette::Palette;
use crate::data::tuning;
use crate::enemies::{AiState, Enemy};
use crate::game_state::{ActiveRun, run_cleanup};
use crate::player::{AimDirection, DashState, Player, PlayerInputState, PostHitGrace};
use crate::save::SaveData;
use crate::weapons::WeaponFiredEvent;
use crate::world::{TileKind, TileMap};

const FLOOR_SHADER_HANDLE: Handle<Shader> = uuid_handle!("37c2f140-4b88-4f17-9c12-900110000001");

const FLOOR_GRID_WGSL: &str = r#"
struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
}

struct FloorUniform {
    base_color: vec4<f32>,
    line_color: vec4<f32>,
    time: f32,
    tile_size: f32,
    combat_pulse: f32,
    _pad: f32,
}

@group(2) @binding(0) var<uniform> material: FloorUniform;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let wp = in.world_position.xy;
    let cell = fract(wp / material.tile_size);
    let line_x = step(0.955, cell.x) + step(cell.x, 0.045);
    let line_y = step(0.955, cell.y) + step(cell.y, 0.045);
    let grid = clamp(line_x + line_y, 0.0, 1.0);

    // Subtle data-packet streak sweeping diagonally across the floor grid.
    let streak = smoothstep(0.92, 1.0, sin((wp.x * 0.015 + wp.y * 0.01) - material.time * 2.4));
    let pulse = 0.72 + 0.28 * sin(material.time * 1.8) + material.combat_pulse * 0.65;
    let rgb = material.base_color.rgb
        + material.line_color.rgb * grid * pulse
        + vec3<f32>(0.0, 0.35, 0.48) * streak * grid * 0.85;
    return vec4<f32>(rgb, 1.0);
}
"#;

/// Custom shader material for the animated cyberpunk arena floor grid (§11.2).
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct FloorGridMaterial {
    #[uniform(0)]
    pub base_color: LinearRgba,
    #[uniform(0)]
    pub line_color: LinearRgba,
    #[uniform(0)]
    pub time: f32,
    #[uniform(0)]
    pub tile_size: f32,
    #[uniform(0)]
    pub combat_pulse: f32,
    #[uniform(0)]
    pub _pad: f32,
}

impl Material2d for FloorGridMaterial {
    fn fragment_shader() -> ShaderRef {
        FLOOR_SHADER_HANDLE.into()
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Opaque
    }
}

/// Camera trauma & chromatic aberration pulse resource (§5.2 / §11.2).
#[derive(Resource, Debug, Default)]
pub struct CameraTrauma {
    pub trauma: f32,
    pub chromatic: f32,
    pub combat_pulse: f32,
    pub smoothed_focus: Vec2,
    pub damage_flash_dir: Option<Vec2>,
    pub damage_flash_timer: f32,
}

/// Shared procedural mesh and material handles built once at startup for batching (§13).
#[derive(Resource)]
pub struct RenderAssetsBank {
    pub player_mesh: Handle<Mesh>,
    pub player_mat: Handle<ColorMaterial>,
    pub player_grace_mat: Handle<ColorMaterial>,
    pub barrel_mesh: Handle<Mesh>,
    pub scout_mesh: Handle<Mesh>,
    pub scout_mat: Handle<ColorMaterial>,
    pub telegraph_mat: Handle<ColorMaterial>,
    pub proj_player_mesh: Handle<Mesh>,
    pub proj_player_mat: Handle<ColorMaterial>,
    pub proj_charged_mat: Handle<ColorMaterial>,
    pub proj_enemy_mesh: Handle<Mesh>,
    pub proj_enemy_mat: Handle<ColorMaterial>,
    pub wall_mesh: Handle<Mesh>,
    pub wall_mat: Handle<ColorMaterial>,
    pub wall_edge_mesh: Handle<Mesh>,
    pub wall_edge_mat: Handle<ColorMaterial>,
    pub spark_mesh: Handle<Mesh>,
    pub cyan_spark_mat: Handle<ColorMaterial>,
    pub magenta_spark_mat: Handle<ColorMaterial>,
    pub orange_spark_mat: Handle<ColorMaterial>,
    pub dash_ghost_mat: Handle<ColorMaterial>,
    pub floor_mat: Handle<FloorGridMaterial>,
}

/// Marker for spawned tile map visual meshes so map updates rebuild cleanly.
#[derive(Component)]
pub struct MapVisualMarker;

/// Marker for player aim indicator child entity.
#[derive(Component)]
pub struct PlayerBarrelMarker;

/// Marker for pooled cosmetic particle entities (§11.2 / §13).
#[derive(Component)]
pub struct PooledParticle {
    pub active: bool,
    pub vel: Vec2,
    pub age: f32,
    pub lifetime: f32,
    pub start_scale: f32,
}

/// Fixed-capacity pool tracking reusable particle entities (`<= MAX_PARTICLES`).
#[derive(Resource, Default)]
pub struct ParticlePool {
    pub entities: Vec<Entity>,
}

fn setup_camera_and_bank(
    mut commands: Commands,
    mut shaders: ResMut<Assets<Shader>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut color_mats: ResMut<Assets<ColorMaterial>>,
    mut floor_mats: ResMut<Assets<FloorGridMaterial>>,
) {
    let _ = shaders.insert(
        &FLOOR_SHADER_HANDLE,
        Shader::from_wgsl(FLOOR_GRID_WGSL, "internal://floor_grid.wgsl"),
    );

    commands.spawn((
        Camera2d,
        Hdr,
        Bloom {
            intensity: 0.18,
            low_frequency_boost: 0.45,
            ..Bloom::NATURAL
        },
        ChromaticAberration {
            color_lut: None,
            intensity: 0.0,
            max_samples: 6,
        },
    ));

    let tile_s = tuning::TILE_SIZE;
    let bank = RenderAssetsBank {
        player_mesh: meshes.add(RegularPolygon::new(15.0, 4)),
        player_mat: color_mats.add(ColorMaterial::from_color(Palette::CYAN_HDR)),
        player_grace_mat: color_mats.add(ColorMaterial::from_color(Palette::ORANGE_HDR)),
        barrel_mesh: meshes.add(Rectangle::new(16.0, 5.0)),
        scout_mesh: meshes.add(RegularPolygon::new(14.5, 3)),
        scout_mat: color_mats.add(ColorMaterial::from_color(Palette::MAGENTA_HDR)),
        telegraph_mat: color_mats.add(ColorMaterial::from_color(Palette::ORANGE_HDR)),
        proj_player_mesh: meshes.add(RegularPolygon::new(6.0, 4)),
        proj_player_mat: color_mats.add(ColorMaterial::from_color(Palette::CYAN_HDR)),
        proj_charged_mat: color_mats.add(ColorMaterial::from_color(LinearRgba::new(0.4, 3.2, 3.6, 1.0))),
        proj_enemy_mesh: meshes.add(Circle::new(6.0)),
        proj_enemy_mat: color_mats.add(ColorMaterial::from_color(Palette::MAGENTA_HDR)),
        wall_mesh: meshes.add(Rectangle::new(tile_s - 2.0, tile_s - 2.0)),
        wall_mat: color_mats.add(ColorMaterial::from_color(Palette::WALL_FILL)),
        wall_edge_mesh: meshes.add(Rectangle::new(tile_s, tile_s)),
        wall_edge_mat: color_mats.add(ColorMaterial::from_color(Palette::WALL_EDGE)),
        spark_mesh: meshes.add(Rectangle::new(6.0, 6.0)),
        cyan_spark_mat: color_mats.add(ColorMaterial::from_color(Palette::CYAN_HDR)),
        magenta_spark_mat: color_mats.add(ColorMaterial::from_color(Palette::MAGENTA_HDR)),
        orange_spark_mat: color_mats.add(ColorMaterial::from_color(Palette::ORANGE_HDR)),
        dash_ghost_mat: color_mats.add(ColorMaterial::from_color(Palette::CYAN_DIM)),
        floor_mat: floor_mats.add(FloorGridMaterial {
            base_color: LinearRgba::from(Palette::BG_VOID),
            line_color: LinearRgba::from(Palette::GRID_LINE),
            time: 0.0,
            tile_size: tile_s,
            combat_pulse: 0.0,
            _pad: 0.0,
        }),
    };
    commands.insert_resource(bank);
}

fn reset_fx_on_run_enter(
    mut trauma: ResMut<CameraTrauma>,
    mut pool: ResMut<ParticlePool>,
    map: Res<TileMap>,
) {
    *trauma = CameraTrauma {
        smoothed_focus: map.player_spawn,
        ..Default::default()
    };
    pool.entities.clear();
}

fn sync_tile_map_visuals(
    mut commands: Commands,
    mut map: ResMut<TileMap>,
    bank: Res<RenderAssetsBank>,
    mut meshes: ResMut<Assets<Mesh>>,
    old_visuals: Query<Entity, With<MapVisualMarker>>,
) {
    if !map.dirty_visuals {
        return;
    }
    map.dirty_visuals = false;
    for ent in &old_visuals {
        commands.entity(ent).despawn();
    }

    let world_w = map.width as f32 * map.tile_size;
    let world_h = map.height as f32 * map.tile_size;
    commands.spawn((
        Mesh2d(meshes.add(Rectangle::new(world_w, world_h))),
        MeshMaterial2d(bank.floor_mat.clone()),
        Transform::from_xyz(world_w * 0.5, world_h * 0.5, 0.0),
        MapVisualMarker,
        run_cleanup(),
    ));

    for r in 0..map.height {
        for c in 0..map.width {
            if map.get(c as isize, r as isize) == TileKind::Wall {
                let p = map.grid_to_world(c, r);
                commands.spawn((
                    Mesh2d(bank.wall_edge_mesh.clone()),
                    MeshMaterial2d(bank.wall_edge_mat.clone()),
                    Transform::from_xyz(p.x, p.y, 1.0),
                    MapVisualMarker,
                    run_cleanup(),
                ));
                commands.spawn((
                    Mesh2d(bank.wall_mesh.clone()),
                    MeshMaterial2d(bank.wall_mat.clone()),
                    Transform::from_xyz(p.x, p.y, 2.0),
                    MapVisualMarker,
                    run_cleanup(),
                ));
            }
        }
    }
}

fn attach_actor_meshes(
    mut commands: Commands,
    bank: Res<RenderAssetsBank>,
    players: Query<Entity, (With<Player>, Without<Mesh2d>)>,
    enemies: Query<Entity, (With<Enemy>, Without<Mesh2d>)>,
    projectiles: Query<(Entity, &Projectile), Without<Mesh2d>>,
) {
    for ent in &players {
        commands.entity(ent).insert((
            Mesh2d(bank.player_mesh.clone()),
            MeshMaterial2d(bank.player_mat.clone()),
        ));
        commands.entity(ent).with_children(|parent| {
            parent.spawn((
                PlayerBarrelMarker,
                Mesh2d(bank.barrel_mesh.clone()),
                MeshMaterial2d(bank.player_mat.clone()),
                Transform::from_xyz(14.0, 0.0, 1.0),
            ));
        });
    }

    for ent in &enemies {
        commands.entity(ent).insert((
            Mesh2d(bank.scout_mesh.clone()),
            MeshMaterial2d(bank.scout_mat.clone()),
        ));
    }

    for (ent, proj) in &projectiles {
        let (mesh, mat) = match proj.owner_faction {
            Faction::Player => (bank.proj_player_mesh.clone(), bank.proj_player_mat.clone()),
            _ => (bank.proj_enemy_mesh.clone(), bank.proj_enemy_mat.clone()),
        };
        commands.entity(ent).insert((
            Mesh2d(mesh),
            MeshMaterial2d(mat),
            if proj.active {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            },
        ));
    }
}

type PlayerVisTuple<'a> = (
    &'a mut Transform,
    &'a AimDirection,
    &'a PostHitGrace,
    &'a DashState,
    &'a mut MeshMaterial2d<ColorMaterial>,
);
type PlayerVisFilter = (With<Player>, Without<Enemy>, Without<Projectile>);
type EnemyVisTuple<'a> = (&'a mut Transform, &'a Enemy, &'a mut MeshMaterial2d<ColorMaterial>);
type EnemyVisFilter = (Without<Player>, Without<Projectile>);
type ProjVisTuple<'a> = (
    &'a Projectile,
    &'a mut Visibility,
    &'a mut Mesh2d,
    &'a mut MeshMaterial2d<ColorMaterial>,
    &'a mut Transform,
);
type ProjVisFilter = (Without<Player>, Without<Enemy>);

fn sync_actor_visual_states(
    bank: Res<RenderAssetsBank>,
    mut player_q: Query<PlayerVisTuple, PlayerVisFilter>,
    mut enemy_q: Query<EnemyVisTuple, EnemyVisFilter>,
    mut proj_q: Query<ProjVisTuple, ProjVisFilter>,
) {
    if let Ok((mut tf, aim, grace, dash, mut mat)) = player_q.single_mut() {
        let angle = aim.0.y.atan2(aim.0.x);
        tf.rotation = Quat::from_rotation_z(angle);
        mat.0 = if dash.is_invulnerable() {
            bank.player_mat.clone()
        } else if grace.remaining > 0.0 {
            bank.player_grace_mat.clone()
        } else {
            bank.player_mat.clone()
        };
    }

    for (mut tf, enemy, mut mat) in &mut enemy_q {
        let angle = enemy.facing.y.atan2(enemy.facing.x) - std::f32::consts::FRAC_PI_2;
        tf.rotation = Quat::from_rotation_z(angle);
        mat.0 = if enemy.state == AiState::Attack && enemy.attack_windup > 0.0 {
            bank.telegraph_mat.clone()
        } else {
            bank.scout_mat.clone()
        };
    }

    for (proj, mut vis, mut mesh, mut mat, mut tf) in &mut proj_q {
        if proj.active {
            *vis = Visibility::Inherited;
            match proj.owner_faction {
                Faction::Player => {
                    mesh.0 = bank.proj_player_mesh.clone();
                    mat.0 = if proj.is_charged {
                        bank.proj_charged_mat.clone()
                    } else {
                        bank.proj_player_mat.clone()
                    };
                    let scale = if proj.is_charged { 1.45 } else { 1.0 };
                    tf.scale = Vec3::splat(scale);
                }
                _ => {
                    mesh.0 = bank.proj_enemy_mesh.clone();
                    mat.0 = bank.proj_enemy_mat.clone();
                    tf.scale = Vec3::ONE;
                }
            }
        } else {
            *vis = Visibility::Hidden;
        }
    }
}

type ParticleVisTuple<'a> = (
    &'a mut PooledParticle,
    &'a mut Transform,
    &'a mut Visibility,
    &'a mut MeshMaterial2d<ColorMaterial>,
);
type DashPlayerTuple<'a> = (&'a Transform, &'a DashState);
type DashPlayerFilter = (With<Player>, Without<PooledParticle>);

use bevy::ecs::system::SystemParam;

#[derive(SystemParam)]
struct ParticleEventReaders<'w, 's> {
    trauma: ResMut<'w, CameraTrauma>,
    rng: ResMut<'w, CosmeticRng>,
    hits: MessageReader<'w, 's, HitEvent>,
    deaths: MessageReader<'w, 's, DeathEvent>,
    fired: MessageReader<'w, 's, WeaponFiredEvent>,
    player_q: Query<'w, 's, DashPlayerTuple<'static>, DashPlayerFilter>,
    floor_mats: ResMut<'w, Assets<FloorGridMaterial>>,
}

struct ParticleSpawnParams {
    pos: Vec2,
    vel: Vec2,
    lifetime: f32,
    scale: f32,
    mat: Handle<ColorMaterial>,
}

fn spawn_particle(
    commands: &mut Commands,
    pool: &mut ParticlePool,
    query: &mut Query<ParticleVisTuple>,
    bank: &RenderAssetsBank,
    spec: ParticleSpawnParams,
) {
    for &ent in &pool.entities {
        if let Ok((mut p, mut tf, mut vis, mut m)) = query.get_mut(ent)
            && !p.active
        {
            p.active = true;
            p.vel = spec.vel;
            p.age = 0.0;
            p.lifetime = spec.lifetime;
            p.start_scale = spec.scale;
            tf.translation = spec.pos.extend(14.0);
            tf.scale = Vec3::splat(spec.scale);
            *vis = Visibility::Inherited;
            m.0 = spec.mat;
            return;
        }
    }
    if pool.entities.len() < tuning::MAX_PARTICLES {
        let ent = commands
            .spawn((
                PooledParticle {
                    active: true,
                    vel: spec.vel,
                    age: 0.0,
                    lifetime: spec.lifetime,
                    start_scale: spec.scale,
                },
                Mesh2d(bank.spark_mesh.clone()),
                MeshMaterial2d(spec.mat),
                Transform::from_translation(spec.pos.extend(14.0))
                    .with_scale(Vec3::splat(spec.scale)),
                Visibility::Inherited,
                run_cleanup(),
            ))
            .id();
        pool.entities.push(ent);
    }
}

fn drive_particles_and_trauma(
    time: Res<Time>,
    mut commands: Commands,
    bank: Res<RenderAssetsBank>,
    mut pool: ResMut<ParticlePool>,
    mut particle_q: Query<ParticleVisTuple>,
    mut events: ParticleEventReaders,
) {
    let dt = time.delta_secs();

    for ev in events.fired.read() {
        events.trauma.combat_pulse = (events.trauma.combat_pulse + 0.15).min(1.0);
        let spread = events.rng.0.random_range(-0.35f32..=0.35f32);
        let dir = Vec2::from_angle(spread).rotate(ev.dir);
        spawn_particle(
            &mut commands,
            &mut pool,
            &mut particle_q,
            &bank,
            ParticleSpawnParams {
                pos: ev.pos,
                vel: dir * 160.0,
                lifetime: 0.10,
                scale: if ev.charged { 1.3 } else { 0.8 },
                mat: bank.cyan_spark_mat.clone(),
            },
        );
    }

    for ev in events.hits.read() {
        events.trauma.combat_pulse = (events.trauma.combat_pulse + 0.35).min(1.0);
        if ev.target_faction == Faction::Player {
            events.trauma.trauma =
                (events.trauma.trauma + tuning::CAMERA_SHAKE_HIT_TRAUMA).min(1.0);
            events.trauma.chromatic = tuning::CHROMATIC_SPIKE_HIT;
            events.trauma.damage_flash_dir = Some((ev.source_pos - ev.pos).normalize_or_zero());
            events.trauma.damage_flash_timer = 0.35;
        }
        let mat = if ev.target_faction == Faction::Player {
            bank.orange_spark_mat.clone()
        } else if ev.is_crit {
            bank.cyan_spark_mat.clone()
        } else {
            bank.magenta_spark_mat.clone()
        };
        for _ in 0..6 {
            let ang = events.rng.0.random_range(0.0..std::f32::consts::TAU);
            let spd = events.rng.0.random_range(90.0..260.0);
            spawn_particle(
                &mut commands,
                &mut pool,
                &mut particle_q,
                &bank,
                ParticleSpawnParams {
                    pos: ev.pos,
                    vel: Vec2::from_angle(ang) * spd,
                    lifetime: 0.18,
                    scale: 0.9,
                    mat: mat.clone(),
                },
            );
        }
    }

    for ev in events.deaths.read() {
        if ev.faction == Faction::Enemy {
            events.trauma.trauma =
                (events.trauma.trauma + tuning::CAMERA_SHAKE_KILL_TRAUMA).min(1.0);
            for _ in 0..14 {
                let ang = events.rng.0.random_range(0.0..std::f32::consts::TAU);
                let spd = events.rng.0.random_range(80.0..310.0);
                spawn_particle(
                    &mut commands,
                    &mut pool,
                    &mut particle_q,
                    &bank,
                    ParticleSpawnParams {
                        pos: ev.pos,
                        vel: Vec2::from_angle(ang) * spd,
                        lifetime: 0.32,
                        scale: 1.2,
                        mat: bank.magenta_spark_mat.clone(),
                    },
                );
            }
        }
    }

    if let Ok((p_tf, dash)) = events.player_q.single()
        && dash.is_dashing()
    {
        spawn_particle(
            &mut commands,
            &mut pool,
            &mut particle_q,
            &bank,
            ParticleSpawnParams {
                pos: p_tf.translation.truncate(),
                vel: Vec2::ZERO,
                lifetime: 0.16,
                scale: 2.4,
                mat: bank.dash_ghost_mat.clone(),
            },
        );
    }

    for (mut p, mut tf, mut vis, _) in &mut particle_q {
        if !p.active {
            continue;
        }
        p.age += dt;
        if p.age >= p.lifetime {
            p.active = false;
            *vis = Visibility::Hidden;
            continue;
        }
        tf.translation.x += p.vel.x * dt;
        tf.translation.y += p.vel.y * dt;
        p.vel *= 0.92;
        let t = 1.0 - (p.age / p.lifetime);
        tf.scale = Vec3::splat((p.start_scale * t).max(0.05));
    }

    events.trauma.combat_pulse = (events.trauma.combat_pulse - dt * 1.4).max(0.0);
    events.trauma.damage_flash_timer = (events.trauma.damage_flash_timer - dt).max(0.0);
    if events.trauma.damage_flash_timer <= 0.0 {
        events.trauma.damage_flash_dir = None;
    }

    if let Some(mut mat) = events.floor_mats.get_mut(&bank.floor_mat) {
        mat.time = time.elapsed_secs();
        mat.combat_pulse = events.trauma.combat_pulse;
    }
}

fn update_camera_follow_and_shake(
    time: Res<Time>,
    save: Res<SaveData>,
    input: Res<PlayerInputState>,
    mut trauma: ResMut<CameraTrauma>,
    mut rng: ResMut<CosmeticRng>,
    player_q: Query<&Transform, (With<Player>, Without<Camera2d>)>,
    mut cam_q: Query<(&mut Transform, &mut ChromaticAberration), With<Camera2d>>,
) {
    let dt = time.delta_secs();
    let Ok((mut cam_tf, mut chromatic)) = cam_q.single_mut() else {
        return;
    };

    if let Ok(p_tf) = player_q.single() {
        let p_pos = p_tf.translation.truncate();
        let look_ahead = input
            .aim_world
            .map(|aim| {
                let d = (aim - p_pos) * tuning::CAMERA_LOOK_AHEAD_FACTOR;
                d.clamp_length_max(tuning::CAMERA_LOOK_AHEAD_MAX)
            })
            .unwrap_or(Vec2::ZERO);
        let desired = p_pos + look_ahead;
        let alpha = 1.0 - (-tuning::CAMERA_FOLLOW_SPEED * dt).exp();
        trauma.smoothed_focus = trauma.smoothed_focus.lerp(desired, alpha);
    }

    trauma.trauma = (trauma.trauma - tuning::CAMERA_SHAKE_DECAY * dt).max(0.0);
    trauma.chromatic = (trauma.chromatic - tuning::CHROMATIC_DECAY_RATE * dt).max(0.0);

    let shake_mult = if save.settings.screen_shake && !save.settings.reduce_motion {
        let sq = trauma.trauma * trauma.trauma;
        let ox = rng.0.random_range(-1.0f32..=1.0) * tuning::CAMERA_SHAKE_MAX_OFFSET * sq;
        let oy = rng.0.random_range(-1.0f32..=1.0) * tuning::CAMERA_SHAKE_MAX_OFFSET * sq;
        Vec2::new(ox, oy)
    } else {
        Vec2::ZERO
    };

    cam_tf.translation.x = trauma.smoothed_focus.x + shake_mult.x;
    cam_tf.translation.y = trauma.smoothed_focus.y + shake_mult.y;

    chromatic.intensity = if save.settings.photosensitivity_safe {
        0.0
    } else {
        trauma.chromatic
    };
}

/// Visual presentation plugin managing camera, custom shaders, procedural meshes, and pooled particles.
pub struct EffectsPlugin;

impl Plugin for EffectsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(Palette::BG_VOID))
            .add_plugins(Material2dPlugin::<FloorGridMaterial>::default())
            .init_resource::<CameraTrauma>()
            .init_resource::<ParticlePool>()
            .add_systems(Startup, setup_camera_and_bank)
            .add_systems(
                OnEnter(ActiveRun),
                reset_fx_on_run_enter.after(crate::world::setup_world_on_run_enter),
            )
            .add_systems(OnExit(ActiveRun), reset_fx_on_run_enter)
            .add_systems(
                Update,
                (
                    sync_tile_map_visuals,
                    attach_actor_meshes,
                    sync_actor_visual_states,
                    drive_particles_and_trauma,
                    update_camera_follow_and_shake,
                )
                    .chain()
                    .in_set(PresentationSet::CameraVfx),
            );
    }
}
