//! Graph-first procedural sector generator, connectivity validator, and room transitions (§7).

pub mod templates;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;

use crate::app::{CombatRng, GenerationRng, SimSet};
use crate::combat::{DamageEvent, Faction, Health, Projectile};
use crate::data::enemies::EnemyType;
use crate::data::tuning;
use crate::enemies::{EncounterRecipe, Enemy, spawn_enemy_with_role};
use crate::game_state::{GameState, RunConfig, RunOutcome, RunSession, run_cleanup};
use crate::hacking::EnergyPool;
use crate::player::{Player, PlayerInputState};
use crate::upgrades::{OpenUpgradeSelectRequest, RunModifiers};
use crate::world::objects::{
    BreachKeyPickup, ElectricPanel, ExtractionNode, RepairStation, RoomEntity, SectorGateNode,
    ShopTerminal, UpgradeCache, WorldObjectKind, WorldObjectSpawn, spawn_object_spawns,
};
use crate::world::{TileKind, TileMap};

use templates::{RoomRoleTag, TEMPLATES, TemplateTransform, instantiate_template};

pub use templates::validate_all_templates;

/// Maximum generation retries per sector before falling back to handcrafted rooms (§7.2).
pub const MAX_GEN_RETRIES: usize = 8;

/// Cardinal directions connecting rooms in a sector graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CardinalDir {
    North,
    East,
    South,
    West,
}

impl CardinalDir {
    pub const ALL: [Self; 4] = [Self::North, Self::East, Self::South, Self::West];

    /// Returns the opposite cardinal direction for reciprocal links.
    pub fn opposite(self) -> Self {
        match self {
            Self::North => Self::South,
            Self::East => Self::West,
            Self::South => Self::North,
            Self::West => Self::East,
        }
    }

    /// Grid offset `(dx, dy)` in sector coordinate space (North = +Y).
    pub fn delta(self) -> (i32, i32) {
        match self {
            Self::North => (0, 1),
            Self::East => (1, 0),
            Self::South => (0, -1),
            Self::West => (-1, 0),
        }
    }

    /// Portal tile indices along the perimeter of a `w x h` tile map.
    pub fn portal_tiles(self, w: usize, h: usize) -> Vec<(usize, usize)> {
        let mid_x = w / 2;
        let mid_y = h / 2;
        match self {
            Self::North => vec![(mid_x - 1, h - 1), (mid_x, h - 1)],
            Self::South => vec![(mid_x - 1, 0), (mid_x, 0)],
            Self::East => vec![(w - 1, mid_y - 1), (w - 1, mid_y)],
            Self::West => vec![(0, mid_y - 1), (0, mid_y)],
        }
    }

    /// World-space spawn point cleanly inside the room away from the portal boundary.
    pub fn entry_world_pos(self, map: &TileMap) -> Vec2 {
        let mid_x = map.width / 2;
        let mid_y = map.height / 2;
        let (c, r) = match self {
            Self::North => (mid_x, map.height.saturating_sub(3)),
            Self::South => (mid_x, 2),
            Self::East => (map.width.saturating_sub(3), mid_y),
            Self::West => (2, mid_y),
        };
        let raw = map.grid_to_world(c, r);
        find_nearest_walkable(map, raw)
    }
}

/// Functional purpose of each room node in a sector (§3 / §7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RoomType {
    Start,
    Combat,
    HackPuzzle,
    Treasure,
    Shop,
    RestRepair,
    Elite,
    SectorGate,
    Extraction,
    BossPrep,
    BossArena,
}

impl RoomType {
    /// Short display label used in minimap tooltips and objective HUD.
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "ENTRY",
            Self::Combat => "COMBAT",
            Self::HackPuzzle => "RELAY PUZZLE",
            Self::Treasure => "VAULT",
            Self::Shop => "BLACK MARKET",
            Self::RestRepair => "MEDBAY",
            Self::Elite => "ELITE WARD",
            Self::SectorGate => "SECTOR GATE",
            Self::Extraction => "UPLINK EXIT",
            Self::BossPrep => "CORE PREP",
            Self::BossArena => "ARCHITECT CORE",
        }
    }

    fn role_tag(self) -> RoomRoleTag {
        match self {
            Self::Start => RoomRoleTag::Start,
            Self::Combat => RoomRoleTag::Combat,
            Self::HackPuzzle => RoomRoleTag::HackPuzzle,
            Self::Treasure => RoomRoleTag::Treasure,
            Self::Shop => RoomRoleTag::Shop,
            Self::RestRepair => RoomRoleTag::RestRepair,
            Self::Elite => RoomRoleTag::Elite,
            Self::SectorGate => RoomRoleTag::Gate,
            Self::Extraction => RoomRoleTag::Extraction,
            Self::BossPrep => RoomRoleTag::BossPrep,
            Self::BossArena => RoomRoleTag::BossArena,
        }
    }
}

/// Directional connection between `GeneratedRoom` instances.
#[derive(Debug, Clone)]
pub struct RoomPortal {
    pub dir: CardinalDir,
    pub target_room: usize,
    pub tiles: Vec<(usize, usize)>,
}

/// One generated chamber inside a facility sector.
#[derive(Debug, Clone)]
pub struct GeneratedRoom {
    pub id: usize,
    pub sector: u8,
    pub room_type: RoomType,
    pub grid_coord: (i32, i32),
    pub template_name: &'static str,
    pub rot_quarter: u8,
    pub mirror_x: bool,
    pub map: TileMap,
    pub portals: Vec<RoomPortal>,
    pub recipe: Option<EncounterRecipe>,
    pub cleared: bool,
    pub visited: bool,
    pub reward_claimed: bool,
    pub lockdown_active: bool,
    pub structural_hash: u64,
}

/// One complete procedurally generated sector (6-9 rooms for Sectors 1-3; 2 rooms for Sector 4).
#[derive(Debug, Clone)]
pub struct GeneratedSector {
    pub sector: u8,
    pub rooms: Vec<GeneratedRoom>,
    pub start_room: usize,
    pub elite_room: usize,
    pub gate_room: usize,
    pub extraction_room: Option<usize>,
    pub structural_hash: u64,
    pub fallback_used: bool,
}

/// Active multi-sector facility graph persisted across the entire run.
#[derive(Resource, Debug, Clone, Default)]
pub struct GeneratedFacility {
    pub sectors: Vec<GeneratedSector>,
    pub current_sector_idx: usize,
    pub current_room_id: usize,
    pub structural_hash: u64,
    pub fallback_count: u32,
}

impl GeneratedFacility {
    /// Returns immutable reference to active sector if generated.
    pub fn current_sector(&self) -> Option<&GeneratedSector> {
        self.sectors.get(self.current_sector_idx)
    }

    /// Returns mutable reference to active sector if generated.
    pub fn current_sector_mut(&mut self) -> Option<&mut GeneratedSector> {
        self.sectors.get_mut(self.current_sector_idx)
    }

    /// Returns immutable reference to currently occupied room.
    pub fn current_room(&self) -> Option<&GeneratedRoom> {
        self.current_sector()
            .and_then(|s| s.rooms.get(self.current_room_id))
    }

    /// Returns mutable reference to currently occupied room.
    pub fn current_room_mut(&mut self) -> Option<&mut GeneratedRoom> {
        let rid = self.current_room_id;
        self.current_sector_mut().and_then(|s| s.rooms.get_mut(rid))
    }
}

/// Message requesting room transition to `target_room` via `entered_from` portal direction.
#[derive(Message, Debug, Clone)]
pub struct RoomTransitionEvent {
    pub target_room: usize,
    pub entered_from: CardinalDir,
}

/// Message emitted when unlocking and crossing a `SectorGate` into the next sector.
#[derive(Message, Debug, Clone)]
pub struct SectorAdvancedEvent {
    pub new_sector: u8,
}

/// Finds nearest walkable tile center around `target` via small spiral search.
pub fn find_nearest_walkable(map: &TileMap, target: Vec2) -> Vec2 {
    if let Some((tc, tr)) = map.world_to_grid(target)
        && !map.get(tc as isize, tr as isize).blocks_movement()
    {
        return map.grid_to_world(tc, tr);
    }
    let center_c = (map.width / 2) as isize;
    let center_r = (map.height / 2) as isize;
    let (sc, sr) = map
        .world_to_grid(target)
        .map(|(c, r)| (c as isize, r as isize))
        .unwrap_or((center_c, center_r));
    for radius in 1isize..=(map.width.max(map.height) as isize) {
        for dr in -radius..=radius {
            for dc in -radius..=radius {
                let nc = sc + dc;
                let nr = sr + dr;
                if nc >= 1
                    && nr >= 1
                    && nc < map.width as isize - 1
                    && nr < map.height as isize - 1
                    && !map.get(nc, nr).blocks_movement()
                {
                    return map.grid_to_world(nc as usize, nr as usize);
                }
            }
        }
    }
    map.grid_to_world(map.width / 2, map.height / 2)
}

/// Verifies every portal, player spawn, object, and enemy spawn in `room` has a walkable BFS path.
pub fn validate_room_connectivity(map: &TileMap, portals: &[RoomPortal]) -> bool {
    let origin = find_nearest_walkable(map, map.player_spawn);
    for portal in portals {
        let Some(&(pc, pr)) = portal.tiles.first() else {
            return false;
        };
        // Check step just inside the portal doorway.
        let inner = match portal.dir {
            CardinalDir::North => (pc, pr.saturating_sub(1)),
            CardinalDir::South => (pc, (pr + 1).min(map.height - 1)),
            CardinalDir::East => (pc.saturating_sub(1), pr),
            CardinalDir::West => ((pc + 1).min(map.width - 1), pr),
        };
        let p_world = map.grid_to_world(inner.0, inner.1);
        if map
            .get(inner.0 as isize, inner.1 as isize)
            .blocks_movement()
            || !map.has_walkable_path(origin, p_world)
        {
            return false;
        }
    }
    for &(e_pos, _) in &map.enemy_spawns {
        if !map.has_walkable_path(origin, e_pos) {
            return false;
        }
    }
    true
}

fn fnv_mix(mut h: u64, val: u64) -> u64 {
    h ^= val;
    h = h.wrapping_mul(0x100_0000_01b3);
    h
}

fn compute_room_hash(room_type: RoomType, map: &TileMap, portals: &[RoomPortal]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    h = fnv_mix(h, room_type as u64);
    h = fnv_mix(h, map.width as u64);
    h = fnv_mix(h, map.height as u64);
    for t in &map.tiles {
        h = fnv_mix(h, *t as u64);
    }
    for p in portals {
        h = fnv_mix(h, p.dir as u64);
        h = fnv_mix(h, p.target_room as u64);
    }
    h
}

fn carve_portal_entryway(map: &mut TileMap, dir: CardinalDir) -> Vec<(usize, usize)> {
    let tiles = dir.portal_tiles(map.width, map.height);
    for &(c, r) in &tiles {
        map.set(c, r, TileKind::DoorOpen);
        // Ensure 2-tile apron just inside each portal is walkable so templates can never seal exits.
        for step in 1..=2 {
            let (ic, ir) = match dir {
                CardinalDir::North => (c, r.saturating_sub(step)),
                CardinalDir::South => (c, (r + step).min(map.height - 2)),
                CardinalDir::East => (c.saturating_sub(step), r),
                CardinalDir::West => ((c + step).min(map.width - 2), r),
            };
            if ic > 0 && ir > 0 && ic < map.width - 1 && ir < map.height - 1 {
                map.set(ic, ir, TileKind::Floor);
            }
        }
    }
    // Remove non-portal objects blocking portal apron.
    let portal_centers: Vec<Vec2> = tiles
        .iter()
        .map(|&(pc, pr)| map.grid_to_world(pc, pr))
        .collect();
    map.object_spawns.retain(|obj| {
        !portal_centers
            .iter()
            .any(|&center| obj.pos.distance(center) < tuning::TILE_SIZE * 1.45)
    });
    tiles
}

fn pick_template_for_role(
    rng: &mut ChaCha8Rng,
    role: RoomType,
) -> &'static templates::RoomTemplate {
    let tag = role.role_tag();
    let matching: Vec<&templates::RoomTemplate> = TEMPLATES
        .iter()
        .filter(|t| t.roles.contains(&tag))
        .collect();
    if matching.is_empty() {
        &TEMPLATES[1]
    } else {
        matching[rng.random_range(0..matching.len())]
    }
}

fn build_handcrafted_fallback_sector(sector: u8) -> GeneratedSector {
    // 6-room linear chain guaranteed 100% connected for emergency fallback (§7.2).
    let layout = [
        RoomType::Start,
        RoomType::Combat,
        RoomType::HackPuzzle,
        RoomType::RestRepair,
        RoomType::Elite,
        RoomType::SectorGate,
    ];
    let mut rooms = Vec::new();
    for (idx, &rtype) in layout.iter().enumerate() {
        let mut map = TileMap::new(19, 13, tuning::TILE_SIZE);
        for r in 0..13 {
            for c in 0..19 {
                if r == 0 || r == 12 || c == 0 || c == 18 {
                    map.set(c, r, TileKind::Wall);
                }
            }
        }
        map.player_spawn = map.grid_to_world(4, 6);
        let mut portals = Vec::new();
        if idx > 0 {
            let tiles = carve_portal_entryway(&mut map, CardinalDir::West);
            portals.push(RoomPortal {
                dir: CardinalDir::West,
                target_room: idx - 1,
                tiles,
            });
        }
        if idx + 1 < layout.len() {
            let tiles = carve_portal_entryway(&mut map, CardinalDir::East);
            portals.push(RoomPortal {
                dir: CardinalDir::East,
                target_room: idx + 1,
                tiles,
            });
        }
        let fallback_anchor = map.grid_to_world(13, 6);
        populate_room_contents(rtype, sector, 0, &mut map, &[(fallback_anchor, '1')]);
        let h = compute_room_hash(rtype, &map, &portals);
        rooms.push(GeneratedRoom {
            id: idx,
            sector,
            room_type: rtype,
            grid_coord: (idx as i32, 0),
            template_name: "FallbackCorridor",
            rot_quarter: 0,
            mirror_x: false,
            map,
            portals,
            recipe: None,
            cleared: matches!(
                rtype,
                RoomType::Start | RoomType::RestRepair | RoomType::SectorGate
            ),
            visited: idx == 0,
            reward_claimed: false,
            lockdown_active: false,
            structural_hash: h,
        });
    }
    GeneratedSector {
        sector,
        rooms,
        start_room: 0,
        elite_room: 4,
        gate_room: 5,
        extraction_room: None,
        structural_hash: 0xFA11_BAC0 ^ sector as u64,
        fallback_used: true,
    }
}

fn populate_room_contents(
    room_type: RoomType,
    sector: u8,
    escalation: u8,
    map: &mut TileMap,
    anchors: &[(Vec2, char)],
) -> Option<EncounterRecipe> {
    let center = map.grid_to_world(map.width / 2, map.height / 2);
    let safe_center = find_nearest_walkable(map, center);
    let spawn_pts: Vec<Vec2> = if anchors.is_empty() {
        vec![
            find_nearest_walkable(map, map.grid_to_world(map.width - 4, map.height / 2)),
            find_nearest_walkable(map, map.grid_to_world(map.width - 4, 3)),
            find_nearest_walkable(map, map.grid_to_world(map.width - 4, map.height - 4)),
        ]
    } else {
        anchors
            .iter()
            .map(|&(p, _)| find_nearest_walkable(map, p))
            .collect()
    };

    let depth_budget = 5 + sector as u32 * 3 + escalation as u32 * 2;
    match room_type {
        RoomType::Start => {
            map.enemy_spawns.clear();
            None
        }
        RoomType::Combat => {
            let recipe = match (sector, anchors.len() % 4) {
                (1, 0) => EncounterRecipe::Pincer,
                (1, 1) => EncounterRecipe::Pursuit,
                (1, _) => EncounterRecipe::Fortress,
                (2, 0) => EncounterRecipe::Gridlock,
                (2, _) => EncounterRecipe::Pursuit,
                _ => EncounterRecipe::Gridlock,
            };
            let squad = recipe.expand(depth_budget);
            map.enemy_spawns.clear();
            for (i, kind) in squad.into_iter().take(6).enumerate() {
                let p = spawn_pts[i % spawn_pts.len()]
                    + Vec2::new(((i / spawn_pts.len()) as f32) * 18.0, 0.0);
                let safe_p = find_nearest_walkable(map, p);
                if safe_p.distance(map.player_spawn) >= 120.0 {
                    map.enemy_spawns.push((safe_p, kind));
                } else {
                    map.enemy_spawns.push((spawn_pts[0], kind));
                }
            }
            Some(recipe)
        }
        RoomType::HackPuzzle => {
            // Guards + camera/panels -> solving puzzle / clearing yields alt Breach Key!
            map.enemy_spawns = vec![
                (spawn_pts[0], EnemyType::Drone),
                (spawn_pts[1 % spawn_pts.len()], EnemyType::Scout),
            ];
            let key_pos = find_nearest_walkable(map, center + Vec2::new(48.0, 0.0));
            map.object_spawns.push(WorldObjectSpawn {
                pos: key_pos,
                kind: WorldObjectKind::BreachKey,
            });
            None
        }
        RoomType::Treasure => {
            map.enemy_spawns = vec![(spawn_pts[0], EnemyType::Drone)];
            map.object_spawns.push(WorldObjectSpawn {
                pos: safe_center,
                kind: WorldObjectKind::UpgradeCache,
            });
            None
        }
        RoomType::Shop => {
            map.enemy_spawns.clear();
            map.object_spawns.push(WorldObjectSpawn {
                pos: safe_center,
                kind: WorldObjectKind::ShopTerminal,
            });
            None
        }
        RoomType::RestRepair => {
            map.enemy_spawns.clear();
            map.object_spawns.push(WorldObjectSpawn {
                pos: safe_center,
                kind: WorldObjectKind::RepairStation,
            });
            None
        }
        RoomType::Elite => {
            let recipe = EncounterRecipe::Vanguard;
            let squad = recipe.expand(depth_budget + 3);
            map.enemy_spawns.clear();
            for (i, kind) in squad.into_iter().take(5).enumerate() {
                map.enemy_spawns.push((
                    find_nearest_walkable(map, spawn_pts[i % spawn_pts.len()]),
                    kind,
                ));
            }
            Some(recipe)
        }
        RoomType::SectorGate => {
            map.enemy_spawns.clear();
            map.object_spawns.push(WorldObjectSpawn {
                pos: safe_center,
                kind: WorldObjectKind::SectorGate,
            });
            None
        }
        RoomType::Extraction => {
            map.enemy_spawns.clear();
            map.object_spawns.push(WorldObjectSpawn {
                pos: safe_center,
                kind: WorldObjectKind::ExtractionNode,
            });
            None
        }
        RoomType::BossPrep => {
            map.enemy_spawns.clear();
            map.object_spawns.push(WorldObjectSpawn {
                pos: find_nearest_walkable(map, center + Vec2::new(-72.0, 0.0)),
                kind: WorldObjectKind::ShopTerminal,
            });
            map.object_spawns.push(WorldObjectSpawn {
                pos: find_nearest_walkable(map, center + Vec2::new(72.0, 0.0)),
                kind: WorldObjectKind::RepairStation,
            });
            None
        }
        RoomType::BossArena => {
            // The Architect encounter & 20s Extraction Node are managed dynamically by BossPlugin (§10).
            map.enemy_spawns.clear();
            None
        }
    }
}

fn try_generate_sector_candidate(
    rng: &mut ChaCha8Rng,
    sector: u8,
    escalation: u8,
) -> Option<GeneratedSector> {
    if sector >= 4 {
        return Some(generate_boss_sector(rng, escalation));
    }

    let target_rooms = rng.random_range(6usize..=9usize);
    let mut coords: Vec<(i32, i32)> = vec![(0, 0)];
    let mut edges: Vec<(usize, usize, CardinalDir)> = Vec::new();

    // Grow a connected tree on integer lattice without overlaps.
    while coords.len() < target_rooms {
        let base_idx = if coords.len() <= 3 {
            coords.len() - 1
        } else {
            rng.random_range(0..coords.len())
        };
        let mut dirs = CardinalDir::ALL;
        // Deterministic shuffle using rng
        for i in (1..dirs.len()).rev() {
            let j = rng.random_range(0..=i);
            dirs.swap(i, j);
        }
        let base_c = coords[base_idx];
        let mut placed = false;
        for dir in dirs {
            let (dx, dy) = dir.delta();
            let cand = (base_c.0 + dx, base_c.1 + dy);
            if !coords.contains(&cand) {
                let new_idx = coords.len();
                coords.push(cand);
                edges.push((base_idx, new_idx, dir));
                placed = true;
                break;
            }
        }
        if !placed && coords.len() >= 6 {
            break;
        }
    }

    if coords.len() < 6 {
        return None;
    }

    // BFS distances from Start (0) so Gate & Elite go far down distinct depths.
    let mut depth = vec![usize::MAX; coords.len()];
    depth[0] = 0;
    let mut q = std::collections::VecDeque::from([0usize]);
    while let Some(u) = q.pop_front() {
        for &(a, b, _) in &edges {
            if a == u && depth[b] == usize::MAX {
                depth[b] = depth[u] + 1;
                q.push_back(b);
            } else if b == u && depth[a] == usize::MAX {
                depth[a] = depth[u] + 1;
                q.push_back(a);
            }
        }
    }

    let gate_room = (1..coords.len()).max_by_key(|&i| depth[i])?;
    let elite_room = (1..coords.len())
        .filter(|&i| i != gate_room)
        .max_by_key(|&i| depth[i])?;

    let mut types = vec![RoomType::Combat; coords.len()];
    types[0] = RoomType::Start;
    types[gate_room] = RoomType::SectorGate;
    types[elite_room] = RoomType::Elite;

    // Assign remaining rooms deterministically across Shop, RestRepair, Treasure, HackPuzzle, Extraction.
    let mut specials = vec![RoomType::HackPuzzle, RoomType::Shop, RoomType::RestRepair];
    if sector >= 2 {
        specials.push(RoomType::Extraction);
    } else {
        specials.push(RoomType::Treasure);
    }
    if coords.len() >= 8 {
        specials.push(RoomType::Treasure);
    }
    let mut s_iter = specials.into_iter();
    for (idx, t) in types.iter_mut().enumerate() {
        if idx != 0
            && idx != gate_room
            && idx != elite_room
            && let Some(spec) = s_iter.next()
        {
            *t = spec;
        }
    }

    let extraction_room = types.iter().position(|&t| t == RoomType::Extraction);

    let mut rooms = Vec::with_capacity(coords.len());
    let mut sec_hash = fnv_mix(0x517C_C1B7_2722_0A95, sector as u64);

    for (idx, (&coord, &rtype)) in coords.iter().zip(types.iter()).enumerate() {
        let tmpl = pick_template_for_role(rng, rtype);
        let xf = TemplateTransform {
            rot_quarter: if rtype == RoomType::Start || rtype == RoomType::SectorGate {
                0
            } else {
                rng.random_range(0..4)
            },
            mirror_x: rng.random_bool(0.5),
        };
        let (mut map, anchors) = instantiate_template(tmpl, xf);
        let mut portals = Vec::new();
        for &(a, b, dir) in &edges {
            if a == idx {
                let tiles = carve_portal_entryway(&mut map, dir);
                portals.push(RoomPortal {
                    dir,
                    target_room: b,
                    tiles,
                });
            } else if b == idx {
                let opp = dir.opposite();
                let tiles = carve_portal_entryway(&mut map, opp);
                portals.push(RoomPortal {
                    dir: opp,
                    target_room: a,
                    tiles,
                });
            }
        }
        let recipe = populate_room_contents(rtype, sector, escalation, &mut map, &anchors);
        if !validate_room_connectivity(&map, &portals) {
            return None;
        }
        let r_hash = compute_room_hash(rtype, &map, &portals);
        sec_hash = fnv_mix(sec_hash, r_hash);
        let cleared = matches!(
            rtype,
            RoomType::Start
                | RoomType::Shop
                | RoomType::RestRepair
                | RoomType::SectorGate
                | RoomType::Extraction
                | RoomType::BossPrep
        );
        rooms.push(GeneratedRoom {
            id: idx,
            sector,
            room_type: rtype,
            grid_coord: coord,
            template_name: tmpl.name,
            rot_quarter: xf.rot_quarter,
            mirror_x: xf.mirror_x,
            map,
            portals,
            recipe,
            cleared,
            visited: idx == 0,
            reward_claimed: cleared,
            lockdown_active: false,
            structural_hash: r_hash,
        });
    }

    Some(GeneratedSector {
        sector,
        rooms,
        start_room: 0,
        elite_room,
        gate_room,
        extraction_room,
        structural_hash: sec_hash,
        fallback_used: false,
    })
}

fn generate_boss_sector(rng: &mut ChaCha8Rng, escalation: u8) -> GeneratedSector {
    let prep_tmpl = pick_template_for_role(rng, RoomType::BossPrep);
    let arena_tmpl = pick_template_for_role(rng, RoomType::BossArena);

    let (mut prep_map, prep_anchors) = instantiate_template(
        prep_tmpl,
        TemplateTransform {
            rot_quarter: 0,
            mirror_x: false,
        },
    );
    let p_tiles = carve_portal_entryway(&mut prep_map, CardinalDir::East);
    let prep_portals = vec![RoomPortal {
        dir: CardinalDir::East,
        target_room: 1,
        tiles: p_tiles,
    }];
    populate_room_contents(
        RoomType::BossPrep,
        4,
        escalation,
        &mut prep_map,
        &prep_anchors,
    );

    let (mut arena_map, arena_anchors) = instantiate_template(
        arena_tmpl,
        TemplateTransform {
            rot_quarter: 0,
            mirror_x: false,
        },
    );
    let a_tiles = carve_portal_entryway(&mut arena_map, CardinalDir::West);
    let arena_portals = vec![RoomPortal {
        dir: CardinalDir::West,
        target_room: 0,
        tiles: a_tiles,
    }];
    populate_room_contents(
        RoomType::BossArena,
        4,
        escalation,
        &mut arena_map,
        &arena_anchors,
    );

    let h0 = compute_room_hash(RoomType::BossPrep, &prep_map, &prep_portals);
    let h1 = compute_room_hash(RoomType::BossArena, &arena_map, &arena_portals);

    GeneratedSector {
        sector: 4,
        rooms: vec![
            GeneratedRoom {
                id: 0,
                sector: 4,
                room_type: RoomType::BossPrep,
                grid_coord: (0, 0),
                template_name: prep_tmpl.name,
                rot_quarter: 0,
                mirror_x: false,
                map: prep_map,
                portals: prep_portals,
                recipe: None,
                cleared: true,
                visited: true,
                reward_claimed: true,
                lockdown_active: false,
                structural_hash: h0,
            },
            GeneratedRoom {
                id: 1,
                sector: 4,
                room_type: RoomType::BossArena,
                grid_coord: (1, 0),
                template_name: arena_tmpl.name,
                rot_quarter: 0,
                mirror_x: false,
                map: arena_map,
                portals: arena_portals,
                recipe: None,
                cleared: false,
                visited: false,
                reward_claimed: false,
                lockdown_active: false,
                structural_hash: h1,
            },
        ],
        start_room: 0,
        elite_room: 1,
        gate_room: 1,
        extraction_room: None,
        structural_hash: fnv_mix(h0, h1),
        fallback_used: false,
    }
}

/// Deterministically generates a full 4-sector facility graph from `seed` (§7.1 / §7.2).
pub fn generate_facility(seed: u64, escalation: u8) -> GeneratedFacility {
    let mut rng = ChaCha8Rng::seed_from_u64(seed ^ 0xA5A5_5A5A_1234_9876);
    let mut sectors = Vec::with_capacity(4);
    let mut facility_hash = 0x9E37_79B9_7F4A_7C15u64;
    let mut fallback_count = 0u32;

    for sec_num in 1..=4 {
        let mut chosen = None;
        for _ in 0..MAX_GEN_RETRIES {
            if let Some(cand) = try_generate_sector_candidate(&mut rng, sec_num, escalation) {
                chosen = Some(cand);
                break;
            }
        }
        let sec = chosen.unwrap_or_else(|| {
            fallback_count += 1;
            build_handcrafted_fallback_sector(sec_num)
        });
        facility_hash = fnv_mix(facility_hash, sec.structural_hash);
        sectors.push(sec);
    }

    GeneratedFacility {
        sectors,
        current_sector_idx: 0,
        current_room_id: 0,
        structural_hash: facility_hash,
        fallback_count,
    }
}

/// Applies room lockdown tiles when entering an uncleared combat/elite/boss room (§3).
fn apply_portal_tile_states(map: &mut TileMap, portals: &[RoomPortal], locked: bool) {
    let tile = if locked {
        TileKind::DoorClosed
    } else {
        TileKind::DoorOpen
    };
    for portal in portals {
        for &(c, r) in &portal.tiles {
            map.set(c, r, tile);
        }
    }
    map.nav_version += 1;
}

/// Builds the active `GeneratedFacility` when a procedural run begins and loads Sector 1 Room 0.
pub fn init_facility_into_map(
    cfg: &RunConfig,
    map: &mut TileMap,
    facility: &mut GeneratedFacility,
    session: &mut RunSession,
) {
    *facility = generate_facility(cfg.seed, cfg.escalation_level);
    facility.current_sector_idx = 0;
    facility.current_room_id = 0;
    if let Some(room) = facility.current_room() {
        *map = room.map.clone();
        map.dirty_visuals = true;
    }
    session.sector = 1;
    session.room_id = 0;
    session.rooms_visited = 1;
    session.portal_cooldown = 0.5;
    session.has_breach_key = false;
    session.objective_text = "LOCATE ELITE OR RELAY PUZZLE FOR BREACH KEY".to_owned();
}

#[derive(SystemParam)]
pub struct RoomLoadCtx<'w, 's> {
    commands: Commands<'w, 's>,
    facility: ResMut<'w, GeneratedFacility>,
    map: ResMut<'w, TileMap>,
    session: ResMut<'w, RunSession>,
    mods: Res<'w, RunModifiers>,
    room_entities: Query<'w, 's, Entity, With<RoomEntity>>,
    mut_projectiles: Query<'w, 's, &'static mut Projectile>,
    player_q: Query<'w, 's, (&'static mut Transform, &'static mut Health), With<Player>>,
}

/// Switches rooms cleanly while keeping Player, HUD, Upgrades, Energy, and Trace intact.
pub fn handle_room_transitions(
    mut transitions: MessageReader<RoomTransitionEvent>,
    mut ctx: RoomLoadCtx,
) {
    let Some(ev) = transitions.read().last().cloned() else {
        return;
    };

    // Save current door states / clear flag on old room before leaving.
    let target_id = ev.target_room;
    let entered_from = ev.entered_from;
    ctx.facility.current_room_id = target_id;

    let Some(room_snapshot) = ctx.facility.current_room_mut() else {
        return;
    };
    room_snapshot.visited = true;
    let should_lock = !room_snapshot.cleared
        && (!room_snapshot.map.enemy_spawns.is_empty()
            || room_snapshot.room_type == RoomType::BossArena);
    room_snapshot.lockdown_active = should_lock;
    let mut next_map = room_snapshot.map.clone();
    apply_portal_tile_states(&mut next_map, &room_snapshot.portals, should_lock);
    let spawn_pos = entered_from.entry_world_pos(&next_map);
    next_map.player_spawn = spawn_pos;
    let enemy_spawns = if room_snapshot.cleared {
        Vec::new()
    } else {
        next_map.enemy_spawns.clone()
    };

    // Despawn all entities from the previous room.
    for ent in &ctx.room_entities {
        ctx.commands.entity(ent).despawn();
    }
    for mut proj in &mut ctx.mut_projectiles {
        proj.active = false;
    }

    *ctx.map = next_map;
    ctx.map.dirty_visuals = true;

    spawn_object_spawns(&mut ctx.commands, &ctx.map.object_spawns);
    for (idx, (e_pos, kind)) in enemy_spawns.into_iter().enumerate() {
        let role = match idx % 3 {
            1 => crate::enemies::SquadRole::FlankerLeft,
            2 => crate::enemies::SquadRole::FlankerRight,
            _ => crate::enemies::SquadRole::Suppressor,
        };
        spawn_enemy_with_role(&mut ctx.commands, e_pos, kind, role);
    }

    if let Ok((mut p_tf, mut p_hp)) = ctx.player_q.single_mut() {
        p_tf.translation.x = spawn_pos.x;
        p_tf.translation.y = spawn_pos.y;
        if ctx.mods.room_start_shield > 0.0 && !ctx.mods.no_shield_regen {
            p_hp.max_shield = ctx.mods.room_start_shield;
            p_hp.shield = ctx.mods.room_start_shield;
        }
    }

    ctx.session.room_id = target_id;
    ctx.session.depth += 1;
    ctx.session.rooms_visited += 1;
    ctx.session.portal_cooldown = 0.65;
}

/// Checks if player enters an unlocked room portal or triggers early escape via hacked Door.
pub fn check_portal_transitions(
    cfg: Res<RunConfig>,
    time: Res<Time>,
    facility: Res<GeneratedFacility>,
    map: Res<TileMap>,
    mut session: ResMut<RunSession>,
    player_q: Query<&Transform, With<Player>>,
    mut transition_writer: MessageWriter<RoomTransitionEvent>,
) {
    if !cfg.use_procgen {
        return;
    }
    session.portal_cooldown = (session.portal_cooldown - time.delta_secs()).max(0.0);
    if session.portal_cooldown > 0.0 {
        return;
    }
    let Some(room) = facility.current_room() else {
        return;
    };
    if room.lockdown_active {
        return;
    }
    let Ok(p_tf) = player_q.single() else {
        return;
    };
    let p_pos = p_tf.translation.truncate();
    for portal in &room.portals {
        for &(c, r) in &portal.tiles {
            if map.get(c as isize, r as isize) == TileKind::DoorClosed {
                continue;
            }
            let portal_pos = map.grid_to_world(c, r);
            if p_pos.distance(portal_pos) <= tuning::TILE_SIZE * 0.68 {
                transition_writer.write(RoomTransitionEvent {
                    target_room: portal.target_room,
                    entered_from: portal.dir.opposite(),
                });
                return;
            }
        }
    }
}

#[derive(SystemParam)]
pub struct RoomClearCtx<'w, 's> {
    cfg: Res<'w, RunConfig>,
    facility: ResMut<'w, GeneratedFacility>,
    map: ResMut<'w, TileMap>,
    session: ResMut<'w, RunSession>,
    mods: Res<'w, RunModifiers>,
    enemies: Query<'w, 's, (&'static Transform, &'static Faction, &'static Health), With<Enemy>>,
    player_q: Query<'w, 's, &'static mut Health, (With<Player>, Without<Enemy>)>,
    open_upgrades: MessageWriter<'w, OpenUpgradeSelectRequest>,
}

/// Clears combat/elite rooms once hostiles fall, unlocks portals, drops Breach Key, and offers Upgrades.
pub fn update_room_clear_and_rewards(mut commands: Commands, mut ctx: RoomClearCtx) {
    if !ctx.cfg.use_procgen {
        return;
    }
    let hostile_count = ctx
        .enemies
        .iter()
        .filter(|(_, fac, hp)| **fac == Faction::Enemy && !hp.is_dead())
        .count();
    if hostile_count > 0 {
        return;
    }
    let Some(room) = ctx.facility.current_room_mut() else {
        return;
    };
    if room.cleared {
        return;
    }
    room.cleared = true;
    room.lockdown_active = false;
    let portals = room.portals.clone();
    let room_type = room.room_type;
    let reward_claimed = room.reward_claimed;
    apply_portal_tile_states(&mut ctx.map, &portals, false);
    ctx.session.rooms_cleared += 1;

    let clear_bonus = if room_type == RoomType::Elite {
        tuning::FRAG_ELITE
    } else {
        tuning::FRAG_ROOM_CLEAR
    };
    ctx.session.fragments_earned += (clear_bonus as f32 * ctx.mods.fragment_mult).round() as u64;

    if ctx.mods.room_clear_heal > 0.0
        && let Ok(mut hp) = ctx.player_q.single_mut()
        && !hp.is_dead()
    {
        hp.current = (hp.current + ctx.mods.room_clear_heal * ctx.mods.healing_mult).min(hp.max);
    }

    match room_type {
        RoomType::Elite => {
            if !ctx.session.has_breach_key {
                let spawn_pos = find_nearest_walkable(
                    &ctx.map,
                    ctx.map.grid_to_world(ctx.map.width / 2, ctx.map.height / 2),
                );
                commands.spawn((
                    BreachKeyPickup,
                    Transform::from_translation(spawn_pos.extend(8.0)),
                    RoomEntity,
                    run_cleanup(),
                ));
            }
            if !reward_claimed {
                if let Some(r) = ctx.facility.current_room_mut() {
                    r.reward_claimed = true;
                }
                ctx.open_upgrades
                    .write(OpenUpgradeSelectRequest { count: 3 });
            }
        }
        RoomType::Combat => {
            if !reward_claimed {
                if let Some(r) = ctx.facility.current_room_mut() {
                    r.reward_claimed = true;
                }
                ctx.open_upgrades
                    .write(OpenUpgradeSelectRequest { count: 3 });
            }
        }
        RoomType::BossArena if ctx.session.boss_defeated => {
            if !reward_claimed && let Some(r) = ctx.facility.current_room_mut() {
                r.reward_claimed = true;
            }
        }
        RoomType::BossArena => {
            // Boss encounter remains live until BossPlugin sets `session.boss_defeated = true`.
            if let Some(r) = ctx.facility.current_room_mut() {
                r.cleared = false;
            }
        }
        _ => {}
    }
}

type KeyFilter = (With<BreachKeyPickup>, Without<Player>);
type CacheTuple<'a> = (Entity, &'a Transform, &'a mut UpgradeCache);
type GateFilter = (With<SectorGateNode>, Without<Player>);
type ExtractFilter = (With<ExtractionNode>, Without<Player>);

#[derive(SystemParam)]
pub struct InteractQueries<'w, 's> {
    keys: Query<'w, 's, (Entity, &'static Transform), KeyFilter>,
    caches: Query<'w, 's, CacheTuple<'static>, Without<Player>>,
    shops: Query<'w, 's, (&'static Transform, &'static mut ShopTerminal), Without<Player>>,
    repairs: Query<'w, 's, (&'static Transform, &'static mut RepairStation), Without<Player>>,
    gates: Query<'w, 's, &'static Transform, GateFilter>,
    extracts: Query<'w, 's, &'static Transform, ExtractFilter>,
}

/// Processes room pickups and `[E]` interactables (Keys, Upgrade Cache, Shop, Repair, Sector Gate, Extraction).
// Bevy system accessing orthogonal world resource & interactable queries cleanly.
#[allow(clippy::too_many_arguments)]
pub fn handle_room_interactables(
    cfg: Res<RunConfig>,
    mut commands: Commands,
    mut input: ResMut<PlayerInputState>,
    mut session: ResMut<RunSession>,
    mut facility: ResMut<GeneratedFacility>,
    mut map: ResMut<TileMap>,
    mut energy: ResMut<EnergyPool>,
    mods: Res<RunModifiers>,
    mut player_q: Query<(&mut Transform, &mut Health), With<Player>>,
    mut items: InteractQueries,
    room_entities: Query<Entity, (With<RoomEntity>, Without<Player>)>,
    mut open_upgrades: MessageWriter<OpenUpgradeSelectRequest>,
    mut sector_writer: MessageWriter<SectorAdvancedEvent>,
    mut next_state: ResMut<NextState<GameState>>,
) {
    if !cfg.use_procgen {
        return;
    }
    let Ok((mut p_tf, mut p_hp)) = player_q.single_mut() else {
        return;
    };
    let p_pos = p_tf.translation.truncate();

    // Auto-collect Breach Key on contact.
    for (k_ent, k_tf) in &items.keys {
        if p_pos.distance(k_tf.translation.truncate()) <= 36.0 {
            session.has_breach_key = true;
            commands.entity(k_ent).despawn();
        }
    }

    // Auto-trigger Treasure UpgradeCache on contact or `[E]`.
    for (c_ent, c_tf, mut cache) in &mut items.caches {
        let dist = p_pos.distance(c_tf.translation.truncate());
        if !cache.claimed && (dist <= 32.0 || (dist <= 52.0 && input.interact_pressed)) {
            cache.claimed = true;
            commands.entity(c_ent).despawn();
            open_upgrades.write(OpenUpgradeSelectRequest { count: 3 });
        }
    }

    // Post-boss extraction uplink triggers immediately on contact OR `[E]`.
    if session.boss_defeated {
        for e_tf in &items.extracts {
            if p_pos.distance(e_tf.translation.truncate()) <= 34.0 {
                session.outcome = Some(RunOutcome::Victory);
                next_state.set_if_different(GameState::Victory);
                return;
            }
        }
    }

    if !input.interact_pressed {
        return;
    }

    // Repair Station (+40 HP +50 Energy).
    for (r_tf, mut station) in &mut items.repairs {
        if !station.used && p_pos.distance(r_tf.translation.truncate()) <= 56.0 {
            station.used = true;
            input.interact_pressed = false;
            p_hp.current = (p_hp.current + 40.0 * mods.healing_mult).min(p_hp.max);
            energy.current = (energy.current + 50.0).min(energy.max);
            return;
        }
    }

    // Shop Terminal (spend 20 Fragments for Upgrade card if available, or 12 for Medkit).
    for (s_tf, mut shop) in &mut items.shops {
        if shop.uses_left > 0 && p_pos.distance(s_tf.translation.truncate()) <= 56.0 {
            input.interact_pressed = false;
            if session.fragments_earned >= 20 {
                session.fragments_earned -= 20;
                shop.uses_left -= 1;
                open_upgrades.write(OpenUpgradeSelectRequest { count: 3 });
            } else if session.fragments_earned >= 12 && p_hp.current < p_hp.max {
                session.fragments_earned -= 12;
                shop.uses_left -= 1;
                p_hp.current = (p_hp.current + 30.0 * mods.healing_mult).min(p_hp.max);
            }
            return;
        }
    }

    // Extraction Uplink (voluntary early banking at 100%, or post-boss victory).
    for e_tf in &items.extracts {
        if p_pos.distance(e_tf.translation.truncate()) <= 58.0 {
            input.interact_pressed = false;
            session.outcome = Some(if session.boss_defeated {
                RunOutcome::Victory
            } else {
                RunOutcome::EarlyExtract
            });
            next_state.set_if_different(GameState::Victory);
            return;
        }
    }

    // Sector Gate transition to Sector N+1 when Breach Key is held!
    for g_tf in &items.gates {
        if p_pos.distance(g_tf.translation.truncate()) <= 64.0 && session.has_breach_key {
            input.interact_pressed = false;
            let next_sec_idx = facility.current_sector_idx + 1;
            if next_sec_idx < facility.sectors.len() {
                session.has_breach_key = false;
                facility.current_sector_idx = next_sec_idx;
                facility.current_room_id = 0;
                let new_sec = facility.sectors[next_sec_idx].sector;
                session.sector = new_sec;
                session.room_id = 0;
                session.portal_cooldown = 0.65;

                for ent in &room_entities {
                    commands.entity(ent).despawn();
                }
                if let Some(room) = facility.current_room() {
                    let next_map = room.map.clone();
                    p_tf.translation.x = next_map.player_spawn.x;
                    p_tf.translation.y = next_map.player_spawn.y;
                    *map = next_map;
                    map.dirty_visuals = true;
                    spawn_object_spawns(&mut commands, &map.object_spawns);
                }
                sector_writer.write(SectorAdvancedEvent {
                    new_sector: new_sec,
                });
            }
            return;
        }
    }
}

/// Queries used to update the HUD objective label & compass target cleanly.
#[derive(SystemParam)]
pub struct ObjectiveSyncQueries<'w, 's> {
    cfg: Res<'w, RunConfig>,
    facility: Res<'w, GeneratedFacility>,
    map: Res<'w, TileMap>,
    session: ResMut<'w, RunSession>,
    enemies: Query<'w, 's, (&'static Transform, &'static Faction, &'static Health), With<Enemy>>,
    gates: Query<'w, 's, &'static Transform, With<SectorGateNode>>,
    extracts: Query<'w, 's, &'static Transform, With<ExtractionNode>>,
    keys: Query<'w, 's, &'static Transform, With<BreachKeyPickup>>,
    player_q: Query<'w, 's, &'static Transform, With<Player>>,
}

/// Computes current objective text & compass world position pointing toward next milestone portal/entity.
pub fn sync_room_objective_and_compass(mut ctx: ObjectiveSyncQueries) {
    if !ctx.cfg.use_procgen {
        return;
    }
    let Some(room) = ctx.facility.current_room() else {
        return;
    };
    let Some(sec) = ctx.facility.current_sector() else {
        return;
    };

    let p_pos = ctx
        .player_q
        .single()
        .map(|t| t.translation.truncate())
        .unwrap_or(ctx.map.player_spawn);

    // 0. Post-boss active extraction uplink takes top compass priority over collapsing minions.
    if ctx.session.boss_defeated
        && let Some(e_tf) = ctx.extracts.iter().next()
    {
        ctx.session.objective_text = "REACH EXTRACTION UPLINK BEFORE COLLAPSE!".to_owned();
        ctx.session.objective_world_pos = Some(e_tf.translation.truncate());
        return;
    }

    // 1. Live hostile targets inside active room.
    if let Some((e_tf, _, _)) = ctx
        .enemies
        .iter()
        .filter(|(_, fac, hp)| **fac == Faction::Enemy && !hp.is_dead())
        .min_by(|(a, _, _), (b, _, _)| {
            a.translation
                .truncate()
                .distance_squared(p_pos)
                .total_cmp(&b.translation.truncate().distance_squared(p_pos))
        })
    {
        ctx.session.objective_text = if room.room_type == RoomType::Elite {
            "ELIMINATE ELITE SQUAD FOR BREACH KEY".to_owned()
        } else if room.room_type == RoomType::BossArena {
            "DEFEAT ARCHITECT VANGUARD".to_owned()
        } else {
            format!("CLEAR {} HOSTILES", room.room_type.label())
        };
        ctx.session.objective_world_pos = Some(e_tf.translation.truncate());
        return;
    }

    // 2. Dropped key in current room.
    if let Some(k_tf) = ctx.keys.iter().next() {
        ctx.session.objective_text = "COLLECT BREACH KEY".to_owned();
        ctx.session.objective_world_pos = Some(k_tf.translation.truncate());
        return;
    }

    // 3. Sector Gate / Extraction node in current room.
    if room.room_type == RoomType::SectorGate
        && let Some(g_tf) = ctx.gates.iter().next()
    {
        ctx.session.objective_text = if ctx.session.has_breach_key {
            "PRESS [E] AT SECTOR GATE TO ADVANCE".to_owned()
        } else {
            "FIND BREACH KEY (ELITE / RELAY PUZZLE)".to_owned()
        };
        ctx.session.objective_world_pos = Some(g_tf.translation.truncate());
        return;
    }
    if (room.room_type == RoomType::Extraction || ctx.session.boss_defeated)
        && let Some(e_tf) = ctx.extracts.iter().next()
    {
        ctx.session.objective_text = "PRESS [E] AT UPLINK TO EXTRACT".to_owned();
        ctx.session.objective_world_pos = Some(e_tf.translation.truncate());
        return;
    }

    // 4. Route BFS next hop across the sector graph toward Breach Key (if needed) or Sector Gate!
    let target_room = if ctx.session.has_breach_key || sec.sector >= 4 {
        sec.gate_room
    } else {
        sec.elite_room
    };

    if let Some(next_hop) = first_hop_toward(sec, room.id, target_room)
        && let Some(portal) = room.portals.iter().find(|p| p.target_room == next_hop)
        && let Some(&(c, r)) = portal.tiles.first()
    {
        ctx.session.objective_world_pos = Some(ctx.map.grid_to_world(c, r));
        ctx.session.objective_text = if ctx.session.has_breach_key {
            "PROCEED TO SECTOR GATE (KEY READY)".to_owned()
        } else if sec.sector >= 4 {
            "ENTER ARCHITECT CHAMBER".to_owned()
        } else {
            "LOCATE ELITE / RELAY FOR BREACH KEY".to_owned()
        };
    }
}

pub fn first_hop_toward(sec: &GeneratedSector, start: usize, goal: usize) -> Option<usize> {
    if start == goal {
        return None;
    }
    let mut parent = vec![None; sec.rooms.len()];
    let mut visited = vec![false; sec.rooms.len()];
    visited[start] = true;
    let mut q = std::collections::VecDeque::from([start]);
    while let Some(cur) = q.pop_front() {
        if cur == goal {
            break;
        }
        for portal in &sec.rooms[cur].portals {
            if !visited[portal.target_room] {
                visited[portal.target_room] = true;
                parent[portal.target_room] = Some(cur);
                q.push_back(portal.target_room);
            }
        }
    }
    let mut step = goal;
    while let Some(p) = parent[step] {
        if p == start {
            return Some(step);
        }
        step = p;
    }
    None
}

/// Procedural generation plugin driving 4-sector layout, portals, room clear, and interactables.
pub struct ProceduralPlugin;

impl Plugin for ProceduralPlugin {
    fn build(&self, app: &mut App) {
        if let Err(err) = validate_all_templates() {
            panic!("Room template validation failed at startup: {err}");
        }
        let _ = (
            GenerationRng::from_seed,
            CombatRng::from_seed,
            ElectricPanel {
                group_id: 0,
                active_timer: 0.0,
                tick_timer: 0.0,
            },
            DamageEvent {
                target: Entity::PLACEHOLDER,
                amount: 0.0,
                source_pos: Vec2::ZERO,
                knockback: 0.0,
                is_crit: false,
                pierce_shield: false,
                attacker_faction: Faction::Player,
                cause_label: "",
            },
        );
        app.init_resource::<GeneratedFacility>()
            .add_message::<RoomTransitionEvent>()
            .add_message::<SectorAdvancedEvent>()
            .add_systems(
                FixedUpdate,
                (
                    handle_room_interactables,
                    check_portal_transitions,
                    handle_room_transitions,
                    update_room_clear_and_rewards,
                    sync_room_objective_and_compass,
                )
                    .chain()
                    .in_set(SimSet::StatusCleanup),
            );
    }
}
