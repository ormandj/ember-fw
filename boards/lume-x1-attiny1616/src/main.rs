// SPDX-License-Identifier: MIT OR Apache-2.0
#![cfg_attr(target_arch = "avr", no_std)]
#![cfg_attr(target_arch = "avr", no_main)]
#![cfg_attr(target_arch = "avr", feature(abi_avr_interrupt, asm_experimental_arch))]

//! Ember firmware binary entry point for Lume-X1 40W boost (`ATtiny1616`, HWID `1001`).

#[cfg(target_arch = "avr")]
mod crt0;
#[cfg(target_arch = "avr")]
mod hw;
#[cfg(target_arch = "avr")]
pub use lume_x1_attiny1616::{math, ramp, regs, supply};

#[cfg(target_arch = "avr")]
#[unsafe(no_mangle)]
pub extern "C" fn main() -> ! {
    use ember_core::EmberEngine;
    use ember_hal::{Board, Sensors, SleepMode};

    use crate::hw::{LumeX1Board, WAKE_BIT_STANDBY, WAKE_BIT_SWITCH, take_wake_events};

    let mut board = LumeX1Board::init();
    if !board.hw_ok() {
        board.halt_fault_polled();
    }
    let mut engine = EmberEngine::new(&mut board);
    let mut current_sleep = engine.desired_sleep(&board);

    // SAFETY: Board fuses, vector table, WDT, PIT, and initial engine state are initialized.
    unsafe { crate::regs::irq::enable() };

    loop {
        let (wake_bits, active_ticks) = take_wake_events();

        if (wake_bits & WAKE_BIT_SWITCH) != 0 {
            if current_sleep != SleepMode::Active
                || board.battery_reading().is_none()
                || board.temp_reading().is_none()
            {
                // Discard stale pre-sleep values (Standby/PowerDown) and measure live cell voltage & die temp.
                board.refresh_sensors();
                board.feed_wdt();
            }
            // Arm Active 64 Hz PIT on wake without counting bounce edges as 64 Hz ticks.
            engine.notify_switch_wake();
        }

        let standby_tick = (wake_bits & WAKE_BIT_STANDBY) != 0;
        if active_ticks > 0 {
            engine.tick_64hz_with_elapsed(&mut board, active_ticks);
            board.ack_safety_tick();
        } else if standby_tick {
            engine.tick_standby_8hz(&mut board);
        }

        if active_ticks > 0 || standby_tick {
            board.sample_sensors_async();
            board.feed_wdt();
        }

        current_sleep = engine.desired_sleep(&board);
        board.sleep(current_sleep);
        if !board.hw_ok() {
            board.halt_fault_polled();
        }
    }
}

#[cfg(not(target_arch = "avr"))]
const fn main() {}
