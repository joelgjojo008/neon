use bevy::ecs::system::SystemParam;
use bevy::input::mouse::MouseWheel;
use bevy::prelude::*;
use rand::RngExt;

use crate::app::{CombatRng, SimSet};
use crate::combat::{ColliderRadius, DamageEvent, Faction, Health, SpawnProjectileRequest};
use crate::data::tuning;
use crate::data::weapons::{WeaponId, WeaponSpec};
use crate::enemies::Enemy;
use crate::game_state::ActiveRun;
use crate::hacking::{BreachState, EnergyPool};
use crate::player::{AimDirection, Player, PlayerInputState};
use crate::save::SaveData;
use crate::upgrades::RunModifiers;
use crate::world::TileMap;
use crate::world::objects::Turret;

/// Equipped weapons and live firing/charge/reload/heat state (§5.4).
#[derive(Component, Debug, Clone)]
pub struct WeaponLoadout {
    pub unlocked: Vec<WeaponId>,
    pub active_idx: usize,
    pub swap_timer: f32,
    pub fire_cooldown: f32,
    pub charge_timer: f32,
    pub charging: bool,
    pub shotgun_shells: u32,
    pub reload_timer: f32,
    pub smg_heat: f32,
    pub smg_overheat_timer: f32,
    pub smg_perfect_vent_timer: f32,
    pub smg_vent_buff_timer: f32,
    pub slug_mode: bool,
    pub twin_lance: bool,
    pub overheat_explosion: bool,
}

impl Default for WeaponLoadout {
    fn default() -> Self {
        Self {
            unlocked: vec![WeaponId::PulsePistol, WeaponId::ScatterShotgun],
            active_idx: 0,
            swap_timer: 0.0,
            fire_cooldown: 0.0,
            charge_timer: 0.0,
            charging: false,
            shotgun_shells: tuning::SHOTGUN_MAG_SIZE,
            reload_timer: 0.0,
            smg_heat: 0.0,
            smg_overheat_timer: 0.0,
            smg_perfect_vent_timer: 0.0,
            smg_vent_buff_timer: 0.0,
            slug_mode: false,
            twin_lance: false,
            overheat_explosion: false,
        }
    }
}

impl WeaponLoadout {
    /// Builds starting weapon loadout from meta unlocks (§9: Pistol + Shotgun always unlocked).
    pub fn from_save(save: &SaveData) -> Self {
        let mut unlocked = vec![WeaponId::PulsePistol, WeaponId::ScatterShotgun];
        if save.unlocks.smg_unlocked {
            unlocked.push(WeaponId::RapidSmg);
        }
        if save.unlocks.lance_unlocked {
            unlocked.push(WeaponId::EnergyLance);
        }
        Self {
            unlocked,
            ..Default::default()
        }
    }

    /// Returns the currently active `WeaponId`.
    pub fn active_weapon(&self) -> WeaponId {
        self.unlocked
            .get(self.active_idx)
            .copied()
            .unwrap_or(WeaponId::PulsePistol)
    }

    /// Returns normalized charge/heat gauge `0.0..=1.0` for UI display.
    pub fn charge_ratio(&self) -> f32 {
        match self.active_weapon() {
            WeaponId::PulsePistol => {
                (self.charge_timer / tuning::PISTOL_CHARGE_TIME).clamp(0.0, 1.0)
            }
            WeaponId::EnergyLance => {
                (self.charge_timer / tuning::LANCE_CHARGE_TIME).clamp(0.0, 1.0)
            }
            WeaponId::RapidSmg => self.smg_heat.clamp(0.0, 1.0),
            WeaponId::ScatterShotgun => {
                self.shotgun_shells as f32 / tuning::SHOTGUN_MAG_SIZE as f32
            }
        }
    }
}

/// Message emitted whenever the player fires a weapon (for SFX, muzzle flash, noise events).
#[derive(Message, Debug, Clone)]
pub struct WeaponFiredEvent {
    pub weapon: WeaponId,
    pub pos: Vec2,
    pub dir: Vec2,
    pub charged: bool,
}

/// Visual beam event emitted when Energy Lance fires (§5.4).
#[derive(Message, Debug, Clone)]
pub struct LanceBeamEvent {
    pub start: Vec2,
    pub end: Vec2,
}

/// Attaches `WeaponLoadout` to the player entity when a run starts.
pub fn attach_player_loadout(
    mut commands: Commands,
    save: Res<SaveData>,
    query: Query<Entity, (With<Player>, Without<WeaponLoadout>)>,
) {
    for ent in &query {
        commands.entity(ent).insert(WeaponLoadout::from_save(&save));
    }
}

/// Captures mouse scroll wheel weapon cycling into `PlayerInputState`.
pub fn poll_weapon_scroll(
    mut wheel: MessageReader<MouseWheel>,
    mut input: ResMut<PlayerInputState>,
    q: Query<&WeaponLoadout, With<Player>>,
) {
    if input.external_override {
        wheel.clear();
        return;
    }
    let Ok(loadout) = q.single() else {
        return;
    };
    let len = loadout.unlocked.len();
    if len <= 1 {
        return;
    }
    for ev in wheel.read() {
        if ev.y > 0.1 {
            input.weapon_slot_request = Some((loadout.active_idx + len - 1) % len);
        } else if ev.y < -0.1 {
            input.weapon_slot_request = Some((loadout.active_idx + 1) % len);
        }
    }
}

type LanceTargetTuple<'a> = (
    Entity,
    &'a Transform,
    &'a ColliderRadius,
    &'a Faction,
    Option<&'a Enemy>,
    Option<&'a Turret>,
    Option<&'a Health>,
);

#[derive(SystemParam)]
pub struct WeaponStepCtx<'w, 's> {
    time: Res<'w, Time>,
    input: ResMut<'w, PlayerInputState>,
    breach: Res<'w, BreachState>,
    energy: ResMut<'w, EnergyPool>,
    combat_rng: ResMut<'w, CombatRng>,
    map: Res<'w, TileMap>,
    mods: Option<Res<'w, RunModifiers>>,
    proj_writer: MessageWriter<'w, SpawnProjectileRequest>,
    fired_writer: MessageWriter<'w, WeaponFiredEvent>,
    lance_writer: MessageWriter<'w, LanceBeamEvent>,
    damage_writer: MessageWriter<'w, DamageEvent>,
    lance_targets: Query<'w, 's, LanceTargetTuple<'static>, Without<Player>>,
}

/// Steps all 4 weapons: cooldowns, charging, shotgun interruptible reload, SMG heat/perfect-vent, and Lance raycast.
pub fn update_player_weapons(
    mut ctx: WeaponStepCtx,
    mut query: Query<(&Transform, &AimDirection, &mut WeaponLoadout), With<Player>>,
) {
    let dt = ctx.time.delta_secs();
    let Ok((tf, aim, mut loadout)) = query.single_mut() else {
        return;
    };
    let fire_rate_mult = ctx.mods.as_ref().map_or(1.0, |m| m.fire_rate_mult);
    let crit_chance = ctx.mods.as_ref().map_or(0.0, |m| m.crit_chance);
    let bonus_pierce = ctx.mods.as_ref().map_or(0, |m| m.bonus_pierce);
    let pistol_charge_mult = ctx.mods.as_ref().map_or(1.0, |m| m.pistol_charge_mult);
    let bonus_pellets = ctx.mods.as_ref().map_or(0, |m| m.bonus_pellets);
    let knockback_mult = ctx.mods.as_ref().map_or(1.0, |m| m.knockback_mult);
    let smg_cool_mult = ctx.mods.as_ref().map_or(1.0, |m| m.smg_cool_mult);

    loadout.swap_timer = (loadout.swap_timer - dt).max(0.0);
    loadout.fire_cooldown = (loadout.fire_cooldown - dt).max(0.0);
    loadout.smg_overheat_timer = (loadout.smg_overheat_timer - dt).max(0.0);
    loadout.smg_perfect_vent_timer = (loadout.smg_perfect_vent_timer - dt).max(0.0);
    loadout.smg_vent_buff_timer = (loadout.smg_vent_buff_timer - dt).max(0.0);

    // Cool SMG passively when not actively firing SMG.
    if !(loadout.active_weapon() == WeaponId::RapidSmg && ctx.input.fire_held)
        && loadout.smg_overheat_timer <= 0.0
    {
        loadout.smg_heat =
            (loadout.smg_heat - tuning::SMG_HEAT_COOL_PER_SEC * smg_cool_mult * dt).max(0.0);
    }

    if let Some(slot) = ctx.input.weapon_slot_request.take()
        && slot < loadout.unlocked.len()
        && slot != loadout.active_idx
    {
        loadout.active_idx = slot;
        loadout.swap_timer = tuning::WEAPON_SWAP_TIME;
        loadout.charging = false;
        loadout.charge_timer = 0.0;
        loadout.reload_timer = 0.0;
    }

    if ctx.breach.active || loadout.swap_timer > 0.0 {
        return;
    }

    let weapon = loadout.active_weapon();
    let spec = WeaponSpec::get(weapon);
    let muzzle_pos = tf.translation.truncate() + aim.0 * 18.0;

    match weapon {
        WeaponId::PulsePistol => {
            if ctx.input.fire_held {
                if !loadout.charging && loadout.fire_cooldown <= 0.0 {
                    let is_crit = ctx.combat_rng.0.random_bool(crit_chance as f64);
                    fire_pistol_shot(
                        muzzle_pos,
                        aim.0,
                        false,
                        is_crit,
                        bonus_pierce,
                        knockback_mult,
                        &spec,
                        &mut ctx.proj_writer,
                        &mut ctx.fired_writer,
                    );
                    loadout.fire_cooldown = 1.0 / (spec.fire_rate * fire_rate_mult);
                    loadout.charging = true;
                    loadout.charge_timer = 0.0;
                } else if loadout.charging {
                    loadout.charge_timer += dt;
                }
            } else {
                if loadout.charging
                    && loadout.charge_timer >= tuning::PISTOL_CHARGE_TIME * pistol_charge_mult
                    && loadout.fire_cooldown <= 0.0
                {
                    fire_pistol_shot(
                        muzzle_pos,
                        aim.0,
                        true,
                        true,
                        bonus_pierce,
                        knockback_mult,
                        &spec,
                        &mut ctx.proj_writer,
                        &mut ctx.fired_writer,
                    );
                    loadout.fire_cooldown = 1.0 / (spec.fire_rate * fire_rate_mult);
                }
                loadout.charging = false;
                loadout.charge_timer = 0.0;
            }
        }
        WeaponId::ScatterShotgun => {
            // Interruptible per-shell reload (§5.4).
            if ctx.input.reload_pressed && loadout.shotgun_shells < tuning::SHOTGUN_MAG_SIZE {
                ctx.input.reload_pressed = false;
                if loadout.reload_timer <= 0.0 {
                    loadout.reload_timer = tuning::SHOTGUN_RELOAD_PER_SHELL;
                }
            }
            if loadout.reload_timer > 0.0 {
                if ctx.input.fire_held && loadout.shotgun_shells > 0 && loadout.fire_cooldown <= 0.0
                {
                    // Interrupt reload to fire loaded shells immediately!
                    loadout.reload_timer = 0.0;
                } else {
                    loadout.reload_timer -= dt;
                    if loadout.reload_timer <= 0.0 {
                        loadout.shotgun_shells =
                            (loadout.shotgun_shells + 1).min(tuning::SHOTGUN_MAG_SIZE);
                        if loadout.shotgun_shells < tuning::SHOTGUN_MAG_SIZE {
                            loadout.reload_timer = tuning::SHOTGUN_RELOAD_PER_SHELL;
                        }
                    }
                }
            } else if loadout.shotgun_shells == 0 {
                loadout.reload_timer = tuning::SHOTGUN_RELOAD_PER_SHELL;
            }

            if ctx.input.fire_held && loadout.shotgun_shells > 0 && loadout.fire_cooldown <= 0.0 {
                loadout.shotgun_shells -= 1;
                loadout.fire_cooldown = 1.0 / (spec.fire_rate * fire_rate_mult);
                if loadout.slug_mode {
                    ctx.proj_writer.write(SpawnProjectileRequest {
                        owner_faction: Faction::Player,
                        pos: muzzle_pos,
                        vel: aim.0 * (spec.projectile_speed * 1.25),
                        radius: 7.0,
                        damage: tuning::SHOTGUN_PELLET_DAMAGE * tuning::SHOTGUN_PELLETS as f32,
                        knockback: tuning::SHOTGUN_KNOCKBACK * 1.3 * knockback_mult,
                        pierce: 1 + bonus_pierce,
                        lifetime: 0.9,
                        is_crit: true,
                        is_charged: false,
                    });
                } else {
                    let pellets = tuning::SHOTGUN_PELLETS + bonus_pellets;
                    let half_spread = tuning::SHOTGUN_SPREAD_DEG.to_radians() * 0.5;
                    for i in 0..pellets {
                        let t = i as f32 / (pellets - 1).max(1) as f32;
                        let base_ang = (t * 2.0 - 1.0) * half_spread;
                        let jitter = ctx.combat_rng.0.random_range(-0.04f32..=0.04);
                        let dir = Vec2::from_angle(base_ang + jitter).rotate(aim.0);
                        let is_crit = ctx.combat_rng.0.random_bool(crit_chance as f64);
                        ctx.proj_writer.write(SpawnProjectileRequest {
                            owner_faction: Faction::Player,
                            pos: muzzle_pos,
                            vel: dir * spec.projectile_speed,
                            radius: spec.radius,
                            damage: if is_crit {
                                tuning::SHOTGUN_PELLET_DAMAGE * 2.0
                            } else {
                                tuning::SHOTGUN_PELLET_DAMAGE
                            },
                            knockback: tuning::SHOTGUN_KNOCKBACK * knockback_mult,
                            pierce: bonus_pierce,
                            lifetime: 0.45,
                            is_crit,
                            is_charged: false,
                        });
                    }
                }
                ctx.fired_writer.write(WeaponFiredEvent {
                    weapon,
                    pos: muzzle_pos,
                    dir: aim.0,
                    charged: false,
                });
            }
        }
        WeaponId::RapidSmg => {
            if ctx.input.reload_pressed {
                ctx.input.reload_pressed = false;
                if loadout.smg_overheat_timer > 0.0 && loadout.smg_perfect_vent_timer > 0.0 {
                    // Perfect vent clears overheat lock and grants fire-rate boost (§5.4)!
                    loadout.smg_overheat_timer = 0.0;
                    loadout.smg_heat = 0.0;
                    loadout.smg_vent_buff_timer = 2.5 * smg_cool_mult;
                } else if loadout.smg_heat > 0.1 && loadout.smg_overheat_timer <= 0.0 {
                    loadout.smg_heat = (loadout.smg_heat - 0.45 * smg_cool_mult).max(0.0);
                }
            }
            if loadout.smg_overheat_timer <= 0.0
                && ctx.input.fire_held
                && loadout.fire_cooldown <= 0.0
            {
                let rate = if loadout.smg_vent_buff_timer > 0.0 {
                    spec.fire_rate * 1.35 * fire_rate_mult
                } else {
                    spec.fire_rate * fire_rate_mult
                };
                loadout.fire_cooldown = 1.0 / rate;
                let spread = ctx.combat_rng.0.random_range(-0.08f32..=0.08);
                let dir = Vec2::from_angle(spread).rotate(aim.0);
                let is_crit = ctx.combat_rng.0.random_bool(crit_chance as f64);
                ctx.proj_writer.write(SpawnProjectileRequest {
                    owner_faction: Faction::Player,
                    pos: muzzle_pos,
                    vel: dir * spec.projectile_speed,
                    radius: spec.radius,
                    damage: if is_crit {
                        spec.damage * 2.0
                    } else {
                        spec.damage
                    },
                    knockback: 22.0 * knockback_mult,
                    pierce: bonus_pierce,
                    lifetime: 0.85,
                    is_crit,
                    is_charged: false,
                });
                ctx.fired_writer.write(WeaponFiredEvent {
                    weapon,
                    pos: muzzle_pos,
                    dir,
                    charged: false,
                });
                loadout.smg_heat = (loadout.smg_heat + tuning::SMG_HEAT_PER_SHOT).min(1.0);
                if loadout.smg_heat >= 1.0 {
                    loadout.smg_overheat_timer = tuning::SMG_OVERHEAT_LOCK
                        + if loadout.overheat_explosion { 0.4 } else { 0.0 };
                    loadout.smg_perfect_vent_timer = tuning::SMG_PERFECT_VENT_WINDOW;
                    if loadout.overheat_explosion {
                        let p_pos = tf.translation.truncate();
                        for (ent, t_tf, _, &t_fac, _, _, hp_opt) in &ctx.lance_targets {
                            if t_fac == Faction::Enemy
                                && !hp_opt.is_some_and(Health::is_dead)
                                && t_tf.translation.truncate().distance(p_pos) <= 130.0
                            {
                                ctx.damage_writer.write(DamageEvent {
                                    target: ent,
                                    amount: 50.0,
                                    source_pos: p_pos,
                                    knockback: 220.0,
                                    is_crit: true,
                                    pierce_shield: false,
                                    attacker_faction: Faction::Player,
                                    cause_label: "Volatile Thermal Vent",
                                });
                            }
                        }
                    }
                }
            }
        }
        WeaponId::EnergyLance => {
            if ctx.input.fire_held && loadout.fire_cooldown <= 0.0 {
                if ctx.energy.current >= tuning::LANCE_ENERGY_COST {
                    loadout.charging = true;
                    loadout.charge_timer += dt;
                    if loadout.charge_timer >= tuning::LANCE_CHARGE_TIME {
                        fire_energy_lance(muzzle_pos, aim.0, &mut loadout, &mut ctx);
                    }
                }
            } else {
                loadout.charging = false;
                loadout.charge_timer = 0.0;
            }
        }
    }
}

fn fire_energy_lance(start: Vec2, dir: Vec2, loadout: &mut WeaponLoadout, ctx: &mut WeaponStepCtx) {
    ctx.energy.current = (ctx.energy.current - tuning::LANCE_ENERGY_COST).max(0.0);
    loadout.fire_cooldown = tuning::LANCE_COOLDOWN;
    loadout.charging = false;
    loadout.charge_timer = 0.0;

    let beams: &[Vec2] = if loadout.twin_lance {
        // Compute rotated twin beams when Twin Lance upgrade is active.
        let _ = 0;
        &[dir]
    } else {
        &[dir]
    };
    let beam_angles: Vec<Vec2> = if loadout.twin_lance {
        vec![
            Vec2::from_angle(0.07).rotate(dir),
            Vec2::from_angle(-0.07).rotate(dir),
        ]
    } else {
        beams.to_vec()
    };
    let dmg_scale = if loadout.twin_lance { 0.65 } else { 1.0 };

    for beam_dir in beam_angles {
        let mut end = start + beam_dir * tuning::LANCE_RANGE;
        let step = 12.0;
        let steps = (tuning::LANCE_RANGE / step) as usize;
        for i in 1..=steps {
            let p = start + beam_dir * (i as f32 * step);
            if ctx.map.point_blocked(p) {
                end = p;
                break;
            }
        }
        let seg = end - start;
        let seg_len = seg.length().max(1.0);
        let seg_dir = seg / seg_len;

        for (ent, t_tf, t_rad, &t_fac, enemy_opt, turret_opt, hp_opt) in &ctx.lance_targets {
            if t_fac == Faction::Player || hp_opt.is_some_and(Health::is_dead) {
                continue;
            }
            let pos = t_tf.translation.truncate();
            let rel = pos - start;
            let proj = rel.dot(seg_dir);
            if proj < 0.0 || proj > seg_len {
                continue;
            }
            let perp = (rel - seg_dir * proj).length();
            if perp <= t_rad.0 + 10.0 {
                let has_shield = hp_opt.is_some_and(|h| h.shield > 0.0);
                let anti_armor = if has_shield || turret_opt.is_some() {
                    tuning::LANCE_BONUS_SHIELD_TURRET
                } else {
                    1.0
                };
                let _ = enemy_opt;
                ctx.damage_writer.write(DamageEvent {
                    target: ent,
                    amount: tuning::LANCE_DAMAGE * anti_armor * dmg_scale,
                    source_pos: start,
                    knockback: 160.0,
                    is_crit: true,
                    pierce_shield: false,
                    attacker_faction: Faction::Player,
                    cause_label: "Energy Lance",
                });
            }
        }
        ctx.lance_writer.write(LanceBeamEvent { start, end });
    }

    ctx.fired_writer.write(WeaponFiredEvent {
        weapon: WeaponId::EnergyLance,
        pos: start,
        dir,
        charged: true,
    });
}

#[allow(clippy::too_many_arguments)]
fn fire_pistol_shot(
    pos: Vec2,
    dir: Vec2,
    charged: bool,
    is_crit: bool,
    bonus_pierce: u32,
    knockback_mult: f32,
    spec: &WeaponSpec,
    proj_writer: &mut MessageWriter<SpawnProjectileRequest>,
    fired_writer: &mut MessageWriter<WeaponFiredEvent>,
) {
    let base_dmg = if charged {
        spec.damage * tuning::PISTOL_CHARGE_MULT
    } else if is_crit {
        spec.damage * 2.0
    } else {
        spec.damage
    };
    let pierce = if charged {
        tuning::PISTOL_CHARGE_PIERCE + bonus_pierce
    } else {
        bonus_pierce
    };
    let radius = if charged {
        spec.radius * 1.45
    } else {
        spec.radius
    };

    proj_writer.write(SpawnProjectileRequest {
        owner_faction: Faction::Player,
        pos,
        vel: dir.normalize_or_zero() * spec.projectile_speed,
        radius,
        damage: base_dmg,
        knockback: (if charged { 140.0 } else { 40.0 }) * knockback_mult,
        pierce,
        lifetime: tuning::PISTOL_PROJECTILE_LIFETIME,
        is_crit: charged || is_crit,
        is_charged: charged,
    });
    fired_writer.write(WeaponFiredEvent {
        weapon: spec.id,
        pos,
        dir,
        charged,
    });
}

/// Weapons plugin managing loadouts, weapon switching, and all 4 firing models.
pub struct WeaponsPlugin;

impl Plugin for WeaponsPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<WeaponFiredEvent>()
            .add_message::<LanceBeamEvent>()
            .add_systems(
                OnEnter(ActiveRun),
                attach_player_loadout.after(crate::player::spawn_player_on_run_enter),
            )
            .add_systems(
                Update,
                poll_weapon_scroll
                    .run_if(resource_exists::<Messages<MouseWheel>>)
                    .after(crate::player::poll_hardware_input),
            )
            .add_systems(
                FixedUpdate,
                update_player_weapons
                    .in_set(SimSet::Input)
                    .after(crate::player::poll_hardware_input),
            );
    }
}
