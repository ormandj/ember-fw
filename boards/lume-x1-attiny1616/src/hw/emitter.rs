// SPDX-License-Identifier: MIT OR Apache-2.0

//! Lume-X1 boost converter (`PB3`), `DAC0`/`VREF`, and UDR sense-path control.

use ember_hal::udr::{UdrIo, execute_udr_transition};
use ember_hal::{GradualStep, MainEmitter, Sensors};

use super::{
    AUX_NEEDS_SYNC, HARD_TEMP_LATCHED, HW_THERM_HARD_TRIP_C, LumeX1Board, is_hard_temp_latched,
};
use crate::crt0::{
    delay_ms_5mhz, delay_us_5mhz, vporta_clear_bit, vportb_clear_bit, vportb_set_bit,
};
use crate::ramp::{DacVref, UdrState, lume_x1_cap_no_v250, lume_x1_state};
use crate::regs::{dac0, irq, mmio, vportb, vref};
use crate::supply::{LVP_OVERVOLTAGE_MV, LVP_START_MIN_MV};

impl LumeX1Board {
    #[inline(never)]
    pub(super) fn batt_in_range(&self, min_mv: u16) -> bool {
        matches!(
            self.battery_reading(),
            Some(r) if r.value >= min_mv && r.value <= LVP_OVERVOLTAGE_MV
        )
    }

    pub(super) fn temp_under(&self, max_excl_c: i16) -> bool {
        matches!(self.temp_reading(), Some(r) if r.value < max_excl_c)
    }

    #[inline(never)]
    fn apply_dac(dac: u8) {
        irq::free(|_| {
            // SAFETY: Runs inside `irq::free`; writes valid `DAC0.DATA` register.
            unsafe {
                let val = if HARD_TEMP_LATCHED.get_raw() { 0 } else { dac };
                mmio::write8(dac0::DATA, val);
            }
        });
    }

    #[inline(never)]
    fn apply_vref(vref_sel: DacVref) {
        irq::free(|_| {
            // SAFETY: Runs inside `irq::free`; writes valid `VREF.CTRLA` register.
            unsafe {
                let eff = if HARD_TEMP_LATCHED.get_raw() {
                    DacVref::V055
                } else {
                    vref_sel
                };
                mmio::modify8(
                    vref::CTRLA,
                    vref::DAC0REFSEL_MASK,
                    match eff {
                        DacVref::V055 => vref::DAC0_0V55,
                        DacVref::V250 => vref::DAC0_2V5,
                    },
                );
            }
        });
    }

    #[inline(never)]
    fn apply_path_rank(rank: u8) {
        irq::free(|_| {
            // SAFETY: Runs inside `irq::free`; toggles `PA7`, `PB5`, `PB4`.
            unsafe {
                let r = if HARD_TEMP_LATCHED.get_raw() { 0 } else { rank };
                let pb_set = (u8::from(r >= 2) << 5) | (u8::from(r >= 3) << 4);
                if r >= 1 {
                    crate::crt0::vporta_set_bit::<7>();
                } else {
                    vporta_clear_bit::<7>();
                }
                mmio::modify8(vportb::OUT, (1 << 5) | (1 << 4), pb_set);
            }
        });
    }

    fn switch_udr(&mut self, target: UdrState) {
        if target != self.current_udr {
            self.current_udr = execute_udr_transition(self, self.current_udr, target);
        }
    }

    #[inline(never)]
    fn apply_udr_level(&mut self, lvl: u8) -> UdrState {
        let st = lume_x1_state(lvl);
        self.switch_udr(st);
        self.applied_level = lvl;
        st
    }

    #[inline(never)]
    fn step_and_sample(&mut self, step_lvl: u8, req: u8, cold: bool) -> (bool, u8) {
        self.apply_udr_level(step_lvl);
        delay_ms_5mhz(1);
        self.sample_battery_blocking();
        let clamped = self.clamp_for_supply(req, cold);
        let healthy = self.supply.extreme_count() == 0 && self.batt_in_range(LVP_START_MIN_MV);
        (healthy && clamped >= step_lvl && clamped > 0, clamped)
    }

    #[inline(never)]
    fn clamp_for_supply(&mut self, level: u8, cold_start: bool) -> u8 {
        let hw_faulted = !self.hw_ok || is_hard_temp_latched();
        let reading = self.battery_reading();
        self.supply
            .clamp_for_supply(level, reading, cold_start, hw_faulted)
    }

    #[inline(never)]
    fn apply_target_level(&mut self, level: u8) -> u8 {
        let cold = !self.boost_on;
        let mut clamped = self.clamp_for_supply(level, cold);
        if clamped == 0 {
            self.off();
            return 0;
        }
        if !cold && clamped > self.applied_level && !self.batt_in_range(LVP_START_MIN_MV) {
            clamped = self.applied_level;
        }

        let mut can_advance = true;
        if cold {
            // 1. Establish zero DAC setpoint and enable VREF before asserting boost (PB3).
            irq::free(|_| {
                // SAFETY: Runs inside `irq::free` on valid `VREF`/`DAC0` registers.
                unsafe {
                    vporta_clear_bit::<4>();
                    mmio::modify8(vref::CTRLB, vref::DAC0REFEN, vref::DAC0REFEN);
                }
            });
            Self::apply_vref(DacVref::V055);
            Self::apply_dac(0);
            // SAFETY: Valid `DAC0.CTRLA` enable + output buffer configuration.
            unsafe { mmio::write8(dac0::CTRLA, dac0::ENABLE | dac0::OUTEN) };
            Self::apply_path_rank(0);
            delay_us_5mhz(50);
            let tripped = irq::free(|_| {
                // SAFETY: Runs inside `irq::free`; asserts PB3 boost enable only when safe.
                unsafe {
                    if HARD_TEMP_LATCHED.get_raw() {
                        true
                    } else {
                        vportb_set_bit::<3>();
                        false
                    }
                }
            });
            if tripped {
                self.off();
                return 0;
            }
            self.boost_on = true;
            // Synchronous boost soft-start settle (TPS61288 / MP3431 startup margin, >= 8.55 ms @ +5% OSC20M).
            delay_ms_5mhz(9);

            // 2. Apply bounded V055 pilot load (<= 6) via blank-before-switch, then sample cell.
            let pilot_lvl = lume_x1_cap_no_v250(clamped).min(6);
            let (passed, next_clamped) = self.step_and_sample(pilot_lvl, level, true);
            clamped = next_clamped;
            can_advance = passed && clamped != 0;
        }

        // 3. Stage any upward high-load transition through progressive V055 + V250 loads.
        let mut stage = 31u8;
        while can_advance && clamped >= stage {
            if self.applied_level < stage {
                let prev = self.applied_level;
                let (ok, next_clamped) = self.step_and_sample(stage, level, cold);
                clamped = next_clamped;
                if !ok {
                    if stage > 97 {
                        self.supply.trigger_v250_backoff();
                    }
                    clamped = prev.min(clamped);
                    break;
                }
            }
            stage = match stage {
                31 => 68,
                68 => 97,
                97 => 98,
                98 => 116,
                _ => break,
            };
        }
        if !self.supply.v250_allowed() {
            clamped = lume_x1_cap_no_v250(clamped);
        }
        let temp_ok = !is_hard_temp_latched();
        if clamped > 0 && temp_ok {
            let prev_level = self.applied_level;
            let raised = clamped > prev_level;
            let prev_vref = self.current_udr.vref;
            let target = self.apply_udr_level(clamped);

            // 4. Confirm cell stays healthy on every entry into V250 and upward steps within high Path 3 V250.
            if target.vref == DacVref::V250
                && (prev_vref != DacVref::V250 || (raised && clamped >= 98))
            {
                let (ok, confirmed) = self.step_and_sample(clamped, clamped, false);
                if !ok || confirmed < clamped {
                    self.supply.trigger_v250_backoff();
                    clamped = confirmed.min(lume_x1_cap_no_v250(clamped)).min(prev_level);
                    if clamped > 0 {
                        self.apply_udr_level(clamped);
                    }
                }
            }
        }
        let fault = is_hard_temp_latched() || !self.temp_under(HW_THERM_HARD_TRIP_C);
        if clamped == 0 || fault {
            self.off();
            return 0;
        }
        clamped
    }
}

impl UdrIo for LumeX1Board {
    fn set_dac(&mut self, dac: u8) {
        Self::apply_dac(dac);
    }

    fn set_vref(&mut self, vref_sel: DacVref) {
        Self::apply_vref(vref_sel);
    }

    fn set_path_rank(&mut self, rank: u8) {
        Self::apply_path_rank(rank);
    }

    fn delay_settle_us(&mut self, us: u8) {
        delay_us_5mhz(us);
    }
}

impl MainEmitter for LumeX1Board {
    #[inline(never)]
    fn off(&mut self) {
        // Safe shutdown order: DAC=0 -> V055 -> boost & OTG OFF first
        // (LED path clamps inductor energy) -> open UDR paths -> power down DAC0/VREF.
        irq::free(|_| {
            // SAFETY: Runs inside `irq::free`; zeroes emitter stage safely.
            unsafe {
                mmio::write8(dac0::DATA, 0);
                mmio::modify8(vref::CTRLA, vref::DAC0REFSEL_MASK, vref::DAC0_0V55);
                vporta_clear_bit::<4>();
                vportb_clear_bit::<3>();
                vporta_clear_bit::<7>();
                mmio::modify8(vportb::OUT, (1 << 5) | (1 << 4), 0);
                mmio::write8(dac0::CTRLA, 0);
                mmio::modify8(vref::CTRLB, vref::DAC0REFEN, 0);
                if HARD_TEMP_LATCHED.get_raw() || AUX_NEEDS_SYNC.get_raw() {
                    AUX_NEEDS_SYNC.set_raw(false);
                    self.aux_pin_cache = [None; 4];
                }
            }
        });
        self.boost_on = false;
        self.current_udr = UdrState::OFF;
        self.applied_level = 0;
    }

    fn set_level(&mut self, level: u8) -> u8 {
        self.apply_target_level(level)
    }

    fn gradual_step(&mut self, target: u8) -> GradualStep {
        let clamped = self.clamp_for_supply(target, false);
        if clamped == 0 {
            self.off();
            return GradualStep::Vetoed;
        }

        let goal = lume_x1_state(clamped);
        if !self.boost_on
            || goal.path_rank != self.current_udr.path_rank
            || goal.vref != self.current_udr.vref
            || self.current_udr.dac <= goal.dac
        {
            return GradualStep::Reached;
        }

        let next = self.current_udr.dac - 1;
        Self::apply_dac(next);
        self.current_udr.dac = next;
        GradualStep::InProgress
    }

    fn supervise(&mut self, target: u8) -> u8 {
        if !self.boost_on && self.current_udr.path_rank == 0 {
            return 0;
        }
        let exhausted = self.supply.tick_unhealthy();
        let safe = self.clamp_for_supply(target, false);
        if safe == 0 || exhausted {
            self.off();
            return 0;
        }
        let eff = safe.min(self.applied_level);
        if eff < self.applied_level
            || (self.current_udr.vref == DacVref::V250 && !self.supply.v250_allowed())
        {
            return self.apply_target_level(eff);
        }
        eff
    }

    fn is_output_active(&self) -> bool {
        self.boost_on || self.current_udr.path_rank != 0
    }

    fn next_ramp_level(&self, current: u8, dir: i8, ceil: u8) -> u8 {
        self.supply.next_ramp_level(current, dir, ceil)
    }
}
