use bevy::prelude::*;

use crate::app::SimSet;
use crate::data::tuning;
use crate::game_state::ActiveRun;

/// Player hacking energy pool (§4.1).
#[derive(Resource, Debug, Clone)]
pub struct EnergyPool {
    pub current: f32,
    pub max: f32,
    pub regen_pause: f32,
}

impl Default for EnergyPool {
    fn default() -> Self {
        Self {
            current: tuning::ENERGY_MAX,
            max: tuning::ENERGY_MAX,
            regen_pause: 0.0,
        }
    }
}

/// Security Trace escalation meter (§4.1).
#[derive(Resource, Debug, Clone, Default)]
pub struct TraceMeter {
    pub current: f32,
    pub max: f32,
}

fn reset_hacking_resources(mut energy: ResMut<EnergyPool>, mut trace: ResMut<TraceMeter>) {
    *energy = EnergyPool::default();
    *trace = TraceMeter {
        current: 0.0,
        max: tuning::TRACE_MAX,
    };
}

fn regen_energy_pool(time: Res<Time>, mut energy: ResMut<EnergyPool>) {
    let dt = time.delta_secs();
    if energy.regen_pause > 0.0 {
        energy.regen_pause = (energy.regen_pause - dt).max(0.0);
    } else {
        energy.current = (energy.current + tuning::ENERGY_REGEN_PER_SEC * dt).min(energy.max);
    }
}

/// Hacking plugin (Energy/Trace initialized in M1; full Breach Mode & targets arrive in M2).
pub struct HackingPlugin;

impl Plugin for HackingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EnergyPool>()
            .insert_resource(TraceMeter {
                current: 0.0,
                max: tuning::TRACE_MAX,
            })
            .add_systems(OnEnter(ActiveRun), reset_hacking_resources)
            .add_systems(FixedUpdate, regen_energy_pool.in_set(SimSet::Hacking));
    }
}
