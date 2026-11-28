use bevy::prelude::*;

/// Semantic color palette per §11.1.
/// Cyan = player/allied/hacked, Magenta = hostile security,
/// Orange = imminent danger/telegraphs, Violet = environmental/system.
pub struct Palette;

impl Palette {
    pub const BG_VOID: Color = Color::srgb(0.020, 0.024, 0.039); // #05060A
    pub const BG_PANEL: Color = Color::srgb(0.043, 0.051, 0.078); // #0B0D14
    pub const BG_TILE: Color = Color::srgb(0.055, 0.068, 0.105);
    pub const GRID_LINE: Color = Color::srgb(0.094, 0.133, 0.212);
    pub const WALL_FILL: Color = Color::srgb(0.075, 0.088, 0.135);
    pub const WALL_EDGE: Color = Color::srgb(0.180, 0.270, 0.440);

    pub const CYAN: Color = Color::srgb(0.0, 0.898, 1.0); // #00E5FF
    pub const CYAN_HDR: LinearRgba = LinearRgba::new(0.0, 2.2, 2.6, 1.0);
    pub const CYAN_DIM: Color = Color::srgba(0.0, 0.898, 1.0, 0.28);

    pub const MAGENTA: Color = Color::srgb(1.0, 0.169, 0.839); // #FF2BD6
    pub const MAGENTA_HDR: LinearRgba = LinearRgba::new(2.4, 0.25, 1.8, 1.0);

    pub const VIOLET: Color = Color::srgb(0.541, 0.361, 1.0); // #8A5CFF
    pub const VIOLET_HDR: LinearRgba = LinearRgba::new(1.1, 0.65, 2.4, 1.0);

    pub const ORANGE: Color = Color::srgb(1.0, 0.541, 0.122); // #FF8A1F
    pub const ORANGE_HDR: LinearRgba = LinearRgba::new(2.8, 1.1, 0.15, 1.0);

    pub const TEXT_PRIMARY: Color = Color::srgb(0.89, 0.93, 0.98);
    pub const TEXT_MUTED: Color = Color::srgb(0.54, 0.62, 0.74);
    pub const SUCCESS: Color = Color::srgb(0.18, 0.95, 0.62);
    pub const DANGER: Color = Color::srgb(1.0, 0.24, 0.34);
}
