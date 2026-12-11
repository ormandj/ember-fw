// SPDX-License-Identifier: MIT OR Apache-2.0

mod common;

use common::MockBoard;
use ember_core::config::Config;
use ember_core::safety::{BATT_STALE_TICKS, TEMP_STALE_SHUTOFF_TICKS};
use ember_core::ui::State;
use ember_hal::{MOON_LEVEL, PowerControl, SleepMode};

#[test]
fn lvp_soft_stepdown_cutoff_immediate_and_4_sample_rearm() {
    let mut b = MockBoard::default();
    b.seed_nvram(Config {
        last_level: 80,
        ..Config::default()
    });
    let mut e = b.new_armed_engine();

    b.click(&mut e, 1);
    assert_eq!(e.target_level(), 80);

    // Sag below 3.15 V steps down gradually (-12 levels) after 8 distinct samples.
    b.voltage_mv = Some(3120);
    b.step_ticks(&mut e, 24);
    assert_eq!(e.target_level(), 68);
    assert!(!e.is_lvp_latched());

    // Heavy sag (< 3.05 V) rescues immediately (-24 levels on 2nd fresh sample) then cuts off on 4th.
    b.voltage_mv = Some(3020);
    b.step_ticks(&mut e, 4);
    assert_eq!(e.target_level(), 44);
    b.step_ticks(&mut e, 8);
    assert_eq!(e.state(), State::Off);
    assert_eq!(b.level, 0);
    assert!(e.is_lvp_latched());
    assert_eq!(e.desired_sleep(&b), SleepMode::PowerDown);

    // 1C is blocked while latched or below 3.30 V rearm threshold.
    b.voltage_mv = Some(3200);
    b.step_standby(&mut e, 6);
    assert!(e.is_lvp_latched());
    b.click(&mut e, 1);
    assert_eq!(e.state(), State::Off);

    // 4 consecutive fresh samples >= 3.30 V clear LVP cutoff latch.
    b.voltage_mv = Some(3350);
    b.step_standby(&mut e, 4);
    assert!(!e.is_lvp_latched());

    // Even when LVP latch clears at 3.35 V (< 3.45 V ceil rearm), LVP ceiling keeps output capped.
    b.click(&mut e, 1);
    assert_eq!(e.state(), State::On);
    assert!(e.target_level() < 80);

    // Immediate cutoff (< 2.95 V, 2 samples) trips urgently.
    b.voltage_mv = Some(2900);
    b.step_ticks(&mut e, 6);
    assert_eq!(e.state(), State::Off);
    assert!(e.is_lvp_latched());
    let _ = MOON_LEVEL;
}

#[test]
fn ovp_cutoff_and_hysteresis_rearm() {
    let mut b = MockBoard::default();
    let mut e = b.new_armed_engine();

    b.click(&mut e, 1);
    assert_eq!(e.state(), State::On);

    // > 4.50 V (2 fresh samples) cuts output immediately.
    b.voltage_mv = Some(4600);
    b.step_ticks(&mut e, 6);
    assert_eq!(e.state(), State::Off);
    assert_eq!(b.level, 0);
    assert!(e.is_lvp_latched());

    // Still blocked while voltage stays > 4.45 V ovp_rearm_mv.
    b.voltage_mv = Some(4480);
    b.step_standby(&mut e, 8);
    assert!(e.is_lvp_latched());

    // Rearms after 4 samples at <= 4.45 V.
    b.voltage_mv = Some(4200);
    b.step_standby(&mut e, 4);
    assert!(!e.is_lvp_latched());
}

#[test]
fn thermal_soft_bands_dd_fet_preemption_hw_trip_and_latch_clear() {
    let mut b = MockBoard::default();
    // Simulate a driver with discrete DD FET at level 136 (`regulated_ceil = 135`).
    b.caps.regulated_ceil = 135;
    let mut e = b.new_armed_engine();

    b.click(&mut e, 2);
    assert_eq!(e.state(), State::Turbo);
    assert_eq!(e.target_level(), 136);

    // Exceed soft ceiling (50 C): exits DD FET immediately to 135 without 3 s lockout,
    // then next severe sample (58 C, excess >= 8) preempts immediately by 12 levels -> 123!
    b.temp_c = Some(52);
    b.step_ticks(&mut e, 2);
    assert!(e.target_level() <= 135);
    b.temp_c = Some(58);
    b.step_ticks(&mut e, 4);
    assert!(e.target_level() <= 123);

    // Hardware ISR overtemperature trip (`take_hw_overtemp_trip`) immediately cuts output & latches.
    b.hw_overtemp_trip = true;
    b.temp_c = Some(66);
    b.step_ticks(&mut e, 2);
    assert_eq!(e.state(), State::Off);
    assert_eq!(b.level, 0);
    assert!(e.is_hard_overtemp());

    // 4 cool readings <= 45 C (`therm_ceil_c - 5`) clear both core trip and board thermal latch.
    b.temp_c = Some(44);
    b.step_standby(&mut e, 3);
    assert!(e.is_hard_overtemp());
    assert!(!b.thermal_latch_cleared);
    b.step_standby(&mut e, 1);
    assert!(!e.is_hard_overtemp());
    assert!(b.thermal_latch_cleared);

    // Fault reset guard also requires 4 cool samples before allowing On.
    let mut fb = MockBoard {
        reset_was_fault: true,
        temp_c: Some(40),
        ..MockBoard::default()
    };
    let mut fe = fb.new_armed_engine();
    assert!(fe.is_hard_overtemp());
    fb.step_standby(&mut fe, 4);
    assert!(!fe.is_hard_overtemp());
    assert!(!fe.is_lvp_latched());
}

#[test]
fn stale_sensors_and_coalesced_tick_accounting() {
    let mut b = MockBoard::default();
    let mut e = b.new_armed_engine();
    b.click(&mut e, 1);

    // Frozen battery sensor trips LVP after BATT_STALE_TICKS.
    b.freeze_batt_seq = true;
    b.step_ticks_frozen(&mut e, u32::from(BATT_STALE_TICKS) + 2);
    assert_eq!(e.state(), State::Off);
    assert!(e.is_lvp_latched());

    // Recover battery, test missing temp sensor -> immediate derate from Turbo & 3 s hard trip.
    b.freeze_batt_seq = false;
    b.step_standby(&mut e, 6);
    b.click(&mut e, 2);
    assert_eq!(e.target_level(), 136);
    b.temp_c = None;
    b.step_ticks(&mut e, 4);
    assert_eq!(e.target_level(), 61); // immediate derate to min_therm_level
    b.step_ticks(&mut e, u32::from(TEMP_STALE_SHUTOFF_TICKS));
    assert_eq!(e.state(), State::Off);
    assert!(e.is_hard_overtemp());

    // Verify `tick_64hz_with_elapsed` advances wall-clock OTG/idle timers without synthetic presses.
    let mut b2 = MockBoard::default();
    b2.caps.has_powerbank = true;
    let mut e2 = b2.new_armed_engine();
    b2.click(&mut e2, 7);
    assert!(b2.powerbank_host_enabled());
    // Hold switch open while advancing 200 ticks via coalesced accounting; no false 1C click occurs.
    e2.tick_64hz_with_elapsed(&mut b2, 200);
    assert_eq!(e2.state(), State::Off);
}

#[test]
fn safe_bringup_profile_enforces_ceilings_and_disables_turbo() {
    let mut b = MockBoard::safe_bringup();
    let mut e = b.new_armed_engine();

    assert_eq!(e.config().last_level, 4);
    // 2C from Off in safe_bringup must NOT enter Turbo.
    b.click(&mut e, 2);
    assert_eq!(e.state(), State::Off);
    assert_eq!(b.level, 0);

    // 1C turns on at safe default 4; ramp cannot exceed safe ceiling 31.
    b.click(&mut e, 1);
    assert_eq!(e.target_level(), 4);
    b.hold_ticks(&mut e, 120);
    assert!(e.target_level() <= 31);
    b.click(&mut e, 1);
    b.step_ticks(&mut e, 4);
    assert_eq!(b.save_count, 0); // allow_nvram_save = false
}

#[test]
fn dd_fet_voltage_sag_guard_startup_cap_lockout_and_standby_rearm() {
    let mut b = MockBoard::default();
    b.caps.regulated_ceil = 135;
    b.voltage_mv = Some(3400);
    let mut e = b.new_armed_engine();

    // Below 3.45 V rearm threshold, 2C Turbo caps cleanly to regulated_ceil (135) without
    // ever requesting DD FET level 136.
    b.click(&mut e, 2);
    assert_eq!(e.state(), State::On);
    assert_eq!(e.target_level(), 135);
    assert!(!b.requested_levels.contains(&136));

    // Return to Off and recover voltage >= 3.45 V: 2C enters DD FET Turbo (136).
    b.click(&mut e, 1);
    b.voltage_mv = Some(3800);
    b.step_standby(&mut e, 2);
    b.click(&mut e, 2);
    assert_eq!(e.state(), State::Turbo);
    assert_eq!(e.target_level(), 136);

    // Single sag glitch (< 3.30 V) followed by >= 3.30 V does not drop DD FET.
    b.voltage_mv = Some(3250);
    b.step_ticks(&mut e, 2);
    assert_eq!(e.state(), State::Turbo);
    b.voltage_mv = Some(3600);
    b.step_ticks(&mut e, 4);
    assert_eq!(e.state(), State::Turbo);
    assert_eq!(e.target_level(), 136);

    // Two consecutive fresh samples < 3.30 V drop immediately to regulated_ceil (135).
    b.voltage_mv = Some(3250);
    b.step_ticks(&mut e, 4);
    assert_eq!(e.state(), State::On);
    assert_eq!(e.target_level(), 135);

    // Even if voltage rebounds while On, pressing 2C stays capped at 135 (no DD FET bounce).
    b.voltage_mv = Some(3700);
    b.step_ticks(&mut e, 2);
    b.click(&mut e, 2);
    assert_eq!(e.state(), State::On);
    assert_eq!(e.target_level(), 135);

    // Holding 3.25 V at regulated_ceil (135) stays steadily at 135 (above 3.15 V LVP stepdown).
    b.voltage_mv = Some(3250);
    b.step_ticks(&mut e, 24);
    assert_eq!(e.target_level(), 135);

    // Turning Off at 3.40 V keeps lvp_ceiling locked at 135 (< 3.45 V ceil_rearm_mv).
    b.voltage_mv = Some(3400);
    b.step_ticks(&mut e, 2);
    b.click(&mut e, 1);
    b.step_standby(&mut e, 4);
    b.click(&mut e, 2);
    assert_eq!(e.state(), State::On);
    assert_eq!(e.target_level(), 135);

    // Standby recovery >= 3.45 V restores full ceiling (136), re-enabling DD FET Turbo.
    b.click(&mut e, 1);
    b.voltage_mv = Some(3600);
    b.step_standby(&mut e, 2);
    b.click(&mut e, 2);
    assert_eq!(e.state(), State::Turbo);
    assert_eq!(e.target_level(), 136);

    // Weak cell sagging directly to 3.10 V drops DD FET first, then regulated LVP stepdown
    // reduces output below 135 within 16 ticks (no 3 s cooldown lockout from the FET drop).
    b.voltage_mv = Some(3100);
    b.step_ticks(&mut e, 4);
    assert_eq!(e.state(), State::On);
    assert_eq!(e.target_level(), 135);
    b.step_ticks(&mut e, 16);
    assert!(e.target_level() < 135);
}
