//! Shared colors for the desktop preset, window frame, and compatible controls.

pub const DESKTOP: [u8; 3] = [98, 99, 155];
pub const ACCENT: [u8; 3] = [76, 79, 141];
pub const SELECTION: [u8; 3] = [193, 194, 227];
pub const FACE: [u8; 3] = [221, 221, 221];
pub const PAPER: [u8; 3] = [255, 255, 255];
pub const CONTROL: [u8; 3] = [238, 238, 238];
pub const HIGHLIGHT: [u8; 3] = [248, 248, 249];
pub const LIGHT_EDGE: [u8; 3] = [192, 192, 200];
pub const SHADOW: [u8; 3] = [106, 106, 121];
pub const INK: [u8; 3] = [29, 29, 36];
pub const MUTED: [u8; 3] = [79, 79, 94];

pub const fn colorref([r, g, b]: [u8; 3]) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}
