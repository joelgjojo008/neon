use std::path::PathBuf;

use bevy::prelude::*;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

/// Current save schema version.
pub const SAVE_VERSION: u32 = 1;

/// Persistent player profile, unlocks, stats, and settings (§12).
#[derive(Resource, Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SaveData {
    pub version: u32,
    pub fragments: u64,
    pub unlocks: UnlockFlags,
    pub meta_upgrades: MetaUpgradeLevels,
    pub best_progress: BestProgress,
    pub stats: LifetimeStats,
    pub settings: UserSettings,
    pub tutorial_flags: TutorialFlags,
}

impl Default for SaveData {
    fn default() -> Self {
        Self {
            version: SAVE_VERSION,
            fragments: 0,
            unlocks: UnlockFlags::default(),
            meta_upgrades: MetaUpgradeLevels::default(),
            best_progress: BestProgress::default(),
            stats: LifetimeStats::default(),
            settings: UserSettings::default(),
            tutorial_flags: TutorialFlags::default(),
        }
    }
}

/// Permanent meta-progression unlock flags.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UnlockFlags {
    pub smg_unlocked: bool,
    pub lance_unlocked: bool,
    pub ghost_step: bool,
    pub chain_lightning: bool,
    pub root_access: bool,
    pub backdoor: bool,
    pub echo: bool,
    pub pool_expanded: bool,
    pub escalation_unlocked: bool,
}

/// Tiered starting stat bonuses kept within 10–25% total growth (§9).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MetaUpgradeLevels {
    pub max_hp_tier: u8,
    pub starting_energy_tier: u8,
    pub hack_range_tier: u8,
    pub dash_cd_tier: u8,
    pub starting_upgrade_choice: bool,
}

/// Best run records.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BestProgress {
    pub highest_sector: u8,
    pub wins: u32,
    pub fastest_win_secs: Option<f32>,
    pub highest_escalation: u8,
}

/// Lifetime gameplay telemetry.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LifetimeStats {
    pub runs_started: u32,
    pub runs_won: u32,
    pub kills: u64,
    pub hacks: u64,
    pub max_chain: u32,
}

/// User audio, accessibility, video, and control preferences.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UserSettings {
    pub master_volume: f32,
    pub music_volume: f32,
    pub sfx_volume: f32,
    pub screen_shake: bool,
    pub reduce_motion: bool,
    pub photosensitivity_safe: bool,
    pub aim_assist: bool,
    pub fullscreen: bool,
    pub vsync: bool,
    pub resolution_scale: f32,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            master_volume: 0.8,
            music_volume: 0.65,
            sfx_volume: 0.85,
            screen_shake: true,
            reduce_motion: false,
            photosensitivity_safe: false,
            aim_assist: false,
            fullscreen: false,
            vsync: true,
            resolution_scale: 1.0,
        }
    }
}

/// One-time onboarding flags.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TutorialFlags {
    pub breach_hint_seen: bool,
}

/// Runtime status of save loading/saving surfaced in UI notices.
#[derive(Resource, Debug, Clone, Default)]
pub struct SaveStatus {
    pub path: Option<PathBuf>,
    pub notice: Option<String>,
    pub read_only_fallback: bool,
}

/// Resolves the OS-appropriate application data directory (`~/Library/Application Support/neon-breach/` on macOS).
pub fn default_save_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "neon-breach").map(|dirs| dirs.data_dir().join("save.json"))
}

/// Loads `SaveData` from disk or returns defaults; full atomic write & `.bak` recovery live here.
pub fn load_or_default(path: Option<&PathBuf>) -> (SaveData, Option<String>) {
    let Some(path) = path else {
        return (
            SaveData::default(),
            Some("No OS save directory resolved; using defaults.".to_owned()),
        );
    };
    match std::fs::read_to_string(path) {
        Ok(raw) => match serde_json::from_str::<SaveData>(&raw) {
            Ok(data) => (data, None),
            Err(err) => (
                SaveData::default(),
                Some(format!("Save parse warning ({err}); defaults loaded.")),
            ),
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => (SaveData::default(), None),
        Err(err) => (
            SaveData::default(),
            Some(format!("Save read warning ({err}); defaults loaded.")),
        ),
    }
}

/// Plugin initializing persistent `SaveData` and `SaveStatus` resources.
pub struct SavePlugin;

impl Plugin for SavePlugin {
    fn build(&self, app: &mut App) {
        let path = default_save_path();
        let (data, notice) = load_or_default(path.as_ref());
        app.insert_resource(data).insert_resource(SaveStatus {
            path,
            notice,
            read_only_fallback: false,
        });
    }
}
