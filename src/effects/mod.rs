use bevy::asset::uuid_handle;
use bevy::camera::Hdr;
use bevy::ecs::system::SystemParam;
use bevy::post_process::bloom::Bloom;
use bevy::post_process::effect_stack::ChromaticAberration;
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use bevy::sprite_render::{AlphaMode2d, Material2d, Material2dPlugin, MeshMaterial2d};
use rand::RngExt;

use crate::app::{CosmeticRng, PresentationSet};
use crate::boss::{ArchitectEncounterState, BossCoreNode, TheArchitect};
use crate::combat::{DeathEvent, Faction, HitEvent, Projectile, RepairPickup};
use crate::data::enemies::EnemyType;
use crate::data::palette::Palette;
use crate::data::tuning;
use crate::enemies::{AiState, Enemy};
use crate::game_state::{ActiveRun, GameState, run_cleanup};
use crate::hacking::{
    BreachState, EnemyHackMode, HackFailedEvent, HackSucceededEvent, HackedEnemyState,
    OverloadDetonatedEvent, Revealed,
};
use crate::player::{AimDirection, DashState, Player, PlayerInputState, PostHitGrace};
use crate::save::SaveData;
use crate::weapons::{LanceBeamEvent, WeaponFiredEvent};
use crate::world::objects::{
    BreachKeyPickup, CameraHackMode, DoorNode, ElectricPanel, EnergyOrb, ExplosiveTank,
    ExtractionNode, RepairStation, SectorGateNode, SecurityCamera, ShopTerminal, Turret,
    TurretHackMode, UpgradeCache,
};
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

    // Subtle data-packet streak sweeping across the floor grid.
    let streak = smoothstep(0.95, 1.0, sin((wp.x * 0.015 + wp.y * 0.01) - material.time * 2.1));
    let pulse = 0.65 + 0.25 * sin(material.time * 1.6) + material.combat_pulse * 0.55;
    let rgb = material.base_color.rgb
        + material.line_color.rgb * grid * pulse
        + vec3<f32>(0.0, 0.24, 0.36) * streak * grid * 0.55;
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
    pub drone_mesh: Handle<Mesh>,
    pub hunter_mesh: Handle<Mesh>,
    pub sniper_mesh: Handle<Mesh>,
    pub enemy_tank_mesh: Handle<Mesh>,
    pub elite_mesh: Handle<Mesh>,
    pub repair_mesh: Handle<Mesh>,
    pub success_mat: Handle<ColorMaterial>,
    pub scout_mat: Handle<ColorMaterial>,
    pub controlled_mat: Handle<ColorMaterial>,
    pub disrupted_mat: Handle<ColorMaterial>,
    pub revealed_mat: Handle<ColorMaterial>,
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
    pub turret_base_mesh: Handle<Mesh>,
    pub camera_mesh: Handle<Mesh>,
    pub door_barrier_mesh: Handle<Mesh>,
    pub panel_mesh: Handle<Mesh>,
    pub panel_idle_mat: Handle<ColorMaterial>,
    pub panel_active_mat: Handle<ColorMaterial>,
    pub tank_mesh: Handle<Mesh>,
    pub orb_mesh: Handle<Mesh>,
    pub key_mesh: Handle<Mesh>,
    pub terminal_mesh: Handle<Mesh>,
    pub gate_mesh: Handle<Mesh>,
    pub glass_mat: Handle<ColorMaterial>,
    pub barrier_mat: Handle<ColorMaterial>,
    pub key_mat: Handle<ColorMaterial>,
    pub violet_mat: Handle<ColorMaterial>,
    pub door_locked_mat: Handle<ColorMaterial>,
    pub door_open_mat: Handle<ColorMaterial>,
    pub dim_mat: Handle<ColorMaterial>,
    pub spark_mesh: Handle<Mesh>,
    pub beam_seg_mesh: Handle<Mesh>,
    pub ring_mesh: Handle<Mesh>,
    pub cyan_spark_mat: Handle<ColorMaterial>,
    pub magenta_spark_mat: Handle<ColorMaterial>,
    pub orange_spark_mat: Handle<ColorMaterial>,
    pub dash_ghost_mat: Handle<ColorMaterial>,
    pub floor_mat: Handle<FloorGridMaterial>,
}

/// Marker for spawned tile map visual meshes so map updates rebuild cleanly.
#[derive(Component)]
pub struct MapVisualMarker;

/// Marker for background grid when in non-run menus.
#[derive(Component)]
pub struct MenuBgGridMarker;

/// Marker for turret directional barrel child entity.
#[derive(Component)]
pub struct TurretBarrelMarker;

/// Transient sine-animated hack beam segment or fail ring fading out over time.
#[derive(Component)]
pub struct TransientFx {
    pub age: f32,
    pub lifetime: f32,
    pub base_pos: Vec2,
    pub normal: Vec2,
    pub phase: f32,
    pub wave_amp: f32,
    pub expand_rate: f32,
}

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

/// Marker for world-space Breach Mode range ring & target selector reticle.
#[derive(Component)]
pub enum BreachWorldGizmo {
    RangeRing,
    SelectRing,
    CursorArc(usize),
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
            intensity: 0.16,
            low_frequency_boost: 0.40,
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
        player_mesh: meshes.add(Triangle2d::new(
            Vec2::new(17.0, 0.0),
            Vec2::new(-12.0, 12.0),
            Vec2::new(-12.0, -12.0),
        )),
        player_mat: color_mats.add(ColorMaterial::from_color(Palette::CYAN_HDR)),
        player_grace_mat: color_mats.add(ColorMaterial::from_color(Palette::ORANGE_HDR)),
        barrel_mesh: meshes.add(Rectangle::new(14.0, 4.0)),
        scout_mesh: meshes.add(RegularPolygon::new(14.5, 3)),
        drone_mesh: meshes.add(RegularPolygon::new(13.5, 4)),
        hunter_mesh: meshes.add(Triangle2d::new(
            Vec2::new(0.0, 17.0),
            Vec2::new(-12.0, -13.0),
            Vec2::new(12.0, -13.0),
        )),
        sniper_mesh: meshes.add(Rectangle::new(10.0, 26.0)),
        enemy_tank_mesh: meshes.add(RegularPolygon::new(20.0, 8)),
        elite_mesh: meshes.add(RegularPolygon::new(22.0, 6)),
        repair_mesh: meshes.add(Rectangle::new(12.0, 12.0)),
        success_mat: color_mats.add(ColorMaterial::from_color(Palette::SUCCESS)),
        scout_mat: color_mats.add(ColorMaterial::from_color(Palette::MAGENTA_HDR)),
        controlled_mat: color_mats.add(ColorMaterial::from_color(Palette::CYAN_HDR)),
        disrupted_mat: color_mats.add(ColorMaterial::from_color(Palette::VIOLET_HDR)),
        revealed_mat: color_mats.add(ColorMaterial::from_color(LinearRgba::new(
            3.2, 0.5, 2.8, 1.0,
        ))),
        telegraph_mat: color_mats.add(ColorMaterial::from_color(Palette::ORANGE_HDR)),
        proj_player_mesh: meshes.add(RegularPolygon::new(6.0, 4)),
        proj_player_mat: color_mats.add(ColorMaterial::from_color(Palette::CYAN_HDR)),
        proj_charged_mat: color_mats.add(ColorMaterial::from_color(LinearRgba::new(
            0.4, 3.2, 3.6, 1.0,
        ))),
        proj_enemy_mesh: meshes.add(Circle::new(6.0)),
        proj_enemy_mat: color_mats.add(ColorMaterial::from_color(Palette::MAGENTA_HDR)),
        wall_mesh: meshes.add(Rectangle::new(tile_s - 4.0, tile_s - 4.0)),
        wall_mat: color_mats.add(ColorMaterial::from_color(Color::srgb(0.085, 0.105, 0.165))),
        wall_edge_mesh: meshes.add(Rectangle::new(tile_s, tile_s)),
        wall_edge_mat: color_mats.add(ColorMaterial::from_color(Palette::WALL_EDGE)),
        turret_base_mesh: meshes.add(RegularPolygon::new(16.0, 8)),
        camera_mesh: meshes.add(RegularPolygon::new(11.0, 6)),
        door_barrier_mesh: meshes.add(Rectangle::new(12.0, tile_s * 1.9)),
        panel_mesh: meshes.add(Rectangle::new(tile_s - 6.0, tile_s - 6.0)),
        panel_idle_mat: color_mats.add(ColorMaterial::from_color(Color::srgba(
            0.54, 0.36, 1.0, 0.35,
        ))),
        panel_active_mat: color_mats.add(ColorMaterial::from_color(Palette::CYAN_HDR)),
        tank_mesh: meshes.add(Circle::new(13.0)),
        orb_mesh: meshes.add(RegularPolygon::new(5.5, 4)),
        key_mesh: meshes.add(RegularPolygon::new(13.0, 4)),
        terminal_mesh: meshes.add(RegularPolygon::new(17.0, 6)),
        gate_mesh: meshes.add(Annulus::new(18.0, 25.0)),
        glass_mat: color_mats.add(ColorMaterial::from_color(Color::srgba(
            0.25, 0.85, 1.0, 0.35,
        ))),
        barrier_mat: color_mats.add(ColorMaterial::from_color(Color::srgb(0.55, 0.25, 0.14))),
        key_mat: color_mats.add(ColorMaterial::from_color(LinearRgba::new(
            3.2, 2.2, 0.2, 1.0,
        ))),
        violet_mat: color_mats.add(ColorMaterial::from_color(Palette::VIOLET_HDR)),
        door_locked_mat: color_mats.add(ColorMaterial::from_color(Palette::MAGENTA_HDR)),
        door_open_mat: color_mats.add(ColorMaterial::from_color(Color::srgba(0.0, 0.9, 1.0, 0.20))),
        dim_mat: color_mats.add(ColorMaterial::from_color(Color::srgb(0.28, 0.32, 0.40))),
        spark_mesh: meshes.add(Rectangle::new(6.0, 6.0)),
        beam_seg_mesh: meshes.add(Circle::new(4.0)),
        ring_mesh: meshes.add(Annulus::new(18.0, 21.0)),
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

fn spawn_menu_backdrop(
    mut commands: Commands,
    bank: Res<RenderAssetsBank>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut cam_q: Query<&mut Transform, With<Camera2d>>,
) {
    if let Ok(mut cam_tf) = cam_q.single_mut() {
        cam_tf.translation.x = 0.0;
        cam_tf.translation.y = 0.0;
    }
    commands.spawn((
        Mesh2d(meshes.add(Rectangle::new(3000.0, 2000.0))),
        MeshMaterial2d(bank.floor_mat.clone()),
        Transform::from_xyz(0.0, 0.0, -5.0),
        MenuBgGridMarker,
        DespawnOnExit(GameState::Menu),
    ));
}

fn reset_fx_on_run_enter(
    mut commands: Commands,
    mut trauma: ResMut<CameraTrauma>,
    mut pool: ResMut<ParticlePool>,
    map: Res<TileMap>,
    bank: Res<RenderAssetsBank>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut cam_q: Query<&mut Transform, With<Camera2d>>,
) {
    *trauma = CameraTrauma {
        smoothed_focus: map.player_spawn,
        ..Default::default()
    };
    pool.entities.clear();
    if let Ok(mut cam_tf) = cam_q.single_mut() {
        cam_tf.translation.x = map.player_spawn.x;
        cam_tf.translation.y = map.player_spawn.y;
    }

    // Spawn Breach Mode world gizmos (hidden until Breach Mode activates).
    commands.spawn((
        BreachWorldGizmo::RangeRing,
        Mesh2d(meshes.add(Annulus::new(tuning::HACK_RANGE - 2.0, tuning::HACK_RANGE))),
        MeshMaterial2d(bank.dash_ghost_mat.clone()),
        Transform::from_xyz(map.player_spawn.x, map.player_spawn.y, 13.0),
        Visibility::Hidden,
        run_cleanup(),
    ));
    commands.spawn((
        BreachWorldGizmo::SelectRing,
        Mesh2d(meshes.add(Annulus::new(22.0, 26.0))),
        MeshMaterial2d(bank.cyan_spark_mat.clone()),
        Transform::from_xyz(0.0, 0.0, 15.0),
        Visibility::Hidden,
        run_cleanup(),
    ));
    for seg in 0..16 {
        commands.spawn((
            BreachWorldGizmo::CursorArc(seg),
            Mesh2d(meshes.add(Rectangle::new(7.0, 3.0))),
            MeshMaterial2d(bank.cyan_spark_mat.clone()),
            Transform::from_xyz(0.0, 0.0, 16.0),
            Visibility::Hidden,
            run_cleanup(),
        ));
    }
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
            let tile = map.get(c as isize, r as isize);
            let p = map.grid_to_world(c, r);
            match tile {
                TileKind::Wall => {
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
                TileKind::Barrier => {
                    commands.spawn((
                        Mesh2d(bank.wall_mesh.clone()),
                        MeshMaterial2d(bank.barrier_mat.clone()),
                        Transform::from_xyz(p.x, p.y, 2.0),
                        MapVisualMarker,
                        run_cleanup(),
                    ));
                }
                TileKind::Glass => {
                    commands.spawn((
                        Mesh2d(bank.wall_mesh.clone()),
                        MeshMaterial2d(bank.glass_mat.clone()),
                        Transform::from_xyz(p.x, p.y, 2.0),
                        MapVisualMarker,
                        run_cleanup(),
                    ));
                }
                TileKind::DoorClosed => {
                    commands.spawn((
                        Mesh2d(bank.wall_edge_mesh.clone()),
                        MeshMaterial2d(bank.door_locked_mat.clone()),
                        Transform::from_xyz(p.x, p.y, 4.0).with_scale(Vec3::new(0.85, 0.85, 1.0)),
                        MapVisualMarker,
                        run_cleanup(),
                    ));
                }
                _ => {}
            }
        }
    }
}

#[derive(SystemParam)]
struct AttachObjectMeshQueries<'w, 's> {
    turrets: Query<'w, 's, Entity, (With<Turret>, Without<Mesh2d>)>,
    cameras: Query<'w, 's, Entity, (With<SecurityCamera>, Without<Mesh2d>)>,
    doors: Query<'w, 's, Entity, (With<DoorNode>, Without<Mesh2d>)>,
    panels: Query<'w, 's, Entity, (With<ElectricPanel>, Without<Mesh2d>)>,
    tanks: Query<'w, 's, Entity, (With<ExplosiveTank>, Without<Mesh2d>)>,
    orbs: Query<'w, 's, Entity, (With<EnergyOrb>, Without<Mesh2d>)>,
    repairs: Query<'w, 's, Entity, (With<RepairPickup>, Without<Mesh2d>)>,
    keys: Query<'w, 's, Entity, (With<BreachKeyPickup>, Without<Mesh2d>)>,
    caches: Query<'w, 's, Entity, (With<UpgradeCache>, Without<Mesh2d>)>,
    shops: Query<'w, 's, Entity, (With<ShopTerminal>, Without<Mesh2d>)>,
    stations: Query<'w, 's, Entity, (With<RepairStation>, Without<Mesh2d>)>,
    gates: Query<'w, 's, Entity, (With<SectorGateNode>, Without<Mesh2d>)>,
    extracts: Query<'w, 's, Entity, (With<ExtractionNode>, Without<Mesh2d>)>,
    bosses: Query<'w, 's, Entity, (With<TheArchitect>, Without<Mesh2d>)>,
    cores: Query<'w, 's, Entity, (With<BossCoreNode>, Without<Mesh2d>)>,
}

fn attach_actor_meshes(
    mut commands: Commands,
    bank: Res<RenderAssetsBank>,
    players: Query<Entity, (With<Player>, Without<Mesh2d>)>,
    enemies: Query<(Entity, &Enemy), Without<Mesh2d>>,
    projectiles: Query<(Entity, &Projectile), Without<Mesh2d>>,
    objects: AttachObjectMeshQueries,
) {
    for ent in &players {
        commands.entity(ent).insert((
            Mesh2d(bank.player_mesh.clone()),
            MeshMaterial2d(bank.player_mat.clone()),
        ));
    }

    for (ent, enemy) in &enemies {
        let mesh = match enemy.kind {
            EnemyType::Scout => bank.scout_mesh.clone(),
            EnemyType::Drone => bank.drone_mesh.clone(),
            EnemyType::Hunter => bank.hunter_mesh.clone(),
            EnemyType::Sniper => bank.sniper_mesh.clone(),
            EnemyType::Tank => bank.enemy_tank_mesh.clone(),
            EnemyType::Elite => bank.elite_mesh.clone(),
        };
        commands
            .entity(ent)
            .insert((Mesh2d(mesh), MeshMaterial2d(bank.scout_mat.clone())));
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

    for ent in &objects.turrets {
        commands
            .entity(ent)
            .insert((
                Mesh2d(bank.turret_base_mesh.clone()),
                MeshMaterial2d(bank.scout_mat.clone()),
            ))
            .with_children(|p| {
                p.spawn((
                    TurretBarrelMarker,
                    Mesh2d(bank.barrel_mesh.clone()),
                    MeshMaterial2d(bank.scout_mat.clone()),
                    Transform::from_xyz(14.0, 0.0, 1.0),
                ));
            });
    }
    for ent in &objects.cameras {
        commands.entity(ent).insert((
            Mesh2d(bank.camera_mesh.clone()),
            MeshMaterial2d(bank.violet_mat.clone()),
        ));
    }
    for ent in &objects.doors {
        commands.entity(ent).insert((
            Mesh2d(bank.door_barrier_mesh.clone()),
            MeshMaterial2d(bank.door_open_mat.clone()),
        ));
    }
    for ent in &objects.panels {
        commands.entity(ent).insert((
            Mesh2d(bank.panel_mesh.clone()),
            MeshMaterial2d(bank.panel_idle_mat.clone()),
        ));
    }
    for ent in &objects.tanks {
        commands.entity(ent).insert((
            Mesh2d(bank.tank_mesh.clone()),
            MeshMaterial2d(bank.orange_spark_mat.clone()),
        ));
    }
    for ent in &objects.orbs {
        commands.entity(ent).insert((
            Mesh2d(bank.orb_mesh.clone()),
            MeshMaterial2d(bank.cyan_spark_mat.clone()),
        ));
    }
    for ent in &objects.repairs {
        commands.entity(ent).insert((
            Mesh2d(bank.repair_mesh.clone()),
            MeshMaterial2d(bank.success_mat.clone()),
        ));
    }
    for ent in &objects.keys {
        commands.entity(ent).insert((
            Mesh2d(bank.key_mesh.clone()),
            MeshMaterial2d(bank.key_mat.clone()),
        ));
    }
    for ent in &objects.caches {
        commands.entity(ent).insert((
            Mesh2d(bank.terminal_mesh.clone()),
            MeshMaterial2d(bank.cyan_spark_mat.clone()),
        ));
    }
    for ent in &objects.shops {
        commands.entity(ent).insert((
            Mesh2d(bank.terminal_mesh.clone()),
            MeshMaterial2d(bank.success_mat.clone()),
        ));
    }
    for ent in &objects.stations {
        commands.entity(ent).insert((
            Mesh2d(bank.terminal_mesh.clone()),
            MeshMaterial2d(bank.orange_spark_mat.clone()),
        ));
    }
    for ent in &objects.gates {
        commands.entity(ent).insert((
            Mesh2d(bank.gate_mesh.clone()),
            MeshMaterial2d(bank.violet_mat.clone()),
        ));
    }
    for ent in &objects.extracts {
        commands.entity(ent).insert((
            Mesh2d(bank.gate_mesh.clone()),
            MeshMaterial2d(bank.key_mat.clone()),
        ));
    }
    for ent in &objects.bosses {
        commands.entity(ent).insert((
            Mesh2d(bank.enemy_tank_mesh.clone()),
            MeshMaterial2d(bank.magenta_spark_mat.clone()),
            Transform::from_scale(Vec3::splat(1.7)),
        ));
    }
    for ent in &objects.cores {
        commands.entity(ent).insert((
            Mesh2d(bank.terminal_mesh.clone()),
            MeshMaterial2d(bank.violet_mat.clone()),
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
type EnemyVisTuple<'a> = (
    &'a mut Transform,
    &'a Enemy,
    Option<&'a HackedEnemyState>,
    Option<&'a Revealed>,
    &'a mut MeshMaterial2d<ColorMaterial>,
);
type EnemyVisFilter = (Without<Player>, Without<Projectile>);
type ProjVisTuple<'a> = (
    &'a Projectile,
    &'a mut Visibility,
    &'a mut Mesh2d,
    &'a mut MeshMaterial2d<ColorMaterial>,
    &'a mut Transform,
);
type ProjVisFilter = (Without<Player>, Without<Enemy>);

type TurretVisTuple<'a> = (
    &'a Turret,
    &'a mut Transform,
    &'a mut MeshMaterial2d<ColorMaterial>,
);
type TurretVisFilter = (
    Without<Player>,
    Without<Enemy>,
    Without<Projectile>,
    Without<SecurityCamera>,
    Without<DoorNode>,
    Without<ElectricPanel>,
);
type CameraVisTuple<'a> = (&'a SecurityCamera, &'a mut MeshMaterial2d<ColorMaterial>);
type CameraVisFilter = (
    Without<Player>,
    Without<Enemy>,
    Without<Projectile>,
    Without<Turret>,
    Without<DoorNode>,
    Without<ElectricPanel>,
);
type DoorVisTuple<'a> = (&'a DoorNode, &'a mut MeshMaterial2d<ColorMaterial>);
type DoorVisFilter = (
    Without<Player>,
    Without<Enemy>,
    Without<Projectile>,
    Without<Turret>,
    Without<SecurityCamera>,
    Without<ElectricPanel>,
);
type PanelVisTuple<'a> = (&'a ElectricPanel, &'a mut MeshMaterial2d<ColorMaterial>);
type PanelVisFilter = (
    Without<Player>,
    Without<Enemy>,
    Without<Projectile>,
    Without<Turret>,
    Without<SecurityCamera>,
    Without<DoorNode>,
);

#[derive(SystemParam)]
struct ObjectVisSync<'w, 's> {
    turrets: Query<'w, 's, TurretVisTuple<'static>, TurretVisFilter>,
    cameras: Query<'w, 's, CameraVisTuple<'static>, CameraVisFilter>,
    doors: Query<'w, 's, DoorVisTuple<'static>, DoorVisFilter>,
    panels: Query<'w, 's, PanelVisTuple<'static>, PanelVisFilter>,
}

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

    for (mut tf, enemy, hacked, revealed, mut mat) in &mut enemy_q {
        let angle = enemy.facing.y.atan2(enemy.facing.x) - std::f32::consts::FRAC_PI_2;
        tf.rotation = Quat::from_rotation_z(angle);
        mat.0 = match hacked.map(|h| h.mode) {
            Some(EnemyHackMode::Control) => bank.controlled_mat.clone(),
            Some(EnemyHackMode::Overload) => bank.telegraph_mat.clone(),
            Some(EnemyHackMode::Disrupt) => bank.disrupted_mat.clone(),
            None if enemy.state == AiState::Attack && enemy.attack_windup > 0.0 => {
                bank.telegraph_mat.clone()
            }
            None if revealed.is_some() => bank.revealed_mat.clone(),
            None => bank.scout_mat.clone(),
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

fn sync_object_visual_states(bank: Res<RenderAssetsBank>, mut objects: ObjectVisSync) {
    for (turret, mut tf, mut mat) in &mut objects.turrets {
        let angle = turret.facing.y.atan2(turret.facing.x);
        tf.rotation = Quat::from_rotation_z(angle);
        mat.0 = if turret.burnout_timer > 0.0 {
            bank.dim_mat.clone()
        } else {
            match turret.mode {
                Some(TurretHackMode::Override) => bank.controlled_mat.clone(),
                Some(TurretHackMode::Overclock) => bank.telegraph_mat.clone(),
                None => bank.scout_mat.clone(),
            }
        };
    }

    for (cam, mut mat) in &mut objects.cameras {
        mat.0 = match cam.mode {
            Some(CameraHackMode::Reveal) => bank.controlled_mat.clone(),
            Some(CameraHackMode::Decoy) => bank.telegraph_mat.clone(),
            None => bank.violet_mat.clone(),
        };
    }

    for (door, mut mat) in &mut objects.doors {
        mat.0 = if door.is_open {
            bank.door_open_mat.clone()
        } else {
            bank.door_locked_mat.clone()
        };
    }

    for (panel, mut mat) in &mut objects.panels {
        mat.0 = if panel.active_timer > 0.0 {
            bank.panel_active_mat.clone()
        } else {
            bank.panel_idle_mat.clone()
        };
    }
}

fn update_breach_world_gizmos(
    breach: Res<BreachState>,
    input: Res<PlayerInputState>,
    player_q: Query<&Transform, (With<Player>, Without<BreachWorldGizmo>)>,
    mut gizmos: Query<(&BreachWorldGizmo, &mut Transform, &mut Visibility)>,
) {
    let p_pos = player_q
        .single()
        .ok()
        .map_or(Vec2::ZERO, |t| t.translation.truncate());
    let cursor_pos = input.aim_world.unwrap_or(p_pos);
    let rem_frac = breach.remaining_fraction();
    let total_segs = 16;
    let visible_segs = (rem_frac * total_segs as f32).ceil() as usize;

    for (gizmo, mut tf, mut vis) in &mut gizmos {
        if !breach.active {
            *vis = Visibility::Hidden;
            continue;
        }
        match *gizmo {
            BreachWorldGizmo::RangeRing => {
                *vis = Visibility::Inherited;
                tf.translation.x = p_pos.x;
                tf.translation.y = p_pos.y;
            }
            BreachWorldGizmo::SelectRing => {
                if let Some(cand) = breach.selected() {
                    *vis = Visibility::Inherited;
                    tf.translation.x = cand.pos.x;
                    tf.translation.y = cand.pos.y;
                } else {
                    *vis = Visibility::Hidden;
                }
            }
            BreachWorldGizmo::CursorArc(idx) => {
                if idx < visible_segs {
                    *vis = Visibility::Inherited;
                    let ang = (idx as f32 / total_segs as f32) * std::f32::consts::TAU;
                    let r = 24.0;
                    tf.translation.x = cursor_pos.x + ang.cos() * r;
                    tf.translation.y = cursor_pos.y + ang.sin() * r;
                    tf.rotation = Quat::from_rotation_z(ang + std::f32::consts::FRAC_PI_2);
                } else {
                    *vis = Visibility::Hidden;
                }
            }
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
type DashPlayerFilter = (With<Player>, Without<PooledParticle>, Without<TransientFx>);

#[derive(SystemParam)]
struct ParticleEventReaders<'w, 's> {
    real_time: Res<'w, Time<Real>>,
    time: Res<'w, Time>,
    trauma: ResMut<'w, CameraTrauma>,
    rng: ResMut<'w, CosmeticRng>,
    hits: MessageReader<'w, 's, HitEvent>,
    deaths: MessageReader<'w, 's, DeathEvent>,
    fired: MessageReader<'w, 's, WeaponFiredEvent>,
    lance_beams: MessageReader<'w, 's, LanceBeamEvent>,
    hack_ok: MessageReader<'w, 's, HackSucceededEvent>,
    hack_fail: MessageReader<'w, 's, HackFailedEvent>,
    overloads: MessageReader<'w, 's, OverloadDetonatedEvent>,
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

fn spawn_hack_beam_segments(
    commands: &mut Commands,
    bank: &RenderAssetsBank,
    from: Vec2,
    to: Vec2,
) {
    let delta = to - from;
    let dist = delta.length().max(1.0);
    let normal = Vec2::new(-delta.y, delta.x) / dist;
    let segs = 14;
    for i in 0..=segs {
        let t = i as f32 / segs as f32;
        let base_pos = from.lerp(to, t);
        commands.spawn((
            TransientFx {
                age: 0.0,
                lifetime: 0.34,
                base_pos,
                normal,
                phase: t * std::f32::consts::TAU * 2.0,
                wave_amp: 9.0,
                expand_rate: 0.0,
            },
            Mesh2d(bank.beam_seg_mesh.clone()),
            MeshMaterial2d(bank.cyan_spark_mat.clone()),
            Transform::from_translation(base_pos.extend(15.0)),
            run_cleanup(),
        ));
    }
}

fn drive_particles_and_trauma(
    mut commands: Commands,
    bank: Res<RenderAssetsBank>,
    mut pool: ResMut<ParticlePool>,
    mut particle_q: Query<ParticleVisTuple>,
    mut events: ParticleEventReaders,
) {
    let dt = events.time.delta_secs();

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

    for ev in events.lance_beams.read() {
        events.trauma.trauma = (events.trauma.trauma + 0.18).min(1.0);
        spawn_hack_beam_segments(&mut commands, &bank, ev.start, ev.end);
    }

    for ev in events.hack_ok.read() {
        events.trauma.chromatic = tuning::CHROMATIC_SPIKE_HACK;
        if let Some(relay) = ev.relay_pos {
            spawn_hack_beam_segments(&mut commands, &bank, ev.caster_pos, relay);
            spawn_hack_beam_segments(&mut commands, &bank, relay, ev.target_pos);
        } else {
            spawn_hack_beam_segments(&mut commands, &bank, ev.caster_pos, ev.target_pos);
        }
    }

    for ev in events.hack_fail.read() {
        commands.spawn((
            TransientFx {
                age: 0.0,
                lifetime: 0.35,
                base_pos: ev.target_pos,
                normal: Vec2::ZERO,
                phase: 0.0,
                wave_amp: 0.0,
                expand_rate: 3.2,
            },
            Mesh2d(bank.ring_mesh.clone()),
            MeshMaterial2d(bank.orange_spark_mat.clone()),
            Transform::from_translation(ev.target_pos.extend(15.0)),
            run_cleanup(),
        ));
    }

    for ev in events.overloads.read() {
        events.trauma.trauma =
            (events.trauma.trauma + tuning::CAMERA_SHAKE_EXPLOSION_TRAUMA).min(1.0);
        commands.spawn((
            TransientFx {
                age: 0.0,
                lifetime: 0.30,
                base_pos: ev.pos,
                normal: Vec2::ZERO,
                phase: 0.0,
                wave_amp: 0.0,
                expand_rate: 14.0,
            },
            Mesh2d(bank.ring_mesh.clone()),
            MeshMaterial2d(bank.orange_spark_mat.clone()),
            Transform::from_translation(ev.pos.extend(15.0)),
            run_cleanup(),
        ));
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
        mat.time = events.real_time.elapsed_secs();
        mat.combat_pulse = events.trauma.combat_pulse;
    }
}

fn drive_transient_fx(
    real_time: Res<Time<Real>>,
    mut commands: Commands,
    mut transient_q: Query<(Entity, &mut TransientFx, &mut Transform)>,
) {
    let real_dt = real_time.delta_secs();
    for (ent, mut fx, mut tf) in &mut transient_q {
        fx.age += real_dt;
        if fx.age >= fx.lifetime {
            commands.entity(ent).despawn();
            continue;
        }
        let life_t = 1.0 - (fx.age / fx.lifetime);
        if fx.wave_amp > 0.0 {
            let offset = fx.normal * ((fx.phase + fx.age * 24.0).sin() * fx.wave_amp * life_t);
            tf.translation.x = fx.base_pos.x + offset.x;
            tf.translation.y = fx.base_pos.y + offset.y;
            tf.scale = Vec3::splat(life_t.max(0.15));
        } else {
            tf.scale = Vec3::splat(1.0 + fx.age * fx.expand_rate);
        }
    }
}

fn update_camera_follow_and_shake(
    real_time: Res<Time<Real>>,
    save: Res<SaveData>,
    input: Res<PlayerInputState>,
    mut trauma: ResMut<CameraTrauma>,
    mut rng: ResMut<CosmeticRng>,
    player_q: Query<&Transform, (With<Player>, Without<Camera2d>)>,
    mut cam_q: Query<(&mut Transform, &mut ChromaticAberration), With<Camera2d>>,
) {
    let dt = real_time.delta_secs();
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

fn draw_sniper_telegraph_lasers(
    mut gizmos: Gizmos,
    map: Res<TileMap>,
    boss_state: Res<ArchitectEncounterState>,
    enemies: Query<(&Transform, &Enemy)>,
) {
    if let Some(tp) = boss_state.telegraph_pos {
        gizmos.circle_2d(tp, boss_state.telegraph_radius, Palette::MAGENTA);
    }
    for (tf, enemy) in &enemies {
        if let Some(end) = enemy.sniper_laser_end {
            let start = tf.translation.truncate();
            let dir = (end - start).normalize_or_zero();
            let max_d = start.distance(end);
            let mut clipped = end;
            let mut d = 16.0;
            while d <= max_d {
                let pt = start + dir * d;
                if map.point_blocked(pt) {
                    clipped = pt;
                    break;
                }
                d += 12.0;
            }
            gizmos.line_2d(start, clipped, Palette::ORANGE);
        }
    }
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
            .add_systems(OnEnter(GameState::Menu), spawn_menu_backdrop)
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
                    sync_object_visual_states,
                    update_breach_world_gizmos,
                    drive_particles_and_trauma,
                    drive_transient_fx,
                    draw_sniper_telegraph_lasers,
                    update_camera_follow_and_shake,
                )
                    .chain()
                    .in_set(PresentationSet::CameraVfx),
            );
    }
}
