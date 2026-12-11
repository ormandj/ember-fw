// SPDX-License-Identifier: MIT OR Apache-2.0

//! Shared 64 Hz CW blink-out and multi-day SOS sequencer.

/// `0.25 s` normal digit flash (CW dit).
pub const BLINK_PULSE_ON: u8 = 16;
/// `0.50 s` off between flashes in the same digit.
pub const BLINK_PULSE_OFF: u8 = 32;
/// `0.75 s` CW dah (`3:1` ratio to `0.25 s` dit) representing `0`.
pub const BLINK_ZERO_ON: u8 = 48;
/// Additional `1.50 s` gap (`+ 0.50 s` `BLINK_PULSE_OFF` = `2.00 s` between digits).
pub const BLINK_DIGIT_GAP: u8 = 96;
/// Repeat boundary: `96 (+32=128)` dark -> `20` marker (`3×`) -> `128` dark.
pub const BLINK_REPEAT_GAP: u8 = 243;
/// `2.00 s` dark pause on `3C` diagnostics entry, `2C` mode switch, and High-Vis SOS repeat.
pub const BLINK_SWITCH_LEAD_IN: u8 = 128;

const SOS_MASK: u16 = 0b000_111_000; // 9-element CW distress prosign: ... --- ... (LSB-first)
const SOS_LEN: u8 = 9;
const SOS_REPEAT_GAP: u8 = 255; // ~3.98s dark pause between Endurance SOS cycles (38.5% duty cycle)
const SOS_HIGH_REPEAT_GAP: u8 = BLINK_SWITCH_LEAD_IN; // 2.00s dark pause between High-Vis SOS cycles

/// Internal state of a running blink/SOS sequence.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
#[repr(u8)]
pub enum BlinkPhase {
    On = 0,
    Off = 1,
    Gap = 2,
    RepeatGap = 3,
}

/// 64 Hz blink-out sequence generator shared by Diagnostics (`3C`) and CW SOS (`5C`).
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct BlinkSeq {
    pub digits: u16,
    pub len: u8,
    pub rem: u8,
    pub sos: bool,
    pub phase: BlinkPhase,
    pub ticks_left: u8,
    pub max_level: u8,
}

impl BlinkSeq {
    pub const EMPTY: Self = Self {
        digits: 0,
        len: 0,
        rem: 0,
        sos: false,
        phase: BlinkPhase::On,
        ticks_left: 0,
        max_level: 0,
    };

    /// Extracts one decimal digit (`0..=9`) of place `unit` by repeated subtraction (no divider).
    #[inline(never)]
    #[must_use]
    pub const fn take_digit(mut rem: u16, unit: u16) -> (u8, u16) {
        let mut d = 0u8;
        while rem >= unit && d < 9 {
            rem -= unit;
            d += 1;
        }
        (d, rem)
    }

    const fn start_current_digit(&mut self) {
        let pulse_ticks = if self.sos {
            self.rem = 1;
            if (self.digits & 1) != 0 {
                BLINK_ZERO_ON
            } else {
                BLINK_PULSE_ON
            }
        } else {
            let d = (self.digits & 0x0F) as u8;
            self.rem = if d == 0 { 1 } else { d };
            if d == 0 {
                BLINK_ZERO_ON
            } else {
                BLINK_PULSE_ON
            }
        };
        self.ticks_left = pulse_ticks;
        self.phase = BlinkPhase::On;
    }

    /// Configures a diagnostic decimal readout (`len` nibbles LSB-first).
    pub const fn load(&mut self, digits: u16, len: u8, level: u8, extra_first_tick: bool) {
        self.digits = digits;
        self.len = len;
        self.sos = false;
        self.max_level = level;
        self.start_current_digit();
        if extra_first_tick {
            // When loaded mid-tick (after RepeatGap returns done=true), compensate for no decrement until next tick.
            self.ticks_left = self.ticks_left.saturating_add(1);
        }
    }

    /// Configures the continuous 9-element CW SOS prosign (`···———···`).
    pub const fn load_sos(&mut self, level: u8) {
        self.digits = SOS_MASK;
        self.len = SOS_LEN;
        self.sos = true;
        self.max_level = level;
        self.start_current_digit();
        // Compensate for the same-tick decrement in update_active_submodes so dit #1 is exact 16 ticks.
        self.ticks_left = self.ticks_left.saturating_add(1);
    }

    /// Configures the `2.00 s` dark lead-in used upon diagnostics `3C` entry or `2C` switch.
    pub const fn start_lead_in(&mut self) {
        self.phase = BlinkPhase::Gap;
        self.ticks_left = BLINK_SWITCH_LEAD_IN;
    }

    /// When switching to High-Vis SOS mid-gap, clamps any remaining dark pause `<= 2.00 s`.
    pub const fn clamp_sos_high_gap(&mut self) {
        if matches!(self.phase, BlinkPhase::Off) && self.ticks_left > SOS_HIGH_REPEAT_GAP {
            self.ticks_left = SOS_HIGH_REPEAT_GAP;
        }
    }

    const fn tick_sos(&mut self, high_sos: bool) {
        match self.phase {
            BlinkPhase::On => {
                self.phase = BlinkPhase::Off;
                self.ticks_left = if self.len > 1 {
                    BLINK_PULSE_ON
                } else if high_sos {
                    SOS_HIGH_REPEAT_GAP
                } else {
                    SOS_REPEAT_GAP
                };
            }
            BlinkPhase::Off | BlinkPhase::Gap | BlinkPhase::RepeatGap => {
                if self.len > 1 {
                    self.digits >>= 1;
                    self.len -= 1;
                } else {
                    self.digits = SOS_MASK;
                    self.len = SOS_LEN;
                }
                self.start_current_digit();
            }
        }
    }

    const fn tick_digits(&mut self) -> bool {
        match self.phase {
            BlinkPhase::On => {
                self.phase = BlinkPhase::Off;
                self.ticks_left = BLINK_PULSE_OFF;
            }
            BlinkPhase::Off => {
                if self.rem > 1 {
                    self.rem -= 1;
                    self.phase = BlinkPhase::On;
                    self.ticks_left = BLINK_PULSE_ON;
                } else if self.len > 1 {
                    self.digits >>= 4;
                    self.len -= 1;
                    self.phase = BlinkPhase::Gap;
                    self.ticks_left = BLINK_DIGIT_GAP;
                } else {
                    self.phase = BlinkPhase::RepeatGap;
                    self.ticks_left = BLINK_REPEAT_GAP;
                }
            }
            BlinkPhase::Gap => self.start_current_digit(),
            BlinkPhase::RepeatGap => return true,
        }
        false
    }

    /// Advances the blink/SOS sequence by one 64 Hz tick, returning `(main_level, finished_cycle)`.
    pub fn tick(&mut self, high_sos: bool) -> (u8, bool) {
        if self.ticks_left > 0 {
            self.ticks_left -= 1;
        }
        if self.ticks_left == 0 {
            if self.sos {
                self.tick_sos(high_sos);
            } else if self.tick_digits() {
                return (0, true);
            }
        }

        let on = self.phase == BlinkPhase::On
            || (!self.sos
                && self.phase == BlinkPhase::RepeatGap
                && self.ticks_left >= 128
                && self.ticks_left < 148
                && (self.ticks_left & 0x04) == 0);
        (if on { self.max_level } else { 0 }, false)
    }
}
