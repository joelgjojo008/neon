use bevy::prelude::*;

/// Top-level application and run states.
#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GameState {
    #[default]
    Boot,
    Menu,
    MetaShop,
    Settings,
    Loading,
    Playing,
    Paused,
    UpgradeSelect,
    GameOver,
    Victory,
}

/// Computed state active across gameplay, pause, and upgrade screens so
/// run-scoped entities survive pausing/upgrades and despawn cleanly on run exit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ActiveRun;

impl ComputedStates for ActiveRun {
    type SourceStates = GameState;
    const ALLOW_SAME_STATE_TRANSITIONS: bool = false;

    fn compute(sources: GameState) -> Option<Self> {
        match sources {
            GameState::Playing | GameState::Paused | GameState::UpgradeSelect => Some(ActiveRun),
            _ => None,
        }
    }
}

/// Convenience constructor for run-scoped entity cleanup when exiting `ActiveRun`.
pub fn run_cleanup() -> DespawnOnExit<ActiveRun> {
    DespawnOnExit(ActiveRun)
}

/// Configuration passed into a run before transitioning into `Playing`.
#[derive(Resource, Debug, Clone)]
pub struct RunConfig {
    pub seed: u64,
    pub seed_label: String,
    pub use_procgen: bool,
    pub escalation_level: u8,
    pub headless_bot: bool,
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            seed: 0x4E45_4F4E_0000_0001,
            seed_label: "NEON-01".to_owned(),
            use_procgen: true,
            escalation_level: 0,
            headless_bot: false,
        }
    }
}

/// Mutable per-run telemetry and progression snapshot.
#[derive(Resource, Debug, Clone, Default)]
pub struct RunSession {
    pub seed: u64,
    pub seed_label: String,
    pub sector: u8,
    pub room_id: usize,
    pub depth: u32,
    pub kills: u32,
    pub hacks_performed: u32,
    pub max_chain: u32,
    pub rooms_cleared: u32,
    pub rooms_visited: u32,
    pub portal_cooldown: f32,
    pub fragments_earned: u64,
    pub elapsed_secs: f32,
    pub has_breach_key: bool,
    pub boss_defeated: bool,
    pub extraction_timer: Option<f32>,
    pub objective_text: String,
    pub objective_world_pos: Option<Vec2>,
    pub cause_of_death: Option<String>,
    pub outcome: Option<RunOutcome>,
}

/// Final outcome of a completed or failed run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome {
    Victory,
    EarlyExtract,
    Defeat,
}

impl RunSession {
    /// Initializes a clean run session from `RunConfig`.
    pub fn reset_from(&mut self, cfg: &RunConfig) {
        *self = Self {
            seed: cfg.seed,
            seed_label: cfg.seed_label.clone(),
            sector: 1,
            room_id: 0,
            depth: 0,
            objective_text: "CLEAR HOSTILES".to_owned(),
            ..Default::default()
        };
    }
}

/// Converts an alphanumeric seed string into a deterministic `u64` via FNV-1a.
pub fn hash_seed_str(input: &str) -> u64 {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return 0x4E45_4F4E_0000_0001;
    }
    if let Ok(num) = trimmed.parse::<u64>() {
        return num.max(1);
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in trimmed.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash.max(1)
}
