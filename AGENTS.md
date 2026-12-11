# Ember (`ember-fw`) Agent & Maintainer Guide

This document defines the mandatory rules, invariants, version-bumping discipline, verification checks, and hardware flashing protocols for working in `ember-fw`.

---

## 1. Version Bumping Rules (Mandatory)

1. **Always bump the firmware version on any behavior, UI, safety, or hardware change** before building release hexes, committing, or flashing hardware.
2. **Lockstep Cargo versions & lockfiles:** Update **both** `[workspace.package].version` in `Cargo.toml` and `[package].version` in every `boards/*/Cargo.toml` (e.g., `boards/lume-x1-attiny1616/Cargo.toml`) in the same commit, then refresh both `Cargo.lock` files offline before running `--locked` builds:
   ```sh
   cargo update --offline
   cargo update --offline --manifest-path boards/lume-x1-attiny1616/Cargo.toml
   ```
3. **Single-digit SemVer components (`0..=9` only):**
   - Blinky `VersionCheck` packs major, minor, and patch into 4-bit nibbles (`VERSION_PACKED` in `crates/ember-core/src/ui.rs`), enforced by a compile-time `const _: () = assert!(...)` check.
   - Roll digits cleanly instead of exceeding `9` (e.g., `0.1.9` -> `0.2.0`, `0.9.9` -> `1.0.0`).
4. **EEPROM format versioning (`CONFIG_VERSION`):**
   - Bump `CONFIG_VERSION` in `crates/ember-core/src/config.rs` **only** when the 8-byte serialized `Config` wire layout changes in an incompatible way.
   - `ember-cli flash` inspects `CONFIG_MAGIC` (`EB 45`) and `CONFIG_VERSION`; incompatible versions require `--force-erase-nvram` so old records are cleanly reset rather than silently misinterpreted.
5. **User guide & docs sync:**
   - `docs/USER_GUIDE.typ` reads the version directly from `../Cargo.toml` (`toml("../Cargo.toml")`). Whenever UI behaviors, expected protections, timings, or versions change, update `docs/USER_GUIDE.typ`, `README.md`, `docs/SAFETY.md`, and `docs/BENCH_TESTING.md`, and recompile `docs/USER_GUIDE.pdf` with `typst compile`.

---

## 2. Independent Implementation, Naming, & Code Quality Rules

- **Independent `MIT OR Apache-2.0` policy:** Every line of code, ramp curve, timing constant, and driver implementation MUST be original work derived strictly from datasheets, bench measurements, and first principles. Never copy third-party code or include external firmware names or external firmware model-registry codes (physical hardware/IC/test-host provenance names such as driver or MCU designations are allowed where technically relevant). Keep board crates free of third-party/copyleft target or host-build dependencies.
- **Datasheet-aligned hardware identifiers:** Name MCU peripheral, register, bitfield, command, flag, and calibration identifiers after their official datasheet designations (e.g., `ATtiny1616` `DS40002204A`: `SIGROW.TEMPSENSE0`/`TEMPSENSE1`, `sigrow_gain`/`sigrow_offset`, `CPU.CCP` `CCP_IOREG`/`CCP_SPM`, `NVMCTRL` `CMD_WP`/`CMD_ER`/`CMD_ERWP`/`CMD_PBC`, `RSTCTRL` `BORF`/`WDRF`/`SWRF`/`SWRE`, `WDT` `PERIOD_*`) wherever doing so does not hurt readability.
- **Board naming & HWID scheme:**
  - Board crate/directory names follow `<driver>-<mcu>` (e.g., `boards/lume-x1-attiny1616`).
  - Hardware IDs (`HWID`) are 4 decimal digits (`1xxx` boost, `2xxx` buck / buck+FET, `3xxx` linear / FET+7135, `4xxx` multi-channel; e.g., `1001` = Lume-X1 ATtiny1616).
- **Safety & maintainability first:** Never remove safety guards, `SAFETY:` docs, readability, or test coverage to micro-optimize Flash bytes.
- **Strict workspace lints:** `rustfmt.toml`, `clippy.toml`, and `[workspace.lints]` (`clippy::pedantic`, `clippy::nursery`, `unwrap_used`/`expect_used`/`panic` = deny in non-test code, `undocumented_unsafe_blocks` / `missing_safety_doc` = deny) must pass with zero warnings.
- **Zero external runtime dependencies in core/HAL/board crates:** `ember-hal`, `ember-core`, and `boards/*/Cargo.toml` stay 100% zero-dependency `#![no_std]` cleanly without external crates (`ember-core`/`ember-hal` contain zero `unsafe`). Only the host tool `crates/ember-cli` uses permissive host crates (`clap`, `serial2`, `ratatui`, `crossterm`).

---

## 3. UI & Expected Behavior Invariants

Keep all user-facing behavior consistent across documentation, core state machine, and tests (`crates/ember-core/src/ui.rs`):

- **Everyday 1–4 click model (`Off` / `On` / `Lockout`):**
  - `Off -> 1C`: On at memorized level (`last_level`, `1..=117`, default `55` / `~0.72 W`).
  - `Off -> 1H`: Immediate Moonlight (`level 1`), holds `~0.34 s` (`22` ticks), then ramps up unconditionally to Ramp Ceiling (`117` / `~20 W`). Releasing before `~0.34 s` stays at Moonlight.
  - `On | Turbo -> 1C / 4C / 5C`: Memorize steady `On` level (`pre_turbo_level` when in `Turbo`, clamping to `1..=117`) and transition to `Off` (`1C`), `Lockout` (`4C`, `0.50 s` Red aux), or `SOS` (`5C`); flush EEPROM only after main emitter turns off cleanly.
  - `On -> 1H` / `2H`: **Unconditional** — `1H` always ramps Up (`1..=117`), `2H` always ramps Down (`117..=1`, from `On` or `Turbo`).
  - `Off | On -> 2C`: Enter Turbo (`level 136`, full `40 W`); `On | Turbo -> 2C` toggles between Turbo and previous On level (`pre_turbo_level`).
  - `On | Turbo -> 3C`: Toggle Smooth ↔ 5-Step Stepped (`[13, 39, 65, 91, 117]`, `0.50 s` / `32` ticks per step) with **1 crisp `125 ms` blink** (Smooth) or **2 crisp `125 ms` blinks** (Stepped).
  - `Lockout -> 4C`: Unlock to Off (`0.50 s` Green aux confirmation, **zero main-LED flash**).
  - `Lockout -> 1H`: Momentary Moonlight while held. All other clicks (`1C`, `2C`, `3C`, `5C`, `6C`, `7C`) are ignored in `Lockout` — config changes are strictly locked out.
  - `Off -> 6C`: Enter `AuxConfig` (`0.50 s` Cyan aux confirm), where `2C` cycles Aux Brightness (`Off -> Low -> High`, persisted) and `3C` cycles Aux Mode / Color (`Voltage -> Red -> Amber -> Green -> Cyan -> Blue -> Magenta -> White -> Rainbow`) with `~1.48 s` (`95`-tick) High preview (3× blink for Voltage, 6-color swirl for Rainbow, auto-bumping `Off -> Low`, persisted). `1C`/`1H` exits to `Off`; `4C` enters `Lockout`.
- **Diagnostics (`Off -> 3C`, repeating until `1C` Off):**
  - Mode cycle via `2C`: **Battery Voltage** (Voltage aux) → **Die Temperature °C** (`Amber` aux `>= 0 °C`, `Blue` aux `< 0 °C`) → **Firmware Version** (`Cyan` aux) → **Hardware ID** (`1001`, `Magenta` aux) → wrap.
  - Timing & brightness: `2.00 s` (`128`-tick) lead-in on `3C` entry & every `2C` switch; `2.00 s` pause between digits and around the repeat boundary; **3 rapid marker flashes (`~0.31 s`)** before each cycle; **level `19`** (`V055` Path 2, `~13.2 mW`) for all digits and markers; **`0.25 s` (`16`) CW dit** / `0.50 s` (`32`) intra-digit off for `1`–`9`; **`0.75 s` (`48`) `3:1` CW dah** for `0`.
  - Low-voltage / safe-bringup fallback: `1.00 s` (`64`-tick) Voltage-colored RGB aux display without energizing main LED when voltage blocks main turn-on under non-OVP / cool conditions.
- **SOS Distress Mode (`Off | On | Turbo -> 5C`, ignored in `Lockout` / `MomentaryMoon` / Diagnostics):**
  - Emits exact international CW prosign `···———···` at **Endurance level `64`** (`V055` Path 3, `~1.38 W` peak, `~3.98 s` / `255`-tick repeat pause), with **`2C` toggling High-Vis level `97`** (`~8.52 W` peak / `~1,120 lm`, **`2.00 s` / `128`-tick repeat pause**, clamping remaining pause `<= 2.00 s`) ↔ Endurance `level 64`: `0.25 s` (`16`) dits, `0.75 s` (`48`) dahs, `0.25 s` (`16`) intra-element gaps; `Low` Red RGB aux + `Low` button LED. Full thermal + LVP supervision remains active; `1C`/`1H` exits to `Off`, `4C` locks out.
- **USB-C OTG (`7C` from Off):** **Disabled by default** on `lume-x1-attiny1616` (`PA4` kept permanently LOW behind the opt-in `otg` Cargo feature) because Lume-X1 ATtiny1616 lacks VBUS-sense and dynamic `Rp`/DRP USB-C CC signaling. Keep OTG disabled on hardware without VBUS sensing.

---

## 4. Safety & Hardware Invariants (`lume-x1-attiny1616`, HWID `1001`)

- **MCU clock, MMIO & fuses (`boards/lume-x1-attiny1616/src/{regs.rs,crt0.rs,hw/power.rs}`):**
  - Strictly `5 MHz` (`20 MHz / 4`), verified live before arming interrupts; `RTC_PIT` runs at `64 Hz` Active (`CYC512` = `15.625 ms` fluid `1.83 s` ramp, `u8` covers up to `3.98 s` without `u16` timers) and `8 Hz` Standby (`CYC4096`).
  - Zero-dependency datasheet (`DS40002204A`) MMIO module (`src/regs.rs`) reading `ADC0.RESL` (`0x0610`) strictly before `ADC0.RESH` (`0x0611`) and enclosing SREG critical sections cleanly.
  - Target fuses: `BODCFG=0x5E` (`2.6 V`, `ENWAKE` + `125 Hz` sampled sleep), `WDTCFG=0x00`, `OSCCFG=0x02` (`OSCLOCK=0`), `TCD0CFG=0x00`, `SYSCFG0` `CRCSRC=NOCRC` (`0b11`) & `RSTPINCFG=UPDI` (`0b01`), `APPEND=0x00`, `BOOTEND=0x00`.
  - Boot debounced switch-release guard: if the e-switch is held/shorted at boot or fault reset, ignore input until a debounced release is observed.
- **UDR & Boost control (`crates/ember-hal/src/udr.rs`, `boards/lume-x1-attiny1616/src/{ramp.rs,supply.rs,hw/emitter.rs}`):**
  - Clear `PA4` & `PB3`, set `DAC=0` in `_start` before RAM init.
  - Cold boost start: `DAC=0` -> enable `PB3` -> wait `9 ms` -> bounded `V055` pilot (`<= 6`) -> progressive staging (`31, 68, 97, 98, 116`) with loaded-battery ADC verification.
  - All active UDR path/VREF transitions MUST use monotonic lower -> `15 us` settle -> raise (`execute_udr_transition`) without blanking `DAC0` to `0`. `boards/lume-x1-attiny1616/src/ramp.rs` uses bench-calibrated `1 : 100 : 11,200` Path 1/2/3 shunt ratios across `1..=136` levels (`2.7%` max quantization error, `0` forced bumps) placing Path 2 -> Path 3 at `level 46 -> 47`.
  - `2.5 V` VREF hysteresis (`< 3.25 V` off, `>= 3.35 V` rearm, boots `false`, 2 s backoff on sag rollback).
- **Thermal, LVP, & OVP (`crates/ember-core/src/safety.rs`):**
  - Soft thermal stepdown ceiling `50 °C` die (`35 °C` safe-bringup), `min_therm_level = 61` (`~1.1 W` on Lume-X1); cooldown hysteresis `<= 47 °C` with 3 progressive bands (`Band 1` gradual, `Band 2/3` immediate `-6`/`-12`). Discrete levels above `regulated_ceil` step down immediately with zero cooldown lockout. *Design & X1S bench correlation:* On cold `40 W` Turbo bursts, front MCPCB temperature beside the emitter leads the driver MCU die by `~20–25 °C`, peaking at **`~77 °C`** on X1S (safe for solder/junction limits) before Band 2/3 regulation pulls output down and settles the MCPCB into the **`~50 °C` range**.
  - Hard overtemperature 1-sample latch at `65 °C` die (`45 °C` safe-bringup) with ADC ISR `safe_kill_outputs()`, clearing idle non-fault aux feedback, and 4 fresh consecutive cool samples `<= 45 °C` (`<= 30 °C` safe-bringup) required to clear (`clear_thermal_latch`).
  - LVP: two-tier sag-adaptive power shedding — mild sag `< 3.15 V` (`8` fresh samples, `2.50 s` / `160`-tick cooldown) steps `-12` levels (`~50%` wattage cut); heavy sag `< 3.05 V` (`2` consecutive fresh samples before cutoff) bypasses cooldown and sheds `-24` levels (`~75–80%` wattage cut); `< 3.05 V` ×4 sustained cutoff, `< 2.95 V` ×2 immediate cutoff, `3.30 V` ×4 latch clear, `3.45 V` standby ceiling restore. On discrete DD FET boards (`regulated_ceil < max_level`), turn-on `< 3.45 V` caps to `regulated_ceil` and 2 consecutive samples `< 3.30 V` drop immediately to `regulated_ceil` without cooldown lockout until idle recovery `>= 3.45 V`.
  - OVP: `> 4.50 V` 2-sample cutoff, `<= 4.45 V` 4-sample rearm.
  - Dead/stale ADC sensors: missing battery (`None`) or stale (`>= 2 s`) latches cutoff; missing temp (`None`) derates immediately and latches hard fault at `3 s`.
- **EEPROM (`boards/lume-x1-attiny1616/src/hw/eeprom.rs`):** Wear-leveled 3-phase commit across `8 × 32 B` pages (`ER` marker -> `ERWP` body+CRC -> fresh battery check -> `WP` `0xC3` commit -> full-slot readback), skipping unchanged saves.

---

## 5. Mandatory Pre-Commit & Pre-Flash Verification Checklist

Run and observe passing results **after your final edit**:

1. **Formatting & strict Clippy (0 warnings):**
   ```sh
   cargo fmt --check
   cargo fmt --manifest-path boards/lume-x1-attiny1616/Cargo.toml --check
   cargo clippy --all-targets
   cargo clippy --manifest-path boards/lume-x1-attiny1616/Cargo.toml --all-targets
   ```
2. **Host unit & integration tests (0 warnings):**
   ```sh
   cargo test
   cargo test --manifest-path boards/lume-x1-attiny1616/Cargo.toml
   ```
3. **Full & safe-bringup AVR release builds (0 warnings, `< 16,384 B` Flash):**
   ```sh
   cargo run -p ember-cli -- build --safe-bringup
   cargo run -p ember-cli -- build
   ```
4. **ELF integrity check:** Automatically verified by `ember-cli build` (section bounds, `EMBER_BUILD_PROFILE`, 31 four-byte `jmp` vectors, and adjacent `OUT 0x34` + `ST Z` CCP write sequences).
5. **User manual compilation & visual check (whenever docs/UI/versions change):**
   ```sh
   typst compile --root . docs/USER_GUIDE.typ docs/USER_GUIDE.pdf
   ```
   Render pages to PNG with `typst compile --format png` and visually inspect every page when layout or content changes.

---

## 6. Hardware Flashing Protocol (`ember-cli`)

- **Always probe first on any new or unknown board:**
  ```sh
  cargo run -p ember-cli -- probe --port /dev/cu.usbserial-XXXX
  ```
  `ember probe` runs in a single UPDI transaction (preventing target resets between reads) and checks ATtiny1616 signature (`1E 94 21`), `sernum`, `BODCFG`, and `SYSCFG0` (`(syscfg0 & 0x0C) == 0x04` keeping UPDI active). If a factory-stock board has `fuse1/BODCFG=0x00`, pass `--program-bod-fuse` on the first `flash` (writes only `fuse1=0x5E`, never touching `SYSCFG0`).
- **Pin `--expect-sernum <HEX>` on every flash:** Avoids accidentally erasing/writing the wrong connected board (`--allow-any-sernum` exists for explicit single-board bench setups).
- **EEPROM handling:** `ember-cli flash` verifies any `--hex` image (bounds, `EMBER_BUILD_PROFILE` tag, 31 `JMP` vectors, and CCP sequences), inspects existing NVRAM slots in one probe pass, settles the serial port, and bundles flash + optional `BODCFG` + EEPROM preserve/erase cleanly, refusing to overwrite incompatible slot versions unless `--force-erase-nvram` is passed.
- **Interrupted flash recovery:** If UPDI contact slips mid-flash, do **not** insert a battery or apply main power until a clean retry succeeds.
