//! Debug overlay (F3), headless autoplay bot, and simulation harness.

use bevy::prelude::*;

/// Debug plugin (expanded with F3 telemetry overlay and bot harness in M5/M6).
pub struct DebugPlugin;

impl Plugin for DebugPlugin {
    fn build(&self, _app: &mut App) {}
}
