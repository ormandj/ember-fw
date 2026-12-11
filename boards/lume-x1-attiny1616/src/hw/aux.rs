// SPDX-License-Identifier: MIT OR Apache-2.0

//! RGB auxiliary (`PC0`, `PB0`, `PB1`) and switch indicator LED (`PC1`) pin control.

use ember_hal::{AuxBrightness, AuxLeds, Rgb8};

use super::{AUX_NEEDS_SYNC, HARD_TEMP_LATCHED, LumeX1Board};
use crate::regs::{irq, mmio, port};

impl LumeX1Board {
    #[inline(never)]
    fn update_aux_pin(&mut self, idx: u8, lvl: AuxBrightness) {
        irq::free(|_| {
            // SAFETY: Runs inside `irq::free`; writes valid `PORTB`/`PORTC` register offsets.
            unsafe {
                if AUX_NEEDS_SYNC.get_raw() {
                    AUX_NEEDS_SYNC.set_raw(false);
                    self.aux_pin_cache = [None; 4];
                }
                let eff = if HARD_TEMP_LATCHED.get_raw() {
                    AuxBrightness::Off
                } else {
                    lvl
                };
                let i = (idx & 0x03) as usize;
                if self.aux_pin_cache[i] == Some(eff) {
                    return;
                }
                self.aux_pin_cache[i] = Some(eff);
                let port_base = if idx == 1 || idx == 2 {
                    port::PORTB_BASE
                } else {
                    port::PORTC_BASE
                };
                let pin_bit = u8::from(idx >= 2);
                let mask = pin_bit + 1;
                let is_low = eff == AuxBrightness::Low;
                mmio::write8(
                    port::pinctrl(port_base, pin_bit),
                    if is_low { port::PINCTRL_PULLUPEN } else { 0 },
                );
                if !is_low {
                    let out_off = if eff == AuxBrightness::High {
                        port::OUTSET_OFF
                    } else {
                        port::OUTCLR_OFF
                    };
                    mmio::write8(port_base + out_off, mask);
                }
                let dir_off = if is_low {
                    port::DIRCLR_OFF
                } else {
                    port::DIRSET_OFF
                };
                mmio::write8(port_base + dir_off, mask);
            }
        });
    }
}

impl AuxLeds for LumeX1Board {
    #[inline(never)]
    fn set_standby(&mut self, brightness: AuxBrightness, color: Rgb8) {
        self.update_aux_pin(
            0,
            if color.r > 0 {
                brightness
            } else {
                AuxBrightness::Off
            },
        );
        self.update_aux_pin(
            1,
            if color.g > 0 {
                brightness
            } else {
                AuxBrightness::Off
            },
        );
        self.update_aux_pin(
            2,
            if color.b > 0 {
                brightness
            } else {
                AuxBrightness::Off
            },
        );
    }

    fn set_button(&mut self, brightness: AuxBrightness) {
        self.update_aux_pin(3, brightness);
    }
}
