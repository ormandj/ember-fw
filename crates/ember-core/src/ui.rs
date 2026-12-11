// SPDX-License-Identifier: MIT OR Apache-2.0

//! Ember UI state machine — designed so every everyday feature fits within 1–4 clicks.

use ember_hal::{
    AuxBrightness, AuxColor, AuxMode, Board, GradualStep, MOON_LEVEL, NvramLoad, Rgb8, SleepMode,
};

use crate::aux::{color_to_rgb, resolve_aux_rgb};
use crate::blinky::BlinkSeq;
use crate::button::{ButtonDecoder, ButtonEvent};
use crate::config::{CONFIG_BYTES, Config, MAX_RAMP_LEVEL};
use crate::persist::PersistManager;
use crate::safety::{LvpAction, LvpController, ThermalAction, ThermalController};

/// Lowest smooth/stepped ramp level.
pub const RAMP_FLOOR: u8 = MOON_LEVEL;
/// Highest smooth/stepped ramp level (ceiling below full turbo).
pub const RAMP_CEIL: u8 = MAX_RAMP_LEVEL;
/// Hard maximum USB-C OTG powerbank session duration (4 hours).
pub const OTG_TIMEOUT_SECS: u16 = 14_400;

const STEPPED_HOLD_DIV: u8 = 32; // 0.50 s per step at 64 Hz (power of 2)
const MOON_HOLD_WAIT: u8 = 22; // ~0.34 s before 1H from Off starts ramping
const PREVIEW_TICKS_AUX: u8 = 95; // ~1.48 s aux color/mode preview (bit 4=1 starts blink High)
const AUX_CONFIRM_TICKS: u8 = 32; // 0.50 s standard aux confirmation
const AUX_ALERT_TICKS: u8 = 64; // 1.00 s fault-reset / aux voltage fallback

const fn parse_ver_u8(s: &str) -> u8 {
    let b = s.as_bytes();
    let mut v = 0u8;
    let mut i = 0usize;
    while i < b.len() {
        v = v
            .saturating_mul(10)
            .saturating_add(b[i].saturating_sub(b'0'));
        i += 1;
    }
    v
}

const VERSION_DIGITS: [u8; 3] = [
    parse_ver_u8(env!("CARGO_PKG_VERSION_MAJOR")),
    parse_ver_u8(env!("CARGO_PKG_VERSION_MINOR")),
    parse_ver_u8(env!("CARGO_PKG_VERSION_PATCH")),
];

const _: () = assert!(
    VERSION_DIGITS[0] <= 9 && VERSION_DIGITS[1] <= 9 && VERSION_DIGITS[2] <= 9,
    "Blinky VersionCheck requires single-digit (0..=9) major/minor/patch components"
);

const VERSION_PACKED: u16 = (VERSION_DIGITS[0] as u16)
    | ((VERSION_DIGITS[1] as u16) << 4)
    | ((VERSION_DIGITS[2] as u16) << 8);

/// Top-level firmware operating state.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
#[repr(u8)]
pub enum State {
    Off = 0,
    Lockout = 1,
    AuxConfig = 2,
    On = 3,
    Turbo = 4,
    MomentaryMoon = 5,
    BatteryCheck = 6,
    TempCheck = 7,
    VersionCheck = 8,
    HwidCheck = 9,
    Sos = 10,
    SosHigh = 11,
}

impl State {
    #[inline]
    #[must_use]
    pub const fn is_idle(self) -> bool {
        (self as u8) <= (Self::AuxConfig as u8)
    }

    #[inline]
    #[must_use]
    pub const fn is_blinky(self) -> bool {
        (self as u8) >= (Self::BatteryCheck as u8)
    }

    #[inline]
    #[must_use]
    pub const fn is_sos(self) -> bool {
        (self as u8) >= (Self::Sos as u8)
    }
}

/// Core Ember UI & safety controller.
pub struct EmberEngine {
    state: State,
    config: Config,
    persist: PersistManager,
    wake_active_ticks: u8,
    boot_fault_blink: bool,
    button: ButtonDecoder,
    thermal: ThermalController,
    lvp: LvpController,
    target_level: u8,
    actual_level: u8,
    pre_turbo_level: u8,
    ramp_dir: i8,
    hold_ramp_ticks: u8,
    hold_started_from_off: bool,
    rainbow_phase: u8,
    standby_div: u8,
    otg_timeout_secs: u16,
    otg_sub_ticks: u8,
    aux_preview_ticks: u8,
    confirm_blink_ticks: u8,
    feedback_ticks: u8,
    feedback_color: Rgb8,
    blinky: BlinkSeq,
}

impl EmberEngine {
    /// Creates an engine instance, loading persisted config from `board` if valid.
    #[inline(never)]
    #[must_use]
    pub fn new(board: &mut impl Board) -> Self {
        let caps = board.capabilities();
        let default_cfg = Config::default_for_caps(caps);
        let mut cfg = if caps.is_safe_bringup {
            default_cfg
        } else {
            let mut buf = [0u8; CONFIG_BYTES];
            match board.load(&mut buf) {
                NvramLoad::Found => Config::from_bytes(&buf).unwrap_or(default_cfg),
                NvramLoad::Empty | NvramLoad::Error => default_cfg,
            }
        };
        let clamped_last = cfg
            .last_level
            .clamp(RAMP_FLOOR, RAMP_CEIL.min(caps.max_level).max(RAMP_FLOOR));
        cfg.last_level = clamped_last;

        let mut engine = Self {
            state: State::Off,
            config: cfg,
            persist: PersistManager::new(cfg),
            wake_active_ticks: 0,
            boot_fault_blink: false,
            button: ButtonDecoder::new_with_initial(board.switch_pressed()),
            thermal: ThermalController::new(),
            lvp: LvpController::new(),
            target_level: 0,
            actual_level: 0,
            pre_turbo_level: clamped_last,
            ramp_dir: 1,
            hold_ramp_ticks: 0,
            hold_started_from_off: false,
            rainbow_phase: 0,
            standby_div: 0,
            otg_timeout_secs: 0,
            otg_sub_ticks: 0,
            aux_preview_ticks: 0,
            confirm_blink_ticks: 0,
            feedback_ticks: 0,
            feedback_color: Rgb8::OFF,
            blinky: BlinkSeq::EMPTY,
        };
        engine.refresh_idle_safety(board, 1);
        if board.reset_was_fault() {
            engine.thermal.require_post_reset_cool();
            engine.lvp.latch_fault();
            if caps.has_rgb_aux {
                engine.boot_fault_blink = true;
                engine.trigger_aux_feedback(color_to_rgb(AuxColor::Red), AUX_ALERT_TICKS);
            }
        } else if caps.is_safe_bringup && caps.has_rgb_aux {
            engine.trigger_aux_feedback(color_to_rgb(AuxColor::Magenta), AUX_CONFIRM_TICKS);
        }
        engine.sync_aux(board);
        engine
    }

    #[must_use]
    pub const fn state(&self) -> State {
        self.state
    }

    #[must_use]
    pub const fn config(&self) -> &Config {
        &self.config
    }

    #[must_use]
    pub const fn target_level(&self) -> u8 {
        self.target_level
    }

    #[must_use]
    pub const fn actual_level(&self) -> u8 {
        self.actual_level
    }

    #[must_use]
    pub const fn is_lvp_latched(&self) -> bool {
        self.lvp.is_cutoff_latched()
    }

    #[must_use]
    pub const fn is_hard_overtemp(&self) -> bool {
        self.thermal.is_hard_tripped()
    }

    /// Alerts the engine that a GPIO switch edge woke the MCU so PIT stays Active without
    /// counting raw bounce edges as 64 Hz ticks.
    pub const fn notify_switch_wake(&mut self) {
        self.wake_active_ticks = 4;
    }

    /// Desired sleep depth after processing ticks.
    #[must_use]
    pub fn desired_sleep(&self, board: &impl Board) -> SleepMode {
        if self.wake_active_ticks > 0
            || self.state.is_blinky()
            || self.target_level > 0
            || self.actual_level > 0
            || self.button.is_busy()
            || self.aux_preview_ticks > 0
            || self.feedback_ticks > 0
        {
            return SleepMode::Active;
        }
        let caps = board.capabilities();
        let otg = board.powerbank_host_enabled();
        if !otg
            && (self.lvp.is_cutoff_latched()
                || (self.thermal.is_hard_tripped() && self.thermal.is_sensor_fault()))
        {
            return SleepMode::PowerDown;
        }
        if otg
            || self.thermal.is_hard_tripped()
            || self.persist.has_pending_retry()
            || ((caps.has_rgb_aux || caps.has_button_led)
                && self.config.aux_brightness != AuxBrightness::Off
                && !self.lvp.is_stale())
        {
            return SleepMode::Standby;
        }
        SleepMode::PowerDown
    }

    /// Runs one 64 Hz active tick while crediting any `elapsed_ticks > 1` coalesced blocking-wait
    /// duration to idle/persistence/OTG timers without replaying synthetic button samples.
    #[inline]
    pub fn tick_64hz_with_elapsed(&mut self, board: &mut impl Board, elapsed_ticks: u8) {
        if elapsed_ticks > 1 {
            let extra = elapsed_ticks - 1;
            self.persist.tick_backoff(extra);
            self.refresh_idle_safety(board, extra);
        }
        self.tick_64hz(board);
    }

    /// Runs one 64 Hz active tick.
    #[inline(never)]
    pub fn tick_64hz(&mut self, board: &mut impl Board) {
        let ev = self.button.tick(board.switch_pressed());

        self.wake_active_ticks = self.wake_active_ticks.saturating_sub(1);
        self.persist.tick_backoff(1);
        self.aux_preview_ticks = self.aux_preview_ticks.saturating_sub(1);
        if self.feedback_ticks > 0 {
            self.feedback_ticks -= 1;
            if self.feedback_ticks == 0 {
                self.boot_fault_blink = false;
            }
        }

        self.standby_div = self.standby_div.wrapping_add(1);
        if self.standby_div.trailing_zeros() >= 3 {
            self.rainbow_phase = self.rainbow_phase.wrapping_add(2);
        }

        self.refresh_idle_safety(board, 1);
        self.update_safety(board);
        self.handle_event(ev, board);
        if !board.capabilities().aux_only_feedback {
            self.update_active_submodes(board);
        }
        self.sync_output(board);
        self.flush_pending_save(board);
        self.sync_aux(board);
    }

    /// Runs one 8 Hz standby tick (for OTG monitoring, LVP/thermal checks, rainbow, and voltage aux).
    pub fn tick_standby_8hz(&mut self, board: &mut impl Board) {
        self.persist.tick_backoff(8);
        self.refresh_idle_safety(board, 8);
        self.flush_pending_save(board);
        if !board.switch_pressed() {
            self.rainbow_phase = self.rainbow_phase.wrapping_add(2);
        }
        self.sync_aux(board);
    }

    #[inline(never)]
    fn refresh_idle_safety(&mut self, board: &mut impl Board, weight: u8) {
        let caps = board.capabilities();
        let batt = board.battery_reading();
        let temp = board.temp_reading();

        if board.take_hw_overtemp_trip() {
            self.thermal.latch_hard_trip(caps.min_therm_level);
            self.cut_output_on_fault(board);
        }

        if self.state.is_idle() {
            self.lvp.update_standby(batt, caps.battery, weight);
            if self.boot_fault_blink
                && matches!(batt, Some(r) if r.value > caps.battery.overvoltage_mv)
            {
                self.feedback_ticks = 0;
                self.boot_fault_blink = false;
            }
            let was_tripped = self.thermal.is_hard_tripped();
            self.thermal.update_standby(temp, &caps, weight);
            if was_tripped && !self.thermal.is_hard_tripped() {
                board.clear_thermal_latch();
            }
            if !self.boot_fault_blink && self.has_latched_fault() {
                self.feedback_ticks = 0;
            }
            if board.is_output_active() {
                // Universal idle invariant: never leave hardware output stranded outside active states.
                self.kill_main_output(board);
            }
        }

        if board.powerbank_host_enabled() {
            let mut timed_out = false;
            if self.otg_timeout_secs > 0 {
                self.otg_sub_ticks = self.otg_sub_ticks.saturating_add(weight);
                while self.otg_sub_ticks >= 64 {
                    self.otg_sub_ticks -= 64;
                    self.otg_timeout_secs = self.otg_timeout_secs.saturating_sub(1);
                    if self.otg_timeout_secs == 0 {
                        timed_out = true;
                    }
                }
            }
            if !caps.has_powerbank
                || timed_out
                || self.lvp.otg_should_cutoff(batt, caps.battery)
                || self.thermal.otg_should_cutoff(temp, &caps)
            {
                self.disable_otg(board);
                if self.feedback_color == color_to_rgb(AuxColor::Cyan) {
                    self.feedback_ticks = 0;
                }
            }
        } else {
            self.otg_timeout_secs = 0;
            self.otg_sub_ticks = 0;
        }
    }

    #[inline]
    fn effective_ceiling(&self, board: &impl Board) -> u8 {
        board
            .capabilities()
            .max_level
            .min(self.thermal.ceiling())
            .min(self.lvp.ceiling())
            .max(RAMP_FLOOR)
    }

    #[inline]
    fn ramp_ceiling(&self, board: &impl Board) -> u8 {
        RAMP_CEIL.min(self.effective_ceiling(board))
    }

    #[inline(never)]
    fn display_batt_mv(board: &impl Board) -> Option<u16> {
        board
            .battery_display_mv()
            .or_else(|| board.battery_reading().map(|r| r.value))
    }

    #[inline(never)]
    fn check_drive_ok(&self, board: &impl Board, check_soft_temp: bool) -> bool {
        let caps = board.capabilities();
        self.thermal
            .can_drive_checked(board.temp_reading(), &caps, check_soft_temp)
            && self
                .lvp
                .can_drive_main(board.battery_reading(), caps.battery)
    }

    fn can_turn_on_main(&self, board: &impl Board) -> bool {
        self.check_drive_ok(board, false)
    }

    fn can_raise_output(&self, board: &impl Board) -> bool {
        self.check_drive_ok(board, true)
    }

    fn disable_otg(&mut self, board: &mut impl Board) {
        self.otg_timeout_secs = 0;
        self.otg_sub_ticks = 0;
        if board.powerbank_host_enabled() {
            board.set_powerbank_host(false);
        }
    }

    #[inline(never)]
    fn kill_main_output(&mut self, board: &mut impl Board) {
        self.target_level = 0;
        self.actual_level = 0;
        board.off();
    }

    const fn has_latched_fault(&self) -> bool {
        self.lvp.is_cutoff_latched() || self.thermal.is_hard_tripped()
    }

    const fn reset_safety_transient(&mut self) {
        self.thermal.reset();
        self.lvp.reset();
    }

    #[inline(never)]
    fn try_start_main(&mut self, board: &mut impl Board) -> bool {
        self.disable_otg(board);
        if self.can_turn_on_main(board) {
            true
        } else {
            self.indicate_blocked();
            false
        }
    }

    #[inline(never)]
    const fn indicate_blocked(&mut self) {
        if !self.has_latched_fault() {
            self.trigger_aux_feedback(color_to_rgb(AuxColor::Red), AUX_CONFIRM_TICKS);
        }
    }

    #[inline(never)]
    fn handle_hw_veto(&mut self, board: &mut impl Board) {
        let caps = board.capabilities();
        if self.thermal.is_hard_tripped()
            || matches!(board.temp_reading(), Some(r) if r.value >= caps.therm_hard_trip_c)
        {
            self.thermal.latch_hard_trip(caps.min_therm_level);
        } else {
            self.lvp.latch_fault();
        }
        self.cut_output_on_fault(board);
    }

    fn set_level_checked(&mut self, level: u8, board: &mut impl Board) -> Option<u8> {
        let applied = board.set_level(level);
        if applied == 0 {
            self.handle_hw_veto(board);
            None
        } else {
            Some(applied)
        }
    }

    #[inline(never)]
    fn commit_clamped_level(&mut self, applied: u8, max_level: u8) {
        self.actual_level = applied;
        self.target_level = self.target_level.min(applied);
        if self.state == State::Turbo && applied < max_level {
            self.state = State::On;
        }
    }

    #[inline(never)]
    fn set_and_clamp_level(&mut self, lvl: u8, board: &mut impl Board) -> bool {
        self.set_level_checked(lvl, board).is_some_and(|applied| {
            self.commit_clamped_level(applied, board.capabilities().max_level);
            true
        })
    }

    #[inline(never)]
    fn apply_safety_stepdown(
        &mut self,
        new_lvl: u8,
        immediate: bool,
        board: &mut impl Board,
    ) -> bool {
        if self.state.is_blinky() {
            self.blinky.max_level = self.blinky.max_level.min(new_lvl);
            if new_lvl < self.actual_level && !self.set_and_clamp_level(new_lvl, board) {
                return true;
            }
            return false;
        }
        let next_target = self.target_level.min(new_lvl);
        if immediate && (next_target < self.target_level || next_target < self.actual_level) {
            self.apply_drive_inner(next_target, false, board);
            if self.state.is_idle() {
                return true;
            }
        } else {
            self.target_level = next_target;
        }
        if self.state == State::Turbo && self.target_level < board.capabilities().max_level {
            self.state = State::On;
        }
        false
    }

    #[inline(never)]
    const fn push_nibble(p: u16, d: u8) -> u16 {
        (p << 4) | (d as u16)
    }

    #[inline(never)]
    fn load_blinky(&mut self, state: State, board: &impl Board, repeat_reload: bool) -> bool {
        let (packed, len) = match state {
            State::BatteryCheck => {
                let Some(mv) = Self::display_batt_mv(board) else {
                    return false;
                };
                let (w, r) = BlinkSeq::take_digit(mv.saturating_add(50), 1000);
                let (t, _) = BlinkSeq::take_digit(r, 100);
                (Self::push_nibble(u16::from(t), w), 2)
            }
            State::TempCheck => {
                let Some(tr) = board.temp_reading() else {
                    return false;
                };
                let abs = tr.value.unsigned_abs().min(99);
                let (t, o) = BlinkSeq::take_digit(abs, 10);
                let mut packed = o;
                let mut len = 1u8;
                if t > 0 {
                    packed = Self::push_nibble(packed, t);
                    len += 1;
                }
                (packed, len)
            }
            State::VersionCheck => (VERSION_PACKED, 3),
            State::HwidCheck => {
                let h = board.hw_id();
                (
                    u16::from_le_bytes([h[0] | (h[1] << 4), h[2] | (h[3] << 4)]),
                    4,
                )
            }
            _ => return false,
        };
        let caps = board.capabilities();
        let level = caps.blinky_level.min(self.effective_ceiling(board));
        self.blinky.load(packed, len, level, repeat_reload);
        true
    }

    fn prepare_submode_entry(&mut self, board: &mut impl Board) -> bool {
        let from_off = self.state == State::Off;
        self.disable_otg(board);
        if self.actual_level > 0 {
            self.kill_main_output(board);
        }
        if board.battery_reading().is_none() || board.temp_reading().is_none() {
            board.refresh_sensors();
            self.refresh_idle_safety(board, 1);
        }
        from_off
    }

    #[inline(never)]
    fn enter_blinky(&mut self, next: State, board: &mut impl Board) {
        let caps = board.capabilities();
        let from_off = self.prepare_submode_entry(board);
        if !caps.aux_only_feedback
            && self.can_turn_on_main(board)
            && self.load_blinky(next, board, false)
        {
            if from_off {
                self.reset_safety_transient();
            }
            self.blinky.start_lead_in();
            self.state = next;
            self.feedback_ticks = 0;
            return;
        }
        if from_off {
            if !self.trigger_voltage_aux_fallback(board) && !caps.aux_only_feedback {
                self.indicate_blocked();
            }
        } else {
            self.cut_output_on_fault(board);
        }
    }

    fn enter_sos(&mut self, board: &mut impl Board) {
        self.memorize_active_level(board);
        let caps = board.capabilities();
        let from_off = self.prepare_submode_entry(board);
        if !caps.aux_only_feedback && self.can_turn_on_main(board) {
            if from_off {
                self.reset_safety_transient();
            }
            let start_cap = self
                .effective_ceiling(board)
                .min(self.thermal.startup_cap(board.temp_reading(), &caps));
            let level = caps.sos_level.min(start_cap).max(RAMP_FLOOR);
            self.blinky.load_sos(level);
            self.state = State::Sos;
            self.feedback_ticks = 0;
            return;
        }
        if from_off {
            self.indicate_blocked();
        } else {
            self.cut_output_on_fault(board);
        }
    }

    fn handle_off_event(&mut self, ev: ButtonEvent, board: &mut impl Board) {
        let caps = board.capabilities();
        let ramp_cap = RAMP_CEIL.min(caps.max_level);
        match ev {
            ButtonEvent::Click(1) | ButtonEvent::HoldStart(1) => {
                if self.try_start_main(board) {
                    let hold = matches!(ev, ButtonEvent::HoldStart(1));
                    self.hold_started_from_off = hold;
                    self.hold_ramp_ticks = 0;
                    self.ramp_dir = 1;
                    self.enter_on(
                        if hold {
                            MOON_LEVEL
                        } else {
                            self.config.last_level
                        },
                        board,
                    );
                }
            }
            ButtonEvent::Click(2) if !caps.is_safe_bringup => {
                if self.try_start_main(board) {
                    self.pre_turbo_level = self.config.last_level.clamp(RAMP_FLOOR, ramp_cap);
                    self.enter_turbo(board);
                }
            }
            ButtonEvent::Click(3) => self.enter_blinky(State::BatteryCheck, board),
            ButtonEvent::Click(6) if caps.has_rgb_aux || caps.has_button_led => {
                self.disable_otg(board);
                self.state = State::AuxConfig;
                self.aux_preview_ticks = PREVIEW_TICKS_AUX;
                self.trigger_aux_feedback(color_to_rgb(AuxColor::Cyan), AUX_CONFIRM_TICKS);
            }
            ButtonEvent::Click(7) if caps.has_powerbank => {
                if board.powerbank_host_enabled() {
                    self.disable_otg(board);
                    self.trigger_aux_feedback(color_to_rgb(AuxColor::Amber), AUX_CONFIRM_TICKS);
                } else {
                    if self
                        .lvp
                        .can_enable_otg(board.battery_reading(), caps.battery)
                        && self.thermal.can_enable_otg(board.temp_reading(), &caps)
                    {
                        board.set_powerbank_host(true);
                    }
                    if board.powerbank_host_enabled() {
                        self.otg_timeout_secs = OTG_TIMEOUT_SECS;
                        self.otg_sub_ticks = 0;
                        self.trigger_aux_feedback(color_to_rgb(AuxColor::Cyan), AUX_CONFIRM_TICKS);
                    } else {
                        self.indicate_blocked();
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_on_or_turbo_event(&mut self, ev: ButtonEvent, board: &mut impl Board) {
        let caps = board.capabilities();
        let ramp_cap = RAMP_CEIL.min(caps.max_level);
        match ev {
            ButtonEvent::Click(1) => {
                self.memorize_active_level(board);
                // Cut main emitter off BEFORE scheduling NVRAM write.
                self.turn_off(board);
            }
            ButtonEvent::HoldStart(c @ (1 | 2)) if c == 2 || self.state == State::On => {
                self.confirm_blink_ticks = 0;
                self.hold_started_from_off = false;
                self.hold_ramp_ticks = 0;
                self.thermal.reset();
                if c == 2 && self.state == State::Turbo {
                    self.state = State::On;
                    let ceil = self.ramp_ceiling(board);
                    self.apply_drive_inner(ceil, false, board);
                }
                self.ramp_dir = if c == 1 { 1 } else { -1 };
            }
            ButtonEvent::HoldTick(1 | 2) if self.state == State::On => {
                self.step_ramp_hold(board);
            }
            ButtonEvent::HoldRelease(1 | 2) if self.state == State::On => {
                self.hold_started_from_off = false;
                self.thermal.reset();
            }
            ButtonEvent::Click(2) if self.state == State::On && !caps.is_safe_bringup => {
                if self.can_raise_output(board) {
                    self.pre_turbo_level = self.target_level.clamp(RAMP_FLOOR, ramp_cap);
                    self.enter_turbo(board);
                }
            }
            ButtonEvent::Click(2) if self.state == State::Turbo => {
                self.enter_on(self.pre_turbo_level, board);
            }
            ButtonEvent::Click(3) => {
                self.config.stepped = !self.config.stepped;
                let ceil = self.effective_ceiling(board);
                if self.state == State::On && self.config.stepped {
                    let snapped = snap_stepped(caps.stepped_levels, self.target_level).min(ceil);
                    if snapped <= self.target_level || self.can_raise_output(board) {
                        self.target_level = snapped;
                    }
                }
                // Defer EEPROM write until main emitter turns off.
                self.persist.mark_dirty();
                if !caps.aux_only_feedback && self.can_turn_on_main(board) {
                    self.confirm_blink_ticks = if self.config.stepped { 25 } else { 9 };
                }
            }
            _ => {}
        }
    }

    fn handle_blinky_event(&mut self, ev: ButtonEvent, board: &mut impl Board) {
        let caps = board.capabilities();
        match ev {
            ButtonEvent::Click(1) | ButtonEvent::HoldStart(1) => self.turn_off(board),
            ButtonEvent::Click(2) if self.state.is_sos() => {
                let next = if self.state == State::Sos {
                    if !self.can_raise_output(board) {
                        self.trigger_aux_feedback(color_to_rgb(AuxColor::Red), AUX_CONFIRM_TICKS);
                        return;
                    }
                    State::SosHigh
                } else {
                    State::Sos
                };
                let base = if next == State::SosHigh {
                    caps.sos_high_level
                } else {
                    caps.sos_level
                };
                let new_lvl = base.min(self.effective_ceiling(board));
                self.state = next;
                self.blinky.max_level = new_lvl;
                if next == State::SosHigh {
                    self.blinky.clamp_sos_high_gap();
                }
                if self.actual_level > 0 {
                    self.apply_drive(new_lvl, board);
                }
            }
            ButtonEvent::Click(2) => {
                let next = match self.state {
                    State::BatteryCheck => State::TempCheck,
                    State::TempCheck => State::VersionCheck,
                    State::VersionCheck => State::HwidCheck,
                    _ => State::BatteryCheck,
                };
                self.enter_blinky(next, board);
            }
            _ => {}
        }
    }

    fn handle_event(&mut self, ev: ButtonEvent, board: &mut impl Board) {
        if matches!(ev, ButtonEvent::Click(4))
            && !matches!(self.state, State::Lockout | State::MomentaryMoon)
        {
            self.enter_lockout(board);
            return;
        }
        if matches!(ev, ButtonEvent::Click(5))
            && matches!(self.state, State::Off | State::On | State::Turbo)
        {
            self.enter_sos(board);
            return;
        }
        match self.state {
            State::Off => self.handle_off_event(ev, board),
            State::On | State::Turbo => self.handle_on_or_turbo_event(ev, board),
            State::Lockout => match ev {
                ButtonEvent::HoldStart(1) => {
                    if self.can_turn_on_main(board) {
                        self.reset_safety_transient();
                        self.state = State::MomentaryMoon;
                        self.apply_drive(MOON_LEVEL, board);
                    }
                }
                ButtonEvent::Click(4) => {
                    self.state = State::Off;
                    self.aux_preview_ticks = 0;
                    if !self.has_latched_fault() {
                        self.trigger_aux_feedback(color_to_rgb(AuxColor::Green), AUX_CONFIRM_TICKS);
                    }
                }
                _ => {}
            },
            State::AuxConfig => match ev {
                ButtonEvent::Click(1) | ButtonEvent::HoldStart(1) => {
                    self.state = State::Off;
                    self.aux_preview_ticks = 0;
                    self.feedback_ticks = 0;
                }
                ButtonEvent::Click(c @ (2 | 3)) => {
                    if c == 2 {
                        self.config.aux_brightness = self.config.aux_brightness.next();
                        self.aux_preview_ticks = 0;
                    } else {
                        self.config.aux_mode = self.config.aux_mode.next();
                        if self.config.aux_brightness == AuxBrightness::Off {
                            self.config.aux_brightness = AuxBrightness::Low;
                        }
                        self.aux_preview_ticks = PREVIEW_TICKS_AUX;
                    }
                    self.feedback_ticks = 0;
                    self.persist.mark_dirty();
                }
                _ => {}
            },
            State::MomentaryMoon => {
                if matches!(ev, ButtonEvent::HoldRelease(1)) {
                    self.state = State::Lockout;
                    self.kill_main_output(board);
                }
            }
            s if s.is_blinky() => self.handle_blinky_event(ev, board),
            _ => {}
        }
    }

    fn step_ramp_hold(&mut self, board: &mut impl Board) {
        self.hold_ramp_ticks += 1;
        if self.hold_ramp_ticks >= MOON_HOLD_WAIT + STEPPED_HOLD_DIV {
            self.hold_ramp_ticks -= STEPPED_HOLD_DIV;
        }
        if self.hold_started_from_off && self.hold_ramp_ticks < MOON_HOLD_WAIT {
            return;
        }

        let caps = board.capabilities();
        let ceil = self.ramp_ceiling(board);
        if self.config.stepped {
            let offset = if self.hold_started_from_off {
                self.hold_ramp_ticks - MOON_HOLD_WAIT
            } else {
                self.hold_ramp_ticks - 1
            };
            if (offset & (STEPPED_HOLD_DIV - 1)) != 0 {
                return;
            }
        }
        if self.ramp_dir > 0 && !self.can_raise_output(board) {
            return;
        }
        let next = if self.config.stepped {
            next_stepped(caps.stepped_levels, self.target_level, self.ramp_dir).min(ceil)
        } else {
            board.next_ramp_level(self.target_level, self.ramp_dir, ceil)
        };
        if next != self.target_level {
            self.apply_drive_inner(next, false, board);
        }
    }

    fn update_active_submodes(&mut self, board: &mut impl Board) {
        if !self.state.is_blinky() || self.blinky.len == 0 {
            return;
        }
        if self.has_latched_fault() {
            self.cut_output_on_fault(board);
            return;
        }
        let ceiling = self.effective_ceiling(board);
        self.blinky.max_level = self.blinky.max_level.min(ceiling);
        let (lvl, done) = self.blinky.tick(self.state == State::SosHigh);
        if lvl == 0 {
            if self.actual_level > 0 {
                self.kill_main_output(board);
            }
        } else if self.actual_level == 0 {
            let was_sos = self.state.is_sos();
            self.apply_drive(lvl, board);
            if !self.state.is_blinky() {
                if !was_sos {
                    let _ = self.trigger_voltage_aux_fallback(board);
                }
                return;
            }
        }
        if done && !self.load_blinky(self.state, board, true) {
            self.turn_off(board);
        }
    }

    fn update_safety(&mut self, board: &mut impl Board) {
        if !matches!(self.state, State::On | State::Turbo | State::MomentaryMoon)
            && !self.state.is_blinky()
        {
            return;
        }

        let caps = board.capabilities();
        let batt = board.battery_reading();
        let temp = board.temp_reading();

        self.disable_otg(board);

        let level_for_safety = if self.state.is_blinky() {
            self.blinky.max_level
        } else {
            self.target_level.max(self.actual_level)
        };

        match self.lvp.update_active(batt, level_for_safety, &caps) {
            LvpAction::Cutoff => {
                self.cut_output_on_fault(board);
                return;
            }
            LvpAction::StepDown(new_lvl) => {
                if self.apply_safety_stepdown(new_lvl, true, board) {
                    return;
                }
            }
            LvpAction::Ok => {}
        }

        match self.thermal.update(temp, level_for_safety, &caps) {
            ThermalAction::HardTrip => {
                self.cut_output_on_fault(board);
                return;
            }
            ThermalAction::StepDownImmediate(new_lvl) => {
                if self.apply_safety_stepdown(new_lvl, true, board) {
                    return;
                }
            }
            ThermalAction::StepDownGradual(new_lvl) => {
                let _ = self.apply_safety_stepdown(new_lvl, false, board);
            }
            ThermalAction::Ok => {}
        }

        if self.actual_level > 0 {
            let applied = board.supervise(self.actual_level);
            if applied == 0 {
                self.handle_hw_veto(board);
            } else if applied < self.actual_level {
                self.commit_clamped_level(applied, caps.max_level);
            }
        }
    }

    fn sync_output(&mut self, board: &mut impl Board) {
        if !matches!(self.state, State::On | State::Turbo) {
            return;
        }
        if self.has_latched_fault() {
            self.cut_output_on_fault(board);
            return;
        }
        let ceil = self.effective_ceiling(board);
        if self.target_level > ceil {
            self.target_level = ceil;
        }
        if self.confirm_blink_ticks > 0 {
            let t = self.confirm_blink_ticks;
            self.confirm_blink_ticks = t - 1;
            if t >= 2 && ((t - 2) & 8) == 0 {
                if self.actual_level > 0 {
                    self.actual_level = 0;
                    board.off();
                }
            } else if self.actual_level == 0 {
                let _ = self.set_and_clamp_level(self.target_level, board);
            }
            return;
        }
        if self.target_level > self.actual_level && !self.can_raise_output(board) {
            self.target_level = self.actual_level;
        }
        if self.actual_level != self.target_level {
            match board.gradual_step(self.target_level) {
                GradualStep::InProgress => {}
                GradualStep::Vetoed => self.handle_hw_veto(board),
                GradualStep::Reached => {
                    let _ = self.set_and_clamp_level(self.target_level, board);
                }
            }
        }
    }

    fn resolve_idle_aux(
        &self,
        board: &impl Board,
        batt_mv: Option<u16>,
    ) -> (AuxBrightness, Option<AuxMode>, u8, AuxBrightness) {
        let mut bright = AuxBrightness::Off;
        let mut mode = None;
        let mut phase = 0u8;
        if self.config.aux_brightness != AuxBrightness::Off
            && (self.config.aux_mode != AuxMode::Voltage || batt_mv.is_some())
        {
            let preview = self.aux_preview_ticks > 0;
            bright = if preview {
                if self.config.aux_mode == AuxMode::Voltage && (self.aux_preview_ticks & 0x10) == 0
                {
                    AuxBrightness::Off
                } else {
                    AuxBrightness::High
                }
            } else {
                self.config.aux_brightness
            };
            phase = if preview {
                (PREVIEW_TICKS_AUX - self.aux_preview_ticks).wrapping_mul(3)
            } else {
                self.rainbow_phase
            };
            mode = Some(self.config.aux_mode);
        }
        let btn = if self.state == State::Off && board.powerbank_host_enabled() {
            if (self.rainbow_phase & 0x3E) < 8 {
                AuxBrightness::Low
            } else {
                AuxBrightness::Off
            }
        } else {
            bright
        };
        (bright, mode, phase, btn)
    }

    #[inline(never)]
    fn sync_aux(&self, board: &mut impl Board) {
        let show_aux_fb = self.feedback_ticks > 0;
        let healthy = !self.has_latched_fault() && !self.lvp.is_stale();
        let (mut bright, mut color, mut btn) = (AuxBrightness::Off, Rgb8::OFF, AuxBrightness::Off);
        if show_aux_fb && (self.boot_fault_blink || healthy) {
            bright = AuxBrightness::High;
            color = self.feedback_color;
            btn = AuxBrightness::High;
        } else if healthy {
            let batt_mv = Self::display_batt_mv(board);
            let mut mode: Option<AuxMode> = None;
            let mut phase = 0u8;
            match self.state {
                State::Off | State::Lockout | State::AuxConfig => {
                    (bright, mode, phase, btn) = self.resolve_idle_aux(board, batt_mv);
                }
                State::BatteryCheck => {
                    btn = AuxBrightness::High;
                    if batt_mv.is_some() {
                        bright = AuxBrightness::High;
                        mode = Some(AuxMode::Voltage);
                    }
                }
                State::TempCheck | State::VersionCheck | State::HwidCheck => {
                    btn = AuxBrightness::High;
                    bright = AuxBrightness::High;
                    mode = Some(AuxMode::Solid(match self.state {
                        State::TempCheck => {
                            if matches!(board.temp_reading(), Some(tr) if tr.value < 0) {
                                AuxColor::Blue
                            } else {
                                AuxColor::Amber
                            }
                        }
                        State::VersionCheck => AuxColor::Cyan,
                        _ => AuxColor::Magenta,
                    }));
                }
                State::Sos | State::SosHigh => {
                    btn = AuxBrightness::Low;
                    bright = AuxBrightness::Low;
                    mode = Some(AuxMode::Solid(AuxColor::Red));
                }
                State::On | State::Turbo | State::MomentaryMoon => {
                    btn = if self.actual_level >= 36 {
                        AuxBrightness::High
                    } else {
                        AuxBrightness::Low
                    };
                }
            }
            if let Some(m) = mode {
                color = resolve_aux_rgb(m, batt_mv.unwrap_or(0), phase);
            }
        }
        let caps = board.capabilities();
        if caps.has_rgb_aux {
            board.set_standby(bright, color);
        }
        if caps.has_button_led {
            board.set_button(btn);
        }
    }

    fn apply_drive(&mut self, level: u8, board: &mut impl Board) {
        self.apply_drive_inner(level, true, board);
    }

    #[inline(never)]
    fn apply_drive_inner(&mut self, level: u8, require_turnon: bool, board: &mut impl Board) {
        self.disable_otg(board);
        let capped = level.min(self.effective_ceiling(board));
        let ok = if require_turnon {
            self.can_turn_on_main(board)
        } else {
            !self.lvp.is_cutoff_latched() && !self.thermal.is_hard_tripped()
        };
        if capped == 0 || !ok {
            self.cut_output_on_fault(board);
            return;
        }
        self.target_level = capped;
        let _ = self.set_and_clamp_level(capped, board);
    }

    #[inline(never)]
    fn enter_active(&mut self, state: State, level: u8, board: &mut impl Board) {
        let caps = board.capabilities();
        self.state = state;
        self.reset_safety_transient();
        self.feedback_ticks = 0;
        self.boot_fault_blink = false;
        self.aux_preview_ticks = 0;
        self.confirm_blink_ticks = 0;
        let mut startup_lvl = level.min(self.thermal.startup_cap(board.temp_reading(), &caps));
        if caps.has_dd_fet() {
            startup_lvl = startup_lvl.min(self.lvp.startup_cap(board.battery_reading(), &caps));
        }
        self.apply_drive(startup_lvl, board);
    }

    #[inline(never)]
    fn enter_on(&mut self, level: u8, board: &mut impl Board) {
        let ceil = self.ramp_ceiling(board);
        self.enter_active(State::On, level.clamp(RAMP_FLOOR, ceil), board);
    }

    #[inline(never)]
    fn enter_turbo(&mut self, board: &mut impl Board) {
        let max_level = board.capabilities().max_level;
        self.enter_active(State::Turbo, max_level, board);
    }

    #[inline(never)]
    fn cut_output_on_fault(&mut self, board: &mut impl Board) {
        self.state = if matches!(self.state, State::Lockout | State::MomentaryMoon) {
            State::Lockout
        } else {
            State::Off
        };
        self.blinky.len = 0;
        self.feedback_ticks = 0;
        self.boot_fault_blink = false;
        self.confirm_blink_ticks = 0;
        self.target_level = 0;
        self.actual_level = 0;
        self.disable_otg(board);
        board.off();
    }

    #[inline(never)]
    fn turn_off(&mut self, board: &mut impl Board) {
        self.state = State::Off;
        self.cut_output_on_fault(board);
    }

    #[inline(never)]
    fn memorize_active_level(&mut self, board: &impl Board) {
        let caps = board.capabilities();
        let ramp_cap = RAMP_CEIL.min(caps.max_level);
        let next_last = if caps.is_safe_bringup {
            caps.default_level
        } else if self.state == State::On {
            self.target_level
        } else if self.state == State::Turbo {
            self.pre_turbo_level
        } else {
            return;
        };
        self.config.last_level = next_last.clamp(RAMP_FLOOR, ramp_cap);
        self.persist.mark_dirty();
    }

    fn enter_lockout(&mut self, board: &mut impl Board) {
        self.memorize_active_level(board);
        self.state = State::Lockout;
        self.aux_preview_ticks = 0;
        self.cut_output_on_fault(board);
        self.trigger_aux_feedback(color_to_rgb(AuxColor::Red), AUX_CONFIRM_TICKS);
    }

    #[inline(never)]
    fn trigger_voltage_aux_fallback(&mut self, board: &impl Board) -> bool {
        let caps = board.capabilities();
        let Some(r) = board.battery_reading() else {
            return false;
        };
        if !self.thermal.is_hard_tripped()
            && !self.thermal.is_stale()
            && r.value <= caps.battery.ovp_rearm_mv
        {
            let mv = Self::display_batt_mv(board).unwrap_or(r.value);
            self.boot_fault_blink = caps.has_rgb_aux;
            self.trigger_aux_feedback(resolve_aux_rgb(AuxMode::Voltage, mv, 0), AUX_ALERT_TICKS);
        }
        true
    }

    #[inline(never)]
    const fn trigger_aux_feedback(&mut self, color: Rgb8, ticks: u8) {
        self.feedback_color = color;
        self.feedback_ticks = ticks;
    }

    #[inline(never)]
    fn flush_pending_save(&mut self, board: &mut impl Board) {
        let caps = board.capabilities();
        let safe = self.state.is_idle()
            && self.feedback_ticks == 0
            && !self.lvp.is_cutoff_latched()
            && !self.lvp.is_stale()
            && !self.thermal.is_hard_tripped()
            && !self.thermal.is_stale();
        self.persist
            .flush(self.config, &caps, caps.battery, safe, board);
    }
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "2-byte reference avoids 5-byte value copy on 8-bit AVR"
)]
const fn snap_stepped(steps: &[u8; 5], level: u8) -> u8 {
    let mut best = steps[0];
    let mut best_diff = level.abs_diff(steps[0]);
    let mut i = 1usize;
    while i < steps.len() {
        let d = level.abs_diff(steps[i]);
        if d < best_diff {
            best_diff = d;
            best = steps[i];
        }
        i += 1;
    }
    best
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "2-byte reference avoids 5-byte value copy on 8-bit AVR"
)]
const fn next_stepped(steps: &[u8; 5], level: u8, dir: i8) -> u8 {
    if dir >= 0 {
        let mut i = 0usize;
        while i < steps.len() {
            if steps[i] > level {
                return steps[i];
            }
            i += 1;
        }
        steps[steps.len() - 1]
    } else {
        let mut i = steps.len();
        while i > 0 {
            i -= 1;
            if steps[i] < level {
                return steps[i];
            }
        }
        RAMP_FLOOR
    }
}
