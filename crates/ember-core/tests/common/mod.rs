// SPDX-License-Identifier: MIT OR Apache-2.0

#![allow(dead_code, unreachable_pub)]

use ember_core::config::Config;
use ember_core::ui::EmberEngine;
use ember_hal::{
    AuxBrightness, AuxLeds, BatteryLimits, Board, BoardCapabilities, GradualStep, MAX_LEVEL,
    MOON_LEVEL, MainEmitter, Nvram, NvramLoad, PowerControl, Rgb8, SensorReading, Sensors,
    SleepMode,
};

pub static TEST_STEPPED: [u8; 5] = [13, 39, 65, 91, 117];

#[expect(
    clippy::struct_excessive_bools,
    reason = "Configurable mock board state for tests"
)]
#[derive(Clone)]
pub struct MockBoard {
    pub caps: BoardCapabilities,
    pub hw_id: [u8; 4],
    pub pressed: bool,
    pub voltage_mv: Option<u16>,
    pub display_mv_override: Option<u16>,
    pub temp_c: Option<i16>,
    pub batt_seq: u8,
    pub temp_seq: u8,
    pub freeze_batt_seq: bool,
    pub freeze_temp_seq: bool,
    pub tick_div: u8,
    pub level: u8,
    pub output_active: bool,
    pub max_clamp_level: Option<u8>,
    pub veto_output: bool,
    pub skip_v250_ramp: bool,
    pub requested_levels: Vec<u8>,
    pub applied_levels: Vec<u8>,
    pub aux_brightness: AuxBrightness,
    pub aux_rgb: Rgb8,
    pub button_led: AuxBrightness,
    pub otg_enabled: bool,
    pub reset_was_fault: bool,
    pub hw_overtemp_trip: bool,
    pub thermal_latch_cleared: bool,
    pub nvram: Option<[u8; 8]>,
    pub nvram_error_on_load: bool,
    pub save_count: u32,
    pub fail_next_saves: u32,
}

impl Default for MockBoard {
    fn default() -> Self {
        Self {
            caps: BoardCapabilities {
                max_level: MAX_LEVEL,
                regulated_ceil: MAX_LEVEL,
                default_level: 55,
                blinky_level: 19,
                sos_level: 64,
                sos_high_level: 97,
                stepped_levels: &TEST_STEPPED,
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
            },
            hw_id: [1, 0, 0, 1],
            pressed: false,
            voltage_mv: Some(4000),
            display_mv_override: None,
            temp_c: Some(25),
            batt_seq: 1,
            temp_seq: 1,
            freeze_batt_seq: false,
            freeze_temp_seq: false,
            tick_div: 0,
            level: 0,
            output_active: false,
            max_clamp_level: None,
            veto_output: false,
            skip_v250_ramp: false,
            requested_levels: Vec::new(),
            applied_levels: Vec::new(),
            aux_brightness: AuxBrightness::Off,
            aux_rgb: Rgb8::OFF,
            button_led: AuxBrightness::Off,
            otg_enabled: false,
            reset_was_fault: false,
            hw_overtemp_trip: false,
            thermal_latch_cleared: false,
            nvram: None,
            nvram_error_on_load: false,
            save_count: 0,
            fail_next_saves: 0,
        }
    }
}

impl MockBoard {
    pub fn safe_bringup() -> Self {
        let mut b = Self::default();
        b.caps.max_level = 31;
        b.caps.default_level = 4;
        b.caps.therm_ceil_c = 35;
        b.caps.therm_hard_trip_c = 45;
        b.caps.min_therm_level = 4;
        b.caps.aux_only_feedback = true;
        b.caps.allow_nvram_save = false;
        b.caps.is_safe_bringup = true;
        b
    }

    pub fn new_armed_engine(&mut self) -> EmberEngine {
        let mut engine = EmberEngine::new(self);
        self.step_ticks(&mut engine, 4);
        self.requested_levels.clear();
        self.applied_levels.clear();
        engine
    }

    pub const fn advance_sensors(&mut self) {
        if !self.freeze_batt_seq && self.voltage_mv.is_some() {
            self.batt_seq = self.batt_seq.wrapping_add(1);
        }
        if !self.freeze_temp_seq && self.temp_c.is_some() {
            self.temp_seq = self.temp_seq.wrapping_add(1);
        }
    }

    pub fn step_ticks(&mut self, engine: &mut EmberEngine, n: u32) {
        for _ in 0..n {
            self.tick_div = self.tick_div.wrapping_add(1);
            if (self.tick_div & 1) == 0 {
                self.advance_sensors();
            }
            engine.tick_64hz(self);
        }
    }

    pub fn step_ticks_frozen(&mut self, engine: &mut EmberEngine, n: u32) {
        for _ in 0..n {
            engine.tick_64hz(self);
        }
    }

    pub fn step_standby(&mut self, engine: &mut EmberEngine, n: u32) {
        for _ in 0..n {
            self.advance_sensors();
            engine.tick_standby_8hz(self);
        }
    }

    pub fn click(&mut self, engine: &mut EmberEngine, count: u8) {
        for _ in 0..count {
            self.pressed = true;
            self.step_ticks(engine, 4);
            self.pressed = false;
            self.step_ticks(engine, 4);
        }
        self.step_ticks(engine, 28);
    }

    pub fn hold_ticks(&mut self, engine: &mut EmberEngine, ticks: u32) {
        self.pressed = true;
        self.step_ticks(engine, ticks);
        self.pressed = false;
        self.step_ticks(engine, 4);
    }

    pub fn click_and_hold(&mut self, engine: &mut EmberEngine, clicks_before: u8, hold: u32) {
        for _ in 0..clicks_before {
            self.pressed = true;
            self.step_ticks(engine, 4);
            self.pressed = false;
            self.step_ticks(engine, 4);
        }
        self.hold_ticks(engine, hold);
    }

    pub fn seed_nvram(&mut self, cfg: Config) {
        self.nvram = Some(cfg.to_bytes());
    }
}

impl MainEmitter for MockBoard {
    fn off(&mut self) {
        self.level = 0;
        self.output_active = false;
    }

    fn set_level(&mut self, level: u8) -> u8 {
        self.requested_levels.push(level);
        if level == 0 || self.veto_output {
            self.off();
            self.applied_levels.push(0);
            return 0;
        }
        let mut applied = level.min(self.caps.max_level);
        if let Some(cap) = self.max_clamp_level {
            applied = applied.min(cap);
        }
        self.level = applied;
        self.output_active = applied > 0;
        self.applied_levels.push(applied);
        applied
    }

    fn gradual_step(&mut self, target: u8) -> GradualStep {
        if self.veto_output {
            self.off();
            return GradualStep::Vetoed;
        }
        let clamped = target
            .min(self.caps.max_level)
            .min(self.max_clamp_level.unwrap_or(u8::MAX));
        match self.level.cmp(&clamped) {
            std::cmp::Ordering::Less => {
                self.level += 1;
                self.output_active = true;
                GradualStep::InProgress
            }
            std::cmp::Ordering::Greater => {
                self.level -= 1;
                self.output_active = self.level > 0;
                GradualStep::InProgress
            }
            std::cmp::Ordering::Equal => GradualStep::Reached,
        }
    }

    fn supervise(&mut self, target: u8) -> u8 {
        if self.veto_output || self.level == 0 {
            self.off();
            return 0;
        }
        let clamped = target
            .min(self.caps.max_level)
            .min(self.max_clamp_level.unwrap_or(u8::MAX));
        self.level = clamped;
        clamped
    }

    fn is_output_active(&self) -> bool {
        self.output_active
    }

    fn next_ramp_level(&self, current: u8, dir: i8, ceil: u8) -> u8 {
        let raw = if dir >= 0 {
            current.saturating_add(1).min(ceil)
        } else {
            current.saturating_sub(1).max(MOON_LEVEL)
        };
        if !self.skip_v250_ramp {
            return raw;
        }
        // Simulate skipping V250 band 8..=14 cleanly (just like Lume-X1 when V250 is disallowed).
        if (8..=14).contains(&raw) {
            if dir >= 0 {
                if ceil >= 15 { 15 } else { current }
            } else {
                7
            }
        } else {
            raw
        }
    }
}

impl AuxLeds for MockBoard {
    fn set_standby(&mut self, brightness: AuxBrightness, color: Rgb8) {
        self.aux_brightness = brightness;
        self.aux_rgb = color;
    }

    fn set_button(&mut self, brightness: AuxBrightness) {
        self.button_led = brightness;
    }
}

impl Sensors for MockBoard {
    fn switch_pressed(&self) -> bool {
        self.pressed
    }

    fn battery_reading(&self) -> Option<SensorReading<u16>> {
        self.voltage_mv.map(|value| SensorReading {
            value,
            seq: self.batt_seq,
        })
    }

    fn battery_display_mv(&self) -> Option<u16> {
        self.display_mv_override.or(self.voltage_mv)
    }

    fn temp_reading(&self) -> Option<SensorReading<i16>> {
        self.temp_c.map(|value| SensorReading {
            value,
            seq: self.temp_seq,
        })
    }
}

impl PowerControl for MockBoard {
    fn set_powerbank_host(&mut self, enabled: bool) {
        self.otg_enabled = enabled && self.caps.has_powerbank && !self.output_active;
    }

    fn powerbank_host_enabled(&self) -> bool {
        self.otg_enabled
    }
}

impl Nvram for MockBoard {
    fn load(&mut self, buf: &mut [u8]) -> NvramLoad {
        if self.nvram_error_on_load {
            return NvramLoad::Error;
        }
        self.nvram.map_or(NvramLoad::Empty, |bytes| {
            let n = buf.len().min(bytes.len());
            buf[..n].copy_from_slice(&bytes[..n]);
            NvramLoad::Found
        })
    }

    fn save(&mut self, buf: &[u8]) -> bool {
        if self.fail_next_saves > 0 {
            self.fail_next_saves -= 1;
            return false;
        }
        let mut bytes = [0u8; 8];
        let n = buf.len().min(bytes.len());
        bytes[..n].copy_from_slice(&buf[..n]);
        self.nvram = Some(bytes);
        self.save_count += 1;
        true
    }
}

impl Board for MockBoard {
    fn capabilities(&self) -> BoardCapabilities {
        self.caps
    }

    fn hw_id(&self) -> [u8; 4] {
        self.hw_id
    }

    fn reset_was_fault(&self) -> bool {
        self.reset_was_fault
    }

    fn take_hw_overtemp_trip(&mut self) -> bool {
        let tripped = self.hw_overtemp_trip;
        self.hw_overtemp_trip = false;
        tripped
    }

    fn clear_thermal_latch(&mut self) {
        self.thermal_latch_cleared = true;
    }

    fn refresh_sensors(&mut self) {
        self.advance_sensors();
    }

    fn sleep(&mut self, _mode: SleepMode) {}
}
