use bevy::prelude::*;

pub mod objects;

use crate::data::enemies::EnemyType;
use crate::data::tuning;
use crate::game_state::{ActiveRun, RunConfig};

pub use objects::{
    BreachKeyPickup, CameraHackMode, DoorNode, ElectricPanel, EnergyOrb, ExplosiveTank,
    ExtractionNode, RepairStation, RoomEntity, SectorGateNode, SecurityCamera, ShopTerminal,
    Turret, TurretHackMode, UpgradeCache, WorldObjectKind, WorldObjectSpawn,
};

/// Logical tile types in the active arena / sector grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TileKind {
    Void,
    Floor,
    Wall,
    DoorClosed,
    DoorOpen,
    ElectricPanel,
    Barrier,
    Glass,
}

impl TileKind {
    /// Returns true if circles cannot move through this tile.
    pub fn blocks_movement(self) -> bool {
        matches!(
            self,
            Self::Void | Self::Wall | Self::DoorClosed | Self::Barrier | Self::Glass
        )
    }

    /// Returns true if projectiles and vision rays stop on this tile.
    pub fn blocks_los_and_shots(self) -> bool {
        matches!(self, Self::Void | Self::Wall | Self::DoorClosed)
    }
}

/// Active room / sector tile grid and world-space helpers.
#[derive(Resource, Debug, Clone)]
pub struct TileMap {
    pub width: usize,
    pub height: usize,
    pub tile_size: f32,
    pub tiles: Vec<TileKind>,
    pub player_spawn: Vec2,
    pub enemy_spawns: Vec<(Vec2, EnemyType)>,
    pub object_spawns: Vec<WorldObjectSpawn>,
    pub dirty_visuals: bool,
    pub nav_version: u64,
}

impl Default for TileMap {
    fn default() -> Self {
        Self::new(19, 13, tuning::TILE_SIZE)
    }
}

impl TileMap {
    /// Allocates an empty floor-filled grid of the given dimensions.
    pub fn new(width: usize, height: usize, tile_size: f32) -> Self {
        Self {
            width,
            height,
            tile_size,
            tiles: vec![TileKind::Floor; width * height],
            player_spawn: Vec2::new(tile_size * 3.5, tile_size * (height as f32 * 0.5)),
            enemy_spawns: Vec::new(),
            object_spawns: Vec::new(),
            dirty_visuals: true,
            nav_version: 1,
        }
    }

    /// Converts world coordinates to grid `(col, row)`, returning `None` if outside bounds.
    pub fn world_to_grid(&self, pos: Vec2) -> Option<(usize, usize)> {
        if pos.x < 0.0 || pos.y < 0.0 {
            return None;
        }
        let col = (pos.x / self.tile_size).floor() as usize;
        let row = (pos.y / self.tile_size).floor() as usize;
        if col < self.width && row < self.height {
            Some((col, row))
        } else {
            None
        }
    }

    /// Converts grid `(col, row)` to the tile center in world pixels.
    pub fn grid_to_world(&self, col: usize, row: usize) -> Vec2 {
        Vec2::new(
            (col as f32 + 0.5) * self.tile_size,
            (row as f32 + 0.5) * self.tile_size,
        )
    }

    /// Reads tile kind at `(col, row)`, treating out-of-bounds as `Wall`.
    pub fn get(&self, col: isize, row: isize) -> TileKind {
        if col < 0 || row < 0 || col >= self.width as isize || row >= self.height as isize {
            return TileKind::Wall;
        }
        self.tiles[row as usize * self.width + col as usize]
    }

    /// Sets tile kind at `(col, row)` if in bounds and flags visual sync.
    pub fn set(&mut self, col: usize, row: usize, kind: TileKind) {
        if col < self.width && row < self.height {
            self.tiles[row * self.width + col] = kind;
            self.dirty_visuals = true;
        }
    }

    /// Resolves circle-vs-tile AABB collision with smooth wall sliding.
    pub fn resolve_circle_collision(&self, mut pos: Vec2, radius: f32) -> Vec2 {
        let min_col = ((pos.x - radius) / self.tile_size).floor() as isize - 1;
        let max_col = ((pos.x + radius) / self.tile_size).floor() as isize + 1;
        let min_row = ((pos.y - radius) / self.tile_size).floor() as isize - 1;
        let max_row = ((pos.y + radius) / self.tile_size).floor() as isize + 1;

        for row in min_row..=max_row {
            for col in min_col..=max_col {
                if !self.get(col, row).blocks_movement() {
                    continue;
                }
                let rx_min = col as f32 * self.tile_size;
                let ry_min = row as f32 * self.tile_size;
                let rx_max = rx_min + self.tile_size;
                let ry_max = ry_min + self.tile_size;

                let closest_x = pos.x.clamp(rx_min, rx_max);
                let closest_y = pos.y.clamp(ry_min, ry_max);
                let delta = Vec2::new(pos.x - closest_x, pos.y - closest_y);
                let dist_sq = delta.length_squared();

                if dist_sq < radius * radius {
                    if dist_sq > 1e-6 {
                        let dist = dist_sq.sqrt();
                        pos += (delta / dist) * (radius - dist);
                    } else {
                        let left_pen = (pos.x - rx_min).abs();
                        let right_pen = (rx_max - pos.x).abs();
                        let bot_pen = (pos.y - ry_min).abs();
                        let top_pen = (ry_max - pos.y).abs();
                        let min_pen = left_pen.min(right_pen).min(bot_pen).min(top_pen);
                        if (min_pen - left_pen).abs() < 1e-4 {
                            pos.x = rx_min - radius;
                        } else if (min_pen - right_pen).abs() < 1e-4 {
                            pos.x = rx_max + radius;
                        } else if (min_pen - bot_pen).abs() < 1e-4 {
                            pos.y = ry_min - radius;
                        } else {
                            pos.y = ry_max + radius;
                        }
                    }
                }
            }
        }
        pos
    }

    /// Returns true if a point lies inside a shot-blocking tile.
    pub fn point_blocked(&self, pos: Vec2) -> bool {
        match self.world_to_grid(pos) {
            Some((c, r)) => self.get(c as isize, r as isize).blocks_los_and_shots(),
            None => true,
        }
    }

    /// Checks unobstructed line-of-sight between `from` and `to` using fixed-step grid sampling.
    pub fn has_line_of_sight(&self, from: Vec2, to: Vec2) -> bool {
        let delta = to - from;
        let dist = delta.length();
        if dist < 1.0 {
            return true;
        }
        let step = self.tile_size * 0.25;
        let steps = (dist / step).ceil() as usize;
        let dir = delta / dist;
        for i in 1..steps {
            let sample = from + dir * (i as f32 * step);
            if self.point_blocked(sample) {
                return false;
            }
        }
        true
    }

    /// Checks simple grid BFS reachability from `from` to `to` (used for door-lock trapping & nav).
    pub fn has_walkable_path(&self, from: Vec2, to: Vec2) -> bool {
        let (Some(start), Some(goal)) = (self.world_to_grid(from), self.world_to_grid(to)) else {
            return false;
        };
        if start == goal {
            return true;
        }
        let mut visited = vec![false; self.width * self.height];
        let mut queue = std::collections::VecDeque::new();
        visited[start.1 * self.width + start.0] = true;
        queue.push_back(start);
        while let Some((c, r)) = queue.pop_front() {
            if (c, r) == goal {
                return true;
            }
            for (dc, dr) in [(-1isize, 0), (1, 0), (0, -1), (0, 1)] {
                let nc = c as isize + dc;
                let nr = r as isize + dr;
                if nc < 0 || nr < 0 || nc >= self.width as isize || nr >= self.height as isize {
                    continue;
                }
                let (nu, nv) = (nc as usize, nr as usize);
                let idx = nv * self.width + nu;
                if !visited[idx] && !self.tiles[idx].blocks_movement() {
                    visited[idx] = true;
                    queue.push_back((nu, nv));
                }
            }
        }
        false
    }

    /// Constructs the tactical sandbox arena with cover pillars, hackable turret, camera,
    /// door bulkhead, linked electric floor panels, and coolant tank.
    pub fn build_m1_arena() -> Self {
        let width = 19;
        let height = 13;
        let mut map = Self::new(width, height, tuning::TILE_SIZE);
        for r in 0..height {
            for c in 0..width {
                if r == 0 || r == height - 1 || c == 0 || c == width - 1 {
                    map.set(c, r, TileKind::Wall);
                }
            }
        }
        // Cover pillars + upper security bulkhead with a hackable door at (9, 9..=10)
        for &(c, r) in &[
            (6, 3),
            (6, 4),
            (6, 8),
            (6, 9),
            (12, 3),
            (12, 4),
            (12, 8),
            (12, 9),
            (9, 11),
        ] {
            map.set(c, r, TileKind::Wall);
        }
        map.set(9, 10, TileKind::DoorOpen);
        map.set(9, 9, TileKind::DoorOpen);

        // Linked electric floor panel pair in center tactical lane
        map.set(9, 5, TileKind::ElectricPanel);
        map.set(10, 6, TileKind::ElectricPanel);
        map.set(11, 7, TileKind::ElectricPanel);

        map.player_spawn = map.grid_to_world(3, 6);
        map.enemy_spawns = vec![
            (map.grid_to_world(11, 6), EnemyType::Scout),
            (map.grid_to_world(15, 3), EnemyType::Scout),
            (map.grid_to_world(15, 9), EnemyType::Scout),
        ];

        map.object_spawns = vec![
            WorldObjectSpawn {
                pos: map.grid_to_world(14, 10),
                kind: WorldObjectKind::Turret {
                    facing: Vec2::new(-1.0, -0.35),
                },
            },
            WorldObjectSpawn {
                pos: map.grid_to_world(8, 10),
                kind: WorldObjectKind::Camera {
                    facing: Vec2::new(0.4, -0.9),
                },
            },
            WorldObjectSpawn {
                pos: (map.grid_to_world(9, 9) + map.grid_to_world(9, 10)) * 0.5,
                kind: WorldObjectKind::Door {
                    tiles: vec![(9, 9), (9, 10)],
                    start_open: true,
                },
            },
            WorldObjectSpawn {
                pos: map.grid_to_world(9, 5),
                kind: WorldObjectKind::ElectricPanel { group_id: 1 },
            },
            WorldObjectSpawn {
                pos: map.grid_to_world(10, 6),
                kind: WorldObjectKind::ElectricPanel { group_id: 1 },
            },
            WorldObjectSpawn {
                pos: map.grid_to_world(11, 7),
                kind: WorldObjectKind::ElectricPanel { group_id: 1 },
            },
            WorldObjectSpawn {
                pos: map.grid_to_world(14, 5),
                kind: WorldObjectKind::CoolantTank,
            },
        ];

        map.dirty_visuals = true;
        map
    }
}

/// Initializes the tile grid when entering an active run (procedural 4-sector layout or M1 sandbox).
pub fn setup_world_on_run_enter(
    cfg: Res<RunConfig>,
    mut map: ResMut<TileMap>,
    mut facility: ResMut<crate::procedural::GeneratedFacility>,
    mut session: ResMut<crate::game_state::RunSession>,
) {
    if cfg.use_procgen {
        crate::procedural::init_facility_into_map(&cfg, &mut map, &mut facility, &mut session);
    } else {
        *map = TileMap::build_m1_arena();
    }
}

/// World plugin managing the tile grid resource and room geometry setup.
pub struct WorldPlugin;

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TileMap>().add_systems(
            OnEnter(ActiveRun),
            (
                setup_world_on_run_enter.after(crate::app::init_run_streams_and_session),
                objects::spawn_world_objects_from_map,
            )
                .chain(),
        );
        objects::register_world_object_systems(app);
    }
}
