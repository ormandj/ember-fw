// SPDX-License-Identifier: MIT OR Apache-2.0

mod common;

use common::MockBoard;
use ember_core::config::Config;
use ember_core::ui::{EmberEngine, OTG_TIMEOUT_SECS, State};
use ember_hal::{AuxBrightness, AuxColor, AuxMode, Board, PowerControl, Rgb8, SleepMode};

#[test]
fn deferred_nvram_save_retries_and_power_cycle_reload() {
    let mut b = MockBoard::default();
    let mut e = b.new_armed_engine();

    // Adjust mode and level while On -> NVRAM MUST NOT write while active.
    b.click(&mut e, 1);
    b.click(&mut e, 3); // toggled stepped
    b.hold_ticks(&mut e, 40); // moved level & updated last_level
    assert_eq!(b.save_count, 0);

    // Turn Off with transient NVRAM write failure -> backs off and succeeds on retry.
    b.fail_next_saves = 1;
    b.click(&mut e, 1);
    assert_eq!(e.state(), State::Off);
    assert_eq!(b.save_count, 0);
    b.step_ticks(&mut e, 70);
    assert_eq!(b.save_count, 1);

    // Low battery (< 3.25 V nvram_min_mv) skips EEPROM save safely until supply recovers.
    b.click(&mut e, 6); // AuxConfig
    b.voltage_mv = Some(3200);
    b.click(&mut e, 2); // changes aux_brightness while undervoltage
    let count_before = b.save_count;
    b.step_standby(&mut e, 16);
    assert_eq!(b.save_count, count_before);

    b.voltage_mv = Some(3900);
    b.step_standby(&mut e, 16);
    assert_eq!(b.save_count, count_before + 1);
    b.click(&mut e, 1); // Exit AuxConfig back to Off

    // Unchanged Off->On->Off skips redundant EEPROM writes.
    let saved_before_noop = b.save_count;
    let saved_cfg = *e.config();
    b.click(&mut e, 1);
    b.click(&mut e, 1);
    b.step_ticks(&mut e, 8);
    assert_eq!(b.save_count, saved_before_noop);

    // Power-cycle: construct a brand-new EmberEngine on the same board NVRAM.
    let reloaded = EmberEngine::new(&mut b);
    assert_eq!(*reloaded.config(), Config { ..saved_cfg });
}

#[test]
fn opt_in_otg_timeout_button_pulse_lvp_and_main_on_exclusion() {
    let mut b = MockBoard::default();
    b.caps.has_powerbank = true;
    let mut e = b.new_armed_engine();

    // 7C from Off enables OTG with Cyan confirm, then pulses button LED slowly while keeping RGB off.
    b.click(&mut e, 7);
    assert!(b.powerbank_host_enabled());
    assert_eq!(b.aux_rgb, Rgb8::CYAN);

    // After 0.50 s Cyan confirm finishes, button LED pulses Low (~0.5 s) and Off (~3.5 s) over 4.0 s,
    // leaving front RGB aux in user's configured state (`AuxMode::Voltage` / Blue at 4.0 V).
    b.step_ticks(&mut e, 36);
    let mut saw_low = 0u32;
    let mut saw_off = 0u32;
    for _ in 0..32 {
        b.step_standby(&mut e, 1);
        match b.button_led {
            AuxBrightness::Low => saw_low += 1,
            AuxBrightness::Off => saw_off += 1,
            AuxBrightness::High => panic!("unexpected High button LED during OTG standby"),
        }
        assert_eq!(b.aux_brightness, AuxBrightness::Low);
        assert_eq!(b.aux_rgb, Rgb8::BLUE);
    }
    assert_eq!(e.desired_sleep(&b), SleepMode::Standby);
    assert_eq!(saw_low, 4);
    assert_eq!(saw_off, 28);

    // Turning main light On (`1C`) immediately disables OTG host output.
    b.click(&mut e, 1);
    assert_eq!(e.state(), State::On);
    assert!(!b.powerbank_host_enabled());
    b.click(&mut e, 1);

    // Re-enable OTG and verify 4 h timeout (`OTG_TIMEOUT_SECS = 14,400 s`).
    b.click(&mut e, 7);
    assert!(b.powerbank_host_enabled());
    // 8 Hz standby ticks -> 8 ticks/sec -> 14,400 * 8 = 115,200 ticks.
    b.step_standby(&mut e, u32::from(OTG_TIMEOUT_SECS) * 8 + 8);
    assert!(!b.powerbank_host_enabled());

    // Low voltage (< 3.50 V rearm) blocks OTG turn-on; healthy voltage allows, < 3.35 V cuts off.
    b.voltage_mv = Some(3450);
    b.step_standby(&mut e, 4);
    b.click(&mut e, 7);
    assert!(!b.powerbank_host_enabled());

    b.voltage_mv = Some(3600);
    b.step_standby(&mut e, 4);
    b.click(&mut e, 7);
    assert!(b.powerbank_host_enabled());

    b.voltage_mv = Some(3320);
    b.step_standby(&mut e, 4);
    assert!(!b.powerbank_host_enabled());

    let _ = (AuxColor::Cyan, AuxMode::Voltage, b.capabilities());
}
