// SPDX-License-Identifier: MIT OR Apache-2.0

//! Lume-X1 40W boost (`ATtiny1616`, HWID `1001`) hardware driver modules.
//!
//! Pin map (`ATtiny1616` SOIC/VQFN-20):
//! - `PA4`: USB-C OTG powerbank host enable (active high; held LOW in default builds)
//! - `PA6`: `DAC0` analog reference output to boost CC amplifier
//! - `PA7`: UDR Path 1 (moonlight)
//! - `PB5`: UDR Path 2 (low)
//! - `PB4`: UDR Path 3 (high)
//! - `PB3`: Boost converter & op-amp enable (active high, `9 ms` soft-start settle)
//! - `PB2`, `PC2`, `PA0..=PA3`, `PA5`: Unused GPIO (input pull-up enabled)
//! - `PC0`: Aux Red (`R`)
//! - `PB0`: Aux Green (`G`)
//! - `PB1`: Aux Blue (`B`)
//! - `PC1`: Switch indicator LED
//! - `PC3`: E-Switch input (external `100k` pull-up, active low)

mod adc;
mod aux;
mod eeprom;
mod emitter;
mod power;

use core::cell::UnsafeCell;
use core::ptr::{read_volatile, write_volatile};

use ember_hal::{
    BatteryLimits, Board, BoardCapabilities, PowerControl, SensorReading, Sensors, SleepMode,
};

use crate::crt0::vporta_clear_bit;
#[cfg(all(feature = "otg", not(feature = "safe-bringup")))]
use crate::crt0::{vporta_read_out, vporta_set_bit};
#[cfg(feature = "safe-bringup")]
use crate::ramp::SAFE_BRINGUP_MAX_LEVEL;
use crate::ramp::{BLINKY_LEVEL, SOS_HIGH_LEVEL, SOS_LEVEL, STEPPED_LEVELS, UdrState};
use crate::regs::{irq, mmio, rstctrl, rtc, vportc};
use crate::supply::SupplySupervisor;

#[cfg(feature = "safe-bringup")]
#[used]
#[unsafe(no_mangle)]
#[unsafe(link_section = ".rodata.EMBER_BUILD_PROFILE")]
pub(crate) static EMBER_BUILD_PROFILE: [u8; 16] = *b"EMBR:1001:SAFE  ";

#[cfg(all(feature = "otg", not(feature = "safe-bringup")))]
#[used]
#[unsafe(no_mangle)]
#[unsafe(link_section = ".rodata.EMBER_BUILD_PROFILE")]
pub(crate) static EMBER_BUILD_PROFILE: [u8; 16] = *b"EMBR:1001:OTGFUL";

#[cfg(not(any(feature = "safe-bringup", feature = "otg")))]
#[used]
#[unsafe(no_mangle)]
#[unsafe(link_section = ".rodata.EMBER_BUILD_PROFILE")]
pub(crate) static EMBER_BUILD_PROFILE: [u8; 16] = *b"EMBR:1001:FULL  ";

#[cfg(feature = "safe-bringup")]
pub(super) const HW_MAX_LEVEL: u8 = SAFE_BRINGUP_MAX_LEVEL;
#[cfg(feature = "safe-bringup")]
pub(super) const HW_DEFAULT_LEVEL: u8 = 4;
#[cfg(feature = "safe-bringup")]
pub(super) const HW_THERM_CEIL_C: i16 = 35;
#[cfg(feature = "safe-bringup")]
pub(super) const HW_THERM_HARD_TRIP_C: i16 = 45;
#[cfg(feature = "safe-bringup")]
pub(super) const HW_MIN_THERM_LEVEL: u8 = 4;
#[cfg(feature = "safe-bringup")]
pub(super) const HW_ALLOW_NVRAM_SAVE: bool = false;
#[cfg(feature = "safe-bringup")]
pub(super) const HW_AUX_ONLY_FEEDBACK: bool = true;
#[cfg(feature = "safe-bringup")]
pub(super) const HW_IS_SAFE_BRINGUP: bool = true;

#[cfg(not(feature = "safe-bringup"))]
pub(super) const HW_MAX_LEVEL: u8 = ember_hal::MAX_LEVEL;
#[cfg(not(feature = "safe-bringup"))]
pub(super) const HW_DEFAULT_LEVEL: u8 = 55;
#[cfg(not(feature = "safe-bringup"))]
pub(super) const HW_THERM_CEIL_C: i16 = 50;
#[cfg(not(feature = "safe-bringup"))]
pub(super) const HW_THERM_HARD_TRIP_C: i16 = 65;
#[cfg(not(feature = "safe-bringup"))]
pub(super) const HW_MIN_THERM_LEVEL: u8 = 61;
#[cfg(not(feature = "safe-bringup"))]
pub(super) const HW_ALLOW_NVRAM_SAVE: bool = true;
#[cfg(not(feature = "safe-bringup"))]
pub(super) const HW_AUX_ONLY_FEEDBACK: bool = false;
#[cfg(not(feature = "safe-bringup"))]
pub(super) const HW_IS_SAFE_BRINGUP: bool = false;

pub(super) const HW_HAS_POWERBANK: bool = cfg!(all(feature = "otg", not(feature = "safe-bringup")));
#[cfg(all(feature = "otg", not(feature = "safe-bringup")))]
pub(super) const OTG_MIN_ENABLE_MV: u16 = BatteryLimits::LI_ION_1S.otg_rearm_mv;

/// Single-core AVR ISR/foreground shared scalar cell.
///
/// # Safety invariant
/// Concurrent access on single-core AVR only occurs between foreground code and non-nested ISRs.
/// All foreground reads/writes execute inside `crate::regs::irq::free`; ISRs execute with
/// global interrupts cleared by hardware (`SREG.I = 0`).
pub(super) struct IrqCell<T>(UnsafeCell<T>);

// SAFETY: Enforced by single-core non-nested AVR IRQ discipline documented on `IrqCell`.
unsafe impl<T: Copy> Sync for IrqCell<T> {}

impl<T: Copy> IrqCell<T> {
    pub(super) const fn new(val: T) -> Self {
        Self(UnsafeCell::new(val))
    }

    #[expect(
        clippy::inline_always,
        reason = "Zero-overhead volatile read inside critical section"
    )]
    #[inline(always)]
    pub(super) unsafe fn get_raw(&self) -> T {
        // SAFETY: Caller guarantees exclusive critical-section or ISR context.
        unsafe { read_volatile(self.0.get()) }
    }

    #[expect(
        clippy::inline_always,
        reason = "Zero-overhead volatile write inside critical section"
    )]
    #[inline(always)]
    pub(super) unsafe fn set_raw(&self, val: T) {
        // SAFETY: Caller guarantees exclusive critical-section or ISR context.
        unsafe { write_volatile(self.0.get(), val) }
    }
}

pub(crate) const WAKE_BIT_SWITCH: u8 = 0x01;
pub(crate) const WAKE_BIT_STANDBY: u8 = 0x02;
pub(super) const WAKE_BIT_IS_STANDBY: u8 = 0x80;

pub(super) static WAKE_BITS: IrqCell<u8> = IrqCell::new(0);
pub(super) static PIT_ACTIVE_TICKS: IrqCell<u8> = IrqCell::new(0);

pub(super) static ADC_PHASE: IrqCell<u8> = IrqCell::new(1); // 0 = battery, 1 = temp
pub(super) static ADC_INFLIGHT_PHASE: IrqCell<u8> = IrqCell::new(0);
pub(super) static ADC_DISCARD_NEXT: IrqCell<bool> = IrqCell::new(false);
pub(super) static BATT_VALID: IrqCell<bool> = IrqCell::new(false);
pub(super) static BATT_MV_RAW: IrqCell<u16> = IrqCell::new(0);
pub(super) static BATT_MV_FILT: IrqCell<u16> = IrqCell::new(0);
pub(super) static BATT_SEQ: IrqCell<u8> = IrqCell::new(0);
pub(super) static TEMP_VALID: IrqCell<bool> = IrqCell::new(false);
pub(super) static TEMP_C: IrqCell<i16> = IrqCell::new(25);
pub(super) static TEMP_SEQ: IrqCell<u8> = IrqCell::new(0);
pub(super) static HARD_TEMP_LATCHED: IrqCell<bool> = IrqCell::new(false);
pub(super) static HARD_TEMP_TRIP_EVENT: IrqCell<bool> = IrqCell::new(false);
pub(super) static AUX_NEEDS_SYNC: IrqCell<bool> = IrqCell::new(false);

/// Atomically reads `HARD_TEMP_LATCHED` inside a critical section.
#[inline(never)]
#[must_use]
pub(super) fn is_hard_temp_latched() -> bool {
    // SAFETY: Single-byte bool read inside critical section for ISR-latched hard temp flag.
    irq::free(|_| unsafe { HARD_TEMP_LATCHED.get_raw() })
}

/// Atomically reads and clears pending switch/standby wake bits and active PIT tick count.
#[must_use]
pub(crate) fn take_wake_events() -> (u8, u8) {
    irq::free(|_| {
        // SAFETY: Runs inside `irq::free`.
        unsafe {
            let bits = WAKE_BITS.get_raw();
            let active = PIT_ACTIVE_TICKS.get_raw();
            if (bits & (WAKE_BIT_SWITCH | WAKE_BIT_STANDBY)) != 0 {
                WAKE_BITS.set_raw(bits & WAKE_BIT_IS_STANDBY);
            }
            if active != 0 {
                PIT_ACTIVE_TICKS.set_raw(0);
            }
            (bits & (WAKE_BIT_SWITCH | WAKE_BIT_STANDBY), active)
        }
    })
}

pub(crate) struct LumeX1Board {
    pub(super) boost_on: bool,
    pub(super) current_udr: UdrState,
    pub(super) applied_level: u8,
    pub(super) pit_mode: Option<SleepMode>,
    pub(super) wdt_period: u8,
    pub(super) wdt_locked: bool,
    pub(super) hw_ok: bool,
    pub(super) supply: SupplySupervisor,
    pub(super) reset_cause: u8,
    pub(super) adc_tick_div: u8,
    pub(super) adc_inflight_ticks: u8,
    eeprom: eeprom::EepromRingState,
    pub(super) aux_pin_cache: [Option<ember_hal::AuxBrightness>; 4],
}

impl LumeX1Board {
    /// Returns `true` if boot and runtime hardware/fuse/WDT/PIT checks passed.
    #[must_use]
    pub(crate) const fn hw_ok(&self) -> bool {
        self.hw_ok
    }

    /// Steps per-tick board supply backoff timers.
    pub(crate) const fn ack_safety_tick(&mut self) {
        self.supply.tick_backoff();
    }
}

impl Sensors for LumeX1Board {
    fn switch_pressed(&self) -> bool {
        // SAFETY: Valid `VPORTC.IN` read (`PC3` active-low e-switch).
        (unsafe { mmio::read8(vportc::IN) } & (1 << 3)) == 0
    }

    #[inline(never)]
    fn battery_reading(&self) -> Option<SensorReading<u16>> {
        irq::free(|_| {
            // SAFETY: Runs inside `irq::free`.
            unsafe {
                if BATT_VALID.get_raw() {
                    Some(SensorReading {
                        value: BATT_MV_RAW.get_raw(),
                        seq: BATT_SEQ.get_raw(),
                    })
                } else {
                    None
                }
            }
        })
    }

    fn battery_display_mv(&self) -> Option<u16> {
        irq::free(|_| {
            // SAFETY: Runs inside `irq::free`.
            unsafe {
                if BATT_VALID.get_raw() {
                    Some(BATT_MV_FILT.get_raw())
                } else {
                    None
                }
            }
        })
    }

    #[inline(never)]
    fn temp_reading(&self) -> Option<SensorReading<i16>> {
        irq::free(|_| {
            // SAFETY: Runs inside `irq::free`.
            unsafe {
                if TEMP_VALID.get_raw() {
                    Some(SensorReading {
                        value: TEMP_C.get_raw(),
                        seq: TEMP_SEQ.get_raw(),
                    })
                } else {
                    None
                }
            }
        })
    }
}

impl PowerControl for LumeX1Board {
    #[cfg(all(feature = "otg", not(feature = "safe-bringup")))]
    #[inline(never)]
    fn set_powerbank_host(&mut self, enabled: bool) {
        use crate::supply::LVP_OVERVOLTAGE_MV;
        let base_ok = enabled
            && HW_HAS_POWERBANK
            && self.hw_ok
            && !self.boost_on
            && self.current_udr.path_rank == 0;
        irq::free(|_| {
            // SAFETY: Runs inside `irq::free`; `vporta_*` toggles PA4 only.
            unsafe {
                let batt_mv = BATT_MV_RAW.get_raw();
                let allow = base_ok
                    && BATT_VALID.get_raw()
                    && batt_mv >= OTG_MIN_ENABLE_MV
                    && batt_mv <= LVP_OVERVOLTAGE_MV
                    && TEMP_VALID.get_raw()
                    && !HARD_TEMP_LATCHED.get_raw()
                    && TEMP_C.get_raw() < HW_THERM_CEIL_C - 4;
                if allow {
                    vporta_set_bit::<4>();
                } else {
                    vporta_clear_bit::<4>();
                }
            }
        });
    }

    #[cfg(all(feature = "otg", not(feature = "safe-bringup")))]
    fn powerbank_host_enabled(&self) -> bool {
        // SAFETY: Single-byte I/O register read of VPORTA.OUT.
        (unsafe { vporta_read_out() } & (1 << 4)) != 0
    }

    #[cfg(not(all(feature = "otg", not(feature = "safe-bringup"))))]
    #[expect(clippy::inline_always, reason = "Compiles to single cbi instruction")]
    #[inline(always)]
    fn set_powerbank_host(&mut self, _enabled: bool) {
        // SAFETY: Clears PA4 unconditionally via `cbi`.
        unsafe { vporta_clear_bit::<4>() };
    }

    #[cfg(not(all(feature = "otg", not(feature = "safe-bringup"))))]
    #[expect(
        clippy::inline_always,
        reason = "Constant false eliminates dead OTG branches in Flash"
    )]
    #[inline(always)]
    fn powerbank_host_enabled(&self) -> bool {
        false
    }
}

impl Board for LumeX1Board {
    #[expect(
        clippy::inline_always,
        reason = "Const capability literal inlines zero-cost"
    )]
    #[inline(always)]
    fn capabilities(&self) -> BoardCapabilities {
        BoardCapabilities {
            max_level: HW_MAX_LEVEL,
            regulated_ceil: HW_MAX_LEVEL,
            default_level: HW_DEFAULT_LEVEL,
            blinky_level: BLINKY_LEVEL,
            sos_level: SOS_LEVEL,
            sos_high_level: SOS_HIGH_LEVEL,
            stepped_levels: &STEPPED_LEVELS,
            has_rgb_aux: true,
            has_button_led: true,
            has_powerbank: HW_HAS_POWERBANK,
            therm_ceil_c: HW_THERM_CEIL_C,
            therm_hard_trip_c: HW_THERM_HARD_TRIP_C,
            min_therm_level: HW_MIN_THERM_LEVEL,
            aux_only_feedback: HW_AUX_ONLY_FEEDBACK,
            allow_nvram_save: HW_ALLOW_NVRAM_SAVE,
            is_safe_bringup: HW_IS_SAFE_BRINGUP,
            battery: &BatteryLimits::LI_ION_1S,
        }
    }

    #[expect(clippy::inline_always, reason = "Tiny constant literal")]
    #[inline(always)]
    fn hw_id(&self) -> [u8; 4] {
        [1, 0, 0, 1]
    }

    fn reset_was_fault(&self) -> bool {
        // BORF (0x02) | WDRF (0x08) | SWRF (0x10) in RSTCTRL.RSTFR, or hardware/fuse verify failure.
        (self.reset_cause & (rstctrl::BORF | rstctrl::WDRF | rstctrl::SWRF)) != 0 || !self.hw_ok
    }

    fn take_hw_overtemp_trip(&mut self) -> bool {
        irq::free(|_| {
            // SAFETY: Runs inside `irq::free`.
            unsafe {
                let tripped = HARD_TEMP_TRIP_EVENT.get_raw();
                if tripped {
                    HARD_TEMP_TRIP_EVENT.set_raw(false);
                }
                tripped
            }
        })
    }

    fn clear_thermal_latch(&mut self) {
        irq::free(|_| {
            // SAFETY: Runs inside `irq::free`; verifies safe temp before releasing latch.
            unsafe {
                if TEMP_VALID.get_raw() && TEMP_C.get_raw() <= HW_THERM_CEIL_C - 5 {
                    HARD_TEMP_LATCHED.set_raw(false);
                    HARD_TEMP_TRIP_EVENT.set_raw(false);
                }
            }
        });
    }

    #[inline(never)]
    fn refresh_sensors(&mut self) {
        self.cancel_adc(false);
        self.kick_adc_blocking_initial();
    }

    fn sleep(&mut self, mode: SleepMode) {
        self.enter_sleep(mode);
    }
}

/// Vector 5: `PORTC_PORT` (e-switch edge interrupt).
///
/// # Safety
/// Hardware interrupt vector entry only.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "avr-interrupt" fn __isr_portc() {
    // SAFETY: Inside AVR ISR (global IRQ disabled); VPORTC is valid ATtiny1616 MMIO.
    unsafe {
        let flags = mmio::read8(vportc::INTFLAGS);
        mmio::write8(vportc::INTFLAGS, flags);
        WAKE_BITS.set_raw(WAKE_BITS.get_raw() | WAKE_BIT_SWITCH);
    }
}

/// Vector 7: `RTC_PIT` (`64 Hz` active / `8 Hz` standby timer).
///
/// # Safety
/// Hardware interrupt vector entry only.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "avr-interrupt" fn __isr_rtc_pit() {
    // SAFETY: Inside AVR ISR (global IRQ disabled); RTC is valid ATtiny1616 MMIO.
    unsafe {
        mmio::write8(rtc::PITINTFLAGS, rtc::PI);
        let bits = WAKE_BITS.get_raw();
        if (bits & WAKE_BIT_IS_STANDBY) != 0 {
            WAKE_BITS.set_raw(bits | WAKE_BIT_STANDBY);
        } else {
            let n = PIT_ACTIVE_TICKS.get_raw();
            if n < 255 {
                PIT_ACTIVE_TICKS.set_raw(n + 1);
            }
        }
    }
}
