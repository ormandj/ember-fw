// SPDX-License-Identifier: MIT OR Apache-2.0

//! Automatic thermal regulation, hard overtemp trip, stale-sensor fail-safe,
//! and non-bypassable low-voltage / over-voltage protection (LVP / OVP).

use ember_hal::{BatteryLimits, BoardCapabilities, MAX_LEVEL, MOON_LEVEL, SensorReading};

/// Active-mode ticks (~0.5 s at 64 Hz) max battery sample age permitted for `can_drive_main()`.
pub const BATT_FRESH_START_TICKS: u8 = 32;
/// Active-mode ticks (~2 s at 64 Hz) without a fresh battery reading before fail-safe cutoff.
pub const BATT_STALE_TICKS: u8 = 128;
/// Ticks (~0.25 s at 64 Hz) of missing (`None`) battery sensor before immediate cutoff latch.
pub const BATT_MISSING_CUTOFF_TICKS: u8 = 16;
/// Active-mode ticks (~2 s at 64 Hz) without a fresh temperature reading before soft cap.
pub const TEMP_STALE_TICKS: u8 = 128;
/// Active-mode ticks (~3 s at 64 Hz) without a fresh temperature reading before latched hard shutoff.
pub const TEMP_STALE_SHUTOFF_TICKS: u8 = 192;

/// Active-mode ticks (~2.5 s at 64 Hz) between regulated LVP stepdowns.
pub const LVP_COOLDOWN_TICKS: u8 = 160;
/// Mild-sag wattage-shedding step (~50% power reduction on `p = 5.0` curve).
pub const LVP_MILD_STEP_LEVELS: u8 = 12;
/// Heavy-sag emergency rescue step (~75–80% power reduction when `< cutoff_mv`).
pub const LVP_HEAVY_STEP_LEVELS: u8 = 24;

// Legacy convenience constants matching BatteryLimits::LI_ION_1S for host tests and docs.
pub const LVP_STEPDOWN_MV: u16 = BatteryLimits::LI_ION_1S.stepdown_mv;
pub const LVP_CUTOFF_MV: u16 = BatteryLimits::LI_ION_1S.cutoff_mv;
pub const LVP_IMMEDIATE_CUTOFF_MV: u16 = BatteryLimits::LI_ION_1S.immediate_cutoff_mv;
pub const LVP_OVERVOLTAGE_MV: u16 = BatteryLimits::LI_ION_1S.overvoltage_mv;
pub const LVP_OVP_REARM_MV: u16 = BatteryLimits::LI_ION_1S.ovp_rearm_mv;
pub const LVP_REARM_MV: u16 = BatteryLimits::LI_ION_1S.rearm_mv;
pub const LVP_CEIL_REARM_MV: u16 = BatteryLimits::LI_ION_1S.ceil_rearm_mv;
pub const OTG_CUTOFF_MV: u16 = BatteryLimits::LI_ION_1S.otg_cutoff_mv;
pub const OTG_REARM_MV: u16 = BatteryLimits::LI_ION_1S.otg_rearm_mv;
pub const DD_FET_SAG_MV: u16 = BatteryLimits::LI_ION_1S.dd_fet_sag_mv;
pub const DD_FET_REARM_MV: u16 = BatteryLimits::LI_ION_1S.dd_fet_rearm_mv;

/// Thermal controller output for a 64 Hz tick.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum ThermalAction {
    Ok,
    /// Step down gradually toward this level.
    StepDownGradual(u8),
    /// Apply this reduced level immediately (urgent overtemp or stale-sensor cap).
    StepDownImmediate(u8),
    /// Hard overtemperature or dead-sensor trip: shut down main emitter.
    HardTrip,
}

#[inline]
const fn in_range_u16(v: u16, lo: u16, hi: u16) -> bool {
    v >= lo && v <= hi
}

/// Thermal regulation and latched hard-overtemperature controller.
#[derive(Copy, Clone, Debug)]
pub struct ThermalController {
    last_seq: u8,
    stale_ticks: u8,
    cooldown_ticks: u8,
    last_band: u8,
    cool_samples: u8,
    last_temp_c: i16,
    filtered_temp_x4: i16,
    has_valid_sample: bool,
    therm_ceiling: u8,
    hard_tripped: bool,
    sensor_fault_latched: bool,
}

impl Default for ThermalController {
    fn default() -> Self {
        Self::new()
    }
}

impl ThermalController {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            last_seq: 0,
            stale_ticks: 0,
            cooldown_ticks: 0,
            last_band: 0,
            cool_samples: 0,
            last_temp_c: 25,
            filtered_temp_x4: 25 << 2,
            has_valid_sample: false,
            therm_ceiling: MAX_LEVEL,
            hard_tripped: false,
            sensor_fault_latched: false,
        }
    }

    /// Returns `true` if a hard overtemperature or dead-sensor trip is currently latched.
    #[must_use]
    pub const fn is_hard_tripped(&self) -> bool {
        self.hard_tripped
    }

    /// Returns `true` if temperature readings have been missing or frozen `>= TEMP_STALE_TICKS`.
    #[must_use]
    pub const fn is_stale(&self) -> bool {
        self.stale_ticks >= TEMP_STALE_TICKS
    }

    /// Returns `true` if the hard trip was caused by a dead/missing temperature sensor.
    #[must_use]
    pub const fn is_sensor_fault(&self) -> bool {
        self.sensor_fault_latched
    }

    /// Persistent soft thermal output ceiling (`1..=MAX_LEVEL`).
    #[must_use]
    pub const fn ceiling(&self) -> u8 {
        self.therm_ceiling
    }

    /// Latches post-fault-reset thermal qualification requiring 4 consecutive cool readings.
    pub const fn require_post_reset_cool(&mut self) {
        self.hard_tripped = true;
        self.sensor_fault_latched = false;
        self.cool_samples = 0;
    }

    /// Resets transient cooldown only (never clears `hard_tripped`, `stale_ticks`, or `therm_ceiling`).
    pub const fn reset(&mut self) {
        self.cooldown_ticks = 0;
        self.last_band = 0;
    }

    /// Derates initial turn-on output if the light is already at or above `therm_ceil_c` or `None`.
    #[must_use]
    pub const fn startup_cap(
        &self,
        reading: Option<SensorReading<i16>>,
        caps: &BoardCapabilities,
    ) -> u8 {
        match reading {
            Some(r) if r.value < caps.therm_ceil_c => caps.max_level,
            _ => caps.min_therm_level,
        }
    }

    const fn can_operate_under(
        &self,
        reading: Option<SensorReading<i16>>,
        max_inclusive_c: i16,
    ) -> bool {
        if self.hard_tripped || self.stale_ticks >= TEMP_STALE_TICKS {
            return false;
        }
        matches!(reading, Some(r) if r.value <= max_inclusive_c)
    }

    /// Returns `true` if thermal state and current sensor reading permit main emitter operation,
    /// optionally enforcing the soft thermal ceiling as well.
    #[must_use]
    pub fn can_drive_checked(
        &self,
        reading: Option<SensorReading<i16>>,
        caps: &BoardCapabilities,
        check_soft_limit: bool,
    ) -> bool {
        let max_c = if check_soft_limit {
            caps.therm_ceil_c.min(caps.therm_hard_trip_c) - 1
        } else {
            caps.therm_hard_trip_c - 1
        };
        self.can_operate_under(reading, max_c)
            && (!check_soft_limit
                || !self.has_valid_sample
                || ((self.filtered_temp_x4 + 2) >> 2) < caps.therm_ceil_c)
    }

    /// Returns `true` if thermal state permits enabling USB-C OTG powerbank mode (`5 C` hysteresis).
    #[must_use]
    pub const fn can_enable_otg(
        &self,
        reading: Option<SensorReading<i16>>,
        caps: &BoardCapabilities,
    ) -> bool {
        self.can_operate_under(reading, caps.therm_ceil_c - 5)
    }

    /// Returns `true` if thermal state requires cutting USB-C OTG powerbank mode (`>= soft ceil`).
    #[must_use]
    pub const fn otg_should_cutoff(
        &self,
        reading: Option<SensorReading<i16>>,
        caps: &BoardCapabilities,
    ) -> bool {
        !self.can_operate_under(reading, caps.therm_ceil_c - 1)
    }

    /// Latches a hard overtemperature trip immediately (e.g., on hardware/ISR veto).
    pub const fn latch_hard_trip(&mut self, min_therm_level: u8) {
        self.trip_hard(false, min_therm_level);
    }

    #[inline(never)]
    const fn trip_hard(&mut self, sensor_fault: bool, min_therm_level: u8) {
        self.hard_tripped = true;
        self.sensor_fault_latched = sensor_fault;
        self.cool_samples = 0;
        self.therm_ceiling = min_therm_level;
    }

    #[inline(never)]
    fn record_sample(
        &mut self,
        reading: Option<SensorReading<i16>>,
        tick_weight: u8,
        therm_ceil_c: i16,
        therm_hard_trip_c: i16,
        min_therm_level: u8,
        max_level: u8,
    ) -> Option<(i16, bool)> {
        let Some(r) = reading else {
            self.stale_ticks = self
                .stale_ticks
                .saturating_add(tick_weight)
                .min(TEMP_STALE_SHUTOFF_TICKS);
            self.cool_samples = 0;
            if self.stale_ticks >= TEMP_STALE_SHUTOFF_TICKS {
                self.trip_hard(true, min_therm_level);
            }
            return None;
        };

        let new_sample = !self.has_valid_sample || self.last_seq != r.seq;
        if new_sample {
            self.last_seq = r.seq;
            self.stale_ticks = 0;
            let scaled = r.value.clamp(-200, 300) << 2;
            if self.has_valid_sample {
                self.filtered_temp_x4 += (scaled - self.filtered_temp_x4 + 2) >> 2;
            } else {
                self.filtered_temp_x4 = scaled;
                self.has_valid_sample = true;
            }
        } else {
            self.stale_ticks = self
                .stale_ticks
                .saturating_add(tick_weight)
                .min(TEMP_STALE_SHUTOFF_TICKS);
        }

        if self.stale_ticks >= TEMP_STALE_TICKS {
            self.cool_samples = 0;
            if self.stale_ticks >= TEMP_STALE_SHUTOFF_TICKS {
                self.trip_hard(true, min_therm_level);
            }
        } else if r.value >= therm_hard_trip_c {
            self.trip_hard(false, min_therm_level);
        } else if self.hard_tripped {
            if new_sample && r.value <= therm_ceil_c - 5 {
                if self.cool_samples < 4 {
                    self.cool_samples += 1;
                }
                if self.cool_samples >= 4 {
                    self.hard_tripped = false;
                    self.sensor_fault_latched = false;
                    self.cool_samples = 0;
                    self.therm_ceiling = max_level;
                    return Some((r.value, new_sample));
                }
            } else if new_sample {
                self.cool_samples = 0;
            }
        } else {
            return Some((r.value, new_sample));
        }

        self.last_temp_c = r.value;
        None
    }

    fn relax_ceiling(&mut self, temp_c: i16, new_sample: bool, step: u8, caps: &BoardCapabilities) {
        if new_sample && temp_c <= caps.therm_ceil_c - 3 {
            self.therm_ceiling = self.therm_ceiling.saturating_add(step).min(caps.max_level);
        }
    }

    /// Updates thermal state from the latest sensor reading (called at 64 Hz while active).
    #[expect(
        clippy::inline_always,
        reason = "Single firmware call site; enables constant-folding of board capabilities on AVR"
    )]
    #[inline(always)]
    pub fn update(
        &mut self,
        reading: Option<SensorReading<i16>>,
        current_target: u8,
        caps: &BoardCapabilities,
    ) -> ThermalAction {
        let Some((temp_c, new_sample)) = self.record_sample(
            reading,
            1,
            caps.therm_ceil_c,
            caps.therm_hard_trip_c,
            caps.min_therm_level,
            caps.max_level,
        ) else {
            if self.hard_tripped {
                return ThermalAction::HardTrip;
            }
            self.therm_ceiling = self.therm_ceiling.min(caps.min_therm_level);
            return if current_target > caps.min_therm_level {
                ThermalAction::StepDownImmediate(caps.min_therm_level)
            } else {
                ThermalAction::Ok
            };
        };

        self.cooldown_ticks = self.cooldown_ticks.saturating_sub(1);

        let eval_temp = temp_c.max((self.filtered_temp_x4 + 2) >> 2);
        let rising = temp_c > self.last_temp_c;
        self.last_temp_c = temp_c;

        if eval_temp < caps.therm_ceil_c {
            self.last_band = 0;
            if self.cooldown_ticks == 0 {
                self.relax_ceiling(temp_c, new_sample, 2, caps);
            }
            return ThermalAction::Ok;
        }

        if current_target <= caps.min_therm_level {
            self.therm_ceiling = self.therm_ceiling.min(caps.min_therm_level);
            return ThermalAction::Ok;
        }

        // Exit discrete DD FET (`current_target > regulated_ceil`) immediately to `regulated_ceil`
        // with `last_band = 0` and short cooldown (`0.5 s`), so urgent band 1/2/3 stepdowns on the
        // regulated stage preempt without any 3-second lockout.
        if caps.has_dd_fet() && current_target > caps.regulated_ceil {
            if self.cooldown_ticks > 0 {
                return ThermalAction::Ok;
            }
            self.last_band = 0;
            self.cooldown_ticks = 32;
            let next = caps.regulated_ceil.max(caps.min_therm_level);
            self.therm_ceiling = self.therm_ceiling.min(next);
            return ThermalAction::StepDownImmediate(next);
        }

        let excess = eval_temp - caps.therm_ceil_c;
        let (band, cd, step, immediate): (u8, u8, u8, bool) = if excess >= 8 {
            (3, 16, 12, true)
        } else if excess >= 4 {
            (2, 24, 6, true)
        } else {
            (1, 48, if rising { 4 } else { 2 }, false)
        };
        if self.cooldown_ticks > 0 && band <= self.last_band {
            return ThermalAction::Ok;
        }
        self.last_band = band;
        self.cooldown_ticks = cd;
        let next = current_target
            .saturating_sub(step)
            .max(caps.min_therm_level);
        self.therm_ceiling = self.therm_ceiling.min(next);
        if immediate {
            ThermalAction::StepDownImmediate(next)
        } else {
            ThermalAction::StepDownGradual(next)
        }
    }

    /// Evaluates thermal latch clearance, staleness, and ceiling relaxation when idle/off.
    pub fn update_standby(
        &mut self,
        reading: Option<SensorReading<i16>>,
        caps: &BoardCapabilities,
        tick_weight: u8,
    ) {
        if let Some((temp_c, new_sample)) = self.record_sample(
            reading,
            tick_weight,
            caps.therm_ceil_c,
            caps.therm_hard_trip_c,
            caps.min_therm_level,
            caps.max_level,
        ) {
            self.relax_ceiling(temp_c, new_sample, 4, caps);
            self.last_temp_c = temp_c;
        }
    }
}

/// Result of an LVP / OVP evaluation tick.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum LvpAction {
    Ok,
    /// Soft battery sag stepdown.
    StepDown(u8),
    /// Critical battery cutoff, overvoltage trip, or dead/stale voltage sensor trip.
    Cutoff,
}

/// Sample-counted, latched low-voltage and over-voltage protection controller.
#[derive(Copy, Clone, Debug)]
pub struct LvpController {
    last_seq: Option<u8>,
    stale_ticks: u8,
    low_samples: u8,
    critical_samples: u8,
    extreme_samples: u8,
    extreme_was_ov: bool,
    rearm_samples: u8,
    dd_fet_sag_samples: u8,
    cooldown_ticks: u8,
    lvp_ceiling: u8,
    cutoff_latched: bool,
}

impl Default for LvpController {
    fn default() -> Self {
        Self::new()
    }
}

impl LvpController {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            last_seq: None,
            stale_ticks: 0,
            low_samples: 0,
            critical_samples: 0,
            extreme_samples: 0,
            extreme_was_ov: false,
            rearm_samples: 0,
            dd_fet_sag_samples: 0,
            cooldown_ticks: 0,
            lvp_ceiling: MAX_LEVEL,
            cutoff_latched: false,
        }
    }

    /// Returns `true` if critical LVP/OVP/sensor-fault cutoff is latched until supply recovers.
    #[must_use]
    pub const fn is_cutoff_latched(&self) -> bool {
        self.cutoff_latched
    }

    /// Returns `true` if battery sensor updates have gone stale.
    #[must_use]
    pub const fn is_stale(&self) -> bool {
        self.stale_ticks >= BATT_STALE_TICKS
    }

    /// Latches a supply cutoff in core (e.g., when hardware supervision vetoes output).
    pub const fn latch_fault(&mut self) {
        self.cutoff_latched = true;
        self.rearm_samples = 0;
    }

    /// Persistent LVP output ceiling (`1..=MAX_LEVEL`).
    #[must_use]
    pub const fn ceiling(&self) -> u8 {
        self.lvp_ceiling
    }

    /// Resets transient sample counters and stepdown cooldown (never clears `cutoff_latched`,
    /// `stale_ticks`, or `lvp_ceiling`).
    pub const fn reset(&mut self) {
        self.low_samples = 0;
        self.critical_samples = 0;
        self.extreme_samples = 0;
        self.dd_fet_sag_samples = 0;
        self.cooldown_ticks = 0;
    }

    /// Caps initial turn-on output to `regulated_ceil` on discrete DD FET boards when supply
    /// voltage is missing or below `dd_fet_rearm_mv`.
    #[expect(
        clippy::inline_always,
        reason = "Single firmware call site; enables constant-folding of board capabilities on AVR"
    )]
    #[must_use]
    #[inline(always)]
    pub const fn startup_cap(
        &self,
        reading: Option<SensorReading<u16>>,
        caps: &BoardCapabilities,
    ) -> u8 {
        if !caps.has_dd_fet() {
            return caps.max_level;
        }
        match reading {
            Some(r) if r.value >= caps.battery.dd_fet_rearm_mv => caps.max_level,
            _ => caps.regulated_ceil,
        }
    }

    #[inline(never)]
    const fn supply_in_window(
        &self,
        reading: Option<SensorReading<u16>>,
        min_mv: u16,
        max_mv: u16,
        max_stale: u8,
    ) -> bool {
        if self.cutoff_latched || self.stale_ticks >= max_stale {
            return false;
        }
        matches!(
            reading,
            Some(r) if r.value >= min_mv && r.value <= max_mv
        )
    }

    /// Returns `true` if turning on the main emitter is permitted by current fresh battery state.
    #[must_use]
    pub const fn can_drive_main(
        &self,
        reading: Option<SensorReading<u16>>,
        batt: &BatteryLimits,
    ) -> bool {
        self.supply_in_window(
            reading,
            batt.cutoff_mv,
            batt.overvoltage_mv,
            BATT_FRESH_START_TICKS,
        )
    }

    #[inline(never)]
    fn update_common(
        &mut self,
        reading: Option<SensorReading<u16>>,
        batt: &BatteryLimits,
        tick_weight: u8,
        latch_missing_fast: bool,
    ) -> Option<(u16, bool)> {
        let Some(r) = reading else {
            let limit = if latch_missing_fast {
                BATT_MISSING_CUTOFF_TICKS
            } else {
                BATT_STALE_TICKS
            };
            self.stale_ticks = self.stale_ticks.saturating_add(tick_weight).min(limit);
            self.rearm_samples = 0;
            self.low_samples = 0;
            if self.stale_ticks >= limit {
                self.cutoff_latched = true;
            }
            return None;
        };

        let new_sample = self.last_seq != Some(r.seq);
        if new_sample {
            self.last_seq = Some(r.seq);
        }
        let in_range = r.value >= batt.cutoff_mv && r.value <= batt.overvoltage_mv;
        if new_sample && in_range {
            self.stale_ticks = 0;
        } else {
            self.stale_ticks = self
                .stale_ticks
                .saturating_add(tick_weight)
                .min(BATT_STALE_TICKS);
        }

        if self.stale_ticks >= BATT_STALE_TICKS {
            self.cutoff_latched = true;
            self.rearm_samples = 0;
            return None;
        }

        let is_ov = r.value > batt.overvoltage_mv;
        let is_crit_uv = r.value < batt.immediate_cutoff_mv;
        if r.value < batt.cutoff_mv {
            if new_sample {
                if self.critical_samples < 4 {
                    self.critical_samples += 1;
                }
                if self.critical_samples >= 4 {
                    self.cutoff_latched = true;
                }
            }
        } else {
            self.critical_samples = 0;
        }

        if is_ov || is_crit_uv {
            self.rearm_samples = 0;
            self.low_samples = 0;
            if self.extreme_was_ov != is_ov {
                self.extreme_samples = 0;
                self.extreme_was_ov = is_ov;
            }
            if new_sample {
                if self.extreme_samples < 2 {
                    self.extreme_samples += 1;
                }
                if self.extreme_samples >= 2 {
                    self.cutoff_latched = true;
                }
            }
            return if self.cutoff_latched {
                None
            } else {
                Some((r.value, new_sample))
            };
        }
        self.extreme_samples = 0;

        if self.cutoff_latched {
            if new_sample && in_range_u16(r.value, batt.rearm_mv, batt.ovp_rearm_mv) {
                if self.rearm_samples < 4 {
                    self.rearm_samples += 1;
                }
                if self.rearm_samples >= 4 {
                    self.cutoff_latched = false;
                    self.rearm_samples = 0;
                    self.critical_samples = 0;
                } else {
                    return None;
                }
            } else {
                if new_sample {
                    self.rearm_samples = 0;
                }
                return None;
            }
        }

        Some((r.value, new_sample))
    }

    /// Evaluates battery voltage at 64 Hz while the main emitter is active.
    #[expect(
        clippy::inline_always,
        reason = "Single firmware call site; enables constant-folding of board capabilities on AVR"
    )]
    #[inline(always)]
    pub fn update_active(
        &mut self,
        reading: Option<SensorReading<u16>>,
        current_target: u8,
        caps: &BoardCapabilities,
    ) -> LvpAction {
        let batt = caps.battery;
        self.cooldown_ticks = self.cooldown_ticks.saturating_sub(1);

        let Some((mv, new_sample)) = self.update_common(reading, batt, 1, true) else {
            return if self.cutoff_latched {
                LvpAction::Cutoff
            } else {
                LvpAction::Ok
            };
        };

        if caps.has_dd_fet() {
            if current_target > caps.regulated_ceil && mv < batt.dd_fet_sag_mv {
                if new_sample && self.dd_fet_sag_samples < 2 {
                    self.dd_fet_sag_samples += 1;
                }
                if self.dd_fet_sag_samples >= 2 {
                    self.dd_fet_sag_samples = 0;
                    let next = caps.regulated_ceil.max(MOON_LEVEL);
                    self.lvp_ceiling = self.lvp_ceiling.min(next);
                    return LvpAction::StepDown(next);
                }
            } else if new_sample {
                self.dd_fet_sag_samples = 0;
            }
        }

        let mut step_levels = 0u8;
        if new_sample && self.critical_samples == 2 && mv < batt.cutoff_mv {
            // Heavy sag rescue (< cutoff_mv for 2 fresh samples): bypass cooldown and shed ~78% power.
            step_levels = LVP_HEAVY_STEP_LEVELS;
        } else if mv < batt.stepdown_mv {
            if new_sample && self.low_samples < 8 {
                self.low_samples += 1;
            }
            if self.low_samples >= 8 && self.cooldown_ticks == 0 {
                // Fixed-stop (~50% wattage) reduction on Stevens p = 5.0 curve.
                step_levels = LVP_MILD_STEP_LEVELS;
            }
        } else {
            self.low_samples = 0;
        }

        if step_levels > 0 && current_target > MOON_LEVEL {
            self.low_samples = 0;
            self.cooldown_ticks = LVP_COOLDOWN_TICKS;
            let next = current_target.saturating_sub(step_levels).max(MOON_LEVEL);
            self.lvp_ceiling = self.lvp_ceiling.min(next);
            return LvpAction::StepDown(next);
        }

        LvpAction::Ok
    }

    /// Updates LVP/OVP latch, staleness, and hysteresis during standby/off/lockout.
    pub fn update_standby(
        &mut self,
        reading: Option<SensorReading<u16>>,
        batt: &BatteryLimits,
        tick_weight: u8,
    ) {
        if let Some((mv, new_sample)) = self.update_common(reading, batt, tick_weight, false)
            && new_sample
            && in_range_u16(mv, batt.ceil_rearm_mv, batt.ovp_rearm_mv)
        {
            // Only restore full LVP ceiling while idle/off with strong recovery voltage.
            self.lvp_ceiling = MAX_LEVEL;
        }
    }

    /// Returns `true` if USB-C OTG powerbank host mode may be enabled right now.
    #[must_use]
    pub const fn can_enable_otg(
        &self,
        reading: Option<SensorReading<u16>>,
        batt: &BatteryLimits,
    ) -> bool {
        self.supply_in_window(
            reading,
            batt.otg_rearm_mv,
            batt.overvoltage_mv,
            BATT_STALE_TICKS,
        )
    }

    /// Returns `true` if USB-C OTG powerbank host mode must be shut off immediately.
    #[must_use]
    pub const fn otg_should_cutoff(
        &self,
        reading: Option<SensorReading<u16>>,
        batt: &BatteryLimits,
    ) -> bool {
        !self.supply_in_window(
            reading,
            batt.otg_cutoff_mv,
            batt.overvoltage_mv,
            BATT_STALE_TICKS,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_caps(regulated_ceil: u8) -> BoardCapabilities {
        BoardCapabilities {
            max_level: MAX_LEVEL,
            regulated_ceil,
            default_level: 55,
            blinky_level: 19,
            sos_level: 64,
            sos_high_level: 97,
            stepped_levels: &[13, 39, 65, 91, 117],
            has_rgb_aux: true,
            has_button_led: true,
            has_powerbank: false,
            therm_ceil_c: 50,
            therm_hard_trip_c: 65,
            min_therm_level: 61,
            aux_only_feedback: false,
            allow_nvram_save: true,
            is_safe_bringup: false,
            battery: &BatteryLimits::LI_ION_1S,
        }
    }

    #[test]
    fn dd_fet_thermal_stepdown_does_not_lock_out_urgent_regulated_band() {
        let caps = test_caps(135);
        let mut tc = ThermalController::new();
        // Exiting discrete DD FET at level 136 while hot drops to 135 and sets short cooldown.
        assert_eq!(
            tc.update(Some(SensorReading { value: 52, seq: 1 }), 136, &caps),
            ThermalAction::StepDownImmediate(135)
        );
        // Very next tick at 58 C (excess >= 8 -> Band 3) MUST preempt immediately, not wait 3 s!
        assert_eq!(
            tc.update(Some(SensorReading { value: 58, seq: 2 }), 135, &caps),
            ThermalAction::StepDownImmediate(123)
        );
    }

    #[test]
    fn thermal_filter_clamping_and_stale_recovery_streak() {
        let caps = test_caps(MAX_LEVEL);
        let mut tc = ThermalController::new();
        assert_ne!(
            tc.update(
                Some(SensorReading {
                    value: i16::MIN,
                    seq: 1
                }),
                50,
                &caps,
            ),
            ThermalAction::HardTrip
        );
        assert_eq!(
            tc.update(Some(SensorReading { value: 70, seq: 2 }), 50, &caps),
            ThermalAction::HardTrip
        );
        assert!(tc.is_hard_tripped());

        for seq in 3..=5u8 {
            tc.update_standby(Some(SensorReading { value: 40, seq }), &caps, 1);
            assert!(tc.is_hard_tripped());
        }
        // Stale outage resets the cool_samples streak.
        for _ in 0..=TEMP_STALE_SHUTOFF_TICKS {
            tc.update_standby(Some(SensorReading { value: 40, seq: 5 }), &caps, 1);
        }
        for seq in 6..=8u8 {
            tc.update_standby(Some(SensorReading { value: 40, seq }), &caps, 1);
            assert!(tc.is_hard_tripped());
        }
        tc.update_standby(Some(SensorReading { value: 40, seq: 9 }), &caps, 1);
        assert!(!tc.is_hard_tripped());
    }

    #[test]
    fn lvp_glitch_filters_and_stale_extreme_budgets() {
        let caps = test_caps(MAX_LEVEL);

        // Opposing or intermittent single glitches recover if healthy returns; 2 consecutive latch.
        let mut lvp = LvpController::new();
        for (seq, mv) in [(1, 2740), (2, 4550), (3, 2740)] {
            assert_eq!(
                lvp.update_active(Some(SensorReading { value: mv, seq }), 50, &caps),
                LvpAction::Ok
            );
            assert!(!lvp.is_cutoff_latched());
        }
        assert_eq!(
            lvp.update_active(
                Some(SensorReading {
                    value: 2740,
                    seq: 4
                }),
                50,
                &caps
            ),
            LvpAction::Cutoff
        );
        assert!(lvp.is_cutoff_latched());

        // Alternating None + OVP trips immediately on the 2nd OVP sample.
        let mut lvp_ov = LvpController::new();
        assert_eq!(
            lvp_ov.update_active(
                Some(SensorReading {
                    value: 4600,
                    seq: 1
                }),
                50,
                &caps
            ),
            LvpAction::Ok
        );
        assert_eq!(lvp_ov.update_active(None, 50, &caps), LvpAction::Ok);
        assert_eq!(
            lvp_ov.update_active(
                Some(SensorReading {
                    value: 4600,
                    seq: 2
                }),
                50,
                &caps
            ),
            LvpAction::Cutoff
        );

        // Alternating opposing extremes (4600 / 2500) without an in-range sample trip within stale budget.
        let mut lvp_opp = LvpController::new();
        let mut tripped = false;
        for seq in 1..=(u16::from(BATT_STALE_TICKS) + 2) {
            let mv = if seq % 2 == 0 { 4600 } else { 2500 };
            if lvp_opp.update_active(
                Some(SensorReading {
                    value: mv,
                    seq: seq.to_le_bytes()[0],
                }),
                50,
                &caps,
            ) == LvpAction::Cutoff
            {
                tripped = true;
                break;
            }
        }
        assert!(tripped && lvp_opp.is_cutoff_latched());

        // Alternating critical UV (2900) and sustained UV (3000) rescues at sample 2 and latches on 4th.
        let mut lvp_alt = LvpController::new();
        assert_eq!(
            lvp_alt.update_active(
                Some(SensorReading {
                    value: 2900,
                    seq: 1
                }),
                50,
                &caps
            ),
            LvpAction::Ok
        );
        assert_eq!(
            lvp_alt.update_active(
                Some(SensorReading {
                    value: 3000,
                    seq: 2
                }),
                50,
                &caps
            ),
            LvpAction::StepDown(50 - LVP_HEAVY_STEP_LEVELS)
        );
        assert_eq!(
            lvp_alt.update_active(
                Some(SensorReading {
                    value: 2900,
                    seq: 3
                }),
                50 - LVP_HEAVY_STEP_LEVELS,
                &caps
            ),
            LvpAction::Ok
        );
        assert_eq!(
            lvp_alt.update_active(
                Some(SensorReading {
                    value: 3000,
                    seq: 4
                }),
                50 - LVP_HEAVY_STEP_LEVELS,
                &caps
            ),
            LvpAction::Cutoff
        );
    }

    #[test]
    fn two_tier_adaptive_lvp_shedding_mild_then_heavy_rescue() {
        let caps = test_caps(MAX_LEVEL);
        let mut lvp = LvpController::new();
        let mut target = 117u8;

        // 7 samples < 3150 mV accumulate without stepping; 8th triggers -12 level mild stepdown.
        for seq in 1..=7u8 {
            assert_eq!(
                lvp.update_active(Some(SensorReading { value: 3120, seq }), target, &caps),
                LvpAction::Ok
            );
        }
        assert_eq!(
            lvp.update_active(
                Some(SensorReading {
                    value: 3120,
                    seq: 8
                }),
                target,
                &caps
            ),
            LvpAction::StepDown(105)
        );
        target = 105;
        assert_eq!(lvp.ceiling(), 105);

        // Mild sag cannot trigger again while cooldown (160 ticks) is active.
        for seq in 9..=20u8 {
            assert_eq!(
                lvp.update_active(Some(SensorReading { value: 3120, seq }), target, &caps),
                LvpAction::Ok
            );
        }

        // Sudden heavy sag (< 3050 mV) during cooldown bypasses cooldown on 2nd fresh sample (-24).
        assert_eq!(
            lvp.update_active(
                Some(SensorReading {
                    value: 3020,
                    seq: 21
                }),
                target,
                &caps
            ),
            LvpAction::Ok
        );
        assert_eq!(
            lvp.update_active(
                Some(SensorReading {
                    value: 3020,
                    seq: 22
                }),
                target,
                &caps
            ),
            LvpAction::StepDown(81)
        );
        assert_eq!(lvp.ceiling(), 81);
    }

    #[test]
    fn dd_fet_sag_filters_glitch_drops_to_regulated_without_lvp_cooldown_lockout() {
        let caps_dd = test_caps(135);
        let caps_reg = test_caps(MAX_LEVEL);
        let mut lvp = LvpController::new();

        assert_eq!(
            lvp.startup_cap(
                Some(SensorReading {
                    value: 3440,
                    seq: 1
                }),
                &caps_dd
            ),
            135
        );
        assert_eq!(lvp.startup_cap(None, &caps_dd), 135);
        assert_eq!(
            lvp.startup_cap(
                Some(SensorReading {
                    value: 3450,
                    seq: 2
                }),
                &caps_dd
            ),
            136
        );
        assert_eq!(
            lvp.startup_cap(
                Some(SensorReading {
                    value: 3200,
                    seq: 3
                }),
                &caps_reg
            ),
            136
        );

        // Single sag glitch < 3300 mV followed by >= 3300 mV does not drop DD FET.
        assert_eq!(
            lvp.update_active(
                Some(SensorReading {
                    value: 3250,
                    seq: 4
                }),
                136,
                &caps_dd
            ),
            LvpAction::Ok
        );
        assert_eq!(
            lvp.update_active(
                Some(SensorReading {
                    value: 3350,
                    seq: 5
                }),
                136,
                &caps_dd
            ),
            LvpAction::Ok
        );
        assert_eq!(lvp.ceiling(), 136);

        // Two consecutive fresh samples < 3300 mV drop immediately to regulated_ceil (135),
        // without setting LVP stepdown cooldown_ticks so regulated < 3150 mV isn't delayed.
        assert_eq!(
            lvp.update_active(
                Some(SensorReading {
                    value: 3100,
                    seq: 6
                }),
                136,
                &caps_dd
            ),
            LvpAction::Ok
        );
        assert_eq!(
            lvp.update_active(
                Some(SensorReading {
                    value: 3100,
                    seq: 7
                }),
                136,
                &caps_dd
            ),
            LvpAction::StepDown(135)
        );
        assert_eq!(lvp.ceiling(), 135);
        assert_eq!(lvp.cooldown_ticks, 0);
    }
}
