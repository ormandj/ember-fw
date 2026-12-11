// SPDX-License-Identifier: MIT OR Apache-2.0
#![no_std]

//! Driver-agnostic Hardware Abstraction Layer (HAL) for Ember firmware.
//!
//! Designed to span regulated boost drivers (e.g. Lume-X1 `ATtiny1616`, HWID `1001`),
//! buck + discrete FET drivers (e.g. Lume10 `AVR32DD20` with `AW2016` RGB aux, HWID `2001`),
//! linear/FET drivers (`3xxx`), and multi-channel lamps (`4xxx`).

pub mod nvram_slot;
pub mod udr;

/// Maximum logical brightness ramp level across Ember boards.
pub const MAX_LEVEL: u8 = 136;
/// Lowest logical brightness ramp level (moonlight).
pub const MOON_LEVEL: u8 = 1;

/// 24-bit RGB color for auxiliary LEDs.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Default)]
pub struct Rgb8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb8 {
    pub const OFF: Self = Self { r: 0, g: 0, b: 0 };
    pub const RED: Self = Self { r: 255, g: 0, b: 0 };
    pub const AMBER: Self = Self {
        r: 255,
        g: 160,
        b: 0,
    };
    pub const GREEN: Self = Self { r: 0, g: 255, b: 0 };
    pub const CYAN: Self = Self {
        r: 0,
        g: 255,
        b: 255,
    };
    pub const BLUE: Self = Self { r: 0, g: 0, b: 255 };
    pub const MAGENTA: Self = Self {
        r: 255,
        g: 0,
        b: 255,
    };
    pub const WHITE: Self = Self {
        r: 255,
        g: 255,
        b: 255,
    };

    /// Creates a new RGB8 color.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

/// Auxiliary LED brightness level in standby/lockout.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Default)]
#[repr(u8)]
pub enum AuxBrightness {
    Off = 0,
    #[default]
    Low = 1,
    High = 2,
}

impl AuxBrightness {
    /// Cycles `Off -> Low -> High -> Off`.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Off => Self::Low,
            Self::Low => Self::High,
            Self::High => Self::Off,
        }
    }

    /// Decodes from a persisted byte.
    #[must_use]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Off),
            1 => Some(Self::Low),
            2 => Some(Self::High),
            _ => None,
        }
    }
}

/// Solid color presets for RGB auxiliary LEDs.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
#[repr(u8)]
pub enum AuxColor {
    Red = 0,
    Amber = 1,
    Green = 2,
    Cyan = 3,
    Blue = 4,
    Magenta = 5,
    White = 6,
}

impl AuxColor {
    /// Decodes from a persisted byte.
    #[must_use]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Red),
            1 => Some(Self::Amber),
            2 => Some(Self::Green),
            3 => Some(Self::Cyan),
            4 => Some(Self::Blue),
            5 => Some(Self::Magenta),
            6 => Some(Self::White),
            _ => None,
        }
    }
}

/// Auxiliary LED display mode.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Default)]
#[repr(u8)]
pub enum AuxMode {
    /// Reflect current battery voltage (blue/cyan -> green -> amber -> red).
    #[default]
    Voltage,
    /// Fixed solid color preset.
    Solid(AuxColor),
    /// Discrete 6-color cycling mode across RGB aux channels.
    Rainbow,
}

impl AuxMode {
    /// Cycles through all auxiliary modes:
    /// `Voltage -> Red -> Amber -> Green -> Cyan -> Blue -> Magenta -> White -> Rainbow -> Voltage`.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Voltage => Self::Solid(AuxColor::Red),
            Self::Solid(c) => match AuxColor::from_u8((c as u8) + 1) {
                Some(next) => Self::Solid(next),
                None => Self::Rainbow,
            },
            Self::Rainbow => Self::Voltage,
        }
    }

    /// Encodes mode into a single persistent byte.
    #[must_use]
    pub const fn to_u8(self) -> u8 {
        match self {
            Self::Voltage => 0,
            Self::Rainbow => 1,
            Self::Solid(c) => 0x10 | (c as u8),
        }
    }

    /// Decodes mode from a persisted byte.
    #[must_use]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Voltage),
            1 => Some(Self::Rainbow),
            0x10..=0x16 => match AuxColor::from_u8(v & 0x0F) {
                Some(c) => Some(Self::Solid(c)),
                None => None,
            },
            _ => None,
        }
    }
}

/// MCU sleep depth requested by the core state machine.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum SleepMode {
    /// Full 64 Hz tick rate (main emitter active, UI interaction, or blink-out).
    Active,
    /// 8 Hz tick rate (standby aux animation/voltage updates, or OTG host monitoring).
    Standby,
    /// Deepest sleep (aux off or static solid color, woken immediately on switch edge).
    PowerDown,
}

/// Sampled sensor value tagged with a monotonically wrapping sample sequence number.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct SensorReading<T> {
    pub value: T,
    pub seq: u8,
}

/// Chemistry and cell-configuration voltage limits (in millivolts) supplied by a board driver.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct BatteryLimits {
    /// Voltage below which active main output begins stepping down.
    pub stepdown_mv: u16,
    /// Sustained cutoff voltage (main emitter off & LVP latched).
    pub cutoff_mv: u16,
    /// Critical undervoltage cutoff (latched on 2 consecutive samples).
    pub immediate_cutoff_mv: u16,
    /// Upper supply ceiling; readings above trigger an overvoltage cutoff latch.
    pub overvoltage_mv: u16,
    /// Overvoltage rearm ceiling.
    pub ovp_rearm_mv: u16,
    /// Minimum voltage (4 samples) required to clear a latched LVP cutoff.
    pub rearm_mv: u16,
    /// Standby voltage required to restore full LVP output ceiling.
    pub ceil_rearm_mv: u16,
    /// Voltage below which OTG powerbank output cuts off.
    pub otg_cutoff_mv: u16,
    /// Minimum voltage required before OTG host mode may be enabled.
    pub otg_rearm_mv: u16,
    /// Minimum supply headroom required for NVRAM writes.
    pub nvram_min_mv: u16,
    /// Loaded voltage below which a discrete DD FET stage drops immediately back to
    /// `regulated_ceil` (`2` consecutive fresh samples).
    pub dd_fet_sag_mv: u16,
    /// Minimum supply voltage required before a discrete DD FET stage may engage at turn-on.
    pub dd_fet_rearm_mv: u16,
}

impl BatteryLimits {
    /// Standard 1S Li-ion protection thresholds (`3.0 V–4.2 V` nominal) with ±5% VREF margins.
    pub const LI_ION_1S: Self = Self {
        stepdown_mv: 3150,
        cutoff_mv: 3050,
        immediate_cutoff_mv: 2950,
        overvoltage_mv: 4500,
        ovp_rearm_mv: 4450,
        rearm_mv: 3300,
        ceil_rearm_mv: 3450,
        otg_cutoff_mv: 3350,
        otg_rearm_mv: 3500,
        nvram_min_mv: 3250,
        dd_fet_sag_mv: 3300,
        dd_fet_rearm_mv: 3450,
    };
}

/// Static hardware capabilities and board-qualified limits reported by a board driver.
#[expect(
    clippy::struct_excessive_bools,
    reason = "Independent capability flags describe physical board hardware and build profile"
)]
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct BoardCapabilities {
    /// Maximum logical ramp level supported by this build (normally [`MAX_LEVEL`], lower for bring-up).
    pub max_level: u8,
    /// Highest continuously regulated level (`< max_level` means discrete direct-drive FET above it).
    pub regulated_ceil: u8,
    /// Default initial `last_level` when NVRAM is empty or invalid.
    pub default_level: u8,
    /// Main emitter level used for diagnostics digit & marker blinkouts.
    pub blinky_level: u8,
    /// Main emitter level used for Endurance SOS (`5C` default).
    pub sos_level: u8,
    /// Main emitter level used for High-Vis SOS (`2C` toggle inside SOS).
    pub sos_high_level: u8,
    /// Five discrete stepped ramp levels (`1..=117`, strictly ascending).
    pub stepped_levels: &'static [u8; 5],
    /// Board has front/body RGB auxiliary LEDs.
    pub has_rgb_aux: bool,
    /// Board has a single-color switch indicator LED.
    pub has_button_led: bool,
    /// Board supports USB-C OTG powerbank host enable.
    pub has_powerbank: bool,
    /// Soft thermal throttling ceiling in degrees Celsius.
    pub therm_ceil_c: i16,
    /// Hard latched overtemperature trip threshold in degrees Celsius (cuts main output off).
    pub therm_hard_trip_c: i16,
    /// Minimum logical level soft thermal regulation will step down to.
    pub min_therm_level: u8,
    /// Route lockout/unlock feedback pulses through aux LEDs only (avoiding main emitter).
    pub aux_only_feedback: bool,
    /// Permit writing updated config records to NVRAM.
    pub allow_nvram_save: bool,
    /// Marks a reduced-power bench bring-up build.
    pub is_safe_bringup: bool,
    /// Battery voltage thresholds for this cell configuration.
    pub battery: &'static BatteryLimits,
}

impl BoardCapabilities {
    /// Returns `true` if this board has a discrete direct-drive FET stage above `regulated_ceil`.
    #[expect(
        clippy::inline_always,
        reason = "Allows board capability dead-code elimination on 8-bit AVR"
    )]
    #[must_use]
    #[inline(always)]
    pub const fn has_dd_fet(&self) -> bool {
        self.regulated_ceil < self.max_level
    }
}

/// Outcome of one 64 Hz gradual brightness fade step.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum GradualStep {
    /// Still fading toward the target DAC value.
    InProgress,
    /// Reached target (or reached a discrete gear/VREF boundary ready for `set_level`).
    Reached,
    /// Hardware supply or verification veto forced output off.
    Vetoed,
}

/// Main LED emitter driver (boost DAC, buck+FET, linear+FET, etc.).
pub trait MainEmitter {
    /// Turns the main emitter completely off (zero current, regulator disabled).
    fn off(&mut self);

    /// Sets the main emitter to a logical ramp level (`1..=capabilities.max_level`).
    /// Passing `0` turns the emitter off. Returns the actual applied logical level (`0` if vetoed).
    fn set_level(&mut self, level: u8) -> u8;

    /// Performs one fine-grained gradual brightness step toward `target` (called at 64 Hz).
    fn gradual_step(&mut self, target: u8) -> GradualStep;

    /// Supervises an already-energized emitter every tick against live board supply/headroom limits.
    /// Returns the actual applied logical level (`0` if hardware veto forced outputs off).
    fn supervise(&mut self, target: u8) -> u8;

    /// Returns `true` if the main emitter power stage or boost converter is currently enabled.
    fn is_output_active(&self) -> bool;

    /// Returns the next reachable logical ramp level from `current` in direction `dir` (`>= 0` up,
    /// `< 0` down) bounded by `[MOON_LEVEL, ceil]`. Boards with voltage-gated gears can skip
    /// currently disallowed bands cleanly without leaking driver tables into `ember-core`.
    fn next_ramp_level(&self, current: u8, dir: i8, ceil: u8) -> u8 {
        if dir >= 0 {
            current.saturating_add(1).min(ceil)
        } else {
            current.saturating_sub(1).max(MOON_LEVEL)
        }
    }
}

/// Auxiliary and switch LED output driver.
pub trait AuxLeds {
    /// Sets the front/body RGB auxiliary LEDs for standby/lockout/preview.
    fn set_standby(&mut self, brightness: AuxBrightness, color: Rgb8);

    /// Sets the switch indicator LED brightness.
    fn set_button(&mut self, brightness: AuxBrightness);
}

/// Board sensor readings (button state, battery voltage, temperature).
pub trait Sensors {
    /// Returns `true` if the e-switch is currently physically pressed.
    fn switch_pressed(&self) -> bool;

    /// Returns the raw latest calibrated battery voltage in millivolts with sample sequence
    /// (validity + sequence; core tracks sample age), or `None` if invalid.
    fn battery_reading(&self) -> Option<SensorReading<u16>>;

    /// Returns a smoothed battery voltage in millivolts for UI display (voltage aux and battery check).
    fn battery_display_mv(&self) -> Option<u16> {
        self.battery_reading().map(|r| r.value)
    }

    /// Returns the latest valid driver/MCU temperature in °C with sample sequence
    /// (validity + sequence; core tracks sample age), or `None` if invalid.
    fn temp_reading(&self) -> Option<SensorReading<i16>>;
}

/// Optional USB-C OTG powerbank host control.
pub trait PowerControl {
    /// Enables or disables USB-C OTG powerbank host output.
    fn set_powerbank_host(&mut self, enabled: bool);

    /// Returns `true` if OTG powerbank host mode is currently enabled.
    fn powerbank_host_enabled(&self) -> bool;
}

/// Outcome of loading non-volatile configuration storage.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum NvramLoad {
    /// A valid persisted configuration record was loaded.
    Found,
    /// Storage is healthy/idle, but no valid record exists yet.
    Empty,
    /// Non-volatile memory was busy or failed to read safely.
    Error,
}

/// Non-volatile configuration storage (EEPROM or emulated flash).
pub trait Nvram {
    /// Loads persisted bytes into `buf`.
    fn load(&mut self, buf: &mut [u8]) -> NvramLoad;

    /// Persists `buf` into non-volatile memory and verifies the commit. Returns `true` on success.
    fn save(&mut self, buf: &[u8]) -> bool;
}

/// Complete board interface consumed by `ember-core`.
pub trait Board: MainEmitter + AuxLeds + Sensors + PowerControl + Nvram {
    /// Returns static capabilities for this board/build.
    fn capabilities(&self) -> BoardCapabilities;

    /// 4-digit decimal hardware/model ID blinked in HWID check (e.g. `[1, 0, 0, 1]` for `1001`).
    fn hw_id(&self) -> [u8; 4] {
        [0; 4]
    }

    /// Returns `true` if the last reset was triggered by a fault (BOD, WDT, SWR) or boot
    /// hardware/fuse verification failed.
    fn reset_was_fault(&self) -> bool {
        false
    }

    /// Returns `true` (clearing the pending event flag) if a hardware/ISR thermal trip occurred
    /// since the last poll, allowing `ember-core` to latch its matching hard-overtemp guard.
    fn take_hw_overtemp_trip(&mut self) -> bool {
        false
    }

    /// Notifies the board that `ember-core` has cleared its latched hard-overtemp guard after
    /// qualified cooling samples, releasing any hardware-side ISR inhibit latch.
    fn clear_thermal_latch(&mut self) {}

    /// Performs a synchronous bounded refresh of battery/temperature sensors (e.g. on wake).
    fn refresh_sensors(&mut self) {}

    /// Puts the MCU into the requested sleep mode until the next timer/switch wake event.
    fn sleep(&mut self, mode: SleepMode);
}
