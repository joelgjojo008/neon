use bevy::prelude::*;

use crate::app::SimSet;
use crate::combat::{Faction, SpawnProjectileRequest};
use crate::data::tuning;
use crate::data::weapons::{WeaponId, WeaponSpec};
use crate::game_state::ActiveRun;
use crate::hacking::BreachState;
use crate::player::{AimDirection, Player, PlayerInputState};

/// Equipped weapons and live firing/charge/reload/heat state.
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
}

impl Default for WeaponLoadout {
    fn default() -> Self {
        Self {
            unlocked: vec![WeaponId::PulsePistol],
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
        }
    }
}

impl WeaponLoadout {
    /// Returns the currently active `WeaponId`.
    pub fn active_weapon(&self) -> WeaponId {
        self.unlocked
            .get(self.active_idx)
            .copied()
            .unwrap_or(WeaponId::PulsePistol)
    }

    /// Returns normalized charge progress `0.0..=1.0` for UI display.
    pub fn charge_ratio(&self) -> f32 {
        match self.active_weapon() {
            WeaponId::PulsePistol => (self.charge_timer / tuning::PISTOL_CHARGE_TIME).clamp(0.0, 1.0),
            WeaponId::EnergyLance => (self.charge_timer / tuning::LANCE_CHARGE_TIME).clamp(0.0, 1.0),
            _ => 0.0,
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

/// Attaches `WeaponLoadout` to the player entity when a run starts.
pub fn attach_player_loadout(
    mut commands: Commands,
    query: Query<Entity, (With<Player>, Without<WeaponLoadout>)>,
) {
    for ent in &query {
        commands.entity(ent).insert(WeaponLoadout::default());
    }
}

/// Steps weapon cooldowns, charging, swapping, and projectile emission in `FixedUpdate`.
pub fn update_player_weapons(
    time: Res<Time>,
    input: Res<PlayerInputState>,
    breach: Res<BreachState>,
    mut query: Query<(&Transform, &AimDirection, &mut WeaponLoadout), With<Player>>,
    mut proj_writer: MessageWriter<SpawnProjectileRequest>,
    mut fired_writer: MessageWriter<WeaponFiredEvent>,
) {
    if breach.active {
        return;
    }
    let dt = time.delta_secs();
    let Ok((tf, aim, mut loadout)) = query.single_mut() else {
        return;
    };

    loadout.swap_timer = (loadout.swap_timer - dt).max(0.0);
    loadout.fire_cooldown = (loadout.fire_cooldown - dt).max(0.0);

    if let Some(slot) = input.weapon_slot_request
        && slot < loadout.unlocked.len()
        && slot != loadout.active_idx
    {
        loadout.active_idx = slot;
        loadout.swap_timer = tuning::WEAPON_SWAP_TIME;
        loadout.charging = false;
        loadout.charge_timer = 0.0;
    }

    if loadout.swap_timer > 0.0 {
        return;
    }

    let weapon = loadout.active_weapon();
    let spec = WeaponSpec::get(weapon);
    let muzzle_pos = tf.translation.truncate() + aim.0 * 18.0;

    if weapon == WeaponId::PulsePistol {
        if input.fire_held {
            if !loadout.charging && loadout.fire_cooldown <= 0.0 {
                // Quick tap fires immediately at start; continuing to hold charges next shot.
                fire_pistol_shot(
                    muzzle_pos,
                    aim.0,
                    false,
                    &spec,
                    &mut proj_writer,
                    &mut fired_writer,
                );
                loadout.fire_cooldown = 1.0 / spec.fire_rate;
                loadout.charging = true;
                loadout.charge_timer = 0.0;
            } else if loadout.charging {
                loadout.charge_timer += dt;
            }
        } else {
            if loadout.charging && loadout.charge_timer >= tuning::PISTOL_CHARGE_TIME && loadout.fire_cooldown <= 0.0 {
                fire_pistol_shot(
                    muzzle_pos,
                    aim.0,
                    true,
                    &spec,
                    &mut proj_writer,
                    &mut fired_writer,
                );
                loadout.fire_cooldown = 1.0 / spec.fire_rate;
            }
            loadout.charging = false;
            loadout.charge_timer = 0.0;
        }
    }
}

fn fire_pistol_shot(
    pos: Vec2,
    dir: Vec2,
    charged: bool,
    spec: &WeaponSpec,
    proj_writer: &mut MessageWriter<SpawnProjectileRequest>,
    fired_writer: &mut MessageWriter<WeaponFiredEvent>,
) {
    let dmg = if charged {
        spec.damage * tuning::PISTOL_CHARGE_MULT
    } else {
        spec.damage
    };
    let pierce = if charged {
        tuning::PISTOL_CHARGE_PIERCE
    } else {
        0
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
        damage: dmg,
        knockback: if charged { 140.0 } else { 40.0 },
        pierce,
        lifetime: tuning::PISTOL_PROJECTILE_LIFETIME,
        is_crit: charged,
        is_charged: charged,
    });
    fired_writer.write(WeaponFiredEvent {
        weapon: spec.id,
        pos,
        dir,
        charged,
    });
}

/// Weapons plugin managing loadouts and firing logic.
pub struct WeaponsPlugin;

impl Plugin for WeaponsPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<WeaponFiredEvent>()
            .add_systems(
                OnEnter(ActiveRun),
                attach_player_loadout.after(crate::player::spawn_player_on_run_enter),
            )
            .add_systems(
                FixedUpdate,
                update_player_weapons
                    .in_set(SimSet::Input)
                    .after(crate::player::poll_hardware_input),
            );
    }
}
