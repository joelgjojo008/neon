use std::path::{Path, PathBuf};

use bevy::prelude::*;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

/// Current save schema version (v1 -> v2 migration supported cleanly).
pub const SAVE_VERSION: u32 = 2;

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

/// Serializable key choices for rebindable gameplay actions (§12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RebindKey {
    Space,
    ShiftLeft,
    KeyQ,
    KeyR,
    KeyE,
    KeyF,
}

impl RebindKey {
    /// Converts `RebindKey` into Bevy's runtime `KeyCode`.
    pub fn to_keycode(self) -> KeyCode {
        match self {
            Self::Space => KeyCode::Space,
            Self::ShiftLeft => KeyCode::ShiftLeft,
            Self::KeyQ => KeyCode::KeyQ,
            Self::KeyR => KeyCode::KeyR,
            Self::KeyE => KeyCode::KeyE,
            Self::KeyF => KeyCode::KeyF,
        }
    }
}

/// Rebindable action keys stored inside `UserSettings` (§12).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyBindings {
    pub dash: RebindKey,
    pub breach: RebindKey,
    pub reload: RebindKey,
    pub interact: RebindKey,
}

impl Default for KeyBindings {
    fn default() -> Self {
        Self {
            dash: RebindKey::Space,
            breach: RebindKey::KeyQ,
            reload: RebindKey::KeyR,
            interact: RebindKey::KeyE,
        }
    }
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
    pub key_bindings: KeyBindings,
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
            key_bindings: KeyBindings::default(),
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

/// Resolves backup file path (`save.json.bak`) next to `path`.
pub fn backup_path(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".bak");
    PathBuf::from(os)
}

/// Migrates parsed JSON save values (including `version == 1`) up to `SAVE_VERSION`.
pub fn parse_and_migrate_save(raw: &str) -> Result<(SaveData, Option<String>), String> {
    let mut val: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("JSON parse error: {e}"))?;
    let file_ver = val.get("version").and_then(|v| v.as_u64()).unwrap_or(1) as u32;
    if file_ver > SAVE_VERSION {
        return Err(format!(
            "Unsupported future save version {file_ver} (max {SAVE_VERSION})"
        ));
    }
    let mut notice = None;
    if file_ver < SAVE_VERSION {
        if let Some(obj) = val.as_object_mut() {
            obj.insert("version".to_owned(), serde_json::json!(SAVE_VERSION));
        }
        notice = Some(format!(
            "Migrated save profile v{file_ver} -> v{SAVE_VERSION}."
        ));
    }
    let mut data: SaveData =
        serde_json::from_value(val).map_err(|e| format!("Schema decode error: {e}"))?;
    data.version = SAVE_VERSION;
    Ok((data, notice))
}

/// Atomically writes `data` to `path` via temp file -> `sync_all()` -> `.bak` preserve -> rename (§12).
pub fn save_atomic(path: &Path, data: &SaveData) -> Result<(), String> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create_dir_all failed: {e}"))?;
    }
    if path.exists() {
        let bak = backup_path(path);
        std::fs::copy(path, &bak).map_err(|e| format!("backup copy failed: {e}"))?;
    }
    let mut tmp_os = path.as_os_str().to_os_string();
    tmp_os.push(".tmp");
    let tmp_path = PathBuf::from(tmp_os);

    let json = serde_json::to_string_pretty(data).map_err(|e| format!("serialize failed: {e}"))?;
    {
        let mut f =
            std::fs::File::create(&tmp_path).map_err(|e| format!("tmp create failed: {e}"))?;
        f.write_all(json.as_bytes())
            .map_err(|e| format!("tmp write failed: {e}"))?;
        f.sync_all().map_err(|e| format!("fsync failed: {e}"))?;
    }
    std::fs::rename(&tmp_path, path).map_err(|e| format!("atomic rename failed: {e}"))?;
    Ok(())
}

/// Loads `SaveData` from `path` with `.bak` corruption recovery and v1->v2 migration (§12).
pub fn load_or_default(path: Option<&PathBuf>) -> (SaveData, Option<String>) {
    let Some(path) = path else {
        return (
            SaveData::default(),
            Some("No OS save directory resolved; using defaults.".to_owned()),
        );
    };

    if let Ok(raw) = std::fs::read_to_string(path) {
        match parse_and_migrate_save(&raw) {
            Ok((data, notice)) => return (data, notice),
            Err(primary_err) => {
                let bak = backup_path(path);
                if let Ok(bak_raw) = std::fs::read_to_string(&bak)
                    && let Ok((recovered, _)) = parse_and_migrate_save(&bak_raw)
                {
                    return (
                        recovered,
                        Some(format!(
                            "Primary save damaged ({primary_err}); recovered from .bak backup."
                        )),
                    );
                }
                return (
                    SaveData::default(),
                    Some(format!(
                        "Save corrupted ({primary_err}); defaults loaded safely."
                    )),
                );
            }
        }
    }

    let bak = backup_path(path);
    if let Ok(bak_raw) = std::fs::read_to_string(&bak)
        && let Ok((recovered, _)) = parse_and_migrate_save(&bak_raw)
    {
        return (
            recovered,
            Some("Primary save missing; recovered from .bak backup.".to_owned()),
        );
    }

    (SaveData::default(), None)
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
