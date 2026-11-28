//! NEON//BREACH game library.
//!
//! Gameplay simulation runs deterministically inside `GameplayPlugins` (compatible with
//! `MinimalPlugins` for headless tests and autoplay bot runs), while rendering, synthesized
//! audio, and UI attach via `PresentationPlugins`.

pub mod app;
pub mod audio;
pub mod boss;
pub mod combat;
pub mod data;
pub mod debug;
pub mod effects;
pub mod enemies;
pub mod game_state;
pub mod hacking;
pub mod player;
pub mod procedural;
pub mod progression;
pub mod save;
pub mod ui;
pub mod upgrades;
pub mod weapons;
pub mod world;

use bevy::app::PluginGroupBuilder;
use bevy::prelude::*;

/// Headless-safe gameplay plugin group running purely on `FixedUpdate` + `States`.
pub struct GameplayPlugins;

impl PluginGroup for GameplayPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(app::CoreSchedulePlugin)
            .add(save::SavePlugin)
            .add(world::WorldPlugin)
            .add(player::PlayerPlugin)
            .add(weapons::WeaponsPlugin)
            .add(combat::CombatPlugin)
            .add(enemies::EnemiesPlugin)
            .add(hacking::HackingPlugin)
            .add(procedural::ProceduralPlugin)
            .add(upgrades::UpgradesPlugin)
            .add(progression::ProgressionPlugin)
            .add(boss::BossPlugin)
            .add(debug::DebugPlugin)
    }
}

/// Graphical, synthesized audio, and UI plugin group layered on top of `GameplayPlugins`.
pub struct PresentationPlugins;

impl PluginGroup for PresentationPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(audio::GameAudioPlugin)
            .add(effects::EffectsPlugin)
            .add(ui::GameUiPlugin)
    }
}
