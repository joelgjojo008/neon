use std::cmp::Ordering;
use std::collections::BinaryHeap;

use bevy::prelude::*;

use crate::world::TileMap;

/// Per-enemy cached A* path state invalidated automatically when `TileMap.nav_version` changes.
#[derive(Component, Debug, Clone, Default)]
pub struct NavPath {
    pub waypoints: Vec<Vec2>,
    pub next_idx: usize,
    pub nav_version: u64,
    pub goal_cell: Option<(usize, usize)>,
    pub recalc_cooldown: f32,
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct AStarNode {
    cost: u32,
    est: u32,
    col: usize,
    row: usize,
}

impl Ord for AStarNode {
    fn cmp(&self, other: &Self) -> Ordering {
        (other.cost + other.est)
            .cmp(&(self.cost + self.est))
            .then_with(|| other.cost.cmp(&self.cost))
    }
}

impl PartialOrd for AStarNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Computes a grid A* path from `from` to `to` avoiding walls, closed doors, and optionally hazard tiles.
pub fn compute_grid_path(
    map: &TileMap,
    from: Vec2,
    to: Vec2,
    hovers: bool,
    hazard_cells: &[(usize, usize)],
) -> Option<Vec<Vec2>> {
    let start = map.world_to_grid(from)?;
    let goal = map.world_to_grid(to)?;
    if start == goal {
        return Some(vec![to]);
    }

    let len = map.width * map.height;
    let mut g_score = vec![u32::MAX; len];
    let mut came_from = vec![usize::MAX; len];
    let mut heap = BinaryHeap::new();

    let start_idx = start.1 * map.width + start.0;
    let goal_idx = goal.1 * map.width + goal.0;
    g_score[start_idx] = 0;
    heap.push(AStarNode {
        cost: 0,
        est: heuristic(start, goal),
        col: start.0,
        row: start.1,
    });

    while let Some(cur) = heap.pop() {
        let cur_idx = cur.row * map.width + cur.col;
        if cur_idx == goal_idx {
            let mut path = Vec::new();
            let mut idx = goal_idx;
            while idx != start_idx && idx != usize::MAX {
                let c = idx % map.width;
                let r = idx / map.width;
                path.push(map.grid_to_world(c, r));
                idx = came_from[idx];
            }
            path.reverse();
            return Some(path);
        }
        if cur.cost > g_score[cur_idx] {
            continue;
        }

        for (dc, dr, step_cost) in [
            (-1isize, 0isize, 10u32),
            (1, 0, 10),
            (0, -1, 10),
            (0, 1, 10),
            (-1, -1, 14),
            (1, -1, 14),
            (-1, 1, 14),
            (1, 1, 14),
        ] {
            let nc = cur.col as isize + dc;
            let nr = cur.row as isize + dr;
            if nc < 0 || nr < 0 || nc >= map.width as isize || nr >= map.height as isize {
                continue;
            }
            let (nu, nv) = (nc as usize, nr as usize);
            let tile = map.get(nc, nr);
            let blocked = if hovers {
                matches!(
                    tile,
                    crate::world::TileKind::Void
                        | crate::world::TileKind::Wall
                        | crate::world::TileKind::DoorClosed
                )
            } else {
                tile.blocks_movement()
            };
            if blocked {
                continue;
            }
            // Prevent diagonal corner clipping across wall corners.
            if dc != 0
                && dr != 0
                && (map
                    .get(cur.col as isize + dc, cur.row as isize)
                    .blocks_movement()
                    || map
                        .get(cur.col as isize, cur.row as isize + dr)
                        .blocks_movement())
            {
                continue;
            }

            let hazard_penalty = if !hovers && hazard_cells.contains(&(nu, nv)) {
                120
            } else {
                0
            };
            let next_cost = cur.cost + step_cost + hazard_penalty;
            let next_idx = nv * map.width + nu;
            if next_cost < g_score[next_idx] {
                g_score[next_idx] = next_cost;
                came_from[next_idx] = cur_idx;
                heap.push(AStarNode {
                    cost: next_cost,
                    est: heuristic((nu, nv), goal),
                    col: nu,
                    row: nv,
                });
            }
        }
    }
    None
}

fn heuristic(a: (usize, usize), b: (usize, usize)) -> u32 {
    let dx = a.0.abs_diff(b.0) as u32;
    let dy = a.1.abs_diff(b.1) as u32;
    10 * (dx + dy)
}
