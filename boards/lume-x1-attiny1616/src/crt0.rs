// SPDX-License-Identifier: MIT OR Apache-2.0

//! Bare-metal `ATtiny1616` startup (`crt0`), 4-byte interrupt vector table, CCP helper,
//! cycle-accurate delays, safe hardware output kill, and pure-Rust integer math intrinsics.

use core::arch::{asm, global_asm};
use core::panic::PanicInfo;
use core::ptr::read_volatile;

use crate::regs::{adc0, cpu, dac0, irq, mmio, port, rstctrl, rtc, tcd0, vref, wdt};

global_asm!(
    r#"
    .section .vectors,"ax",@progbits
    .global __vectors
__vectors:
    jmp _start              /*  0: RESET */
    jmp __unexpected_isr    /*  1: CRCSCAN_NMI */
    jmp __unexpected_isr    /*  2: BOD_VLM */
    jmp __unexpected_isr    /*  3: PORTA_PORT */
    jmp __unexpected_isr    /*  4: PORTB_PORT */
    jmp __isr_portc         /*  5: PORTC_PORT */
    jmp __unexpected_isr    /*  6: RTC_CNT */
    jmp __isr_rtc_pit       /*  7: RTC_PIT */
    jmp __unexpected_isr    /*  8: TCA0_LUNF_OVF */
    jmp __unexpected_isr    /*  9: TCA0_HUNF */
    jmp __unexpected_isr    /* 10: TCA0_CMP0_LCMP0 */
    jmp __unexpected_isr    /* 11: TCA0_CMP1_LCMP1 */
    jmp __unexpected_isr    /* 12: TCA0_CMP2_LCMP2 */
    jmp __unexpected_isr    /* 13: TCB0_INT */
    jmp __unexpected_isr    /* 14: TCB1_INT */
    jmp __unexpected_isr    /* 15: TCD0_OVF */
    jmp __unexpected_isr    /* 16: TCD0_TRIG */
    jmp __unexpected_isr    /* 17: AC0_AC */
    jmp __unexpected_isr    /* 18: AC1_AC */
    jmp __unexpected_isr    /* 19: AC2_AC */
    jmp __isr_adc0          /* 20: ADC0_RESRDY */
    jmp __unexpected_isr    /* 21: ADC0_WCOMP */
    jmp __unexpected_isr    /* 22: ADC1_RESRDY */
    jmp __unexpected_isr    /* 23: ADC1_WCOMP */
    jmp __unexpected_isr    /* 24: TWI0_TWIS */
    jmp __unexpected_isr    /* 25: TWI0_TWIM */
    jmp __unexpected_isr    /* 26: SPI0_INT */
    jmp __unexpected_isr    /* 27: USART0_RXC */
    jmp __unexpected_isr    /* 28: USART0_DRE */
    jmp __unexpected_isr    /* 29: USART0_TXC */
    jmp __unexpected_isr    /* 30: NVMCTRL_EE */

    .section .text._start,"ax",@progbits
    .global _start
_start:
    cli
    eor r1, r1
    out 0x3F, r1        /* SREG = 0 */
    ldi r16, lo8(__stack_top)
    out 0x3D, r16       /* SPL */
    ldi r16, hi8(__stack_top)
    out 0x3E, r16       /* SPH */

    /* Disable TCD0 and clear fuse-loaded FAULTCTRL overrides (PA4/PA5/PC0/PC1) before driving DIR. */
    sts 0x0A80, r1
    ldi r30, 0x92
    ldi r31, 0x0A
    ldi r16, 0xD8
    out 0x34, r16
    st Z, r1

    /* Drive boost, UDR paths, OTG, and aux outputs low immediately on reset before RAM init. */
    out 0x01, r1        /* VPORTA.OUT = 0 */
    out 0x05, r1        /* VPORTB.OUT = 0 */
    out 0x09, r1        /* VPORTC.OUT = 0 */
    ldi r16, 0xD0       /* PA4 (OTG) | PA6 (DAC) | PA7 (PATH1) */
    out 0x00, r16       /* VPORTA.DIR */
    ldi r16, 0x3B       /* PB0..1 (aux G/B) | PB3 (boost) | PB4..5 (PATH3/2) */
    out 0x04, r16       /* VPORTB.DIR */
    ldi r16, 0x03       /* PC0 (aux R) | PC1 (switch LED) */
    out 0x08, r16       /* VPORTC.DIR */

    /* Copy .data from data-mapped flash (0x8000 + __sdata_load) to RAM */
    ldi r26, lo8(__sdata)
    ldi r27, hi8(__sdata)
    ldi r30, lo8(__sdata_load + 0x8000)
    ldi r31, hi8(__sdata_load + 0x8000)
    ldi r16, hi8(__edata)
    rjmp 2f
1:
    ld r0, Z+
    st X+, r0
2:
    cpi r26, lo8(__edata)
    cpc r27, r16
    brne 1b

    /* Zero .bss */
    ldi r26, lo8(__sbss)
    ldi r27, hi8(__sbss)
    ldi r16, hi8(__ebss)
    rjmp 4f
3:
    st X+, r1
4:
    cpi r26, lo8(__ebss)
    cpc r27, r16
    brne 3b

    jmp main

    .section .text.memcpy,"ax",@progbits
    .global memcpy
memcpy:
    movw r26, r24
    movw r30, r22
    rjmp 2f
1:
    ld r0, Z+
    st X+, r0
2:
    subi r20, 1
    sbci r21, 0
    brcc 1b
    ret

    .section .text.memset,"ax",@progbits
    .global memset
memset:
    movw r26, r24
    rjmp 2f
1:
    st X+, r22
2:
    subi r20, 1
    sbci r21, 0
    brcc 1b
    ret
"#
);

/// Writes a CCP-protected IO register (`key = 0xD8`) within the 4-cycle hardware window.
///
/// The `ATtiny1616` CCP hardware automatically defers interrupts for 4 cycles after `CCP`
/// is written, keeping `out 0x34` + `st Z` atomic; callers use `interrupt::free` when
/// enclosing a multi-register transaction.
///
/// # Safety
/// `addr` must point to a valid CCP-protected IO register.
#[expect(
    clippy::inline_always,
    reason = "4-cycle CCP write window must inline to single pair"
)]
#[inline(always)]
pub(crate) unsafe fn ccp_ioreg_write(addr: *mut u8, val: u8) {
    // SAFETY: Caller guarantees `addr` is a valid CCP-protected I/O register.
    unsafe {
        ccp_write_raw(cpu::CCP_IOREG, addr, val);
    }
}

/// Writes a CCP-protected SPM/NVM register (`key = 0x9D`) within the 4-cycle hardware window.
///
/// # Safety
/// `addr` must point to a valid SPM/NVM CCP-protected register.
#[expect(
    clippy::inline_always,
    reason = "4-cycle CCP write window must inline to single pair"
)]
#[inline(always)]
pub(crate) unsafe fn ccp_spm_write(addr: *mut u8, val: u8) {
    // SAFETY: Caller guarantees `addr` is a valid SPM/NVM CCP-protected register.
    unsafe {
        ccp_write_raw(cpu::CCP_SPM, addr, val);
    }
}

#[expect(
    clippy::inline_always,
    reason = "Must stay adjacent out 0x34 + st Z for CCP verification"
)]
#[inline(always)]
unsafe fn ccp_write_raw(key: u8, addr: *mut u8, val: u8) {
    let p = addr as u16;
    // SAFETY: `p` is caller-verified MMIO address and AVR CCP defers interrupts for 4 cycles.
    unsafe {
        asm!(
            "out 0x34, {key}",
            "st Z, {val}",
            key = in(reg) key,
            val = in(reg) val,
            in("r30") p as u8,
            in("r31") (p >> 8) as u8,
            options(nostack, preserves_flags),
        );
    }
}

/// Cycle-accurate assembly delay in milliseconds at `F_CPU = 5 MHz` (`5_000` cycles/ms).
#[inline(never)]
pub(crate) fn delay_ms_5mhz(ms: u8) {
    for _ in 0..ms {
        // SAFETY: Pure busy-wait loop clobbering only `r24`/`r25` with no stack access.
        unsafe {
            // 1250 * 4 cycles (sbiw = 2, brne = 2) = 5,000 cycles = 1.000 ms
            asm!(
                "ldi r24, 0xE2",
                "ldi r25, 0x04",
                "1: sbiw r24, 1",
                "brne 1b",
                out("r24") _,
                out("r25") _,
                options(nostack),
            );
        }
    }
}

/// Cycle-accurate assembly delay in microseconds at `F_CPU = 5 MHz` (`5` cycles/us).
#[inline(never)]
pub(crate) fn delay_us_5mhz(us: u8) {
    if us == 0 {
        return;
    }
    // SAFETY: Each iteration consumes 2 * nop (2) + dec (1) + brne (2) = 5 cycles = 1.0 us.
    unsafe {
        asm!(
            "1: nop",
            "nop",
            "dec {cnt}",
            "brne 1b",
            cnt = inout(reg) us => _,
            options(nostack),
        );
    }
}

/// Sets bit `BIT` (`0..=7`) in `VPORTA.OUT` (`0x01`) via `sbi` without null-pointer Rust references.
///
/// # Safety
/// Hardware access on `ATtiny1616` only.
#[expect(
    clippy::inline_always,
    reason = "Single-instruction atomic I/O bit set"
)]
#[inline(always)]
pub(crate) unsafe fn vporta_set_bit<const BIT: u8>() {
    // SAFETY: Atomic single-cycle AVR `sbi` on VPORTA.OUT without memory alias assumptions.
    unsafe { asm!("sbi 0x01, {b}", b = const BIT, options(nostack, preserves_flags)) };
}

/// Clears bit `BIT` (`0..=7`) in `VPORTA.OUT` (`0x01`) via `cbi` without null-pointer Rust references.
///
/// # Safety
/// Hardware access on `ATtiny1616` only.
#[expect(
    clippy::inline_always,
    reason = "Single-instruction atomic I/O bit clear"
)]
#[inline(always)]
pub(crate) unsafe fn vporta_clear_bit<const BIT: u8>() {
    // SAFETY: Atomic single-cycle AVR `cbi` on VPORTA.OUT without memory alias assumptions.
    unsafe { asm!("cbi 0x01, {b}", b = const BIT, options(nostack, preserves_flags)) };
}

/// Reads `VPORTA.OUT` (`0x01`) directly via `in`.
///
/// # Safety
/// Hardware access on `ATtiny1616` only.
#[cfg(all(feature = "otg", not(feature = "safe-bringup")))]
#[expect(clippy::inline_always, reason = "Single-instruction VPORTA read")]
#[inline(always)]
pub(crate) unsafe fn vporta_read_out() -> u8 {
    let val: u8;
    // SAFETY: Reads VPORTA.OUT I/O register directly via `in`.
    unsafe { asm!("in {v}, 0x01", v = out(reg) val, options(nostack, preserves_flags)) };
    val
}

/// Sets direction bits in `VPORTx.DIR` (`IO` = `0x00`/`0x04`/`0x08`) without null-pointer Rust refs.
///
/// # Safety
/// Caller must run inside `interrupt::free` so `VPORTx.DIR` RMW has no race.
#[expect(
    clippy::inline_always,
    reason = "Small MMIO direction helper in shutdown path"
)]
#[inline(always)]
unsafe fn vport_dir_or<const IO: u8>(mask: u8) {
    // SAFETY: Caller enforces critical section; `in`/`or`/`out` updates VPORTx.DIR safely.
    unsafe {
        asm!(
            "in {t}, {io}",
            "or {t}, {m}",
            "out {io}, {t}",
            io = const IO,
            t = out(reg) _,
            m = in(reg) mask,
            options(nostack),
        );
    }
}

/// Sets bit `BIT` (`0..=7`) in `VPORTB.OUT` (`0x05`) via `sbi`.
///
/// # Safety
/// Hardware access on `ATtiny1616` only.
#[expect(
    clippy::inline_always,
    reason = "Single-instruction atomic I/O bit set"
)]
#[inline(always)]
pub(crate) unsafe fn vportb_set_bit<const BIT: u8>() {
    // SAFETY: Atomic single-cycle AVR `sbi` on VPORTB.OUT.
    unsafe { asm!("sbi 0x05, {b}", b = const BIT, options(nostack, preserves_flags)) };
}

/// Clears bit `BIT` (`0..=7`) in `VPORTB.OUT` (`0x05`) via `cbi`.
///
/// # Safety
/// Hardware access on `ATtiny1616` only.
#[expect(
    clippy::inline_always,
    reason = "Single-instruction atomic I/O bit clear"
)]
#[inline(always)]
pub(crate) unsafe fn vportb_clear_bit<const BIT: u8>() {
    // SAFETY: Atomic single-cycle AVR `cbi` on VPORTB.OUT.
    unsafe { asm!("cbi 0x05, {b}", b = const BIT, options(nostack, preserves_flags)) };
}

/// Returns true when the masked bits are set (`expect_nonzero`) or clear, or false on timeout.
#[inline(never)]
pub(crate) fn poll_addr_bits(addr: usize, mask: u8, expect_nonzero: bool, limit: u16) -> bool {
    let mut rem = limit;
    while rem > 0 {
        // SAFETY: Caller supplies a valid readable MMIO status register address (`>= 0x0005`).
        let nz = (unsafe { read_volatile(addr as *const u8) } & mask) != 0;
        if nz == expect_nonzero {
            return true;
        }
        rem -= 1;
    }
    false
}

/// Immediately disables `TCD0` overrides, OTG, zeros `DAC`/`VREF`, shuts down boost while UDR
/// paths clamp inductor energy, then opens UDR paths and clears aux LEDs.
#[inline(never)]
pub(crate) fn safe_kill_outputs() {
    irq::free(|_| {
        // SAFETY: Runs inside `irq::free`; addresses match ATtiny1616 hardware MMIO/VPORTs.
        unsafe {
            // 0. Clear TCD0 timer & CCP-protected FAULTCTRL first so TCD0 cannot override PA4/PA5/PC0/PC1.
            mmio::write8(tcd0::CTRLA, 0);
            ccp_ioreg_write(tcd0::FAULTCTRL as *mut u8, 0);
            // 1. Clear OTG latch (PA4) BEFORE ensuring direction so high-latch pins never glitch high.
            vporta_clear_bit::<4>();
            asm!("sbi 0x00, 4", options(nostack, preserves_flags));
            // 2. Zero DAC0 output and lower VREF before disabling boost.
            mmio::write8(dac0::DATA, 0);
            mmio::modify8(vref::CTRLA, vref::DAC0REFSEL_MASK, vref::DAC0_0V55);
            // 3. Clear boost latch (PB3) BEFORE ensuring direction while UDR paths still clamp inductor energy.
            vportb_clear_bit::<3>();
            asm!("sbi 0x04, 3", options(nostack, preserves_flags));
            // 4. Open UDR paths (PA7, PB5, PB4), zero PA6 DAC and aux outputs.
            asm!("out 0x01, {z}", z = in(reg) 0u8, options(nostack, preserves_flags));
            vport_dir_or::<0x00>(0xD0);
            asm!("out 0x05, {z}", z = in(reg) 0u8, options(nostack, preserves_flags));
            vport_dir_or::<0x04>(0x3B);
            // 5. Power down DAC0 & VREF reference.
            mmio::write8(dac0::CTRLA, 0);
            mmio::modify8(vref::CTRLB, vref::DAC0REFEN, 0);
            // 6. Clear aux LED pull-ups and drive aux outputs low.
            mmio::write8(port::pinctrl(port::PORTB_BASE, 0), 0);
            mmio::write8(port::pinctrl(port::PORTB_BASE, 1), 0);
            mmio::write8(port::pinctrl(port::PORTC_BASE, 0), 0);
            mmio::write8(port::pinctrl(port::PORTC_BASE, 1), 0);
            asm!("out 0x09, {z}", z = in(reg) 0u8, options(nostack, preserves_flags));
            vport_dir_or::<0x08>(0x03);
        }
    });
}

/// Software 32-bit multiply runtime intrinsic (`__mulsi3`) so `rust-lld` needs no `libgcc`.
#[unsafe(no_mangle)]
pub(crate) extern "C" fn __mulsi3(mut a: u32, mut b: u32) -> u32 {
    let mut res: u32 = 0;
    while b != 0 {
        if (b & 1) != 0 {
            res = res.wrapping_add(a);
        }
        a = a.wrapping_shl(1);
        b >>= 1;
    }
    res
}

#[inline(never)]
fn fault_kill_and_wdt_reset() -> ! {
    // SAFETY: Fault trap disables interrupts permanently before killing outputs and resetting.
    unsafe { irq::disable() };
    safe_kill_outputs();
    // SAFETY: Interrupts disabled; accesses valid ATtiny1616 reset/timer/ADC control registers.
    unsafe {
        mmio::write8(adc0::INTCTRL, 0);
        mmio::write8(adc0::CTRLA, 0);
        mmio::write8(rtc::PITINTCTRL, 0);
        let mut addr = rstctrl::SWRR as *mut u8;
        let mut val = rstctrl::SWRE;
        if (mmio::read8(wdt::STATUS) & wdt::LOCK) == 0
            && poll_addr_bits(wdt::STATUS, wdt::SYNCBUSY, false, 25_000)
        {
            addr = wdt::CTRLA as *mut u8; // 8 ms hard WDT reset
            val = wdt::PERIOD_8CLK;
        }
        ccp_ioreg_write(addr, val);
    }
    loop {
        // SAFETY: Inert wait while reset completes.
        unsafe { asm!("nop", options(nostack)) };
    }
}

/// Fault trap for any unconfigured interrupt vector: kills outputs and forces an 8 ms WDT reset.
///
/// # Safety
/// Hardware interrupt vector entry only.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "avr-interrupt" fn __unexpected_isr() {
    fault_kill_and_wdt_reset();
}

#[panic_handler]
fn panic(_info: &PanicInfo<'_>) -> ! {
    fault_kill_and_wdt_reset();
}
