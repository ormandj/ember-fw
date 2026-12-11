// SPDX-License-Identifier: MIT OR Apache-2.0

//! Deferred NVRAM configuration persistence with bounded retry & safety gating.

use ember_hal::{BatteryLimits, Board, BoardCapabilities};

use crate::config::Config;

/// Tracks dirty configuration state and flushes safely when the emitter is idle.
#[derive(Copy, Clone, Debug)]
pub struct PersistManager {
    saved_config: Config,
    pending_save: bool,
    save_backoff_ticks: u8,
    save_retries: u8,
}

impl PersistManager {
    #[must_use]
    pub const fn new(initial: Config) -> Self {
        Self {
            saved_config: initial,
            pending_save: false,
            save_backoff_ticks: 0,
            save_retries: 0,
        }
    }

    #[must_use]
    pub const fn has_pending_retry(&self) -> bool {
        self.pending_save && self.save_retries < 4
    }

    pub const fn mark_dirty(&mut self) {
        self.pending_save = true;
        self.save_retries = 0;
    }

    pub const fn tick_backoff(&mut self, ticks: u8) {
        self.save_backoff_ticks = self.save_backoff_ticks.saturating_sub(ticks);
    }

    /// Flushes modified configuration to NVRAM once the emitter is completely off and supply is healthy.
    pub fn flush(
        &mut self,
        config: Config,
        caps: &BoardCapabilities,
        batt: &BatteryLimits,
        safe_to_write: bool,
        board: &mut impl Board,
    ) {
        if !caps.allow_nvram_save || config == self.saved_config {
            self.pending_save = false;
            self.save_retries = 0;
            return;
        }
        if !self.pending_save || self.save_retries >= 4 || self.save_backoff_ticks > 0 {
            return;
        }
        let env_safe = safe_to_write
            && matches!(
                board.battery_reading(),
                Some(b) if b.value >= batt.nvram_min_mv && b.value <= batt.overvoltage_mv
            )
            && matches!(board.temp_reading(), Some(t) if t.value < caps.therm_hard_trip_c - 5);
        if env_safe && !board.is_output_active() && !board.powerbank_host_enabled() {
            let bytes = config.to_bytes();
            if board.save(&bytes) {
                self.saved_config = config;
                self.pending_save = false;
                self.save_retries = 0;
            } else {
                // Avoid hammering EEPROM on consecutive 64 Hz ticks after a failure.
                self.save_backoff_ticks = 64;
                self.save_retries += 1;
            }
        }
    }
}
