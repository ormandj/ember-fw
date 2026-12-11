// SPDX-License-Identifier: MIT OR Apache-2.0

//! Clock, fuse, BOD, watchdog, `RTC_PIT`, sleep transitions, and halted fault loop.

use core::arch::asm;

use ember_hal::{MainEmitter, SleepMode};

use super::{
    HW_IS_SAFE_BRINGUP, HW_MAX_LEVEL, LumeX1Board, PIT_ACTIVE_TICKS, WAKE_BIT_IS_STANDBY,
    WAKE_BIT_STANDBY, WAKE_BIT_SWITCH, WAKE_BITS,
};
use crate::crt0::{
    ccp_ioreg_write, delay_ms_5mhz, poll_addr_bits, safe_kill_outputs, vporta_clear_bit,
};
use crate::math::wdt_locked_period_ok;
use crate::ramp::UdrState;
use crate::regs::{
    adc0, bod, clkctrl, cpuint, dac0, fuse, irq, mmio, port, rstctrl, rtc, slpctrl, tcd0, vportc,
    vref, wdt,
};
use crate::supply::SupplySupervisor;

const WDT_ACTIVE_PERIOD: u8 = wdt::PERIOD_512CLK; // 512 cycles (~0.512 s)
const SYNC_SPIN_LIMIT: u16 = 25_000;

impl LumeX1Board {
    /// Initializes clocks (`5 MHz`, valid down to `1.8 V`), GPIO, `DAC0`/`VREF`, `ADC0`,
    /// `RTC_PIT`, `WDT`, and switch IRQ.
    #[must_use]
    pub(crate) fn init() -> Self {
        // SAFETY: Runs once at single-core reset entry with interrupts masked; all addresses match ATtiny1616 DS40002204A.
        let (reset_cause, fuses_ok, wdt_locked, wdt_period) = unsafe {
            let reset_cause = mmio::read8(rstctrl::RSTFR);
            mmio::write8(rstctrl::RSTFR, 0xFF);

            // Select OSC20M with CLKOUT off; _start already cleared TCD0 (verified via FAULTCTRL readback below).
            ccp_ioreg_write(cpuint::CTRLA as *mut u8, 0);
            ccp_ioreg_write(clkctrl::MCLKCTRLA as *mut u8, 0);

            let bad_zero = (mmio::read8(cpuint::CTRLA) & 0x60)
                | mmio::read8(fuse::BOOTEND)
                | mmio::read8(fuse::APPEND)
                | (mmio::read8(fuse::TCD0CFG) & 0xF0)
                | (mmio::read8(tcd0::FAULTCTRL) & 0xF0)
                | ((mmio::read8(fuse::SYSCFG0) & 0xC0) ^ 0xC0); // CRCSRC = NOCRC
            let mut fuses_ok = bad_zero == 0;
            let wf = mmio::read8(fuse::WDTCFG);
            fuses_ok &= wf == 0 || wdt_locked_period_ok(wf);

            let bod = mmio::read8(fuse::BODCFG);
            let bod_ok = (bod >> 5) == 2 && matches!(bod & 0x0F, 0x05 | 0x0D | 0x0E);
            if bod_ok {
                ccp_ioreg_write(bod::CTRLA as *mut u8, bod & 0x1F);
                fuses_ok &= (mmio::read8(bod::CTRLA) & 0x0F) == (bod & 0x0F)
                    && (mmio::read8(bod::CTRLB) & 0x07) == 2;
            } else {
                fuses_ok = false;
            }

            // Set system clock to 5 MHz (20 MHz OSC20M / 4) across full 1.8 V - 5.5 V supply range.
            ccp_ioreg_write(clkctrl::MCLKCTRLB as *mut u8, clkctrl::PDIV_4X_PEN);
            let clk_ok = Self::wait_sync_clear(clkctrl::MCLKSTATUS, clkctrl::SOSC);
            // DS80000886C erratum: OSCCFG.OSCLOCK blocks factory oscillator calibration load.
            let bad_clk = (mmio::read8(clkctrl::MCLKCTRLB) ^ clkctrl::PDIV_4X_PEN)
                | mmio::read8(clkctrl::MCLKCTRLA)
                | ((mmio::read8(fuse::OSCCFG) & 0x83) ^ 0x02);
            fuses_ok &= clk_ok && bad_clk == 0;

            // Pull-ups on unused / unconnected pins to minimize sleep leakage.
            mmio::write8(port::pinctrl(port::PORTA_BASE, 0), port::PINCTRL_PULLUPEN);
            mmio::write8(port::pinctrl(port::PORTA_BASE, 1), port::PINCTRL_PULLUPEN);
            mmio::write8(port::pinctrl(port::PORTA_BASE, 2), port::PINCTRL_PULLUPEN);
            mmio::write8(port::pinctrl(port::PORTA_BASE, 3), port::PINCTRL_PULLUPEN);
            mmio::write8(port::pinctrl(port::PORTA_BASE, 5), port::PINCTRL_PULLUPEN);
            // Disable PA6 digital input buffer while DAC0 drives analog voltage (DS40002204A §16.5.11).
            mmio::write8(
                port::pinctrl(port::PORTA_BASE, 6),
                port::PINCTRL_ISC_INPUT_DISABLE,
            );
            mmio::write8(port::pinctrl(port::PORTB_BASE, 2), port::PINCTRL_PULLUPEN);
            mmio::write8(port::pinctrl(port::PORTC_BASE, 2), port::PINCTRL_PULLUPEN);
            mmio::write8(port::pinctrl(port::PORTC_BASE, 3), 0);

            // Keep DAC0 and VREF DAC0REFEN disabled at boot to eliminate idle standby drain.
            mmio::write8(vref::CTRLA, vref::DAC0_0V55 | vref::ADC0_1V5);
            mmio::write8(vref::CTRLB, 0);
            mmio::write8(dac0::DATA, 0);
            mmio::write8(dac0::CTRLA, 0);

            let wdt_locked = (mmio::read8(wdt::STATUS) & wdt::LOCK) != 0;
            let cur_wdt = mmio::read8(wdt::CTRLA);
            (reset_cause, fuses_ok, wdt_locked, cur_wdt)
        };

        let mut board = Self {
            boost_on: false,
            current_udr: UdrState::OFF,
            applied_level: 0,
            pit_mode: None,
            wdt_period,
            wdt_locked,
            hw_ok: false,
            supply: SupplySupervisor::new(HW_MAX_LEVEL, HW_IS_SAFE_BRINGUP),
            reset_cause,
            adc_tick_div: 0,
            adc_inflight_ticks: 0,
            eeprom: super::eeprom::EepromRingState::default(),
            aux_pin_cache: [None; 4],
        };
        if fuses_ok {
            // SAFETY: Clearing pending PORTC IRQ flags, enabling PC3 both-edge wake, and selecting 32k RTC.
            unsafe {
                mmio::write8(vportc::INTFLAGS, 0xFF);
                mmio::write8(
                    port::pinctrl(port::PORTC_BASE, 3),
                    port::PINCTRL_ISC_BOTHEDGES,
                );
                mmio::write8(rtc::CLKSEL, rtc::CLKSEL_INT32K);
            }
            let wdt_ok = board.ensure_active_wdt();
            let pit_ok = board.set_pit_mode(SleepMode::Active);
            board.hw_ok = wdt_ok && pit_ok;
            if board.hw_ok {
                board.kick_adc_blocking_initial();
            }
        }
        board
    }

    /// Halts in a polled outputs-off fault state with interrupts masked (e.g. bad fuses/WDT/PIT).
    #[inline(never)]
    pub(crate) fn halt_fault_polled(&mut self) -> ! {
        // SAFETY: Fault halt masks interrupts permanently and stops active peripherals.
        unsafe { irq::disable() };
        safe_kill_outputs();
        // SAFETY: Interrupts masked; disabling ADC, PIT, and PORTC IRQ registers cleanly.
        let wdt_ctrl = unsafe {
            mmio::write8(adc0::INTCTRL, 0);
            mmio::write8(adc0::CTRLA, 0);
            mmio::write8(rtc::PITINTCTRL, 0);
            mmio::write8(port::pinctrl(port::PORTC_BASE, 3), 0);
            mmio::read8(wdt::CTRLA)
        };

        let wdt_active = (wdt_ctrl & wdt::PERIOD_MASK) != wdt::PERIOD_OFF;
        if (wdt_ctrl & wdt::WINDOW_MASK) != 0 && wdt_active {
            // Invalid fuse-locked windowed WDT: leave outputs killed and let hardware reset safely.
            loop {
                // SAFETY: Inert wait for hardware reset.
                unsafe { asm!("nop", options(nostack)) };
            }
        }
        if wdt_active {
            self.feed_wdt();
        }

        // safe_kill_outputs() already configured PC0 (aux R) & PC1 (switch) as low push-pull outputs.
        for i in 0..8u8 {
            // SAFETY: Valid VPORTC.OUT write (PC0/PC1 only).
            unsafe { mmio::write8(vportc::OUT, (i & 1) ^ 1) };
            for _ in 0..200u8 {
                delay_ms_5mhz(1);
                if wdt_active {
                    self.feed_wdt();
                }
            }
        }
        if self.set_wdt_period(wdt::PERIOD_OFF) {
            // SAFETY: PowerDown sleep with interrupts disabled waits permanently.
            unsafe {
                mmio::write8(slpctrl::CTRLA, slpctrl::SMODE_PDOWN | slpctrl::SEN);
                loop {
                    asm!("sleep", options(nostack));
                }
            }
        }
        loop {
            delay_ms_5mhz(1);
            self.feed_wdt();
        }
    }

    /// Feeds the hardware watchdog timer from the foreground loop.
    #[inline]
    pub(crate) fn feed_wdt(&mut self) {
        // SAFETY: AVR watchdog reset instruction.
        unsafe { asm!("wdr", options(nostack)) };
    }

    #[inline(never)]
    fn wait_sync_clear(addr: usize, mask: u8) -> bool {
        poll_addr_bits(addr, mask, false, SYNC_SPIN_LIMIT)
    }

    #[inline(never)]
    fn ensure_active_wdt(&mut self) -> bool {
        if self.set_wdt_period(WDT_ACTIVE_PERIOD) {
            return true;
        }
        // SAFETY: Valid `WDT.CTRLA` register read.
        let cur = unsafe { mmio::read8(wdt::CTRLA) };
        if self.wdt_locked && wdt_locked_period_ok(cur) {
            return true;
        }
        self.hw_ok = false;
        self.off();
        false
    }

    #[inline(never)]
    fn set_wdt_period(&mut self, period: u8) -> bool {
        if self.wdt_locked {
            return false;
        }
        // SAFETY: Valid `WDT` MMIO accesses on ATtiny1616.
        unsafe {
            if self.wdt_period == period && mmio::read8(wdt::CTRLA) == period {
                return true;
            }
            if !Self::wait_sync_clear(wdt::STATUS, wdt::SYNCBUSY) {
                return false;
            }
            if (mmio::read8(wdt::STATUS) & wdt::LOCK) != 0 {
                self.wdt_locked = true;
                return false;
            }
            ccp_ioreg_write(wdt::CTRLA as *mut u8, period);
            if !Self::wait_sync_clear(wdt::STATUS, wdt::SYNCBUSY)
                || mmio::read8(wdt::CTRLA) != period
            {
                return false;
            }
        }
        self.wdt_period = period;
        true
    }

    #[inline(never)]
    fn set_pit_mode(&mut self, mode: SleepMode) -> bool {
        let expected: u8 = match mode {
            SleepMode::Active => rtc::PIT_PERIOD_CYC512 | rtc::PITEN, // 64 Hz | PITEN
            SleepMode::Standby => rtc::PIT_PERIOD_CYC4096 | rtc::PITEN, // 8 Hz | PITEN
            SleepMode::PowerDown => 0x00,
        };
        // SAFETY: Valid `RTC_PIT` register reads/writes; flag/intctrl updates run inside `irq::free`.
        let synced = unsafe {
            if self.pit_mode == Some(mode) && mmio::read8(rtc::PITCTRLA) == expected {
                return true;
            }
            mmio::write8(rtc::PITINTCTRL, 0);
            Self::wait_sync_clear(rtc::PITSTATUS, 0xFF) && {
                mmio::write8(rtc::PITCTRLA, expected);
                Self::wait_sync_clear(rtc::PITSTATUS, 0xFF)
                    && mmio::read8(rtc::PITCTRLA) == expected
            }
        };
        irq::free(|_| {
            // SAFETY: Runs inside `irq::free` on valid `RTC` PIT flags/intctrl registers.
            unsafe {
                mmio::write8(rtc::PITINTFLAGS, rtc::PI);
                PIT_ACTIVE_TICKS.set_raw(0);
                WAKE_BITS.set_raw(if mode == SleepMode::Standby {
                    WAKE_BIT_IS_STANDBY
                } else {
                    0
                });
                if synced && mode != SleepMode::PowerDown {
                    mmio::write8(rtc::PITINTCTRL, rtc::PI);
                }
            }
        });
        if synced {
            self.pit_mode = Some(mode);
        } else {
            self.pit_mode = None;
            self.hw_ok = false;
            self.off();
        }
        synced
    }

    pub(super) fn enter_sleep(&mut self, mut mode: SleepMode) {
        if mode == SleepMode::PowerDown && !self.set_wdt_period(wdt::PERIOD_OFF) {
            // If WDT is fuse-locked enabled, stay in Standby so 8 Hz PIT feeds WDT.
            mode = SleepMode::Standby;
        }
        if mode != SleepMode::PowerDown && !self.ensure_active_wdt() {
            return;
        }
        if !self.set_pit_mode(mode) {
            // SAFETY: Clear PA4 OTG pin if PIT reconfiguration failed.
            unsafe { vporta_clear_bit::<4>() };
            if mode == SleepMode::PowerDown {
                let _ = self.ensure_active_wdt();
            }
            return;
        }
        if mode == SleepMode::PowerDown {
            self.cancel_adc(false);
        }

        let smode = match mode {
            SleepMode::Active => slpctrl::SMODE_IDLE,
            SleepMode::Standby => slpctrl::SMODE_STANDBY,
            SleepMode::PowerDown => slpctrl::SMODE_PDOWN,
        };
        // SAFETY: Valid `SLPCTRL.CTRLA` write, race check with interrupts disabled, and atomic `sei; sleep`.
        unsafe {
            mmio::write8(slpctrl::CTRLA, smode | slpctrl::SEN);
            irq::disable();
            let pending = (WAKE_BITS.get_raw() & (WAKE_BIT_SWITCH | WAKE_BIT_STANDBY)) != 0
                || PIT_ACTIVE_TICKS.get_raw() != 0;
            if !pending {
                // AVR guarantees the instruction immediately after `sei` executes before any pending IRQ.
                asm!("sei", "sleep", options(nostack));
            } else {
                irq::enable();
            }
            mmio::write8(slpctrl::CTRLA, smode);
        }

        if mode == SleepMode::PowerDown {
            let _ = self.ensure_active_wdt();
            self.feed_wdt();
        }
    }
}
