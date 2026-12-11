// SPDX-License-Identifier: MIT OR Apache-2.0

//! Zero-dependency `ATtiny1616` datasheet (`DS40002204A`) MMIO addresses, bitmasks,
//! atomic SREG critical sections, and 16-bit register accessors.
//!
//! Replaces third-party SVD-generated PAC crates so the entire target firmware builds with zero
//! external dependencies under `MIT OR Apache-2.0`.

/// Virtual Port C registers (direct single-cycle I/O space; `VPORTA` uses inline `asm!`).
pub mod vportc {
    pub const OUT: usize = 0x0009;
    pub const IN: usize = 0x000A;
    pub const INTFLAGS: usize = 0x000B;
}

/// Virtual Port B registers.
pub mod vportb {
    pub const OUT: usize = 0x0005;
}

/// CPU Configuration Change Protection (`CPU.CCP`, `DS40002204A` §8.5.7) keys.
pub mod cpu {
    pub const CCP_IOREG: u8 = 0xD8;
    pub const CCP_SPM: u8 = 0x9D;
}

/// Reset Controller (`RSTCTRL`, `DS40002204A` §12.5.1–§12.5.2) registers and bitmasks.
pub mod rstctrl {
    pub const RSTFR: usize = 0x0040;
    pub const SWRR: usize = 0x0041;

    pub const BORF: u8 = 0x02;
    pub const WDRF: u8 = 0x08;
    pub const SWRF: u8 = 0x10;
    pub const SWRE: u8 = 0x01;
}

/// Sleep Controller (`SLPCTRL`) registers and bitmasks.
pub mod slpctrl {
    pub const CTRLA: usize = 0x0050;
    pub const SEN: u8 = 0x01;
    pub const SMODE_IDLE: u8 = 0x00;
    pub const SMODE_STANDBY: u8 = 0x02;
    pub const SMODE_PDOWN: u8 = 0x04;
}

/// Clock Controller (`CLKCTRL`) registers and bitmasks.
pub mod clkctrl {
    pub const MCLKCTRLA: usize = 0x0060;
    pub const MCLKCTRLB: usize = 0x0061;
    pub const MCLKSTATUS: usize = 0x0063;
    pub const SOSC: u8 = 0x01;
    /// `OSC20M / 4` (`PDIV = 0x01 << 1`, `PEN = 0x01`) -> `5.0 MHz`.
    pub const PDIV_4X_PEN: u8 = 0x03;
}

/// Brown-out Detector (`BOD`) registers.
pub mod bod {
    pub const CTRLA: usize = 0x0080;
    pub const CTRLB: usize = 0x0081;
}

/// Voltage Reference (`VREF`) registers and bitmasks.
pub mod vref {
    pub const CTRLA: usize = 0x00A0;
    pub const CTRLB: usize = 0x00A1;

    pub const DAC0REFSEL_MASK: u8 = 0x07;
    pub const DAC0_0V55: u8 = 0x00;
    pub const DAC0_2V5: u8 = 0x02;

    pub const ADC0REFSEL_MASK: u8 = 0x70;
    pub const ADC0_1V1: u8 = 0x10;
    pub const ADC0_1V5: u8 = 0x40;

    pub const DAC0REFEN: u8 = 0x01;
}

/// Watchdog Timer (`WDT`, `DS40002204A` §20.5.1) registers and bitmasks.
pub mod wdt {
    pub const CTRLA: usize = 0x0100;
    pub const STATUS: usize = 0x0101;
    pub const PERIOD_MASK: u8 = 0x0F;
    pub const WINDOW_MASK: u8 = 0xF0;
    pub const PERIOD_OFF: u8 = 0x00;
    pub const PERIOD_8CLK: u8 = 0x01;
    pub const PERIOD_256CLK: u8 = 0x06;
    pub const PERIOD_512CLK: u8 = 0x07;
    pub const PERIOD_1KCLK: u8 = 0x08;
    pub const SYNCBUSY: u8 = 0x01;
    pub const LOCK: u8 = 0x80;
}

/// CPU Interrupt Controller (`CPUINT`) registers.
pub mod cpuint {
    pub const CTRLA: usize = 0x0110;
}

/// Real-Time Counter / Periodic Interrupt Timer (`RTC`) registers and bitmasks.
pub mod rtc {
    pub const CLKSEL: usize = 0x0147;
    pub const PITCTRLA: usize = 0x0150;
    pub const PITSTATUS: usize = 0x0151;
    pub const PITINTCTRL: usize = 0x0152;
    pub const PITINTFLAGS: usize = 0x0153;

    pub const CLKSEL_INT32K: u8 = 0x00;
    pub const PITEN: u8 = 0x01;
    pub const PIT_PERIOD_CYC512: u8 = 8 << 3;
    pub const PIT_PERIOD_CYC4096: u8 = 11 << 3;
    pub const PI: u8 = 0x01;
}

/// Port Configuration (`PORTA`, `PORTB`, `PORTC`) base addresses, offsets, and `PINCTRL` flags.
pub mod port {
    pub const PORTA_BASE: usize = 0x0400;
    pub const PORTB_BASE: usize = 0x0420;
    pub const PORTC_BASE: usize = 0x0440;

    pub const DIRSET_OFF: usize = 0x01;
    pub const DIRCLR_OFF: usize = 0x02;
    pub const OUTSET_OFF: usize = 0x05;
    pub const OUTCLR_OFF: usize = 0x06;
    pub const PINCTRL_OFF: usize = 0x10;

    pub const PINCTRL_ISC_BOTHEDGES: u8 = 0x01;
    pub const PINCTRL_ISC_INPUT_DISABLE: u8 = 0x04;
    pub const PINCTRL_PULLUPEN: u8 = 0x08;

    #[must_use]
    pub const fn pinctrl(base: usize, pin: u8) -> usize {
        base + PINCTRL_OFF + (pin as usize)
    }
}

/// Analog-to-Digital Converter 0 (`ADC0`) registers and bitmasks.
pub mod adc0 {
    pub const CTRLA: usize = 0x0600;
    pub const CTRLB: usize = 0x0601;
    pub const CTRLC: usize = 0x0602;
    pub const CTRLD: usize = 0x0603;
    pub const SAMPCTRL: usize = 0x0605;
    pub const MUXPOS: usize = 0x0606;
    pub const COMMAND: usize = 0x0608;
    pub const INTCTRL: usize = 0x060A;
    pub const INTFLAGS: usize = 0x060B;
    pub const RESL: usize = 0x0610;
    pub const RESH: usize = 0x0611;

    pub const ENABLE: u8 = 0x01;
    pub const RUNSTBY: u8 = 0x80;
    pub const SAMPNUM_ACC4: u8 = 0x02;
    pub const PRESC_DIV8: u8 = 0x02;
    pub const REFSEL_INTREF: u8 = 0x00;
    pub const REFSEL_VDDREF: u8 = 0x10;
    pub const SAMPCAP: u8 = 0x40;
    pub const INITDLY_DLY32: u8 = 2 << 5;
    pub const MUXPOS_INTREF: u8 = 0x1D;
    pub const MUXPOS_TEMPSENSE: u8 = 0x1E;
    pub const STCONV: u8 = 0x01;
    pub const RESRDY: u8 = 0x01;
}

/// 8-bit Digital-to-Analog Converter 0 (`DAC0`) registers and bitmasks (`0x06A0` base; `0x0680` is `AC0`).
pub mod dac0 {
    pub const CTRLA: usize = 0x06A0;
    pub const DATA: usize = 0x06A1;

    pub const ENABLE: u8 = 0x01;
    pub const OUTEN: u8 = 0x40;
}

/// Timer/Counter Type D 0 (`TCD0`) registers.
pub mod tcd0 {
    pub const CTRLA: usize = 0x0A80;
    pub const FAULTCTRL: usize = 0x0A92;
}

/// Non-Volatile Memory Controller (`NVMCTRL`, `DS40002204A` §9.5.1–§9.5.2) registers and bitmasks.
pub mod nvmctrl {
    pub const CTRLA: usize = 0x1000;
    pub const STATUS: usize = 0x1002;

    pub const CMD_WP: u8 = 0x01;
    pub const CMD_ER: u8 = 0x02;
    pub const CMD_ERWP: u8 = 0x03;
    pub const CMD_PBC: u8 = 0x04;

    pub const FBUSY: u8 = 0x01;
    pub const EEBUSY: u8 = 0x02;
    pub const BUSY_MASK: u8 = FBUSY | EEBUSY;
    pub const WRERROR: u8 = 0x04;
}

/// Signature Row (`SIGROW`) factory temperature calibration registers.
pub mod sigrow {
    pub const TEMPSENSE0: usize = 0x1120;
    pub const TEMPSENSE1: usize = 0x1121;
}

/// Device Configuration Fuses (`FUSE`).
pub mod fuse {
    pub const WDTCFG: usize = 0x1280;
    pub const BODCFG: usize = 0x1281;
    pub const OSCCFG: usize = 0x1282;
    pub const TCD0CFG: usize = 0x1284;
    pub const SYSCFG0: usize = 0x1285;
    pub const APPEND: usize = 0x1287;
    pub const BOOTEND: usize = 0x1288;
}

#[cfg(target_arch = "avr")]
pub mod mmio {
    //! Volatile MMIO register accessors for `ATtiny1616` (`addr >= 0x0005`).

    use core::ptr::{read_volatile, write_volatile};

    use super::adc0;

    /// Reads an 8-bit MMIO register at `addr`.
    ///
    /// # Safety
    /// `addr` must be a valid `ATtiny1616` readable MMIO/EEPROM address (`>= 0x0005`).
    #[expect(clippy::inline_always, reason = "Direct 8-bit AVR MMIO load")]
    #[inline(always)]
    #[must_use]
    pub unsafe fn read8(addr: usize) -> u8 {
        // SAFETY: Caller guarantees valid non-null MMIO address.
        unsafe { read_volatile(addr as *const u8) }
    }

    /// Writes an 8-bit MMIO register at `addr`.
    ///
    /// # Safety
    /// `addr` must be a valid `ATtiny1616` writable MMIO/EEPROM address (`>= 0x0005`).
    #[expect(clippy::inline_always, reason = "Direct 8-bit AVR MMIO store")]
    #[inline(always)]
    pub unsafe fn write8(addr: usize, val: u8) {
        // SAFETY: Caller guarantees valid non-null MMIO address.
        unsafe { write_volatile(addr as *mut u8, val) };
    }

    /// Atomically updates masked bits `(old & !mask) | (val & mask)` on an 8-bit MMIO register.
    ///
    /// # Safety
    /// Caller must ensure exclusive access (inside `irq::free` or ISR) and a valid `addr`.
    #[expect(clippy::inline_always, reason = "Compact RMW helper on 8-bit AVR")]
    #[inline(always)]
    pub unsafe fn modify8(addr: usize, mask: u8, val: u8) {
        // SAFETY: Caller enforces critical section and valid non-null MMIO address.
        unsafe {
            let cur = read8(addr);
            write8(addr, (cur & !mask) | (val & mask));
        }
    }

    /// Reads the 16-bit `ADC0.RES` register, strictly reading `RESL` (`0x0610`) BEFORE
    /// `RESH` (`0x0611`) to preserve 16-bit `TEMP` latch atomicity (`DS40002204A` §7.5.6).
    ///
    /// # Safety
    /// `ADC0` peripheral must be enabled or hold a valid conversion result.
    #[expect(clippy::inline_always, reason = "Preserves RESL-before-RESH order")]
    #[inline(always)]
    #[must_use]
    pub unsafe fn adc0_read_res() -> u16 {
        // SAFETY: Reading RESL latches RESH in the 8-bit AVR TEMP register.
        unsafe {
            let lo = read8(adc0::RESL);
            let hi = read8(adc0::RESH);
            u16::from_le_bytes([lo, hi])
        }
    }
}

#[cfg(target_arch = "avr")]
pub mod irq {
    //! AVR `SREG` global interrupt disable/restore primitives with compiler fences.

    use core::arch::asm;
    use core::sync::atomic::{Ordering, compiler_fence};

    /// Disables global interrupts (`cli`) and inserts a full compiler memory fence.
    ///
    /// # Safety
    /// Caller assumes responsibility for re-enabling interrupts when safe.
    #[expect(clippy::inline_always, reason = "Single cli instruction")]
    #[inline(always)]
    pub unsafe fn disable() {
        // SAFETY: Executes AVR `cli` instruction with memory ordering barrier.
        unsafe {
            asm!("cli", options(nostack, preserves_flags));
        }
        compiler_fence(Ordering::SeqCst);
    }

    /// Enables global interrupts (`sei`) after a compiler memory fence.
    ///
    /// # Safety
    /// Must only be called after interrupt vectors and shared state are initialized.
    #[expect(clippy::inline_always, reason = "Single sei instruction")]
    #[inline(always)]
    pub unsafe fn enable() {
        compiler_fence(Ordering::SeqCst);
        // SAFETY: Executes AVR `sei` instruction.
        unsafe {
            asm!("sei", options(nostack, preserves_flags));
        }
    }

    /// Runs `f` with interrupts disabled, restoring the prior `SREG` state afterward.
    #[expect(clippy::inline_always, reason = "Zero-overhead AVR critical section")]
    #[inline(always)]
    pub fn free<R>(f: impl FnOnce(()) -> R) -> R {
        let sreg: u8;
        // SAFETY: Saves SREG (`0x3F`) and clears global interrupt enable bit via `cli`.
        unsafe {
            asm!(
                "in {s}, 0x3F",
                "cli",
                s = out(reg) sreg,
                options(nostack, preserves_flags),
            );
        }
        compiler_fence(Ordering::SeqCst);
        let ret = f(());
        compiler_fence(Ordering::SeqCst);
        // SAFETY: Restores saved SREG (`0x3F`, including prior global I flag).
        unsafe {
            asm!("out 0x3F, {s}", s = in(reg) sreg, options(nostack));
        }
        ret
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn datasheet_mmio_addresses_and_masks_match_ds40002204a() {
        assert_eq!(vportb::OUT, 0x0005);
        assert_eq!(vportc::OUT, 0x0009);
        assert_eq!(vportc::IN, 0x000A);
        assert_eq!(vportc::INTFLAGS, 0x000B);
        assert_eq!(cpu::CCP_IOREG, 0xD8);
        assert_eq!(cpu::CCP_SPM, 0x9D);
        assert_eq!(rstctrl::RSTFR, 0x0040);
        assert_eq!(rstctrl::SWRR, 0x0041);
        assert_eq!(rstctrl::BORF, 0x02);
        assert_eq!(rstctrl::WDRF, 0x08);
        assert_eq!(rstctrl::SWRF, 0x10);
        assert_eq!(rstctrl::SWRE, 0x01);
        assert_eq!(slpctrl::CTRLA, 0x0050);
        assert_eq!(clkctrl::MCLKCTRLA, 0x0060);
        assert_eq!(clkctrl::MCLKCTRLB, 0x0061);
        assert_eq!(clkctrl::MCLKSTATUS, 0x0063);
        assert_eq!(bod::CTRLA, 0x0080);
        assert_eq!(bod::CTRLB, 0x0081);
        assert_eq!(vref::CTRLA, 0x00A0);
        assert_eq!(vref::CTRLB, 0x00A1);
        assert_eq!(wdt::CTRLA, 0x0100);
        assert_eq!(wdt::STATUS, 0x0101);
        assert_eq!(wdt::PERIOD_MASK, 0x0F);
        assert_eq!(wdt::WINDOW_MASK, 0xF0);
        assert_eq!(wdt::PERIOD_OFF, 0x00);
        assert_eq!(wdt::PERIOD_8CLK, 0x01);
        assert_eq!(wdt::PERIOD_256CLK, 0x06);
        assert_eq!(wdt::PERIOD_512CLK, 0x07);
        assert_eq!(wdt::PERIOD_1KCLK, 0x08);
        assert_eq!(cpuint::CTRLA, 0x0110);
        assert_eq!(rtc::CLKSEL, 0x0147);
        assert_eq!(rtc::PITCTRLA, 0x0150);
        assert_eq!(rtc::PITSTATUS, 0x0151);
        assert_eq!(rtc::PITINTCTRL, 0x0152);
        assert_eq!(rtc::PITINTFLAGS, 0x0153);
        assert_eq!(port::pinctrl(port::PORTA_BASE, 6), 0x0416);
        assert_eq!(port::pinctrl(port::PORTB_BASE, 2), 0x0432);
        assert_eq!(port::pinctrl(port::PORTC_BASE, 3), port::PORTC_BASE + 0x13);
        assert_eq!(adc0::CTRLA, 0x0600);
        assert_eq!(adc0::RESL, 0x0610);
        assert_eq!(adc0::RESH, 0x0611);
        assert_eq!(dac0::CTRLA, 0x06A0);
        assert_eq!(dac0::DATA, 0x06A1);
        assert_eq!(tcd0::CTRLA, 0x0A80);
        assert_eq!(tcd0::FAULTCTRL, 0x0A92);
        assert_eq!(nvmctrl::CTRLA, 0x1000);
        assert_eq!(nvmctrl::STATUS, 0x1002);
        assert_eq!(nvmctrl::CMD_WP, 0x01);
        assert_eq!(nvmctrl::CMD_ER, 0x02);
        assert_eq!(nvmctrl::CMD_ERWP, 0x03);
        assert_eq!(nvmctrl::CMD_PBC, 0x04);
        assert_eq!(nvmctrl::FBUSY, 0x01);
        assert_eq!(nvmctrl::EEBUSY, 0x02);
        assert_eq!(nvmctrl::BUSY_MASK, 0x03);
        assert_eq!(sigrow::TEMPSENSE0, 0x1120);
        assert_eq!(sigrow::TEMPSENSE1, 0x1121);
        assert_eq!(fuse::WDTCFG, 0x1280);
        assert_eq!(fuse::BODCFG, 0x1281);
        assert_eq!(fuse::OSCCFG, 0x1282);
        assert_eq!(fuse::TCD0CFG, 0x1284);
        assert_eq!(fuse::SYSCFG0, 0x1285);
        assert_eq!(fuse::APPEND, 0x1287);
        assert_eq!(fuse::BOOTEND, 0x1288);
    }
}
