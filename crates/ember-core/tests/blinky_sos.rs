// SPDX-License-Identifier: MIT OR Apache-2.0

mod common;

use common::MockBoard;
use ember_core::blinky::{
    BLINK_DIGIT_GAP, BLINK_PULSE_OFF, BLINK_PULSE_ON, BLINK_SWITCH_LEAD_IN, BLINK_ZERO_ON,
};
use ember_core::ui::State;
use ember_hal::{AuxBrightness, Rgb8};

#[test]
fn diagnostics_sequence_cw_zero_subzero_and_version_hwid() {
    let mut b = MockBoard {
        voltage_mv: Some(4020), // 4.0 V -> 4 dits, 2 s gap, 0 dah (48 ticks)
        temp_c: Some(-7),
        ..MockBoard::default()
    };
    let mut e = b.new_armed_engine();

    // 3C enters BatteryCheck with 2.00 s (128 ticks) dark lead-in.
    b.click(&mut e, 3);
    assert_eq!(e.state(), State::BatteryCheck);
    assert_eq!(b.level, 0);

    // Advance dark lead-in (`BLINK_SWITCH_LEAD_IN = 128` minus small post-click ticks already elapsed?
    // Note click released 28 ticks, click resolved at tick ~21, so ~8 ticks already ticked in BatteryCheck!).
    let mut digit1_pulses = 0u32;
    let mut prev_on = false;
    for _ in 0..(u32::from(BLINK_SWITCH_LEAD_IN)
        + 4 * (u32::from(BLINK_PULSE_ON) + u32::from(BLINK_PULSE_OFF))
        + 10)
    {
        b.step_ticks(&mut e, 1);
        let on = b.level == b.caps.blinky_level;
        if on && !prev_on {
            digit1_pulses += 1;
        }
        prev_on = on;
    }
    assert_eq!(digit1_pulses, 4);

    // Measure continuous ON duration of second digit (`0` = 48-tick CW dah).
    let mut dah_ticks = 0u32;
    for _ in 0..(u32::from(BLINK_DIGIT_GAP) + u32::from(BLINK_ZERO_ON) + 64) {
        b.step_ticks(&mut e, 1);
        if b.level > 0 {
            dah_ticks += 1;
        } else if dah_ticks > 0 {
            break;
        }
    }
    assert_eq!(dah_ticks, u32::from(BLINK_ZERO_ON));

    // 2C -> TempCheck: sub-zero uses BLUE aux indicator.
    b.click(&mut e, 2);
    assert_eq!(e.state(), State::TempCheck);
    assert_eq!(b.aux_rgb, Rgb8::BLUE);

    // 2C -> VersionCheck (Cyan aux).
    b.click(&mut e, 2);
    assert_eq!(e.state(), State::VersionCheck);
    assert_eq!(b.aux_rgb, Rgb8::CYAN);

    // 2C -> HwidCheck (`1001`, Magenta aux).
    b.click(&mut e, 2);
    assert_eq!(e.state(), State::HwidCheck);
    assert_eq!(b.aux_rgb, Rgb8::MAGENTA);

    // Missing temperature sensor cleanly exits TempCheck back to Off instead of hanging.
    b.click(&mut e, 2); // wraps back to BatteryCheck while temp is still valid
    assert_eq!(e.state(), State::BatteryCheck);
    b.temp_c = None;
    b.click(&mut e, 2); // TempCheck -> missing sensor exits cleanly
    assert_eq!(e.state(), State::Off);

    // OVP blocks Blinky aux-voltage fallback cleanly.
    b.temp_c = Some(25);
    b.voltage_mv = Some(4600);
    b.step_standby(&mut e, 4);
    b.aux_brightness = AuxBrightness::Off;
    b.click(&mut e, 3);
    assert_eq!(e.state(), State::Off);
    assert_eq!(b.level, 0);
}

#[test]
fn sos_endurance_high_vis_toggle_and_thermal_gating() {
    let mut b = MockBoard::default();
    let mut e = b.new_armed_engine();

    // 5C from Off enters Endurance SOS (level 64) with Low Red aux.
    b.click(&mut e, 5);
    assert_eq!(e.state(), State::Sos);
    assert_eq!(b.aux_rgb, Rgb8::RED);
    assert_eq!(b.aux_brightness, AuxBrightness::Low);
    assert_eq!(b.level, 64);

    // 2C toggles Endurance -> High-Vis (level 97).
    b.click(&mut e, 2);
    assert_eq!(e.state(), State::SosHigh);
    b.applied_levels.clear();
    b.step_ticks(&mut e, 64);
    assert!(b.applied_levels.contains(&97));

    // 2C toggles back to Endurance (64).
    b.click(&mut e, 2);
    assert_eq!(e.state(), State::Sos);

    // 1C exits SOS cleanly to Off.
    b.click(&mut e, 1);
    assert_eq!(e.state(), State::Off);
    assert_eq!(b.level, 0);

    // Ramping from Moonlight (1H from Off), entering SOS (5C), and exiting (1C) memorizes
    // the ramped level (not stale last_level), while Turbo -> 5C preserves pre_turbo_level.
    b.hold_ticks(&mut e, 48);
    let ramped_level = e.target_level();
    assert!(ramped_level > 1);
    b.click(&mut e, 5);
    assert_eq!(e.state(), State::Sos);
    b.click(&mut e, 1);
    assert_eq!(e.state(), State::Off);
    b.click(&mut e, 1);
    assert_eq!(e.target_level(), ramped_level);
    b.click(&mut e, 2); // Turbo
    b.click(&mut e, 5); // SOS from Turbo preserves pre_turbo_level
    b.click(&mut e, 1);
    b.click(&mut e, 1);
    assert_eq!(e.target_level(), ramped_level);
    b.click(&mut e, 1);

    // Hot start (>= soft ceiling) derates initial SOS and refuses 2C raise to High-Vis.
    b.temp_c = Some(52);
    b.step_standby(&mut e, 2);
    b.click(&mut e, 5);
    assert_eq!(e.state(), State::Sos);
    b.click(&mut e, 2);
    assert_eq!(e.state(), State::Sos); // refused raise while >= therm_ceil_c
    b.click(&mut e, 1);

    // Safe-bringup disables main-emitter SOS (`aux_only_feedback = true`).
    let mut sb = MockBoard::safe_bringup();
    let mut se = sb.new_armed_engine();
    sb.click(&mut se, 5);
    assert_eq!(se.state(), State::Off);
    assert_eq!(sb.level, 0);
}
