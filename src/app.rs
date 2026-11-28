use bevy::prelude::*;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;

use crate::game_state::{ActiveRun, GameState, RunConfig, RunSession};

/// Fixed-timestep deterministic simulation sets (§14).
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SimSet {
    Input,
    AiPerception,
    Movement,
    CombatCollision,
    Hacking,
    StatusCleanup,
}

/// Variable-timestep presentation sets (§14).
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PresentationSet {
    CameraVfx,
    UiSync,
}

/// Seeded RNG stream for procedural level & encounter generation.
#[derive(Resource, Debug, Clone)]
pub struct GenerationRng(pub ChaCha8Rng);

/// Seeded RNG stream for combat rolls, spread, and AI variance.
#[derive(Resource, Debug, Clone)]
pub struct CombatRng(pub ChaCha8Rng);

/// Seeded RNG stream for upgrades, drops, and shop stock.
#[derive(Resource, Debug, Clone)]
pub struct LootRng(pub ChaCha8Rng);

/// Seeded RNG stream for cosmetic particles, audio pitch jitter, and shake.
/// Never read by simulation systems so replays stay deterministic.
#[derive(Resource, Debug, Clone)]
pub struct CosmeticRng(pub ChaCha8Rng);

fn derive_stream_seed(base: u64, stream_tag: u64) -> u64 {
    let mut x = base ^ stream_tag.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

impl GenerationRng {
    pub fn from_seed(seed: u64) -> Self {
        Self(ChaCha8Rng::seed_from_u64(derive_stream_seed(seed, 1)))
    }
}

impl CombatRng {
    pub fn from_seed(seed: u64) -> Self {
        Self(ChaCha8Rng::seed_from_u64(derive_stream_seed(seed, 2)))
    }
}

impl LootRng {
    pub fn from_seed(seed: u64) -> Self {
        Self(ChaCha8Rng::seed_from_u64(derive_stream_seed(seed, 3)))
    }
}

impl CosmeticRng {
    pub fn from_seed(seed: u64) -> Self {
        Self(ChaCha8Rng::seed_from_u64(derive_stream_seed(seed, 4)))
    }
}

/// Resets run telemetry and all four RNG streams deterministically when a run starts.
pub fn init_run_streams_and_session(
    cfg: Res<RunConfig>,
    mut session: ResMut<RunSession>,
    mut gen_rng: ResMut<GenerationRng>,
    mut combat_rng: ResMut<CombatRng>,
    mut loot_rng: ResMut<LootRng>,
    mut cosmetic_rng: ResMut<CosmeticRng>,
) {
    session.reset_from(&cfg);
    *gen_rng = GenerationRng::from_seed(cfg.seed);
    *combat_rng = CombatRng::from_seed(cfg.seed);
    *loot_rng = LootRng::from_seed(cfg.seed);
    *cosmetic_rng = CosmeticRng::from_seed(cfg.seed);
}

/// Tracks elapsed run time while playing.
pub fn tick_run_clock(time: Res<Time>, mut session: ResMut<RunSession>) {
    session.elapsed_secs += time.delta_secs();
}

/// Core schedule configuration, state setup, and deterministic RNG plugin.
pub struct CoreSchedulePlugin;

impl Plugin for CoreSchedulePlugin {
    fn build(&self, app: &mut App) {
        let default_cfg = RunConfig::default();
        app.init_state::<GameState>()
            .add_computed_state::<ActiveRun>()
            .insert_resource(Time::<Fixed>::from_hz(crate::data::tuning::SIM_HZ))
            .insert_resource(default_cfg.clone())
            .init_resource::<RunSession>()
            .insert_resource(GenerationRng::from_seed(default_cfg.seed))
            .insert_resource(CombatRng::from_seed(default_cfg.seed))
            .insert_resource(LootRng::from_seed(default_cfg.seed))
            .insert_resource(CosmeticRng::from_seed(default_cfg.seed))
            .configure_sets(
                FixedUpdate,
                (
                    SimSet::Input,
                    SimSet::AiPerception,
                    SimSet::Movement,
                    SimSet::CombatCollision,
                    SimSet::Hacking,
                    SimSet::StatusCleanup,
                )
                    .chain()
                    .run_if(in_state(GameState::Playing)),
            )
            .configure_sets(
                Update,
                (PresentationSet::CameraVfx, PresentationSet::UiSync).chain(),
            )
            .add_systems(OnEnter(GameState::Boot), boot_to_menu)
            .add_systems(OnEnter(ActiveRun), init_run_streams_and_session)
            .add_systems(FixedUpdate, tick_run_clock.in_set(SimSet::StatusCleanup));
    }
}

fn boot_to_menu(mut next_state: ResMut<NextState<GameState>>) {
    next_state.set_if_different(GameState::Menu);
}
