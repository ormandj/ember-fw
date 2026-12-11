// SPDX-License-Identifier: MIT OR Apache-2.0

//! Asynchronous & blocking `ADC0` measurement and ISR-level hard-overtemp protection.

use super::{
    ADC_DISCARD_NEXT, ADC_INFLIGHT_PHASE, ADC_PHASE, AUX_NEEDS_SYNC, BATT_MV_FILT, BATT_MV_RAW,
    BATT_SEQ, BATT_VALID, HARD_TEMP_LATCHED, HARD_TEMP_TRIP_EVENT, HW_THERM_HARD_TRIP_C,
    LumeX1Board, TEMP_C, TEMP_SEQ, TEMP_VALID,
};
use crate::crt0::{poll_addr_bits, safe_kill_outputs};
use crate::math::{batt_mv_from_adc, temp_c_from_adc};
use crate::regs::{adc0, irq, mmio, sigrow, vref};
use ember_hal::MainEmitter;

const ADC_SPIN_LIMIT: u16 = 12_500;

impl LumeX1Board {
    #[inline(never)]
    fn sample_channel_blocking(&mut self, phase: u8) {
        irq::free(|_| {
            // SAFETY: Runs inside `irq::free`.
            unsafe {
                ADC_PHASE.set_raw(phase);
                ADC_INFLIGHT_PHASE.set_raw(phase);
                ADC_DISCARD_NEXT.set_raw(false);
                if phase == 0 {
                    BATT_VALID.set_raw(false);
                } else {
                    TEMP_VALID.set_raw(false);
                }
            }
        });
        self.start_adc_conversion(phase, false);
        // Discard first sample after mux/VREF change per ATtiny1616 ADC best practice.
        if Self::wait_adc_resrdy_bounded() {
            // SAFETY: Reads & clears ADC0 result, triggers second conversion under `irq::free` when ready.
            unsafe {
                let _ = mmio::adc0_read_res();
                mmio::write8(adc0::INTFLAGS, adc0::RESRDY);
                mmio::write8(adc0::COMMAND, adc0::STCONV);
            }
            if Self::wait_adc_resrdy_bounded() {
                // SAFETY: Reading RESL before RESH inside `irq::free` after RESRDY.
                irq::free(|_| unsafe {
                    let res = mmio::adc0_read_res();
                    process_adc_result(phase, res);
                });
            }
        }
        self.cancel_adc(false);
    }

    pub(super) fn kick_adc_blocking_initial(&mut self) {
        for phase in 0..=1u8 {
            self.sample_channel_blocking(phase);
        }
    }

    #[inline(never)]
    pub(super) fn sample_battery_blocking(&mut self) {
        self.cancel_adc(false);
        self.sample_channel_blocking(0);
    }

    fn wait_adc_resrdy_bounded() -> bool {
        poll_addr_bits(adc0::INTFLAGS, adc0::RESRDY, true, ADC_SPIN_LIMIT)
    }

    /// Triggers an asynchronous single-shot ADC measurement (alternating voltage & temp in Active,
    /// battery-dominant + `~1 Hz` temp in Standby).
    pub(crate) fn sample_sensors_async(&mut self) {
        // SAFETY: Valid ATtiny1616 `ADC0.CTRLA` status check.
        if (unsafe { mmio::read8(adc0::CTRLA) } & adc0::ENABLE) != 0 {
            if self.adc_inflight_ticks < 4 {
                self.adc_inflight_ticks += 1;
            }
            if self.adc_inflight_ticks >= 4 {
                self.cancel_adc(true);
            }
            return;
        }

        self.adc_tick_div = self.adc_tick_div.wrapping_add(1);
        let in_standby = self.pit_mode == Some(ember_hal::SleepMode::Standby);
        // Active output: 32 Hz batt + 32 Hz temp; active idle: 16 Hz each; Standby: 7:1 at 8 Hz.
        if !in_standby && !self.is_output_active() && (self.adc_tick_div & 0x01) != 0 {
            return;
        }

        let next_phase = if in_standby {
            u8::from(self.adc_tick_div.trailing_zeros() >= 3)
        } else {
            irq::free(|_| {
                // SAFETY: Runs inside `irq::free`.
                unsafe {
                    let p = ADC_PHASE.get_raw() ^ 1;
                    ADC_PHASE.set_raw(p);
                    p
                }
            })
        };

        self.adc_inflight_ticks = 0;
        irq::free(|_| {
            // SAFETY: Runs inside `irq::free`.
            unsafe {
                ADC_INFLIGHT_PHASE.set_raw(next_phase);
                ADC_DISCARD_NEXT.set_raw(true);
            }
        });
        self.start_adc_conversion(next_phase, true);
    }

    #[inline(never)]
    pub(super) fn cancel_adc(&mut self, invalidate_inflight: bool) {
        irq::free(|_| {
            // SAFETY: Runs inside `irq::free` on valid `ADC0` MMIO registers.
            unsafe {
                mmio::write8(adc0::INTCTRL, 0);
                mmio::write8(adc0::CTRLA, 0);
                mmio::write8(adc0::INTFLAGS, adc0::RESRDY);
                ADC_DISCARD_NEXT.set_raw(false);
                if invalidate_inflight {
                    if ADC_INFLIGHT_PHASE.get_raw() == 0 {
                        BATT_VALID.set_raw(false);
                    } else {
                        TEMP_VALID.set_raw(false);
                    }
                }
            }
        });
        self.adc_inflight_ticks = 0;
    }

    #[inline(never)]
    fn start_adc_conversion(&mut self, phase: u8, enable_irq: bool) {
        let is_batt = phase == 0;
        // SAFETY: Valid `VREF`/`ADC0` MMIO writes; RMW on `VREF.CTRLA` is enclosed in `irq::free`.
        unsafe {
            mmio::write8(adc0::CTRLB, adc0::SAMPNUM_ACC4);
            // Phase 0: VDD vs 1.5V intref (SAMPLEN=4); Phase 1: TEMPSENSE vs 1.1V intref (DLY32 + SAMPLEN=22).
            irq::free(|_| {
                mmio::modify8(
                    vref::CTRLA,
                    vref::ADC0REFSEL_MASK,
                    if is_batt {
                        vref::ADC0_1V5
                    } else {
                        vref::ADC0_1V1
                    },
                );
            });
            mmio::write8(
                adc0::MUXPOS,
                if is_batt {
                    adc0::MUXPOS_INTREF
                } else {
                    adc0::MUXPOS_TEMPSENSE
                },
            );
            mmio::write8(
                adc0::CTRLC,
                adc0::SAMPCAP
                    | adc0::PRESC_DIV8
                    | if is_batt {
                        adc0::REFSEL_VDDREF
                    } else {
                        adc0::REFSEL_INTREF
                    },
            );
            mmio::write8(adc0::SAMPCTRL, if is_batt { 4 } else { 22 });
            mmio::write8(adc0::CTRLD, adc0::INITDLY_DLY32);
            mmio::write8(adc0::INTFLAGS, adc0::RESRDY);
            mmio::write8(adc0::INTCTRL, u8::from(enable_irq) & adc0::RESRDY);
            mmio::write8(adc0::CTRLA, adc0::ENABLE | adc0::RUNSTBY);
            mmio::write8(adc0::COMMAND, adc0::STCONV);
        }
    }
}

#[inline(never)]
fn process_adc_result(phase: u8, res: u16) {
    if phase == 0 {
        if res == 0 {
            // SAFETY: Called from ISR or `irq::free`.
            unsafe { BATT_VALID.set_raw(false) };
            return;
        }
        let sample = batt_mv_from_adc(res);
        if sample >= 1500 {
            // SAFETY: Called from ISR or `irq::free`.
            unsafe {
                let filtered = if BATT_VALID.get_raw() {
                    let p = BATT_MV_FILT.get_raw();
                    ((p << 1) + p + sample + 2) >> 2
                } else {
                    sample
                };
                BATT_MV_RAW.set_raw(sample);
                BATT_MV_FILT.set_raw(filtered);
                BATT_SEQ.set_raw(BATT_SEQ.get_raw().wrapping_add(1));
                BATT_VALID.set_raw(true);
            }
        } else {
            // SAFETY: Called from ISR or `irq::free`.
            unsafe { BATT_VALID.set_raw(false) };
        }
    } else {
        // SAFETY: SIGROW MMIO block is read-only factory calibration on ATtiny1616.
        let (sigrow_gain, sigrow_offset) = unsafe {
            (
                mmio::read8(sigrow::TEMPSENSE0),
                i8::from_ne_bytes([mmio::read8(sigrow::TEMPSENSE1)]),
            )
        };
        let Some(cooked) = temp_c_from_adc(res, sigrow_gain, sigrow_offset) else {
            // SAFETY: Called from ISR or `irq::free`.
            unsafe { TEMP_VALID.set_raw(false) };
            return;
        };
        // SAFETY: Called from ISR or `irq::free`.
        unsafe {
            if cooked >= HW_THERM_HARD_TRIP_C {
                HARD_TEMP_LATCHED.set_raw(true);
                HARD_TEMP_TRIP_EVENT.set_raw(true);
                AUX_NEEDS_SYNC.set_raw(true);
                safe_kill_outputs();
            }
            TEMP_C.set_raw(cooked);
            TEMP_SEQ.set_raw(TEMP_SEQ.get_raw().wrapping_add(1));
            TEMP_VALID.set_raw(true);
        }
    }
}

/// Vector 20: `ADC0_RESRDY` (non-blocking sensor read completion with 1st-sample discard).
///
/// # Safety
/// Hardware interrupt vector entry only.
#[unsafe(no_mangle)]
pub(super) unsafe extern "avr-interrupt" fn __isr_adc0() {
    // SAFETY: Inside AVR ISR (global IRQ disabled); ADC0 is valid ATtiny1616 MMIO.
    unsafe {
        let res = mmio::adc0_read_res();
        mmio::write8(adc0::INTFLAGS, adc0::RESRDY);
        if ADC_DISCARD_NEXT.get_raw() {
            ADC_DISCARD_NEXT.set_raw(false);
            mmio::write8(adc0::COMMAND, adc0::STCONV);
            return;
        }
        mmio::write8(adc0::INTCTRL, 0);
        mmio::modify8(adc0::CTRLA, adc0::ENABLE, 0);
        let phase = ADC_INFLIGHT_PHASE.get_raw();
        process_adc_result(phase, res);
    }
}
