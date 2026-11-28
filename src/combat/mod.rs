use std::collections::HashMap;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rand::RngExt;

use crate::app::{CombatRng, SimSet};
use crate::data::enemies::{EnemyParams, EnemyType};
use crate::data::tuning;
use crate::game_state::{ActiveRun, GameState, RunOutcome, RunSession, run_cleanup};
use crate::hacking::{ChainKind, ChainTracker, Revealed};
use crate::player::{DashState, Player, PostHitGrace};
use crate::upgrades::RunModifiers;
use crate::world::TileMap;

/// Combat allegiance used for projectile hit filtering and friendly fire rules.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Faction {
    Player,
    Enemy,
    Neutral,
}

/// Circular collision radius in world pixels.
#[derive(Component, Debug, Clone, Copy)]
pub struct ColliderRadius(pub f32);

/// Health and shield values for player, enemies, and boss.
#[derive(Component, Debug, Clone)]
pub struct Health {
    pub current: f32,
    pub max: f32,
    pub shield: f32,
    pub max_shield: f32,
}

impl Health {
    pub fn new(max_hp: f32, max_shield: f32) -> Self {
        Self {
            current: max_hp,
            max: max_hp,
            shield: max_shield,
            max_shield,
        }
    }

    pub fn is_dead(&self) -> bool {
        self.current <= 0.0
    }
}

/// Message emitted to apply damage to a target entity.
#[derive(Message, Debug, Clone)]
pub struct DamageEvent {
    pub target: Entity,
    pub amount: f32,
    pub source_pos: Vec2,
    pub knockback: f32,
    pub is_crit: bool,
    pub pierce_shield: bool,
    pub attacker_faction: Faction,
    pub cause_label: &'static str,
}

/// Message emitted whenever an entity actually takes damage (for SFX, shake, sparks).
#[derive(Message, Debug, Clone)]
pub struct HitEvent {
    pub target: Entity,
    pub pos: Vec2,
    pub amount: f32,
    pub is_crit: bool,
    pub target_faction: Faction,
    pub source_pos: Vec2,
}

/// Message emitted when an entity dies.
#[derive(Message, Debug, Clone)]
pub struct DeathEvent {
    pub entity: Entity,
    pub pos: Vec2,
    pub faction: Faction,
    pub enemy_type: Option<EnemyType>,
}

/// Pooled projectile entity state (§5.5 / §13).
#[derive(Component, Debug, Clone)]
pub struct Projectile {
    pub active: bool,
    pub owner_faction: Faction,
    pub pos: Vec2,
    pub vel: Vec2,
    pub radius: f32,
    pub damage: f32,
    pub knockback: f32,
    pub pierce_left: u32,
    pub lifetime: f32,
    pub is_crit: bool,
    pub is_charged: bool,
    pub hit_entities: Vec<Entity>,
}

impl Default for Projectile {
    fn default() -> Self {
        Self {
            active: false,
            owner_faction: Faction::Player,
            pos: Vec2::ZERO,
            vel: Vec2::ZERO,
            radius: 5.0,
            damage: 10.0,
            knockback: 0.0,
            pierce_left: 0,
            lifetime: 0.0,
            is_crit: false,
            is_charged: false,
            hit_entities: Vec::new(),
        }
    }
}

/// Pool tracking reusable projectile entities capped at `MAX_PROJECTILES`.
#[derive(Resource, Debug, Default)]
pub struct ProjectilePool {
    pub entities: Vec<Entity>,
}

type SpatialBucket = Vec<(Entity, Vec2, f32, Faction)>;

/// Reusable 2D spatial hash grid for O(1)-ish collision and perception lookups (§13).
#[derive(Resource, Debug, Default)]
pub struct SpatialHash {
    pub cell_size: f32,
    buckets: HashMap<(i32, i32), SpatialBucket>,
}

impl SpatialHash {
    pub fn with_cell_size(cell_size: f32) -> Self {
        Self {
            cell_size,
            buckets: HashMap::with_capacity(128),
        }
    }

    fn cell_of(&self, pos: Vec2) -> (i32, i32) {
        (
            (pos.x / self.cell_size).floor() as i32,
            (pos.y / self.cell_size).floor() as i32,
        )
    }

    /// Clears bucket vectors without deallocating capacity.
    pub fn clear(&mut self) {
        for bucket in self.buckets.values_mut() {
            bucket.clear();
        }
    }

    /// Inserts a collidable actor into its grid cell.
    pub fn insert(&mut self, entity: Entity, pos: Vec2, radius: f32, faction: Faction) {
        let cell = self.cell_of(pos);
        self.buckets
            .entry(cell)
            .or_insert_with(|| Vec::with_capacity(8))
            .push((entity, pos, radius, faction));
    }

    /// Invokes `visitor` for all entries in the 3x3 cell neighborhood around `pos`.
    pub fn query_nearby(
        &self,
        pos: Vec2,
        mut visitor: impl FnMut(Entity, Vec2, f32, Faction) -> bool,
    ) {
        let (cx, cy) = self.cell_of(pos);
        for dy in -1..=1 {
            for dx in -1..=1 {
                if let Some(bucket) = self.buckets.get(&(cx + dx, cy + dy)) {
                    for &(ent, e_pos, e_rad, fac) in bucket {
                        if !visitor(ent, e_pos, e_rad, fac) {
                            return;
                        }
                    }
                }
            }
        }
    }
}

/// Request to spawn a pooled projectile.
#[derive(Message, Debug, Clone)]
pub struct SpawnProjectileRequest {
    pub owner_faction: Faction,
    pub pos: Vec2,
    pub vel: Vec2,
    pub radius: f32,
    pub damage: f32,
    pub knockback: f32,
    pub pierce: u32,
    pub lifetime: f32,
    pub is_crit: bool,
    pub is_charged: bool,
}

/// Resets pool book-keeping on entering a run (actual entities are auto-despawned via `RunCleanup`).
pub fn reset_projectile_pool(mut pool: ResMut<ProjectilePool>, mut hash: ResMut<SpatialHash>) {
    pool.entities.clear();
    hash.buckets.clear();
}

/// Rebuilds the spatial hash from living actors with `Health` and `ColliderRadius`.
pub fn rebuild_spatial_hash(
    mut hash: ResMut<SpatialHash>,
    query: Query<(Entity, &Transform, &ColliderRadius, &Faction, &Health)>,
) {
    hash.clear();
    for (entity, tf, rad, &faction, hp) in &query {
        if !hp.is_dead() {
            hash.insert(entity, tf.translation.truncate(), rad.0, faction);
        }
    }
}

/// Handles `SpawnProjectileRequest` messages using the capped `ProjectilePool`.
pub fn spawn_projectiles_from_requests(
    mut commands: Commands,
    mut requests: MessageReader<SpawnProjectileRequest>,
    mut pool: ResMut<ProjectilePool>,
    mut proj_q: Query<(&mut Projectile, &mut Transform)>,
) {
    for req in requests.read() {
        let mut reused = false;
        for &ent in &pool.entities {
            if let Ok((mut proj, mut tf)) = proj_q.get_mut(ent)
                && !proj.active
            {
                proj.active = true;
                proj.owner_faction = req.owner_faction;
                proj.pos = req.pos;
                proj.vel = req.vel;
                proj.radius = req.radius;
                proj.damage = req.damage;
                proj.knockback = req.knockback;
                proj.pierce_left = req.pierce;
                proj.lifetime = req.lifetime;
                proj.is_crit = req.is_crit;
                proj.is_charged = req.is_charged;
                proj.hit_entities.clear();
                tf.translation = req.pos.extend(12.0);
                reused = true;
                break;
            }
        }

        if !reused && pool.entities.len() < tuning::MAX_PROJECTILES {
            let ent = commands
                .spawn((
                    Projectile {
                        active: true,
                        owner_faction: req.owner_faction,
                        pos: req.pos,
                        vel: req.vel,
                        radius: req.radius,
                        damage: req.damage,
                        knockback: req.knockback,
                        pierce_left: req.pierce,
                        lifetime: req.lifetime,
                        is_crit: req.is_crit,
                        is_charged: req.is_charged,
                        hit_entities: Vec::new(),
                    },
                    Transform::from_translation(req.pos.extend(12.0)),
                    run_cleanup(),
                ))
                .id();
            pool.entities.push(ent);
        }
    }
}

/// Steps active pooled projectiles, checks tile walls and spatial-hashed targets, and emits damage.
pub fn step_projectiles(
    time: Res<Time>,
    map: Res<TileMap>,
    hash: Res<SpatialHash>,
    mut proj_q: Query<(&mut Projectile, &mut Transform)>,
    mut damage_writer: MessageWriter<DamageEvent>,
) {
    let dt = time.delta_secs();
    for (mut proj, mut tf) in &mut proj_q {
        if !proj.active {
            continue;
        }
        proj.lifetime -= dt;
        if proj.lifetime <= 0.0 {
            proj.active = false;
            continue;
        }

        let next_pos = proj.pos + proj.vel * dt;
        if map.point_blocked(next_pos) {
            proj.active = false;
            continue;
        }
        proj.pos = next_pos;
        tf.translation.x = next_pos.x;
        tf.translation.y = next_pos.y;

        let owner_fac = proj.owner_faction;
        let p_pos = proj.pos;
        let p_rad = proj.radius;
        let mut hit_target: Option<Entity> = None;

        hash.query_nearby(p_pos, |ent, e_pos, e_rad, e_fac| {
            // Friendly fire rule (§5.5): player shots don't hit player; enemy shots don't hit player allies?
            // Wait: enemy shots hit Player (and hacked allies), player shots hit Enemy.
            let valid_target = match owner_fac {
                Faction::Player => e_fac == Faction::Enemy || e_fac == Faction::Neutral,
                Faction::Enemy => e_fac == Faction::Player,
                Faction::Neutral => e_fac != Faction::Neutral,
            };
            if !valid_target || proj.hit_entities.contains(&ent) {
                return true;
            }
            let r_sum = p_rad + e_rad;
            if p_pos.distance_squared(e_pos) <= r_sum * r_sum {
                hit_target = Some(ent);
                return false;
            }
            true
        });

        if let Some(target) = hit_target {
            proj.hit_entities.push(target);
            damage_writer.write(DamageEvent {
                target,
                amount: proj.damage,
                source_pos: p_pos - proj.vel.normalize_or_zero() * 12.0,
                knockback: proj.knockback,
                is_crit: proj.is_crit,
                pierce_shield: false,
                attacker_faction: owner_fac,
                cause_label: "Projectile impact",
            });
            if proj.pierce_left > 0 {
                proj.pierce_left -= 1;
            } else {
                proj.active = false;
            }
        }
    }
}

type DamageTargetTuple<'a> = (
    &'a mut Health,
    &'a mut Transform,
    &'a Faction,
    &'a ColliderRadius,
    Option<&'a DashState>,
    Option<&'a mut PostHitGrace>,
    Option<&'a crate::enemies::Enemy>,
    Option<&'a Revealed>,
);

#[derive(SystemParam)]
pub struct DamageOutcomeCtx<'w> {
    hit_writer: MessageWriter<'w, HitEvent>,
    death_writer: MessageWriter<'w, DeathEvent>,
    next_state: ResMut<'w, NextState<GameState>>,
    session: ResMut<'w, RunSession>,
    combat_rng: ResMut<'w, CombatRng>,
    map: Res<'w, TileMap>,
    chains: ResMut<'w, ChainTracker>,
    mods: Option<Res<'w, RunModifiers>>,
}

/// Applies `DamageEvent`s respecting player dash i-frames and post-hit grace, and emits `HitEvent`/`DeathEvent`.
pub fn apply_damage_events(
    mut commands: Commands,
    mut damage_reader: MessageReader<DamageEvent>,
    mut ctx: DamageOutcomeCtx,
    mut targets: Query<DamageTargetTuple>,
) {
    for ev in damage_reader.read() {
        let Ok((mut hp, mut tf, &faction, radius, dash_opt, grace_opt, enemy_opt, revealed_opt)) =
            targets.get_mut(ev.target)
        else {
            continue;
        };
        if hp.is_dead() {
            continue;
        }

        // Player i-frames and post-hit grace check (§5.2 / §5.3).
        if faction == Faction::Player {
            if let Some(dash) = dash_opt
                && dash.is_invulnerable()
            {
                continue;
            }
            if let Some(mut grace) = grace_opt {
                if grace.remaining > 0.0 {
                    continue;
                }
                grace.remaining = tuning::PLAYER_POST_HIT_GRACE;
            }
        }

        let pos = tf.translation.truncate();
        let mut remaining_dmg = ev.amount.max(0.0);
        if faction == Faction::Player
            && let Some(mods) = ctx.mods.as_ref()
        {
            remaining_dmg *= mods.incoming_damage_mult;
        }
        if ev.attacker_faction == Faction::Player
            && faction != Faction::Player
            && let Some(mods) = ctx.mods.as_ref()
        {
            remaining_dmg *= mods.weapon_damage_mult;
            if hp.shield > 0.0 {
                remaining_dmg *= mods.shield_armor_bonus_mult;
            }
        }

        // Tank 70% frontal armor mitigation (§6.4 / §15).
        if let Some(enemy) = enemy_opt {
            let params = EnemyParams::for_type(enemy.kind);
            if params.frontal_armor > 0.0 {
                let to_attacker = (ev.source_pos - pos).normalize_or_zero();
                if enemy.facing.dot(to_attacker) > 0.35 {
                    remaining_dmg *= 1.0 - params.frontal_armor;
                }
            }
        }

        // Chain #5: Revealed enemies take +25% damage from precision/charged/Lance hits (§4.4).
        if revealed_opt.is_some()
            && ev.attacker_faction == Faction::Player
            && (ev.is_crit || ev.pierce_shield)
        {
            remaining_dmg *= tuning::LANCE_BONUS_REVEALED;
            ctx.chains.trigger(ChainKind::RevealPrecisionHit, pos);
        }

        if !ev.pierce_shield && hp.shield > 0.0 {
            let absorbed = hp.shield.min(remaining_dmg);
            hp.shield -= absorbed;
            remaining_dmg -= absorbed;
        }
        hp.current = (hp.current - remaining_dmg).max(0.0);

        if ev.knockback > 0.0 {
            let push_dir = (pos - ev.source_pos).normalize_or_zero();
            let pushed = ctx
                .map
                .resolve_circle_collision(pos + push_dir * (ev.knockback * 0.08), radius.0);
            tf.translation.x = pushed.x;
            tf.translation.y = pushed.y;
        }

        ctx.hit_writer.write(HitEvent {
            target: ev.target,
            pos,
            amount: ev.amount,
            is_crit: ev.is_crit,
            target_faction: faction,
            source_pos: ev.source_pos,
        });

        if hp.is_dead() {
            let enemy_type = enemy_opt.map(|e| e.kind);
            ctx.death_writer.write(DeathEvent {
                entity: ev.target,
                pos,
                faction,
                enemy_type,
            });
            match faction {
                Faction::Player => {
                    ctx.session.cause_of_death = Some(ev.cause_label.to_owned());
                    ctx.session.outcome = Some(RunOutcome::Defeat);
                    ctx.session.fragments_earned = ((ctx.session.fragments_earned as f32)
                        * tuning::FRAG_DEATH_PAYOUT_RATIO)
                        .floor() as u64;
                    ctx.next_state.set_if_different(GameState::GameOver);
                }
                Faction::Enemy => {
                    ctx.session.kills += 1;
                    let frag_bonus = ctx
                        .combat_rng
                        .0
                        .random_range(tuning::FRAG_KILL_MIN..=tuning::FRAG_KILL_MAX);
                    ctx.session.fragments_earned += frag_bonus;
                    commands.entity(ev.target).despawn();
                }
                Faction::Neutral => {
                    commands.entity(ev.target).despawn();
                }
            }
        }
    }
}

/// Medkit/repair pickup restoring player integrity.
#[derive(Component, Debug, Clone)]
pub struct RepairPickup {
    pub heal_amount: f32,
}

fn collect_repair_pickups(
    mut commands: Commands,
    mods: Option<Res<RunModifiers>>,
    mut player_q: Query<(&Transform, &mut Health), With<Player>>,
    pickups: Query<(Entity, &Transform, &RepairPickup), Without<Player>>,
) {
    let Ok((p_tf, mut hp)) = player_q.single_mut() else {
        return;
    };
    let heal_mult = mods.as_ref().map_or(1.0, |m| m.healing_mult);
    let p_pos = p_tf.translation.truncate();
    for (ent, tf, patch) in &pickups {
        if tf.translation.truncate().distance(p_pos) <= 34.0 && hp.current < hp.max {
            hp.current = (hp.current + patch.heal_amount * heal_mult).min(hp.max);
            commands.entity(ent).despawn();
        }
    }
}

/// Combat plugin registering collision, pooled projectiles, and damage resolution.
pub struct CombatPlugin;

impl Plugin for CombatPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<DamageEvent>()
            .add_message::<HitEvent>()
            .add_message::<DeathEvent>()
            .add_message::<SpawnProjectileRequest>()
            .init_resource::<ProjectilePool>()
            .insert_resource(SpatialHash::with_cell_size(tuning::SPATIAL_CELL_SIZE))
            .add_systems(OnEnter(ActiveRun), reset_projectile_pool)
            .add_systems(OnExit(ActiveRun), reset_projectile_pool)
            .add_systems(
                FixedUpdate,
                (
                    rebuild_spatial_hash,
                    spawn_projectiles_from_requests,
                    step_projectiles,
                    apply_damage_events,
                    collect_repair_pickups,
                )
                    .chain()
                    .in_set(SimSet::CombatCollision),
            );
    }
}
