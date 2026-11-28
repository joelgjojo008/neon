use serde::{Deserialize, Serialize};

use crate::data::tuning;

/// Playable weapon archetypes (§5.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WeaponId {
    #[default]
    PulsePistol,
    ScatterShotgun,
    RapidSmg,
    EnergyLance,
}

/// Static weapon descriptor derived from `data::tuning`.
#[derive(Debug, Clone, Copy)]
pub struct WeaponSpec {
    pub id: WeaponId,
    pub name: &'static str,
    pub fire_rate: f32,
    pub projectile_speed: f32,
    pub damage: f32,
    pub radius: f32,
}

impl WeaponSpec {
    /// Returns the baseline specification for a weapon id.
    pub fn get(id: WeaponId) -> Self {
        match id {
            WeaponId::PulsePistol => Self {
                id,
                name: "PULSE PISTOL",
                fire_rate: tuning::PISTOL_FIRE_RATE,
                projectile_speed: tuning::PISTOL_PROJECTILE_SPEED,
                damage: tuning::PISTOL_DAMAGE,
                radius: tuning::PISTOL_PROJECTILE_RADIUS,
            },
            WeaponId::ScatterShotgun => Self {
                id,
                name: "SCATTER SHOTGUN",
                fire_rate: tuning::SHOTGUN_FIRE_RATE,
                projectile_speed: tuning::SHOTGUN_PROJECTILE_SPEED,
                damage: tuning::SHOTGUN_PELLET_DAMAGE,
                radius: 4.5,
            },
            WeaponId::RapidSmg => Self {
                id,
                name: "FLUX SMG",
                fire_rate: tuning::SMG_FIRE_RATE,
                projectile_speed: tuning::SMG_PROJECTILE_SPEED,
                damage: tuning::SMG_DAMAGE,
                radius: 4.0,
            },
            WeaponId::EnergyLance => Self {
                id,
                name: "ENERGY LANCE",
                fire_rate: 1.0 / tuning::LANCE_COOLDOWN,
                projectile_speed: 0.0,
                damage: tuning::LANCE_DAMAGE,
                radius: 10.0,
            },
        }
    }
}
