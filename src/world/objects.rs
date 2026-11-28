use bevy::prelude::*;
use rand::RngExt;

use crate::app::{CombatRng, SimSet};
use crate::combat::{
    ColliderRadius, DamageEvent, DeathEvent, Faction, Health, SpawnProjectileRequest,
};
use crate::data::tuning;
use crate::enemies::Enemy;
use crate::game_state::run_cleanup;
use crate::hacking::{EnergyPool, HackTargetKind, Hackable, Revealed, Staggered};
use crate::player::Player;
use crate::upgrades::RunModifiers;
use crate::world::{TileKind, TileMap};

/// Marker placed on entities scoped to the currently loaded room (despawned on room change).
#[derive(Component, Debug, Default, Clone, Copy)]
pub struct RoomEntity;

/// Collectible Breach Key granting access through a Sector Gate (§3 / §7).
#[derive(Component, Debug, Default, Clone)]
pub struct BreachKeyPickup;

/// Interactive upgrade terminal cache in Treasure/cleared chambers (§8).
#[derive(Component, Debug, Default, Clone)]
pub struct UpgradeCache {
    pub claimed: bool,
}

/// Interactive shop terminal accepting Data Fragments in-run (§3 / §8).
#[derive(Component, Debug, Clone)]
pub struct ShopTerminal {
    pub uses_left: u8,
}

/// Interactive repair station restoring HP & Energy once per room (§3).
#[derive(Component, Debug, Default, Clone)]
pub struct RepairStation {
    pub used: bool,
}

/// Sector Gate terminal leading to the next facility sector (§3).
#[derive(Component, Debug, Default, Clone)]
pub struct SectorGateNode;

/// Early or post-boss extraction uplink banking 100% of fragments (§3 / §10).
#[derive(Component, Debug, Default, Clone)]
pub struct ExtractionNode;

/// Turret hack states (§4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurretHackMode {
    Override,
    Overclock,
}

/// Interactive security turret entity.
#[derive(Component, Debug, Clone)]
pub struct Turret {
    pub faction: Faction,
    pub facing: Vec2,
    pub fire_cooldown: f32,
    pub range: f32,
    pub mode: Option<TurretHackMode>,
    pub mode_timer: f32,
    pub burnout_timer: f32,
    pub hacked_kills: u32,
}

impl Default for Turret {
    fn default() -> Self {
        Self {
            faction: Faction::Enemy,
            facing: -Vec2::X,
            fire_cooldown: 0.4,
            range: 360.0,
            mode: None,
            mode_timer: 0.0,
            burnout_timer: 0.0,
            hacked_kills: 0,
        }
    }
}

/// Camera hack states (§4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraHackMode {
    Reveal,
    Decoy,
}

/// Security camera providing detection/decoy and LOS-free hack relay in its cone (§4.1 / §4.3).
#[derive(Component, Debug, Clone)]
pub struct SecurityCamera {
    pub facing: Vec2,
    pub fov_half_angle: f32,
    pub range: f32,
    pub mode: Option<CameraHackMode>,
    pub mode_timer: f32,
    pub decoy_pulse_timer: f32,
}

impl Default for SecurityCamera {
    fn default() -> Self {
        Self {
            facing: -Vec2::Y,
            fov_half_angle: 0.95,
            range: 380.0,
            mode: None,
            mode_timer: 0.0,
            decoy_pulse_timer: 0.0,
        }
    }
}

impl SecurityCamera {
    /// Returns true if `world_pos` falls inside this camera's relay cone and line of sight.
    pub fn covers_point(&self, cam_pos: Vec2, world_pos: Vec2, map: &TileMap) -> bool {
        let delta = world_pos - cam_pos;
        let dist = delta.length();
        if dist > self.range || dist < 1e-3 {
            return dist <= 32.0;
        }
        let dir = delta / dist;
        if self.facing.dot(dir) < self.fov_half_angle.cos() {
            return false;
        }
        map.has_line_of_sight(cam_pos, world_pos)
    }
}

/// Hackable security door occupying one or more grid tiles (§4.3).
#[derive(Component, Debug, Clone)]
pub struct DoorNode {
    pub tiles: Vec<(usize, usize)>,
    pub is_open: bool,
    pub lock_timer: f32,
    pub backdoor_persistent: bool,
}

/// Linked electric floor panel node (§4.3 / §4.4).
#[derive(Component, Debug, Clone)]
pub struct ElectricPanel {
    pub group_id: u8,
    pub active_timer: f32,
    pub tick_timer: f32,
}

/// Explosive coolant tank triggered via hack or weapon damage (§4.3).
#[derive(Component, Debug, Clone)]
pub struct ExplosiveTank {
    pub detonated: bool,
}

/// Energy orb dropped by killed enemies / hacked turret kills (§4.1 / §4.4).
#[derive(Component, Debug, Clone)]
pub struct EnergyOrb {
    pub amount: f32,
    pub age: f32,
}

/// Spawns world interactive hackables declared by `TileMap.object_spawns`.
pub fn spawn_world_objects_from_map(mut commands: Commands, map: Res<TileMap>) {
    spawn_object_spawns(&mut commands, &map.object_spawns);
}

/// Spawns interactive facility objects from a slice of `WorldObjectSpawn` descriptors.
pub fn spawn_object_spawns(commands: &mut Commands, spawns: &[WorldObjectSpawn]) {
    for spawn in spawns {
        match spawn.kind {
            WorldObjectKind::Turret { facing } => {
                commands.spawn((
                    Turret {
                        facing: facing.normalize_or_zero(),
                        ..Default::default()
                    },
                    Hackable::new(HackTargetKind::Turret, tuning::HACK_COST_TURRET),
                    ColliderRadius(16.0),
                    Transform::from_translation(spawn.pos.extend(8.0)),
                    RoomEntity,
                    run_cleanup(),
                ));
            }
            WorldObjectKind::Camera { facing } => {
                commands.spawn((
                    SecurityCamera {
                        facing: facing.normalize_or_zero(),
                        ..Default::default()
                    },
                    Hackable::new(HackTargetKind::Camera, tuning::HACK_COST_CAMERA),
                    Transform::from_translation(spawn.pos.extend(11.0)),
                    RoomEntity,
                    run_cleanup(),
                ));
            }
            WorldObjectKind::Door {
                ref tiles,
                start_open,
            } => {
                commands.spawn((
                    DoorNode {
                        tiles: tiles.clone(),
                        is_open: start_open,
                        lock_timer: 0.0,
                        backdoor_persistent: false,
                    },
                    Hackable::new(HackTargetKind::Door, tuning::HACK_COST_DOOR),
                    Transform::from_translation(spawn.pos.extend(7.0)),
                    RoomEntity,
                    run_cleanup(),
                ));
            }
            WorldObjectKind::ElectricPanel { group_id } => {
                commands.spawn((
                    ElectricPanel {
                        group_id,
                        active_timer: 0.0,
                        tick_timer: 0.0,
                    },
                    Hackable::new(HackTargetKind::Environment, tuning::HACK_COST_ENVIRONMENT),
                    Transform::from_translation(spawn.pos.extend(3.0)),
                    RoomEntity,
                    run_cleanup(),
                ));
            }
            WorldObjectKind::CoolantTank => {
                commands.spawn((
                    ExplosiveTank { detonated: false },
                    Faction::Neutral,
                    Health::new(15.0, 0.0),
                    ColliderRadius(15.0),
                    Hackable::new(HackTargetKind::Environment, tuning::HACK_COST_ENVIRONMENT),
                    Transform::from_translation(spawn.pos.extend(8.0)),
                    RoomEntity,
                    run_cleanup(),
                ));
            }
            WorldObjectKind::BreachKey => {
                commands.spawn((
                    BreachKeyPickup,
                    Transform::from_translation(spawn.pos.extend(8.0)),
                    RoomEntity,
                    run_cleanup(),
                ));
            }
            WorldObjectKind::UpgradeCache => {
                commands.spawn((
                    UpgradeCache { claimed: false },
                    Transform::from_translation(spawn.pos.extend(7.0)),
                    RoomEntity,
                    run_cleanup(),
                ));
            }
            WorldObjectKind::ShopTerminal => {
                commands.spawn((
                    ShopTerminal { uses_left: 3 },
                    Transform::from_translation(spawn.pos.extend(7.0)),
                    RoomEntity,
                    run_cleanup(),
                ));
            }
            WorldObjectKind::RepairStation => {
                commands.spawn((
                    RepairStation { used: false },
                    Transform::from_translation(spawn.pos.extend(7.0)),
                    RoomEntity,
                    run_cleanup(),
                ));
            }
            WorldObjectKind::SectorGate => {
                commands.spawn((
                    SectorGateNode,
                    Transform::from_translation(spawn.pos.extend(7.0)),
                    RoomEntity,
                    run_cleanup(),
                ));
            }
            WorldObjectKind::ExtractionNode => {
                commands.spawn((
                    ExtractionNode,
                    Transform::from_translation(spawn.pos.extend(7.0)),
                    RoomEntity,
                    run_cleanup(),
                ));
            }
        }
    }
}

/// World object placement descriptors stored inside `TileMap`.
#[derive(Debug, Clone)]
pub struct WorldObjectSpawn {
    pub pos: Vec2,
    pub kind: WorldObjectKind,
}

/// Interactive facility object archetypes placed in rooms.
#[derive(Debug, Clone)]
pub enum WorldObjectKind {
    Turret {
        facing: Vec2,
    },
    Camera {
        facing: Vec2,
    },
    Door {
        tiles: Vec<(usize, usize)>,
        start_open: bool,
    },
    ElectricPanel {
        group_id: u8,
    },
    CoolantTank,
    BreachKey,
    UpgradeCache,
    ShopTerminal,
    RepairStation,
    SectorGate,
    ExtractionNode,
}

type TurretEnemyTuple<'a> = (&'a Transform, &'a Faction, &'a Health);
type TurretEnemyFilter = (With<Enemy>, Without<Turret>);

/// Steps turrets: handles override/overclock expiry, target acquisition, and projectile firing.
pub fn step_turrets(
    time: Res<Time>,
    map: Res<TileMap>,
    player_q: Query<&Transform, (With<Player>, Without<Turret>)>,
    enemies_q: Query<TurretEnemyTuple, TurretEnemyFilter>,
    mut turrets: Query<(&mut Turret, &mut Hackable, &Transform)>,
    mut proj_writer: MessageWriter<SpawnProjectileRequest>,
) {
    let dt = time.delta_secs();
    let player_pos = player_q.single().ok().map(|t| t.translation.truncate());

    for (mut turret, mut hackable, tf) in &mut turrets {
        let pos = tf.translation.truncate();

        if turret.burnout_timer > 0.0 {
            turret.burnout_timer = (turret.burnout_timer - dt).max(0.0);
            if turret.burnout_timer <= 0.0 {
                hackable.active_hack = false;
            }
            continue;
        }

        if let Some(mode) = turret.mode {
            turret.mode_timer = (turret.mode_timer - dt).max(0.0);
            if turret.mode_timer <= 0.0 {
                match mode {
                    TurretHackMode::Override => {
                        turret.mode = None;
                        turret.faction = Faction::Enemy;
                        hackable.active_hack = false;
                    }
                    TurretHackMode::Overclock => {
                        turret.mode = None;
                        turret.burnout_timer = tuning::HACK_DUR_TURRET_BURNOUT;
                    }
                }
            }
        }

        turret.fire_cooldown = (turret.fire_cooldown - dt).max(0.0);

        // Pick closest valid hostile target with line of sight.
        let mut best_target: Option<(Vec2, f32)> = None;
        if turret.faction == Faction::Player {
            for (e_tf, &e_fac, e_hp) in &enemies_q {
                if e_hp.is_dead() || e_fac == Faction::Player {
                    continue;
                }
                let e_pos = e_tf.translation.truncate();
                let d = pos.distance(e_pos);
                if d <= turret.range
                    && map.has_line_of_sight(pos, e_pos)
                    && best_target.is_none_or(|(_, bd)| d < bd)
                {
                    best_target = Some((e_pos, d));
                }
            }
        } else {
            if let Some(p_pos) = player_pos {
                let d = pos.distance(p_pos);
                if d <= turret.range && map.has_line_of_sight(pos, p_pos) {
                    best_target = Some((p_pos, d));
                }
            }
            for (e_tf, &e_fac, e_hp) in &enemies_q {
                if e_hp.is_dead() || e_fac != Faction::Player {
                    continue;
                }
                let e_pos = e_tf.translation.truncate();
                let d = pos.distance(e_pos);
                if d <= turret.range
                    && map.has_line_of_sight(pos, e_pos)
                    && best_target.is_none_or(|(_, bd)| d < bd)
                {
                    best_target = Some((e_pos, d));
                }
            }
        }

        if let Some((target_pos, _)) = best_target {
            let dir = (target_pos - pos).normalize_or_zero();
            if dir.length_squared() > 0.0 {
                turret.facing = dir;
            }
            if turret.fire_cooldown <= 0.0 {
                let rate_mult = match turret.mode {
                    Some(TurretHackMode::Override) => 1.5,
                    Some(TurretHackMode::Overclock) => 2.0,
                    None => 1.0,
                };
                turret.fire_cooldown = 0.65 / rate_mult;
                proj_writer.write(SpawnProjectileRequest {
                    owner_faction: turret.faction,
                    pos: pos + turret.facing * 20.0,
                    vel: turret.facing * 720.0,
                    radius: 5.0,
                    damage: if turret.faction == Faction::Player {
                        16.0
                    } else {
                        10.0
                    },
                    knockback: 40.0,
                    pierce: 0,
                    lifetime: 1.2,
                    is_crit: false,
                    is_charged: false,
                });
            }
        }
    }
}

/// Updates security cameras: reveal timers, decoy lures, and active relay status.
pub fn step_security_cameras(
    time: Res<Time>,
    mut commands: Commands,
    map: Res<TileMap>,
    mut cameras: Query<(&mut SecurityCamera, &mut Hackable, &Transform)>,
    enemies: Query<(Entity, &Transform), With<Enemy>>,
    mut noise_writer: MessageWriter<crate::enemies::NoiseEvent>,
) {
    let dt = time.delta_secs();
    for (mut cam, mut hackable, tf) in &mut cameras {
        let pos = tf.translation.truncate();
        if let Some(mode) = cam.mode {
            cam.mode_timer = (cam.mode_timer - dt).max(0.0);
            match mode {
                CameraHackMode::Reveal => {
                    for (e_ent, e_tf) in &enemies {
                        let e_pos = e_tf.translation.truncate();
                        if pos.distance(e_pos) <= cam.range * 1.4 {
                            commands.entity(e_ent).insert(Revealed { remaining: 1.5 });
                        }
                    }
                }
                CameraHackMode::Decoy => {
                    cam.decoy_pulse_timer -= dt;
                    if cam.decoy_pulse_timer <= 0.0 {
                        cam.decoy_pulse_timer = 0.75;
                        noise_writer.write(crate::enemies::NoiseEvent {
                            origin: pos,
                            radius: 420.0,
                        });
                    }
                }
            }
            if cam.mode_timer <= 0.0 {
                cam.mode = None;
                hackable.active_hack = false;
            }
        } else {
            // Unhacked cameras sweep gently and still require hacking to become relays.
            let _ = map;
        }
    }
}

/// Updates door lock timers and syncs `TileMap` walkability + `nav_version` on state change.
pub fn step_doors(
    time: Res<Time>,
    mut map: ResMut<TileMap>,
    mut doors: Query<(&mut DoorNode, &mut Hackable)>,
) {
    let dt = time.delta_secs();
    for (mut door, mut hackable) in &mut doors {
        if !door.is_open && door.lock_timer > 0.0 {
            door.lock_timer = (door.lock_timer - dt).max(0.0);
            if door.lock_timer <= 0.0 {
                door.is_open = true;
                hackable.active_hack = false;
                for &(c, r) in &door.tiles {
                    map.set(c, r, TileKind::DoorOpen);
                }
                map.nav_version += 1;
            }
        }
    }
}

/// Steps energized electric floor panels and deals arc damage to hostiles standing on them.
pub fn step_electric_panels(
    time: Res<Time>,
    mut commands: Commands,
    mods: Option<Res<RunModifiers>>,
    mut panels: Query<(&mut ElectricPanel, &mut Hackable, &Transform)>,
    enemies: Query<(Entity, &Transform, &Health), With<Enemy>>,
    mut damage_writer: MessageWriter<DamageEvent>,
) {
    let dt = time.delta_secs();
    let dmg_mult = mods.as_ref().map_or(1.0, |m| m.panel_damage_mult);
    let stagger_hits = mods.as_ref().is_some_and(|m| m.panel_stagger);
    for (mut panel, mut hackable, tf) in &mut panels {
        if panel.active_timer <= 0.0 {
            continue;
        }
        panel.active_timer = (panel.active_timer - dt).max(0.0);
        if panel.active_timer <= 0.0 {
            hackable.active_hack = false;
            continue;
        }
        panel.tick_timer -= dt;
        if panel.tick_timer <= 0.0 {
            panel.tick_timer = 0.35;
            let p_pos = tf.translation.truncate();
            for (e_ent, e_tf, e_hp) in &enemies {
                if e_hp.is_dead() {
                    continue;
                }
                if e_tf.translation.truncate().distance(p_pos) <= tuning::TILE_SIZE * 0.72 {
                    damage_writer.write(DamageEvent {
                        target: e_ent,
                        amount: 24.0 * dmg_mult,
                        source_pos: p_pos,
                        knockback: 45.0,
                        is_crit: true,
                        pierce_shield: false,
                        attacker_faction: Faction::Player,
                        cause_label: "Electric Floor Arc",
                    });
                    if stagger_hits {
                        commands.entity(e_ent).insert(Staggered { remaining: 1.2 });
                    }
                }
            }
        }
    }
}

/// Spawns energy orbs when enemies die (and extra energy when an overridden turret is active).
pub fn spawn_energy_orbs_on_deaths(
    mut commands: Commands,
    mut deaths: MessageReader<DeathEvent>,
    mut rng: ResMut<CombatRng>,
    turrets: Query<&Turret>,
    mut chains: ResMut<crate::hacking::ChainTracker>,
) {
    let has_overridden_turret = turrets
        .iter()
        .any(|t| t.mode == Some(TurretHackMode::Override) && t.mode_timer > 0.0);

    for ev in deaths.read() {
        if ev.faction != Faction::Enemy {
            continue;
        }
        let mut amount = rng
            .0
            .random_range(tuning::ENERGY_ORB_MIN..=tuning::ENERGY_ORB_MAX);
        if has_overridden_turret {
            amount += 3.0;
            chains.trigger(crate::hacking::ChainKind::TurretEnergyLoop, ev.pos);
        }
        commands.spawn((
            EnergyOrb { amount, age: 0.0 },
            Transform::from_translation(ev.pos.extend(6.0)),
            RoomEntity,
            run_cleanup(),
        ));
    }
}

/// Magnetizes and collects nearby `EnergyOrb`s into `EnergyPool`.
pub fn collect_energy_orbs(
    time: Res<Time>,
    mut commands: Commands,
    mods: Option<Res<RunModifiers>>,
    mut energy: ResMut<EnergyPool>,
    player_q: Query<&Transform, With<Player>>,
    mut orbs: Query<(Entity, &mut Transform, &mut EnergyOrb), Without<Player>>,
) {
    let dt = time.delta_secs();
    let Ok(p_tf) = player_q.single() else {
        return;
    };
    let p_pos = p_tf.translation.truncate();
    let pickup_mult = mods
        .as_ref()
        .map_or(1.0, |m| if m.room_clear_heal > 0.0 { 1.15 } else { 1.0 });

    for (ent, mut o_tf, mut orb) in &mut orbs {
        orb.age += dt;
        let o_pos = o_tf.translation.truncate();
        let dist = p_pos.distance(o_pos);
        if dist <= 34.0 {
            energy.current = (energy.current + orb.amount * pickup_mult).min(energy.max);
            commands.entity(ent).despawn();
        } else if dist <= 130.0 {
            let dir = (p_pos - o_pos).normalize_or_zero();
            o_tf.translation.x += dir.x * 260.0 * dt;
            o_tf.translation.y += dir.y * 260.0 * dt;
        }
    }
}

/// Detonates any remaining `ExplosiveTank` killed by weapon fire.
pub fn detonate_shot_tanks(
    mut deaths: MessageReader<DeathEvent>,
    enemies_ro: Query<(Entity, &Transform, &Health), With<Enemy>>,
    mut damage_writer: MessageWriter<DamageEvent>,
) {
    for ev in deaths.read() {
        if ev.faction != Faction::Neutral {
            continue;
        }
        for (e_ent, e_tf, e_hp) in &enemies_ro {
            if !e_hp.is_dead() && e_tf.translation.truncate().distance(ev.pos) <= 130.0 {
                damage_writer.write(DamageEvent {
                    target: e_ent,
                    amount: 65.0,
                    source_pos: ev.pos,
                    knockback: 220.0,
                    is_crit: true,
                    pierce_shield: false,
                    attacker_faction: Faction::Player,
                    cause_label: "Coolant Tank Rupture",
                });
            }
        }
    }
}

/// Registers world object step systems.
pub fn register_world_object_systems(app: &mut App) {
    app.add_systems(
        FixedUpdate,
        (
            step_turrets,
            step_security_cameras,
            step_doors,
            step_electric_panels,
            collect_energy_orbs,
            spawn_energy_orbs_on_deaths,
            detonate_shot_tanks,
        )
            .in_set(SimSet::Hacking),
    );
}
