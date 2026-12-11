# Changelog

All notable changes to Ember (`ember-fw`) are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to single-digit 3-part SemVer (`0..=9` per component for CW `VersionCheck` blink-out).

---

## [0.2.5] - 2026-12-11

### Fixed
- Fixed `ATtiny1616` `DAC0` MMIO base address (`0x06A0` instead of `0x0680`, which is `AC0`).

### Added & Changed
- **Hardware & Zero-Dependency Target:**
  - `boards/lume-x1-attiny1616` (`HWID 1001`) builds with zero external crates (`#![no_std]`), custom `_start`/`crt0.rs`, `memory.x` linker script, and datasheet-verified (`DS40002204A`) MMIO map (`regs.rs`).
  - Analytic Stevens `p = 5.0` 136-level UDR ramp (`RAMP_DAC`, bench-calibrated `1 : 100 : 11,200` shunt gains, max quantization error `<= 2.7%`, `0` forced bumps) with monotonic `lower -> 15 µs settle -> raise` gear shifting (`execute_udr_transition`).
  - `2.50 V` VREF hysteresis (`< 3.25 V` off, `>= 3.35 V` rearm, `2 s` sag backoff) and staged cold boost start (`DAC=0 -> PB3 -> 9 ms -> V055 pilot <= 6 -> staged ramp`).
- **UI & Sub-Modes (`ember-core`):**
  - 1–4 click everyday UI (`1C` on/off, `1H` moonlight/unconditional up-ramp, `2C` Turbo `level 136` toggle, `2H` unconditional down-ramp, `3C` Smooth ↔ 5-Step `[13, 39, 65, 91, 117]` with `1`/`2` blinks, `4C` strict Lockout with `1H` momentary moonlight).
  - `3C` from Off repeating CW Diagnostics (`Battery -> 2C Temp -> 2C Version -> 2C HWID`) with `0.25 s` dit / `0.75 s` `3:1` dah for `0` and 1s low-battery RGB fallback.
  - `5C` SOS Distress (`···———···`) with `2C` toggle between Endurance (`level 64`, `~3.98 s` pause) and High-Vis (`level 97`, `2.00 s` pause).
  - `6C` from Off Aux Config (`2C` Brightness `Off/Low/High`, `3C` Mode/Color with `~1.48 s` preview).
  - `7C` USB-C OTG disabled by default (`otg` opt-in Cargo feature only).
- **Safety & Persistence:**
  - 3-band soft thermal regulation (`50 °C` ceiling / `35 °C` safe-bringup, `min_therm_level = 61`, discrete DD FET preemption) plus 1-sample `__isr_adc0` hard overtemp latch (`65 °C` / `45 °C`).
  - Two-tier sag-adaptive LVP (`-12` levels `< 3.15 V`, `-24` levels rescue `< 3.05 V`, cutoff `< 3.05 V ×4` / `< 2.95 V ×2`, `3.30 V ×4` rearm), OVP (`> 4.50 V ×2`), discrete DD FET voltage-sag guard, and missing/stale sensor cutoffs.
  - Wear-leveled 3-phase atomic EEPROM persistence (`8 × 32 B` pages, dual CRC-8, `CONFIG_VERSION = 2`).
- **Host Tooling (`ember-cli`) & Documentation:**
  - Pure-Rust AVR builder + ELF/HEX verifier (`verify_elf`, `verify_hex`), real-time 64 Hz `ratatui` TUI simulator (`ember-cli sim`, plus `--repl`), and single-session `avrdude` UPDI `probe` / `flash` with pinned `--expect-sernum`, `--program-bod-fuse`, and EEPROM backup/compatibility checks.
  - 4-page vector User Manual (`docs/USER_GUIDE.typ` / `.pdf`), `docs/SAFETY.md`, `docs/BENCH_TESTING.md`, `docs/PORTING.md`, `CONTRIBUTING.md`, `SECURITY.md`, and `CODE_OF_CONDUCT.md`.

---

## License

Dual-licensed under `MIT OR Apache-2.0` (see [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE)).
