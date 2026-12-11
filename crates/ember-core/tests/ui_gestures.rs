// SPDX-License-Identifier: MIT OR Apache-2.0

mod common;

use common::MockBoard;
use ember_core::ui::{EmberEngine, RAMP_CEIL, RAMP_FLOOR, State};
use ember_hal::{AuxBrightness, AuxColor, AuxMode, MAX_LEVEL, MOON_LEVEL, Rgb8, SleepMode};

#[test]
fn on_off_memorized_and_moonlight_hold_from_off() {
    let mut b = MockBoard::default();
    let mut e = b.new_armed_engine();

    assert_eq!(e.state(), State::Off);
    b.click(&mut e, 1);
    assert_eq!(e.state(), State::On);
    assert_eq!(e.target_level(), 55);
    assert_eq!(b.level, 55);

    // 1C Off turns off cleanly.
    b.click(&mut e, 1);
    assert_eq!(e.state(), State::Off);
    assert_eq!(b.level, 0);

    // Quick 1H from Off (~0.40 s) enters Moonlight and stays at MOON_LEVEL upon release.
    b.hold_ticks(&mut e, 26);
    assert_eq!(e.state(), State::On);
    assert_eq!(e.target_level(), MOON_LEVEL);
    assert_eq!(b.level, MOON_LEVEL);
    assert_eq!(e.config().last_level, 55);

    b.click(&mut e, 1);
    assert_eq!(e.state(), State::Off);

    // Long 1H from Off (> 22 ticks after hold start) ramps up past MOON_LEVEL.
    b.hold_ticks(&mut e, 80);
    assert_eq!(e.state(), State::On);
    assert!(e.target_level() > MOON_LEVEL);
}

#[test]
fn smooth_and_stepped_ramping_and_turbo_toggle() {
    let mut b = MockBoard::default();
    let mut e = b.new_armed_engine();

    b.click(&mut e, 1);
    let start = e.target_level();
    // 1H unconditionally ramps UP.
    b.hold_ticks(&mut e, 40);
    assert!(e.target_level() > start);
    let after_up = e.target_level();

    // 2H unconditionally ramps DOWN.
    b.click_and_hold(&mut e, 1, 38);
    assert!(e.target_level() < after_up);

    // 2C enters Turbo (`136`) and 2C returns to previous On level.
    let pre_turbo = e.target_level();
    b.click(&mut e, 2);
    assert_eq!(e.state(), State::Turbo);
    assert_eq!(e.target_level(), MAX_LEVEL);
    // 2H from Turbo steps down cleanly below RAMP_CEIL.
    b.click_and_hold(&mut e, 1, 30);
    assert_eq!(e.state(), State::On);
    assert!(e.target_level() <= RAMP_CEIL);

    // 2C -> Turbo -> 2C back to saved pre-turbo level.
    let pre_second_turbo = e.target_level();
    b.click(&mut e, 2);
    assert_eq!(e.state(), State::Turbo);
    b.click(&mut e, 2);
    assert_eq!(e.state(), State::On);
    assert_eq!(e.target_level(), pre_second_turbo);
    let _ = pre_turbo;

    // 3C while On toggles Smooth -> 5-step Stepped (`[13, 39, 65, 91, 117]`) with 2 crisp blinks.
    for _ in 0..3 {
        b.pressed = true;
        b.step_ticks(&mut e, 4);
        b.pressed = false;
        b.step_ticks(&mut e, 4);
    }
    let mut stepped_blink_trace = Vec::new();
    for _ in 0..48 {
        b.step_ticks(&mut e, 1);
        stepped_blink_trace.push(b.level);
    }
    assert!(e.config().stepped);
    assert!([13, 39, 65, 91, 117].contains(&e.target_level()));
    assert_eq!(
        stepped_blink_trace
            .windows(2)
            .filter(|w| (w[0] == 0) != (w[1] == 0))
            .count(),
        4
    );
    assert_eq!(b.level, e.target_level());
    let stepped_before = e.target_level();
    b.hold_ticks(&mut e, 56);
    assert!(e.target_level() >= stepped_before);

    // 3C back to Smooth confirms with 1 crisp blink and restores output.
    for _ in 0..3 {
        b.pressed = true;
        b.step_ticks(&mut e, 4);
        b.pressed = false;
        b.step_ticks(&mut e, 4);
    }
    let mut smooth_blink_trace = Vec::new();
    for _ in 0..36 {
        b.step_ticks(&mut e, 1);
        smooth_blink_trace.push(b.level);
    }
    assert!(!e.config().stepped);
    assert_eq!(
        smooth_blink_trace
            .windows(2)
            .filter(|w| (w[0] == 0) != (w[1] == 0))
            .count(),
        2
    );
    assert_eq!(b.level, e.target_level());
}

#[test]
fn lockout_unlock_aux_feedback_and_momentary_moonlight() {
    let mut b = MockBoard::default();
    let mut e = b.new_armed_engine();

    // Ramp while On, then 4C locks out (memorizing the ramped level) with 0.50 s Red aux confirm.
    b.click(&mut e, 1);
    b.hold_ticks(&mut e, 24);
    let ramped_before_lock = e.target_level();
    assert!(ramped_before_lock > 55);
    b.click(&mut e, 4);
    assert_eq!(e.state(), State::Lockout);
    assert_eq!(b.level, 0);
    assert_eq!(e.config().last_level, ramped_before_lock);
    assert_eq!(b.aux_rgb, Rgb8::RED);
    assert_eq!(b.aux_brightness, AuxBrightness::High);

    b.step_ticks(&mut e, 40);

    // Lockout strictly blocks config edits and non-lockout modes (2C/3C/5C/6C).
    b.click(&mut e, 2);
    b.click(&mut e, 3);
    b.click(&mut e, 5);
    b.click(&mut e, 6);
    assert_eq!(e.state(), State::Lockout);
    assert_eq!(e.config().aux_brightness, AuxBrightness::Low);
    assert_eq!(e.config().aux_mode, AuxMode::Voltage);

    // 1H in Lockout gives momentary moonlight while held, then returns to Lockout.
    b.pressed = true;
    b.step_ticks(&mut e, 24);
    assert_eq!(e.state(), State::MomentaryMoon);
    assert_eq!(b.level, MOON_LEVEL);
    b.pressed = false;
    b.step_ticks(&mut e, 8);
    assert_eq!(e.state(), State::Lockout);
    assert_eq!(b.level, 0);

    // 4C unlocks with Green aux feedback (not main LED), and 1C recalls memorized level.
    b.click(&mut e, 4);
    assert_eq!(e.state(), State::Off);
    assert_eq!(b.level, 0);
    b.click(&mut e, 1);
    assert_eq!(e.state(), State::On);
    assert_eq!(e.target_level(), ramped_before_lock);

    // Turbo -> 4C preserves pre_turbo_level (not MAX_LEVEL).
    b.click(&mut e, 2);
    assert_eq!(e.state(), State::Turbo);
    b.click(&mut e, 4);
    assert_eq!(e.state(), State::Lockout);
    assert_eq!(e.config().last_level, ramped_before_lock);
    b.click(&mut e, 4);
    assert_eq!(e.state(), State::Off);

    // Off -> 6C enters AuxConfig (Cyan confirm) where 2C/3C customize aux and 1C exits.
    b.click(&mut e, 6);
    assert_eq!(e.state(), State::AuxConfig);
    assert_eq!(b.aux_rgb, Rgb8::CYAN);

    // 2C in AuxConfig cycles AuxBrightness (`Low -> High -> Off -> Low`).
    b.click(&mut e, 2);
    assert_eq!(e.config().aux_brightness, AuxBrightness::High);
    b.click(&mut e, 2);
    assert_eq!(e.config().aux_brightness, AuxBrightness::Off);
    b.click(&mut e, 2);
    assert_eq!(e.config().aux_brightness, AuxBrightness::Low);

    // 3C in AuxConfig cycles AuxMode (`Voltage -> Solid(Red)`) with preview.
    b.click(&mut e, 3);
    assert_eq!(e.config().aux_mode, AuxMode::Solid(AuxColor::Red));
    b.step_ticks(&mut e, 100);

    // 1C exits AuxConfig back to Off; 4C from AuxConfig enters Lockout.
    b.click(&mut e, 1);
    assert_eq!(e.state(), State::Off);
    b.click(&mut e, 6);
    assert_eq!(e.state(), State::AuxConfig);
    b.click(&mut e, 4);
    assert_eq!(e.state(), State::Lockout);
    b.click(&mut e, 4);
    assert_eq!(e.state(), State::Off);
    assert_eq!(b.level, 0);
}

#[test]
fn held_switch_at_boot_ignored_until_released() {
    let mut b = MockBoard {
        pressed: true,
        ..MockBoard::default()
    };
    let mut e = EmberEngine::new(&mut b);
    b.step_ticks(&mut e, 60);
    assert_eq!(e.state(), State::Off);
    assert_eq!(b.level, 0);

    // Once released, normal clicks work again.
    b.pressed = false;
    b.step_ticks(&mut e, 4);
    b.click(&mut e, 1);
    assert_eq!(e.state(), State::On);
}

#[test]
fn board_ramp_skip_and_same_tick_clamp_recorded_on_requested_levels() {
    let mut b = MockBoard {
        skip_v250_ramp: true,
        ..MockBoard::default()
    };
    b.seed_nvram(ember_core::config::Config {
        last_level: 7,
        ..ember_core::config::Config::default()
    });
    let mut e = b.new_armed_engine();

    b.click(&mut e, 1);
    assert_eq!(e.target_level(), 7);
    b.requested_levels.clear();

    // Hold long enough for one ramp step upward from 7 -> should skip V250 (8..=14) cleanly to 15!
    b.hold_ticks(&mut e, 24);
    assert!(
        b.requested_levels.contains(&15),
        "expected board next_ramp_level skip to jump 7 -> 15, got {:?}",
        b.requested_levels
    );
    assert!(
        !(8..=14).any(|bad| b.requested_levels.contains(&bad)),
        "disallowed V250 intermediate levels requested: {:?}",
        b.requested_levels
    );

    // Simulate runtime hardware clamp below requested target during steady On.
    b.max_clamp_level = Some(12);
    b.step_ticks(&mut e, 10);
    assert_eq!(b.level, 12);
    assert_eq!(e.actual_level(), 12);
    assert_eq!(e.target_level(), 12);
}

#[test]
fn board_without_rgb_or_button_led_drives_zero_aux_outputs() {
    let mut b = MockBoard::default();
    b.caps.has_rgb_aux = false;
    b.caps.has_button_led = false;
    let mut e = b.new_armed_engine();

    assert_eq!(b.aux_brightness, AuxBrightness::Off);
    assert_eq!(b.aux_rgb, Rgb8::OFF);
    assert_eq!(b.button_led, AuxBrightness::Off);

    // 6C from Off is ignored when a board has neither RGB aux nor button LED.
    b.click(&mut e, 6);
    assert_eq!(e.state(), State::Off);
    assert_eq!(e.desired_sleep(&b), SleepMode::PowerDown);

    b.click(&mut e, 4); // Lockout
    b.step_ticks(&mut e, 40);
    assert_eq!(b.aux_brightness, AuxBrightness::Off);
    assert_eq!(b.aux_rgb, Rgb8::OFF);
    assert_eq!(b.button_led, AuxBrightness::Off);
    assert_eq!(e.desired_sleep(&b), SleepMode::PowerDown);
    let _ = RAMP_FLOOR;
}
