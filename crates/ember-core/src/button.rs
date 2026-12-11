// SPDX-License-Identifier: MIT OR Apache-2.0

//! 64 Hz debounced e-switch gesture decoder.

/// Ticks of identical raw input required to accept a press/release transition (~31 ms at 64 Hz).
pub const DEBOUNCE_TICKS: u8 = 2;
/// Continuous pressed ticks after debounced press before hold triggers (~281 ms hold after ~31 ms debounce, ~312 ms total).
pub const HOLD_TICKS: u8 = 18;
/// Released ticks after a short click before finalizing a click sequence (~312 ms at 64 Hz).
pub const CLICK_TIMEOUT_TICKS: u8 = 20;
/// Maximum click count tracked in a single sequence.
pub const MAX_CLICKS: u8 = 8;

/// Decoded button gesture event emitted on each 64 Hz tick.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum ButtonEvent {
    None,
    /// Complete multi-click sequence (`1..=MAX_CLICKS`).
    Click(u8),
    /// Press #`clicks` transitioned into a hold (`1` = `1H`, `2` = `2H`, ...).
    HoldStart(u8),
    /// Continuing hold on every tick after `HoldStart`.
    HoldTick(u8),
    /// Hold was released.
    HoldRelease(u8),
}

/// Debounced switch state machine driven at 64 Hz.
#[expect(
    clippy::struct_excessive_bools,
    reason = "Explicit debouncer edge/lock/hold flags compile tightly on 8-bit AVR"
)]
#[derive(Copy, Clone, Debug)]
pub struct ButtonDecoder {
    raw_last: bool,
    stable_pressed: bool,
    debounce_count: u8,
    clicks: u8,
    press_ticks: u8,
    release_ticks: u8,
    holding: bool,
    require_release: bool,
}

impl Default for ButtonDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl ButtonDecoder {
    #[must_use]
    pub const fn new() -> Self {
        Self::new_with_initial(false)
    }

    /// Starts disarmed until a debounced release (`DEBOUNCE_TICKS` open samples) is observed.
    #[must_use]
    pub const fn new_with_initial(initial_pressed: bool) -> Self {
        Self {
            raw_last: initial_pressed,
            stable_pressed: true,
            debounce_count: 0,
            clicks: 0,
            press_ticks: 0,
            release_ticks: 0,
            holding: false,
            require_release: true,
        }
    }

    /// Creates an already-armed decoder (for isolated gesture unit tests).
    #[must_use]
    pub const fn new_armed() -> Self {
        Self {
            raw_last: false,
            stable_pressed: false,
            debounce_count: 0,
            clicks: 0,
            press_ticks: 0,
            release_ticks: 0,
            holding: false,
            require_release: false,
        }
    }

    /// Returns `true` if a gesture or debounce is currently in progress (prevents deep sleep).
    /// Note: if held/shorted at boot (`require_release && raw_last`), returns `false` so the MCU
    /// may enter low-power sleep and wake on the eventual release edge to finish debouncing.
    #[must_use]
    pub const fn is_busy(&self) -> bool {
        if self.require_release {
            return !self.raw_last || self.debounce_count > 0;
        }
        self.stable_pressed || self.clicks > 0 || self.debounce_count > 0 || self.raw_last
    }

    /// Returns `true` when the debounced switch is currently pressed.
    #[must_use]
    pub const fn is_pressed(&self) -> bool {
        self.stable_pressed
    }

    const fn clear_gesture(&mut self) {
        self.clicks = 0;
        self.press_ticks = 0;
        self.release_ticks = 0;
        self.holding = false;
    }

    const fn handle_debounced_edge(&mut self, raw_pressed: bool) -> ButtonEvent {
        self.debounce_count = 0;
        self.stable_pressed = raw_pressed;

        if self.require_release {
            if !self.stable_pressed {
                self.require_release = false;
                self.clear_gesture();
            }
            return ButtonEvent::None;
        }

        if self.stable_pressed {
            if self.clicks < MAX_CLICKS {
                self.clicks += 1;
            }
            self.press_ticks = 0;
            self.release_ticks = 0;
            self.holding = false;
            return ButtonEvent::None;
        }

        if self.holding {
            let c = self.clicks;
            self.clear_gesture();
            return ButtonEvent::HoldRelease(c);
        }
        self.release_ticks = 0;
        ButtonEvent::None
    }

    /// Advances the decoder by one 64 Hz tick given the raw switch state.
    #[inline(never)]
    pub const fn tick(&mut self, raw_pressed: bool) -> ButtonEvent {
        if raw_pressed == self.stable_pressed {
            self.raw_last = raw_pressed;
            self.debounce_count = 0;
        } else {
            if raw_pressed == self.raw_last {
                if self.debounce_count < DEBOUNCE_TICKS {
                    self.debounce_count += 1;
                }
            } else {
                self.raw_last = raw_pressed;
                self.debounce_count = 1;
            }
            if self.debounce_count >= DEBOUNCE_TICKS {
                return self.handle_debounced_edge(raw_pressed);
            }
        }

        if self.require_release || self.debounce_count > 0 {
            return ButtonEvent::None;
        }

        if self.stable_pressed {
            if self.press_ticks < HOLD_TICKS {
                self.press_ticks += 1;
            }
            if !self.holding && self.press_ticks >= HOLD_TICKS {
                self.holding = true;
                return ButtonEvent::HoldStart(self.clicks);
            }
            if self.holding {
                return ButtonEvent::HoldTick(self.clicks);
            }
        } else if self.clicks > 0 {
            if self.release_ticks < CLICK_TIMEOUT_TICKS {
                self.release_ticks += 1;
            }
            if self.release_ticks >= CLICK_TIMEOUT_TICKS {
                let c = self.clicks;
                self.clear_gesture();
                return ButtonEvent::Click(c);
            }
        }

        ButtonEvent::None
    }
}
