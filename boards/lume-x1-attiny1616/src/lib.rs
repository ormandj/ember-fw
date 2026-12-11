// SPDX-License-Identifier: MIT OR Apache-2.0
#![no_std]
#![cfg_attr(target_arch = "avr", feature(asm_experimental_arch))]

//! Reusable, host-testable logic and datasheet MMIO map for Lume-X1 40W boost drivers (`ATtiny1616`, HWID `1001`).

pub mod math;
pub mod ramp;
pub mod regs;
pub mod supply;
