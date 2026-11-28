//! Curated 19x13 ASCII room templates with rotation/mirroring and startup validation (§7.2).

use bevy::prelude::*;

use crate::data::enemies::EnemyType;
use crate::data::tuning;
use crate::world::objects::{WorldObjectKind, WorldObjectSpawn};
use crate::world::{TileKind, TileMap};

/// Expected canonical room template dimensions (width x height tiles).
pub const TEMPLATE_W: usize = 19;
pub const TEMPLATE_H: usize = 13;

/// Role tags indicating which room archetypes a template is suitable for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomRoleTag {
    Start,
    Combat,
    HackPuzzle,
    Treasure,
    Shop,
    RestRepair,
    Elite,
    Gate,
    Extraction,
    BossPrep,
    BossArena,
}

/// Symmetry transform applied deterministically when instantiating a template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TemplateTransform {
    /// Quarter-turns clockwise (`0..=3`). Even rotations keep 19x13; odd rotations swap to 13x19.
    pub rot_quarter: u8,
    pub mirror_x: bool,
}

/// Static ASCII template definition (`13` rows of `19` ASCII legend characters).
#[derive(Debug, Clone, Copy)]
pub struct RoomTemplate {
    pub name: &'static str,
    pub roles: &'static [RoomRoleTag],
    pub rows: [&'static str; TEMPLATE_H],
}

/// Legend:
/// `#` Wall, `.` Floor, `D` Hackable Door, `E` Linked Electric Panel,
/// `B` Barrier (blocks move, clear LOS), `G` Glass (blocks move, clear LOS),
/// `T` Turret, `C` Camera, `K` Explosive Coolant Tank, `P` Player/Safe Anchor,
/// `1/2/3/4` Enemy spawn anchors.
pub const TEMPLATES: &[RoomTemplate] = &[
    RoomTemplate {
        name: "EntrySanctum",
        roles: &[RoomRoleTag::Start, RoomRoleTag::BossPrep],
        rows: [
            "###################",
            "#.................#",
            "#..BB.........BB..#",
            "#.................#",
            "#.....C.....T.....#",
            "#.................#",
            "#...P.............#",
            "#.................#",
            "#.....K...........#",
            "#.................#",
            "#..BB.........BB..#",
            "#.................#",
            "###################",
        ],
    },
    RoomTemplate {
        name: "CrossroadsPillars",
        roles: &[RoomRoleTag::Combat, RoomRoleTag::Elite],
        rows: [
            "###################",
            "#.................#",
            "#.................#",
            "#....##.....##....#",
            "#....##..E..##....#",
            "#........E......1.#",
            "#..P........K.....#",
            "#........E......2.#",
            "#....##.....##....#",
            "#....##.....##..3.#",
            "#......C..........#",
            "#.................#",
            "###################",
        ],
    },
    RoomTemplate {
        name: "SecurityBulkhead",
        roles: &[
            RoomRoleTag::Combat,
            RoomRoleTag::HackPuzzle,
            RoomRoleTag::Elite,
        ],
        rows: [
            "###################",
            "#........#......T.#",
            "#........D...1....#",
            "#.....#..D........#",
            "#.....#..#........#",
            "#...C....#..E..K..#",
            "#..P........E...2.#",
            "#.....B.....E.....#",
            "#.....B........3..#",
            "#........G........#",
            "#........G....C...#",
            "#.................#",
            "###################",
        ],
    },
    RoomTemplate {
        name: "ShockCorridor",
        roles: &[RoomRoleTag::Combat, RoomRoleTag::HackPuzzle],
        rows: [
            "###################",
            "#.................#",
            "#...###.....###...#",
            "#...#.........#1..#",
            "#......E...E......#",
            "#......E...E....T.#",
            "#..P.....K......2.#",
            "#......E...E......#",
            "#...#.........#3..#",
            "#...###.....###...#",
            "#......C..........#",
            "#.................#",
            "###################",
        ],
    },
    RoomTemplate {
        name: "GlassKillbox",
        roles: &[RoomRoleTag::Combat, RoomRoleTag::Elite],
        rows: [
            "###################",
            "#.................#",
            "#...GGGG...GGGG...#",
            "#.............1...#",
            "#.......T.........#",
            "#...B........K....#",
            "#..P..........2...#",
            "#...B.....E.......#",
            "#.........E...3...#",
            "#...GGGG...GGGG...#",
            "#........C........#",
            "#.................#",
            "###################",
        ],
    },
    RoomTemplate {
        name: "DataVault",
        roles: &[RoomRoleTag::Treasure, RoomRoleTag::HackPuzzle],
        rows: [
            "###################",
            "#.................#",
            "#.....###D###.....#",
            "#.....#.....#.....#",
            "#..C..#..K..#.....#",
            "#.....#..E..#..1..#",
            "#..P..D..E........#",
            "#.....#.....#..2..#",
            "#.....#..T..#.....#",
            "#.....#######.....#",
            "#.................#",
            "#.................#",
            "###################",
        ],
    },
    RoomTemplate {
        name: "ServerStack",
        roles: &[RoomRoleTag::Combat],
        rows: [
            "###################",
            "#.................#",
            "#..##..##.##..##..#",
            "#..##..##.##..##1.#",
            "#.................#",
            "#.....E..K..E...2.#",
            "#..P..............#",
            "#.....B.....B...3.#",
            "#.................#",
            "#..##..##.##..##..#",
            "#..##..##.##..##C.#",
            "#.................#",
            "###################",
        ],
    },
    RoomTemplate {
        name: "TurretNest",
        roles: &[RoomRoleTag::Combat, RoomRoleTag::Elite, RoomRoleTag::Gate],
        rows: [
            "###################",
            "#..............T..#",
            "#.....BBBB........#",
            "#.............1...#",
            "#...C....E........#",
            "#........E...K..2.#",
            "#..P..............#",
            "#........E........#",
            "#.............3...#",
            "#.....BBBB........#",
            "#..............T..#",
            "#.................#",
            "###################",
        ],
    },
    RoomTemplate {
        name: "CoolantDepot",
        roles: &[RoomRoleTag::Combat],
        rows: [
            "###################",
            "#.................#",
            "#...K...###...K...#",
            "#........#......1.#",
            "#...BB.......BB...#",
            "#......E...E....2.#",
            "#..P.....K........#",
            "#......E...E....3.#",
            "#...BB.......BB...#",
            "#........#........#",
            "#...C...###...K...#",
            "#.................#",
            "###################",
        ],
    },
    RoomTemplate {
        name: "DualFlank",
        roles: &[RoomRoleTag::Combat, RoomRoleTag::Elite],
        rows: [
            "###################",
            "#.................#",
            "#.....##...##.....#",
            "#.....D.....D..1..#",
            "#.....##...##.....#",
            "#...C....E......2.#",
            "#..P.....E...K....#",
            "#........E......3.#",
            "#.....##...##.....#",
            "#.....D.....D.....#",
            "#.....##...##..T..#",
            "#.................#",
            "###################",
        ],
    },
    RoomTemplate {
        name: "SniperOverwatch",
        roles: &[RoomRoleTag::Combat, RoomRoleTag::Gate],
        rows: [
            "###################",
            "#...............T.#",
            "#...G.......G...1.#",
            "#...G.......G.....#",
            "#.......B.........#",
            "#...C.......K...2.#",
            "#..P..............#",
            "#.......E.........#",
            "#...G.......G...3.#",
            "#...G.......G.....#",
            "#.................#",
            "#.................#",
            "###################",
        ],
    },
    RoomTemplate {
        name: "RelaySanctum",
        roles: &[
            RoomRoleTag::HackPuzzle,
            RoomRoleTag::Gate,
            RoomRoleTag::Extraction,
        ],
        rows: [
            "###################",
            "#.................#",
            "#....####D####....#",
            "#....#...C...#....#",
            "#....#..E.E..#..1.#",
            "#..P.D.......D....#",
            "#....#...K...#..2.#",
            "#....#..E.E..#....#",
            "#....####D####....#",
            "#.................#",
            "#......B...B......#",
            "#.................#",
            "###################",
        ],
    },
    RoomTemplate {
        name: "VendorTerminal",
        roles: &[
            RoomRoleTag::Shop,
            RoomRoleTag::RestRepair,
            RoomRoleTag::Extraction,
            RoomRoleTag::BossPrep,
        ],
        rows: [
            "###################",
            "#.................#",
            "#..##.........##..#",
            "#..#....C......#..#",
            "#.................#",
            "#......B...B......#",
            "#..P..............#",
            "#......B...B......#",
            "#.................#",
            "#..#...........#..#",
            "#..##.........##..#",
            "#.................#",
            "###################",
        ],
    },
    RoomTemplate {
        name: "ArchitectChamber",
        roles: &[RoomRoleTag::BossArena, RoomRoleTag::Elite],
        rows: [
            "###################",
            "#..T...........T..#",
            "#...B.........B...#",
            "#......E...E......#",
            "#.....K.....K.....#",
            "#.................#",
            "#..P..........1...#",
            "#.................#",
            "#.....K.....K.....#",
            "#......E...E......#",
            "#...B.........B...#",
            "#..C...........C..#",
            "###################",
        ],
    },
];

/// Verifies every ASCII room template obeys structural & legend invariants at startup (§7.2).
pub fn validate_all_templates() -> Result<(), String> {
    if TEMPLATES.len() < 12 {
        return Err(format!(
            "Expected at least 12 room templates, found {}",
            TEMPLATES.len()
        ));
    }
    for tmpl in TEMPLATES {
        let mut floor_count = 0usize;
        let mut has_player = false;
        for (r, row) in tmpl.rows.iter().enumerate() {
            if row.len() != TEMPLATE_W {
                return Err(format!(
                    "Template '{}' row {r} has length {}, expected {TEMPLATE_W}",
                    tmpl.name,
                    row.len()
                ));
            }
            for (c, ch) in row.chars().enumerate() {
                let on_border = r == 0 || r == TEMPLATE_H - 1 || c == 0 || c == TEMPLATE_W - 1;
                if on_border && ch != '#' {
                    return Err(format!(
                        "Template '{}' border ({c},{r}) must be '#', got '{ch}'",
                        tmpl.name
                    ));
                }
                match ch {
                    '#' | 'B' | 'G' => {}
                    '.' | 'D' | 'E' | 'T' | 'C' | 'K' | '1' | '2' | '3' | '4' => floor_count += 1,
                    'P' => {
                        has_player = true;
                        floor_count += 1;
                    }
                    other => {
                        return Err(format!(
                            "Template '{}' has invalid legend char '{other}' at ({c},{r})",
                            tmpl.name
                        ));
                    }
                }
            }
        }
        if !has_player {
            return Err(format!("Template '{}' missing 'P' spawn anchor", tmpl.name));
        }
        if floor_count < 85 {
            return Err(format!(
                "Template '{}' floor count {floor_count} too cramped",
                tmpl.name
            ));
        }
    }
    Ok(())
}

/// Converts a template + rotation/mirroring into a live `TileMap` (note row 0 of ASCII is North = high Y).
pub fn instantiate_template(
    tmpl: &RoomTemplate,
    xf: TemplateTransform,
) -> (TileMap, Vec<(Vec2, char)>) {
    let rot = xf.rot_quarter % 4;
    let (w, h) = if rot.is_multiple_of(2) {
        (TEMPLATE_W, TEMPLATE_H)
    } else {
        (TEMPLATE_H, TEMPLATE_W)
    };
    let mut map = TileMap::new(w, h, tuning::TILE_SIZE);
    let mut anchors: Vec<(Vec2, char)> = Vec::new();
    let mut door_tiles: Vec<(usize, usize)> = Vec::new();

    for (src_r_top, row) in tmpl.rows.iter().enumerate() {
        // Map ASCII top row to high-Y row in Bevy's Y-up coordinates.
        let src_r = TEMPLATE_H - 1 - src_r_top;
        for (src_c_raw, ch) in row.chars().enumerate() {
            let src_c = if xf.mirror_x {
                TEMPLATE_W - 1 - src_c_raw
            } else {
                src_c_raw
            };
            let (c, r) = match rot {
                0 => (src_c, src_r),
                1 => (TEMPLATE_H - 1 - src_r, src_c),
                2 => (TEMPLATE_W - 1 - src_c, TEMPLATE_H - 1 - src_r),
                _ => (src_r, TEMPLATE_W - 1 - src_c),
            };
            let pos = map.grid_to_world(c, r);
            match ch {
                '#' => map.set(c, r, TileKind::Wall),
                'B' => map.set(c, r, TileKind::Barrier),
                'G' => map.set(c, r, TileKind::Glass),
                'D' => {
                    map.set(c, r, TileKind::DoorOpen);
                    door_tiles.push((c, r));
                }
                'E' => {
                    map.set(c, r, TileKind::ElectricPanel);
                    map.object_spawns.push(WorldObjectSpawn {
                        pos,
                        kind: WorldObjectKind::ElectricPanel { group_id: 1 },
                    });
                }
                'T' => {
                    map.set(c, r, TileKind::Floor);
                    let to_center = (Vec2::new(w as f32 * 0.5, h as f32 * 0.5) * tuning::TILE_SIZE
                        - pos)
                        .normalize_or_zero();
                    map.object_spawns.push(WorldObjectSpawn {
                        pos,
                        kind: WorldObjectKind::Turret {
                            facing: if to_center.length_squared() > 0.0 {
                                to_center
                            } else {
                                -Vec2::X
                            },
                        },
                    });
                }
                'C' => {
                    map.set(c, r, TileKind::Floor);
                    let to_center = (Vec2::new(w as f32 * 0.5, h as f32 * 0.5) * tuning::TILE_SIZE
                        - pos)
                        .normalize_or_zero();
                    map.object_spawns.push(WorldObjectSpawn {
                        pos,
                        kind: WorldObjectKind::Camera {
                            facing: if to_center.length_squared() > 0.0 {
                                to_center
                            } else {
                                -Vec2::Y
                            },
                        },
                    });
                }
                'K' => {
                    map.set(c, r, TileKind::Floor);
                    map.object_spawns.push(WorldObjectSpawn {
                        pos,
                        kind: WorldObjectKind::CoolantTank,
                    });
                }
                'P' => {
                    map.set(c, r, TileKind::Floor);
                    map.player_spawn = pos;
                }
                '1' | '2' | '3' | '4' => {
                    map.set(c, r, TileKind::Floor);
                    anchors.push((pos, ch));
                }
                _ => map.set(c, r, TileKind::Floor),
            }
        }
    }

    // Group adjacent interior `'D'` tiles into hackable DoorNode objects.
    let mut used = vec![false; door_tiles.len()];
    for i in 0..door_tiles.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut group = vec![door_tiles[i]];
        let mut head = 0;
        while head < group.len() {
            let (gc, gr) = group[head];
            head += 1;
            for j in 0..door_tiles.len() {
                if !used[j] {
                    let (nc, nr) = door_tiles[j];
                    if (gc as isize - nc as isize).abs() + (gr as isize - nr as isize).abs() == 1 {
                        used[j] = true;
                        group.push((nc, nr));
                    }
                }
            }
        }
        let sum: Vec2 = group
            .iter()
            .map(|&(c, r)| map.grid_to_world(c, r))
            .fold(Vec2::ZERO, |a, b| a + b);
        let center = sum / group.len().max(1) as f32;
        map.object_spawns.push(WorldObjectSpawn {
            pos: center,
            kind: WorldObjectKind::Door {
                tiles: group,
                start_open: true,
            },
        });
    }

    let _ = EnemyType::Scout;
    (map, anchors)
}
