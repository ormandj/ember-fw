// SPDX-License-Identifier: MIT OR Apache-2.0

//! Persistent user configuration and compact 8-byte EEPROM serialization.

use ember_hal::{AuxBrightness, AuxMode, BoardCapabilities};

pub use ember_hal::nvram_slot::crc8_poly;

/// Record magic header bytes identifying serialized Ember EEPROM configs.
pub const CONFIG_MAGIC: [u8; 2] = [0xEB, 0x45];
/// Serialized EEPROM config format version.
pub const CONFIG_VERSION: u8 = 2;

/// Highest non-turbo ramp level stored as `last_level`.
pub const MAX_RAMP_LEVEL: u8 = 117;

/// Serialized configuration record length in bytes.
pub const CONFIG_BYTES: usize = 8;

/// Inner config CRC-8 seed and polynomial (`x^8 + x^2 + x + 1`).
pub const CONFIG_CRC_SEED: u8 = 0x5A;
pub const CONFIG_CRC_POLY: u8 = 0x07;

/// Persisted Ember user configuration.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct Config {
    /// Remembered output level (`1..=117`).
    pub last_level: u8,
    /// Ramp style (`false` = smooth, `true` = 5-step stepped).
    pub stepped: bool,
    /// Standby/lockout aux brightness.
    pub aux_brightness: AuxBrightness,
    /// Standby/lockout aux display mode.
    pub aux_mode: AuxMode,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            last_level: 55,
            stepped: false,
            aux_brightness: AuxBrightness::Low,
            aux_mode: AuxMode::Voltage,
        }
    }
}

impl Config {
    /// Returns default configuration constrained by board capabilities (e.g. safe-bringup default level 4).
    #[must_use]
    pub fn default_for_caps(caps: BoardCapabilities) -> Self {
        let ceil = MAX_RAMP_LEVEL.min(caps.max_level).max(1);
        Self {
            last_level: caps.default_level.clamp(1, ceil),
            ..Self::default()
        }
    }

    /// Encodes this configuration into an 8-byte CRC-protected record.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; CONFIG_BYTES] {
        let mut out = [
            CONFIG_MAGIC[0],
            CONFIG_MAGIC[1],
            CONFIG_VERSION,
            self.last_level.clamp(1, MAX_RAMP_LEVEL),
            u8::from(self.stepped),
            self.aux_brightness as u8,
            self.aux_mode.to_u8(),
            0,
        ];
        out[7] = crc8_poly(&out[..7], CONFIG_CRC_SEED, CONFIG_CRC_POLY);
        out
    }

    /// Decodes and validates an 8-byte configuration record.
    #[inline(never)]
    #[must_use]
    pub fn from_bytes(buf: &[u8]) -> Option<Self> {
        let b = buf.first_chunk::<CONFIG_BYTES>()?;
        if b[0] != CONFIG_MAGIC[0] || b[1] != CONFIG_MAGIC[1] || b[2] != CONFIG_VERSION {
            return None;
        }
        if b[7] != crc8_poly(&b[..7], CONFIG_CRC_SEED, CONFIG_CRC_POLY) {
            return None;
        }
        let last_level = b[3].clamp(1, MAX_RAMP_LEVEL);
        let stepped = (b[4] & 1) != 0;
        let aux_brightness = AuxBrightness::from_u8(b[5])?;
        let aux_mode = AuxMode::from_u8(b[6])?;
        Some(Self {
            last_level,
            stepped,
            aux_brightness,
            aux_mode,
        })
    }
}
