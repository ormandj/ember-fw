// SPDX-License-Identifier: MIT OR Apache-2.0

//! Host-testable Lume-X1 supply headroom supervision, 2-sample extreme LVP/OVP glitch filter,
//! and `2.50 V` VREF lockout/rearm hysteresis.

use ember_hal::SensorReading;

use crate::ramp::{lume_x1_cap_no_v250, lume_x1_next_ramp_level};

/// Minimum supply voltage to permit `2.50 V` DAC VREF (`VDD >= 2.9 V` datasheet minimum + sag margin).
pub const LVP_V25_MIN_MV: u16 = 3250;
/// Recovery hysteresis voltage before re-enabling `2.50 V` DAC VREF after sag.
pub const LVP_V25_REARM_MV: u16 = 3350;
/// Minimum battery voltage required for cold boost start / upward stage progression.
pub const LVP_START_MIN_MV: u16 = 3050;
/// Immediate critical cutoff floor (2 consecutive distinct ADC samples while active).
pub const LVP_BOARD_MIN_MV: u16 = 2950;
/// Overvoltage ceiling.
pub const LVP_OVERVOLTAGE_MV: u16 = 4500;

/// Board-level supply supervision state governing `V250` VREF access and extreme UV/OV vetoes.
#[expect(
    clippy::struct_excessive_bools,
    reason = "Independent supply state flags map compactly to single-byte AVR storage"
)]
#[derive(Copy, Clone, Debug)]
pub struct SupplySupervisor {
    v250_allowed: bool,
    v250_backoff_ticks: u8,
    extreme_count: u8,
    extreme_was_ov: bool,
    batt_unhealthy_ticks: u8,
    last_batt_seq: u8,
    has_seen_batt_seq: bool,
    max_level: u8,
    is_safe_bringup: bool,
}

impl SupplySupervisor {
    #[must_use]
    pub const fn new(max_level: u8, is_safe_bringup: bool) -> Self {
        Self {
            v250_allowed: false,
            v250_backoff_ticks: 0,
            extreme_count: 0,
            extreme_was_ov: false,
            batt_unhealthy_ticks: 0,
            last_batt_seq: 0,
            has_seen_batt_seq: false,
            max_level,
            is_safe_bringup,
        }
    }

    #[must_use]
    pub const fn v250_allowed(&self) -> bool {
        self.v250_allowed
    }

    #[must_use]
    pub const fn extreme_count(&self) -> u8 {
        self.extreme_count
    }

    #[must_use]
    pub const fn next_ramp_level(&self, current: u8, dir: i8, ceil: u8) -> u8 {
        lume_x1_next_ramp_level(current, dir, ceil, self.v250_allowed)
    }

    pub const fn tick_backoff(&mut self) {
        self.v250_backoff_ticks = self.v250_backoff_ticks.saturating_sub(1);
    }

    pub const fn trigger_v250_backoff(&mut self) {
        self.v250_allowed = false;
        self.v250_backoff_ticks = 128; // ~2 s backoff before re-allowing V250
    }

    /// Tracks consecutive ticks while energized without an in-range battery reading.
    /// Returns `true` when the active output supervision budget (`128` ticks / `~2 s`) is exhausted.
    pub const fn tick_unhealthy(&mut self) -> bool {
        if self.batt_unhealthy_ticks < 128 {
            self.batt_unhealthy_ticks += 1;
        }
        self.batt_unhealthy_ticks >= 128
    }

    /// Evaluates `reading` against board supply rules and returns the maximum safe level (`0` = cutoff).
    #[inline]
    pub const fn clamp_for_supply(
        &mut self,
        level: u8,
        reading: Option<SensorReading<u16>>,
        cold_start: bool,
        hw_faulted: bool,
    ) -> u8 {
        if level == 0 || hw_faulted {
            return 0;
        }
        let mut clamped = if level > self.max_level {
            self.max_level
        } else {
            level
        };
        if let Some(r) = reading {
            let new_sample = !self.has_seen_batt_seq || self.last_batt_seq != r.seq;
            if new_sample {
                self.has_seen_batt_seq = true;
                self.last_batt_seq = r.seq;
            }
            let min_mv = if cold_start {
                LVP_START_MIN_MV
            } else {
                LVP_BOARD_MIN_MV
            };
            let undervolt = r.value < min_mv;
            let overvolt = r.value > LVP_OVERVOLTAGE_MV;
            if undervolt || overvolt {
                self.v250_allowed = false;
                if cold_start {
                    return 0;
                }
                if self.extreme_was_ov != overvolt {
                    self.extreme_count = 0;
                    self.extreme_was_ov = overvolt;
                }
                if new_sample && self.extreme_count < 2 {
                    self.extreme_count += 1;
                }
                if self.extreme_count >= 2 {
                    return 0;
                }
            } else {
                self.extreme_count = 0;
                if cold_start || new_sample {
                    self.batt_unhealthy_ticks = 0;
                }
                if self.is_safe_bringup || r.value < LVP_V25_MIN_MV {
                    self.v250_allowed = false;
                } else if self.v250_backoff_ticks == 0 && r.value >= LVP_V25_REARM_MV {
                    self.v250_allowed = true;
                }
            }
        } else {
            self.v250_allowed = false;
            if cold_start {
                return 0;
            }
        }
        if !self.v250_allowed {
            clamped = lume_x1_cap_no_v250(clamped);
        }
        clamped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v250_hysteresis_backoff_and_two_sample_glitch_filter() {
        let mut sup = SupplySupervisor::new(136, false);
        // Boots with V250 disallowed until >= 3350 mV is observed.
        assert_eq!(
            sup.clamp_for_supply(
                136,
                Some(SensorReading {
                    value: 3300,
                    seq: 1
                }),
                true,
                false
            ),
            97
        );
        assert!(!sup.v250_allowed());
        assert_eq!(
            sup.clamp_for_supply(
                136,
                Some(SensorReading {
                    value: 3400,
                    seq: 2
                }),
                true,
                false
            ),
            136
        );
        assert!(sup.v250_allowed());

        // Single extreme UV sample drops V250 to V055 without cutting off; 2nd cuts off.
        assert_eq!(
            sup.clamp_for_supply(
                136,
                Some(SensorReading {
                    value: 2800,
                    seq: 3
                }),
                false,
                false
            ),
            97
        );
        assert_eq!(
            sup.clamp_for_supply(
                136,
                Some(SensorReading {
                    value: 2800,
                    seq: 4
                }),
                false,
                false
            ),
            0
        );

        // Sag backoff locks out V250 for 128 ticks even at 4100 mV.
        sup.trigger_v250_backoff();
        assert_eq!(
            sup.clamp_for_supply(
                136,
                Some(SensorReading {
                    value: 4100,
                    seq: 5
                }),
                false,
                false
            ),
            97
        );
        for _ in 0..128 {
            sup.tick_backoff();
        }
        assert_eq!(
            sup.clamp_for_supply(
                136,
                Some(SensorReading {
                    value: 4100,
                    seq: 6
                }),
                false,
                false
            ),
            136
        );
    }
}
