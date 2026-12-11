// SPDX-License-Identifier: MIT OR Apache-2.0

//! Auxiliary LED color mapping and integer color wheel.

use ember_hal::{AuxColor, AuxMode, Rgb8};

const AUX_COLORS: [Rgb8; 7] = [
    Rgb8::RED,
    Rgb8::AMBER,
    Rgb8::GREEN,
    Rgb8::CYAN,
    Rgb8::BLUE,
    Rgb8::MAGENTA,
    Rgb8::WHITE,
];

/// Maps battery voltage in millivolts to an intuitive status color.
#[must_use]
pub const fn voltage_to_rgb(mv: u16) -> Rgb8 {
    let idx = if mv >= 4000 {
        4
    } else if mv >= 3800 {
        3
    } else if mv >= 3550 {
        2
    } else if mv >= 3250 {
        1
    } else {
        0
    };
    AUX_COLORS[idx]
}

/// Maps a solid [`AuxColor`] preset to [`Rgb8`].
#[must_use]
pub const fn color_to_rgb(color: AuxColor) -> Rgb8 {
    AUX_COLORS[color as usize]
}

/// Discrete 6-color auxiliary cycle across the on/off RGB channels (`phase` wraps `0..=255`).
#[must_use]
pub const fn rainbow_rgb(phase: u8) -> Rgb8 {
    AUX_COLORS[((phase as u16 * 6) >> 8) as usize]
}

/// Computes the target [`Rgb8`] for a given [`AuxMode`], battery voltage, and rainbow phase.
#[inline(never)]
#[must_use]
pub const fn resolve_aux_rgb(mode: AuxMode, battery_mv: u16, rainbow_phase: u8) -> Rgb8 {
    match mode {
        AuxMode::Voltage => voltage_to_rgb(battery_mv),
        AuxMode::Solid(c) => color_to_rgb(c),
        AuxMode::Rainbow => rainbow_rgb(rainbow_phase),
    }
}
