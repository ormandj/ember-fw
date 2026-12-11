// SPDX-License-Identifier: MIT OR Apache-2.0

//! Interactive flashlight simulator driving `EmberEngine` (64 Hz TUI + `--repl` fallback).

use std::collections::VecDeque;
use std::io::{self, IsTerminal as _, Stdout, Write as _};
use std::time::{Duration, Instant};

use crossterm::cursor::{Hide, Show};
use crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, KeyboardEnhancementFlags,
    PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
    supports_keyboard_enhancement,
};
use ember_core::ui::{EmberEngine, State};
use ember_hal::{
    AuxBrightness, AuxLeds, AuxMode, BatteryLimits, Board, BoardCapabilities, GradualStep,
    MainEmitter, Nvram, NvramLoad, PowerControl, Rgb8, SensorReading, Sensors, SleepMode,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Gauge, Paragraph, Sparkline, Wrap};
use ratatui::{Frame, Terminal};

use crate::boards::BoardSpec;

const TICK_INTERVAL: Duration = Duration::from_micros(15_625); // 64 Hz
const HIST_LEN: usize = 240;
const EVENT_LEN: usize = 64;
const TEMP_HIST_OFFSET: i16 = 20;
const VOLT_MIN_MV: u16 = 2400;
const VOLT_MAX_MV: u16 = 4500;
const TEMP_MIN_C: i16 = -20;
const TEMP_MAX_C: i16 = 95;

struct SimBoard {
    spec: &'static BoardSpec,
    pressed: bool,
    voltage_mv: u16,
    temp_c: i16,
    seq: u8,
    level: u8,
    aux_brightness: AuxBrightness,
    rgb: Rgb8,
    button_brightness: AuxBrightness,
    otg: bool,
    nvram: [u8; 8],
    has_nvram: bool,
    nvram_writes: u32,
}

impl SimBoard {
    const fn new(spec: &'static BoardSpec) -> Self {
        Self {
            spec,
            pressed: false,
            voltage_mv: 4100,
            temp_c: 24,
            seq: 1,
            level: 0,
            aux_brightness: AuxBrightness::Off,
            rgb: Rgb8::OFF,
            button_brightness: AuxBrightness::Off,
            otg: false,
            nvram: [0xFF; 8],
            has_nvram: false,
            nvram_writes: 0,
        }
    }
}

impl MainEmitter for SimBoard {
    fn off(&mut self) {
        self.level = 0;
    }

    fn set_level(&mut self, level: u8) -> u8 {
        self.level = if level == 0 {
            0
        } else {
            level.min(self.spec.max_level)
        };
        self.level
    }

    fn gradual_step(&mut self, target: u8) -> GradualStep {
        let clamped = target.min(self.spec.max_level);
        match self.level.cmp(&clamped) {
            std::cmp::Ordering::Less => {
                self.level += 1;
                GradualStep::InProgress
            }
            std::cmp::Ordering::Greater => {
                self.level -= 1;
                GradualStep::InProgress
            }
            std::cmp::Ordering::Equal => GradualStep::Reached,
        }
    }

    fn supervise(&mut self, target: u8) -> u8 {
        self.set_level(target)
    }

    fn is_output_active(&self) -> bool {
        self.level > 0
    }
}

impl AuxLeds for SimBoard {
    fn set_standby(&mut self, brightness: AuxBrightness, color: Rgb8) {
        self.aux_brightness = brightness;
        self.rgb = color;
    }

    fn set_button(&mut self, brightness: AuxBrightness) {
        self.button_brightness = brightness;
    }
}

impl Sensors for SimBoard {
    fn switch_pressed(&self) -> bool {
        self.pressed
    }

    fn battery_reading(&self) -> Option<SensorReading<u16>> {
        Some(SensorReading {
            value: self.voltage_mv,
            seq: self.seq,
        })
    }

    fn temp_reading(&self) -> Option<SensorReading<i16>> {
        Some(SensorReading {
            value: self.temp_c,
            seq: self.seq,
        })
    }
}

impl PowerControl for SimBoard {
    fn set_powerbank_host(&mut self, enabled: bool) {
        self.otg = enabled;
    }

    fn powerbank_host_enabled(&self) -> bool {
        self.otg
    }
}

impl Nvram for SimBoard {
    fn load(&mut self, buf: &mut [u8]) -> NvramLoad {
        if !self.has_nvram {
            return NvramLoad::Empty;
        }
        let len = buf.len().min(self.nvram.len());
        buf[..len].copy_from_slice(&self.nvram[..len]);
        NvramLoad::Found
    }

    fn save(&mut self, buf: &[u8]) -> bool {
        let len = buf.len().min(self.nvram.len());
        self.nvram[..len].copy_from_slice(&buf[..len]);
        self.has_nvram = true;
        self.nvram_writes = self.nvram_writes.saturating_add(1);
        true
    }
}

impl Board for SimBoard {
    fn capabilities(&self) -> BoardCapabilities {
        BoardCapabilities {
            max_level: self.spec.max_level,
            regulated_ceil: self.spec.max_level,
            default_level: self.spec.default_level,
            blinky_level: self.spec.blinky_level,
            sos_level: self.spec.sos_level,
            sos_high_level: self.spec.sos_high_level,
            stepped_levels: &self.spec.stepped_levels,
            has_rgb_aux: true,
            has_button_led: true,
            has_powerbank: false,
            therm_ceil_c: 50,
            therm_hard_trip_c: 65,
            min_therm_level: 61,
            aux_only_feedback: false,
            allow_nvram_save: true,
            is_safe_bringup: false,
            battery: &BatteryLimits::LI_ION_1S,
        }
    }

    fn hw_id(&self) -> [u8; 4] {
        self.spec.hwid_digits
    }

    fn refresh_sensors(&mut self) {
        self.seq = self.seq.wrapping_add(1);
    }

    fn sleep(&mut self, _mode: SleepMode) {}
}

struct SwitchInput {
    key_held: bool,
    hold_latched: bool,
    macro_queue: VecDeque<(bool, u8)>,
}

impl SwitchInput {
    const fn new() -> Self {
        Self {
            key_held: false,
            hold_latched: false,
            macro_queue: VecDeque::new(),
        }
    }

    fn is_pressed(&self) -> bool {
        self.key_held
            || self.hold_latched
            || self
                .macro_queue
                .front()
                .is_some_and(|(pressed, _)| *pressed)
    }

    fn clear(&mut self) {
        self.key_held = false;
        self.hold_latched = false;
        self.macro_queue.clear();
    }
}

#[derive(PartialEq, Eq)]
struct SafetyLatches {
    lvp: bool,
    overtemp: bool,
}

struct DeltaSnapshot {
    state: State,
    latches: SafetyLatches,
    stepped: bool,
    aux: (AuxBrightness, AuxMode),
    nvram_writes: u32,
    otg: bool,
}

impl DeltaSnapshot {
    const fn capture(engine: &EmberEngine, board: &SimBoard) -> Self {
        let cfg = engine.config();
        Self {
            state: engine.state(),
            latches: SafetyLatches {
                lvp: engine.is_lvp_latched(),
                overtemp: engine.is_hard_overtemp(),
            },
            stepped: cfg.stepped,
            aux: (cfg.aux_brightness, cfg.aux_mode),
            nvram_writes: board.nvram_writes,
            otg: board.otg,
        }
    }
}

struct SimApp {
    spec: &'static BoardSpec,
    board: SimBoard,
    engine: EmberEngine,
    paused: bool,
    kitty_events: bool,
    input: SwitchInput,
    ticks: u64,
    level_hist: VecDeque<u64>,
    temp_hist: VecDeque<u64>,
    volt_hist: VecDeque<u64>,
    events: VecDeque<String>,
    prev: DeltaSnapshot,
}

impl SimApp {
    fn new(spec: &'static BoardSpec, kitty_events: bool) -> Self {
        let mut board = SimBoard::new(spec);
        let engine = EmberEngine::new(&mut board);
        let prev = DeltaSnapshot::capture(&engine, &board);

        let mut app = Self {
            spec,
            board,
            engine,
            paused: false,
            kitty_events,
            input: SwitchInput::new(),
            ticks: 0,
            level_hist: VecDeque::with_capacity(HIST_LEN),
            temp_hist: VecDeque::with_capacity(HIST_LEN),
            volt_hist: VecDeque::with_capacity(HIST_LEN),
            events: VecDeque::with_capacity(EVENT_LEN),
            prev,
        };
        app.prefill_history();
        app.push_event(&format!("Booted {} (HWID {})", spec.id, spec.hwid));
        app
    }

    fn push_event(&mut self, msg: &str) {
        if self.events.len() >= EVENT_LEN {
            self.events.pop_front();
        }
        let tenths = (self.ticks * 10) / 64;
        self.events
            .push_back(format!("[{:>4}.{}s] {msg}", tenths / 10, tenths % 10));
    }

    fn push_sample(buf: &mut VecDeque<u64>, value: u64) {
        if buf.len() >= HIST_LEN {
            buf.pop_front();
        }
        buf.push_back(value);
    }

    fn prefill_history(&mut self) {
        let level = u64::from(self.engine.actual_level());
        let temp_shifted = u64::try_from(
            (self.board.temp_c + TEMP_HIST_OFFSET).clamp(0, TEMP_MAX_C + TEMP_HIST_OFFSET),
        )
        .unwrap_or(0);
        let volt = u64::from(self.board.voltage_mv.saturating_sub(VOLT_MIN_MV));
        for _ in 0..HIST_LEN {
            Self::push_sample(&mut self.level_hist, level);
            Self::push_sample(&mut self.temp_hist, temp_shifted);
            Self::push_sample(&mut self.volt_hist, volt);
        }
    }

    fn tail_samples(buf: &VecDeque<u64>, inner_width: u16) -> Vec<u64> {
        let count = usize::from(inner_width.max(1)).min(buf.len());
        let skip = buf.len().saturating_sub(count);
        buf.iter().skip(skip).copied().collect()
    }

    fn sample_history(&mut self) {
        Self::push_sample(&mut self.level_hist, u64::from(self.engine.actual_level()));
        let temp_shifted = u64::try_from(
            (self.board.temp_c + TEMP_HIST_OFFSET).clamp(0, TEMP_MAX_C + TEMP_HIST_OFFSET),
        )
        .unwrap_or(0);
        Self::push_sample(&mut self.temp_hist, temp_shifted);
        Self::push_sample(
            &mut self.volt_hist,
            u64::from(self.board.voltage_mv.saturating_sub(VOLT_MIN_MV)),
        );
    }

    fn enqueue_clicks(&mut self, count: u8, clear_existing: bool) {
        if clear_existing {
            self.input.macro_queue.clear();
        } else if self.input.macro_queue.len() >= 12 {
            return;
        }
        self.input.key_held = false;
        self.input.hold_latched = false;
        for _ in 0..count {
            self.input.macro_queue.push_back((true, 4));
            self.input.macro_queue.push_back((false, 4));
        }
        self.push_event(&format!("Input: {count}C macro"));
    }

    fn step_one_tick(&mut self) {
        self.board.pressed = self.input.is_pressed();
        if let Some((_, rem)) = self.input.macro_queue.front_mut() {
            *rem = rem.saturating_sub(1);
            if *rem == 0 {
                self.input.macro_queue.pop_front();
            }
        }

        self.board.seq = self.board.seq.wrapping_add(1);
        self.engine.tick_64hz(&mut self.board);
        self.ticks = self.ticks.saturating_add(1);

        self.record_deltas();
        if self.ticks.is_multiple_of(16) {
            self.sample_history();
        }
    }

    fn record_deltas(&mut self) {
        let cur = DeltaSnapshot::capture(&self.engine, &self.board);
        if cur.state != self.prev.state {
            self.push_event(&format!("State: {:?} -> {:?}", self.prev.state, cur.state));
        }
        if cur.latches.lvp != self.prev.latches.lvp {
            if cur.latches.lvp {
                self.push_event(&format!(
                    "Safety: LVP cutoff latched ({} mV)",
                    self.board.voltage_mv
                ));
            } else {
                self.push_event("Safety: LVP latch cleared");
            }
        }
        if cur.latches.overtemp != self.prev.latches.overtemp {
            if cur.latches.overtemp {
                self.push_event(&format!(
                    "Safety: HARD OVERTEMP trip ({} C)",
                    self.board.temp_c
                ));
            } else {
                self.push_event("Safety: hard overtemp latch cleared");
            }
        }
        if cur.stepped != self.prev.stepped {
            self.push_event(&format!(
                "Ramp mode: {}",
                if cur.stepped { "Stepped" } else { "Smooth" }
            ));
        }
        if cur.aux != self.prev.aux {
            self.push_event(&format!("Aux: {:?} / {:?}", cur.aux.0, cur.aux.1));
        }
        if cur.nvram_writes != self.prev.nvram_writes {
            self.push_event(&format!("NVRAM saved (write #{})", cur.nvram_writes));
        }
        if cur.otg != self.prev.otg {
            self.push_event(&format!("USB-C OTG: {}", cur.otg));
        }
        self.prev = cur;
    }

    fn reboot(&mut self) {
        self.input.clear();
        self.board.pressed = false;
        self.engine = EmberEngine::new(&mut self.board);
        self.prev = DeltaSnapshot::capture(&self.engine, &self.board);
        self.push_event("MCU rebooted (reloaded NVRAM)");
    }

    fn handle_key(&mut self, key: KeyEvent) -> bool {
        if key.modifiers.contains(KeyModifiers::CONTROL) && matches!(key.code, KeyCode::Char('c')) {
            return true;
        }
        if self.kitty_events && matches!(key.code, KeyCode::Char(' ')) {
            match key.kind {
                KeyEventKind::Press => {
                    self.input.macro_queue.clear();
                    self.input.hold_latched = false;
                    self.input.key_held = true;
                }
                KeyEventKind::Release => {
                    self.input.key_held = false;
                }
                KeyEventKind::Repeat => {}
            }
            return false;
        }
        if key.kind != KeyEventKind::Press {
            return false;
        }

        match key.code {
            KeyCode::Char('q' | 'Q') | KeyCode::Esc => return true,
            KeyCode::Char(' ') => self.enqueue_clicks(1, false),
            KeyCode::Char('h' | 'H') => {
                self.input.macro_queue.clear();
                self.input.key_held = false;
                self.input.hold_latched = !self.input.hold_latched;
                self.push_event(if self.input.hold_latched {
                    "Switch: hold latched"
                } else {
                    "Switch: hold released"
                });
            }
            KeyCode::Char(c @ '1'..='6') => {
                let clicks = (c as u8) - b'0';
                self.enqueue_clicks(clicks, true);
            }
            KeyCode::Up | KeyCode::Char('k' | 'K') => {
                self.board.temp_c = (self.board.temp_c + 2).min(TEMP_MAX_C);
            }
            KeyCode::Down | KeyCode::Char('j' | 'J') => {
                self.board.temp_c = (self.board.temp_c - 2).max(TEMP_MIN_C);
            }
            KeyCode::Right | KeyCode::Char(']' | '+') => {
                self.board.voltage_mv = (self.board.voltage_mv + 50).min(VOLT_MAX_MV);
            }
            KeyCode::Left | KeyCode::Char('[' | '-') => {
                self.board.voltage_mv = (self.board.voltage_mv - 50).max(VOLT_MIN_MV);
            }
            KeyCode::Char('p' | 'P') => {
                self.paused = !self.paused;
                self.push_event(if self.paused {
                    "Clock paused"
                } else {
                    "Clock resumed (64 Hz)"
                });
            }
            KeyCode::Char('.') if self.paused => self.step_one_tick(),
            KeyCode::Char('r' | 'R') => self.reboot(),
            _ => {}
        }
        false
    }

    fn render(&self, frame: &mut Frame<'_>) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),
                Constraint::Length(7),
                Constraint::Length(6),
                Constraint::Min(5),
                Constraint::Length(2),
            ])
            .split(frame.area());

        self.render_header(frame, chunks[0]);
        self.render_status_row(frame, chunks[1]);
        self.render_sparklines(frame, chunks[2]);
        self.render_events(frame, chunks[3]);
        Self::render_footer(frame, chunks[4]);
    }

    fn render_header(&self, frame: &mut Frame<'_>, area: Rect) {
        let sleep = self.engine.desired_sleep(&self.board);
        let switch_label = if self.board.pressed {
            Span::styled(
                "PRESSED",
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::styled("OPEN", Style::default().fg(Color::DarkGray))
        };
        let clock_label = if self.paused {
            Span::styled("PAUSED", Style::default().fg(Color::Yellow))
        } else {
            Span::styled("64 Hz", Style::default().fg(Color::Green))
        };
        let key_mode = if self.kitty_events {
            "Space=hold/release"
        } else {
            "Space=click, h=hold"
        };

        let line = Line::from(vec![
            Span::styled(
                format!(" {} ", self.spec.id),
                Style::default().add_modifier(Modifier::BOLD),
            ),
            Span::raw(format!("HWID {} | Clock: ", self.spec.hwid)),
            clock_label,
            Span::raw(" | Switch: "),
            switch_label,
            Span::raw(format!(" | Sleep: {sleep:?} | {key_mode}")),
        ]);
        let block = Block::default()
            .borders(Borders::ALL)
            .title(" Ember Simulator ");
        frame.render_widget(Paragraph::new(line).block(block), area);
    }

    fn render_status_row(&self, frame: &mut Frame<'_>, area: Rect) {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
            .split(area);

        let actual = self.engine.actual_level();
        let target = self.engine.target_level();
        let max_level = self.spec.max_level.max(1);
        let ratio = (f64::from(actual) / f64::from(max_level)).clamp(0.0, 1.0);
        let gauge_color = match actual {
            0 => Color::DarkGray,
            1..=35 => Color::Blue,
            36..=117 => Color::Cyan,
            _ => Color::LightYellow,
        };

        let left_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(3), Constraint::Min(3)])
            .split(cols[0]);

        let gauge = Gauge::default()
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Main Emitter "),
            )
            .gauge_style(Style::default().fg(gauge_color).bg(Color::Black))
            .ratio(ratio)
            .label(format!(
                "actual {actual}/{max_level}  target {target}  ({:.0}%)",
                ratio * 100.0
            ));
        frame.render_widget(gauge, left_chunks[0]);

        let cfg = self.engine.config();
        let mut flags = Vec::new();
        if self.engine.is_lvp_latched() {
            flags.push(Span::styled(
                " [LVP LATCH] ",
                Style::default().fg(Color::White).bg(Color::Red),
            ));
        }
        if self.engine.is_hard_overtemp() {
            flags.push(Span::styled(
                " [OVERTEMP] ",
                Style::default().fg(Color::White).bg(Color::Red),
            ));
        }
        if flags.is_empty() {
            flags.push(Span::styled(" OK", Style::default().fg(Color::Green)));
        }

        let mut line2 = vec![Span::raw(format!(
            "State: {:?}  |  Ramp: {}  |  Last: {}  |",
            self.engine.state(),
            if cfg.stepped { "Stepped" } else { "Smooth" },
            cfg.last_level
        ))];
        line2.extend(flags);
        frame.render_widget(
            Paragraph::new(Line::from(line2)).block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Mode & Safety "),
            ),
            left_chunks[1],
        );

        let aux_color = aux_display_color(self.board.aux_brightness, self.board.rgb);
        let btn_color = match self.board.button_brightness {
            AuxBrightness::Off => Color::DarkGray,
            AuxBrightness::Low => Color::Blue,
            AuxBrightness::High => Color::Cyan,
        };
        let right_lines = vec![
            Line::from(vec![
                Span::raw("Aux LED:    "),
                Span::styled("██", Style::default().fg(aux_color)),
                Span::raw(format!(
                    " {:?}  RGB({}, {}, {})  [{:?}]",
                    self.board.aux_brightness,
                    self.board.rgb.r,
                    self.board.rgb.g,
                    self.board.rgb.b,
                    cfg.aux_mode
                )),
            ]),
            Line::from(vec![
                Span::raw("Button LED: "),
                Span::styled("●", Style::default().fg(btn_color)),
                Span::raw(format!(
                    " {:?}   NVRAM writes: {}",
                    self.board.button_brightness, self.board.nvram_writes
                )),
            ]),
            Line::from(format!(
                "Battery:    {} mV   MCU Temp: {} C   OTG: {}",
                self.board.voltage_mv, self.board.temp_c, self.board.otg
            )),
        ];
        frame.render_widget(
            Paragraph::new(right_lines).block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Aux & Sensors "),
            ),
            cols[1],
        );
    }

    fn render_sparklines(&self, frame: &mut Frame<'_>, area: Rect) {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(34),
                Constraint::Percentage(33),
                Constraint::Percentage(33),
            ])
            .split(area);

        let level_data = Self::tail_samples(&self.level_hist, cols[0].width.saturating_sub(2));
        let temp_data = Self::tail_samples(&self.temp_hist, cols[1].width.saturating_sub(2));
        let volt_data = Self::tail_samples(&self.volt_hist, cols[2].width.saturating_sub(2));

        let temp_color = match self.board.temp_c {
            i16::MIN..=49 => Color::Green,
            50..=64 => Color::Yellow,
            65..=i16::MAX => Color::LightRed,
        };
        let volt_color = match self.board.voltage_mv {
            3400..=u16::MAX => Color::Green,
            3050..=3399 => Color::Yellow,
            0..=3049 => Color::LightRed,
        };

        frame.render_widget(
            Sparkline::default()
                .block(Block::default().borders(Borders::ALL).title(format!(
                    " Level History ({}/{}) ",
                    self.engine.actual_level(),
                    self.spec.max_level
                )))
                .data(level_data)
                .max(u64::from(self.spec.max_level))
                .style(Style::default().fg(Color::Cyan)),
            cols[0],
        );
        frame.render_widget(
            Sparkline::default()
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title(format!(" Temp History ({} C) ", self.board.temp_c)),
                )
                .data(temp_data)
                .max(u64::try_from(TEMP_MAX_C + TEMP_HIST_OFFSET).unwrap_or(115))
                .style(Style::default().fg(temp_color)),
            cols[1],
        );
        frame.render_widget(
            Sparkline::default()
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title(format!(" Battery History ({} mV) ", self.board.voltage_mv)),
                )
                .data(volt_data)
                .max(u64::from(VOLT_MAX_MV - VOLT_MIN_MV))
                .style(Style::default().fg(volt_color)),
            cols[2],
        );
    }

    fn render_events(&self, frame: &mut Frame<'_>, area: Rect) {
        let visible_rows = usize::from(area.height.saturating_sub(2));
        let skip = self.events.len().saturating_sub(visible_rows);
        let lines: Vec<Line<'_>> = self
            .events
            .iter()
            .skip(skip)
            .map(|entry| Line::from(entry.as_str()))
            .collect();
        frame.render_widget(
            Paragraph::new(lines)
                .wrap(Wrap { trim: false })
                .block(Block::default().borders(Borders::ALL).title(" Event Log ")),
            area,
        );
    }

    fn render_footer(frame: &mut Frame<'_>, area: Rect) {
        let line = Line::from(
            " Keys: [1-6] click macro  [h] toggle hold  [Space] press/hold  [↑/↓ or j/k] +/-2C  [←/→ or [/]] +/-50mV  [p] pause  [.] step  [r] reboot  [q/Esc] quit",
        );
        frame.render_widget(
            Paragraph::new(line).style(Style::default().fg(Color::Gray)),
            area,
        );
    }
}

fn aux_display_color(brightness: AuxBrightness, rgb: Rgb8) -> Color {
    match brightness {
        AuxBrightness::Off => Color::DarkGray,
        AuxBrightness::Low => {
            if rgb == Rgb8::OFF {
                Color::DarkGray
            } else {
                Color::Rgb(
                    if rgb.r > 0 { (rgb.r / 3).max(60) } else { 0 },
                    if rgb.g > 0 { (rgb.g / 3).max(60) } else { 0 },
                    if rgb.b > 0 { (rgb.b / 3).max(60) } else { 0 },
                )
            }
        }
        AuxBrightness::High => Color::Rgb(rgb.r, rgb.g, rgb.b),
    }
}

struct TerminalGuard {
    kitty_pushed: bool,
}

impl TerminalGuard {
    fn enter() -> Result<Self, String> {
        enable_raw_mode().map_err(|e| format!("failed to enable raw mode: {e}"))?;
        let mut stdout = io::stdout();
        if let Err(err) = execute!(stdout, EnterAlternateScreen, Hide) {
            let _ = disable_raw_mode();
            return Err(format!("failed to enter alternate screen: {err}"));
        }
        let kitty_pushed = if supports_keyboard_enhancement().unwrap_or(false) {
            execute!(
                stdout,
                PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::REPORT_EVENT_TYPES)
            )
            .is_ok()
        } else {
            false
        };
        Ok(Self { kitty_pushed })
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let mut stdout = io::stdout();
        if self.kitty_pushed {
            let _ = execute!(stdout, PopKeyboardEnhancementFlags);
        }
        let _ = execute!(stdout, Show, LeaveAlternateScreen);
        let _ = disable_raw_mode();
    }
}

fn run_tui(spec: &'static BoardSpec) -> Result<(), String> {
    let guard = TerminalGuard::enter()?;
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal: Terminal<CrosstermBackend<Stdout>> =
        Terminal::new(backend).map_err(|e| format!("failed to initialize terminal: {e}"))?;
    let mut app = SimApp::new(spec, guard.kitty_pushed);
    let mut next_tick = Instant::now() + TICK_INTERVAL;

    loop {
        terminal
            .draw(|frame| app.render(frame))
            .map_err(|e| format!("TUI draw failed: {e}"))?;

        let timeout = if app.paused {
            Duration::from_millis(50)
        } else {
            next_tick.saturating_duration_since(Instant::now())
        };

        if event::poll(timeout).map_err(|e| format!("event poll failed: {e}"))?
            && let Event::Key(key) = event::read().map_err(|e| format!("event read failed: {e}"))?
            && app.handle_key(key)
        {
            break;
        }

        if app.paused {
            next_tick = Instant::now() + TICK_INTERVAL;
            continue;
        }

        let now = Instant::now();
        let mut catchup = 0u8;
        while now >= next_tick && catchup < 8 {
            app.step_one_tick();
            next_tick += TICK_INTERVAL;
            catchup += 1;
        }
        if catchup == 8 && now >= next_tick {
            next_tick = now + TICK_INTERVAL;
        }
    }

    Ok(())
}

fn step_ticks(engine: &mut EmberEngine, board: &mut SimBoard, count: u32) {
    for _ in 0..count {
        board.seq = board.seq.wrapping_add(1);
        engine.tick_64hz(board);
    }
}

fn click(engine: &mut EmberEngine, board: &mut SimBoard, count: u8) {
    for _ in 0..count {
        board.pressed = true;
        step_ticks(engine, board, 4);
        board.pressed = false;
        step_ticks(engine, board, 4);
    }
    step_ticks(engine, board, 36);
}

fn print_status(engine: &EmberEngine, board: &SimBoard) {
    println!(
        "state={:?} target={} actual={} v={}mV t={}C aux={:?}/{:?} btn={:?} otg={}",
        engine.state(),
        engine.target_level(),
        engine.actual_level(),
        board.voltage_mv,
        board.temp_c,
        board.aux_brightness,
        board.rgb,
        board.button_brightness,
        board.otg,
    );
}

fn run_repl(spec: &'static BoardSpec) -> Result<(), String> {
    let mut board = SimBoard::new(spec);
    let mut engine = EmberEngine::new(&mut board);
    println!(
        "Ember interactive simulator for {} (HWID {})",
        spec.id, spec.hwid
    );
    println!("Commands: c <n>, hold <ticks>, tick <ticks>, v <mv>, t <degC>, status, quit");
    print_status(&engine, &board);

    let stdin = io::stdin();
    let mut line = String::new();
    loop {
        print!("ember> ");
        io::stdout()
            .flush()
            .map_err(|e| format!("stdout flush failed: {e}"))?;
        line.clear();
        if stdin
            .read_line(&mut line)
            .map_err(|e| format!("stdin read failed: {e}"))?
            == 0
        {
            break;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.is_empty() {
            continue;
        }
        match parts[0] {
            "q" | "quit" | "exit" => break,
            "status" | "s" => {}
            "c" => {
                let n = parts.get(1).and_then(|s| s.parse::<u8>().ok()).unwrap_or(1);
                click(&mut engine, &mut board, n);
            }
            "hold" => {
                let ticks = parts
                    .get(1)
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(32);
                board.pressed = true;
                step_ticks(&mut engine, &mut board, ticks);
                board.pressed = false;
                step_ticks(&mut engine, &mut board, 36);
            }
            "tick" => {
                let ticks = parts
                    .get(1)
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(64);
                step_ticks(&mut engine, &mut board, ticks);
            }
            "v" => {
                if let Some(mv) = parts.get(1).and_then(|s| s.parse::<u16>().ok()) {
                    board.voltage_mv = mv;
                }
            }
            "t" => {
                if let Some(deg) = parts.get(1).and_then(|s| s.parse::<i16>().ok()) {
                    board.temp_c = deg;
                }
            }
            other => {
                println!("unknown simulator command '{other}'");
                continue;
            }
        }
        print_status(&engine, &board);
    }
    Ok(())
}

/// Launch the interactive simulator targeting `spec` (real-time TUI on TTY, `--repl` fallback).
pub(crate) fn cmd_sim(spec: &'static BoardSpec, force_repl: bool) -> Result<(), String> {
    if force_repl || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        run_repl(spec)
    } else {
        run_tui(spec)
    }
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
    use ember_core::ui::State;

    use super::{HIST_LEN, SimApp};
    use crate::boards::DEFAULT_BOARD;

    fn run_ticks(app: &mut SimApp, count: usize) {
        for _ in 0..count {
            app.step_one_tick();
        }
    }

    #[test]
    fn tui_app_simulates_clicks_thermal_lvp_and_nvram_reboot() {
        let mut app = SimApp::new(DEFAULT_BOARD, false);
        assert_eq!(app.engine.state(), State::Off);
        assert_eq!(app.level_hist.len(), HIST_LEN);
        assert_eq!(app.level_hist.back(), Some(&0));
        // Settle the boot switch-release debounce guard (DEBOUNCE_TICKS = 2)
        run_ticks(&mut app, 4);

        // 1C turns on at memorized default level
        app.enqueue_clicks(1, true);
        run_ticks(&mut app, 48);
        assert_eq!(app.engine.state(), State::On);
        assert_eq!(app.engine.actual_level(), DEFAULT_BOARD.default_level);
        assert_eq!(app.level_hist.len(), HIST_LEN);
        assert_eq!(
            app.level_hist.back(),
            Some(&u64::from(DEFAULT_BOARD.default_level))
        );

        // 2C enters Turbo
        app.enqueue_clicks(2, true);
        run_ticks(&mut app, 48);
        assert_eq!(app.engine.state(), State::Turbo);
        assert_eq!(app.engine.actual_level(), DEFAULT_BOARD.max_level);

        // High temp triggers hard overtemp trip and latch
        app.board.temp_c = 70;
        run_ticks(&mut app, 128);
        assert!(app.engine.is_hard_overtemp());
        assert_eq!(app.engine.actual_level(), 0);

        // Reboot clears transient faults; stepped mode persists after 3C NVRAM save
        app.board.temp_c = 24;
        app.reboot();
        run_ticks(&mut app, 4);
        app.enqueue_clicks(1, true);
        run_ticks(&mut app, 48);
        app.enqueue_clicks(3, true);
        run_ticks(&mut app, 64);
        assert!(app.engine.config().stepped);
        // 1C turns off cleanly, flushing dirty NVRAM config
        app.enqueue_clicks(1, true);
        run_ticks(&mut app, 64);
        assert_eq!(app.engine.state(), State::Off);
        assert!(app.board.nvram_writes >= 1);

        app.reboot();
        run_ticks(&mut app, 4);
        assert!(app.engine.config().stepped);

        // Low voltage triggers LVP cutoff latch
        app.enqueue_clicks(1, true);
        run_ticks(&mut app, 48);
        app.board.voltage_mv = 2700;
        run_ticks(&mut app, 32);
        assert!(app.engine.is_lvp_latched());

        // Quit key exits cleanly
        assert!(app.handle_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE)));
        assert!(!app.handle_key(KeyEvent {
            code: KeyCode::Char(' '),
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
            state: crossterm::event::KeyEventState::NONE,
        }));
    }
}
