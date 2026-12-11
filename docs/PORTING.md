# Porting Ember to a New Board (`<driver>-<mcu>`)

Ember cleanly separates hardware-independent UI/safety logic (`crates/ember-core`), abstract driver interfaces (`crates/ember-hal`), and target-specific MCU/power-stage crates (`boards/<driver>-<mcu>`). This guide walks through adding a new board crate.

---

## 1. Choose a Board ID & Hardware ID (`HWID`)

1. **Board Directory & Crate Name:** Use `<driver>-<mcu>` (for example, `boards/lume-x1-attiny1616`).
2. **Assign a Unique 4-Digit `HWID`:** By driver topology family:
   - `1xxx`: Boost drivers (`1001` = Lume-X1 40W `ATtiny1616`)
   - `2xxx`: Buck and buck+FET drivers (`2001` = reserved for planned buck+FET `AVR32DD20`)
   - `3xxx`: Linear / FET+7135 drivers
   - `4xxx`: Multi-channel / tint-ramping drivers

Each digit of `HWID` must be `0..=9` so Diagnostics `HwidCheck` can blink it in CW.

---

## 2. Create the Board Crate (`boards/<driver>-<mcu>/`)

Keep board crates `#![no_std]` with **zero external runtime or build-time dependencies** (only `ember-hal` and `ember-core` as path dependencies), and derive all register maps (`regs.rs`), fuse assumptions, and ADC formulas strictly from the MCU datasheet and board schematics/measurements.

### Required Files
- `Cargo.toml` — Match `[package].version` to `[workspace.package].version` in root `Cargo.toml`; include `safe-bringup` feature and `[lints]` matching the workspace; add `[profile.release]` (`opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`).
- `memory.x` & `build.rs` — Exact Flash/SRAM bounds and stack reserve assertions for your MCU.
- `src/crt0.rs` — Reset vector table, `_start` initializing `SP` and immediately driving emitter/power pins LOW before RAM init, CCP/register helpers, `safe_kill_outputs()`, and `__unexpected_isr` / `#[panic_handler]` hard-fault reset trap.
- `src/regs.rs` — Datasheet MMIO addresses, bitmasks, atomic 16-bit register accessors, and `irq::free` critical sections (with host unit tests verifying addresses against the datasheet).
- `src/ramp.rs` — Physics-derived brightness curve (`1..=136` or board `max_level`) with host tests proving formula reproduction and spike-free transitions.
- `src/hw/` — Implementations of `ember_hal` traits:
  - `MainEmitter` (`off`, `set_level`, `gradual_step`, `supervise`, `is_output_active`, and `next_ramp_level` if gears are voltage-gated)
  - `AuxLeds` (`set_standby`, `set_button`)
  - `Sensors` (`switch_pressed`, `battery_reading`, `battery_display_mv`, `temp_reading` with wrapping `seq` counters)
  - `PowerControl` (`set_powerbank_host`, `powerbank_host_enabled` — keep disabled by default if VBUS sensing / USB-C CC signaling is absent)
  - `Nvram` (`load`, `save` using `ember_hal::nvram_slot` 14-byte framed slots or equivalent wear-leveled atomic commits)
  - `Board` (`capabilities`, `hw_id`, `reset_was_fault`, `take_hw_overtemp_trip`, `clear_thermal_latch`, `refresh_sensors`, `sleep`)

### Mandatory Hardware Invariants
- **Build Profile Tag:** Embed a 16-byte static `EMBER_BUILD_PROFILE` in `.rodata.EMBER_BUILD_PROFILE` matching `BoardSpec::expected_profile_tag()` (e.g., `b"EMBR:<HWID>:SAFE  "` / `"FULL  "` / `"OTGFUL"`).
- **ISR Hard Overtemp:** If the ADC ISR reads `>= therm_hard_trip_c`, call `safe_kill_outputs()` immediately inside the ISR and set a latch cleared only after `ember-core` observes 4 cool samples (`clear_thermal_latch`).
- **Discrete Direct-Drive FET Boards (`regulated_ceil < max_level`):** Set `regulated_ceil` accurately in `BoardCapabilities` and populate `BatteryLimits::{dd_fet_sag_mv, dd_fet_rearm_mv}`. `ember-core` automatically caps turn-on `< dd_fet_rearm_mv`, drops DD FET on 2 consecutive active samples `< dd_fet_sag_mv`, and preempts DD FET thermally without cooldown lockout.

---

## 3. Register the Board in `ember-cli`

In [`crates/ember-cli/src/boards.rs`](../crates/ember-cli/src/boards.rs):

1. Define a new `pub(crate) const <BOARD>: BoardSpec` with exact MCU signature, `avrdude_part`, Flash/EEPROM/SRAM budgets, `target_bodcfg`, `profile_prefix`, and UI/ramp constants.
2. Add `&<BOARD>` to `BOARDS`.
3. Update ELF/HEX verification in `crates/ember-cli/src/image.rs` if the new MCU has a different vector count, instruction set, or CCP opcode pattern.

---

## 4. Verify on Host & Bench Hardware

1. Run all host checks (`cargo fmt --check`, `cargo clippy --all-targets`, `cargo test`) on both the workspace and the new board crate.
2. Build `--safe-bringup` and full images via `cargo run -p ember-cli -- build --board <driver>-<mcu>`.
3. Test the UI and safety curves in `cargo run -p ember-cli -- sim --board <driver>-<mcu>`.
4. On hardware, always `probe` first, then flash `--safe-bringup` on a current-limited bench supply (`<= 1 A` initially) before graduating to full-power tests following [`docs/BENCH_TESTING.md`](BENCH_TESTING.md).

---

## License

Dual-licensed under `MIT OR Apache-2.0` (see [LICENSE-MIT](../LICENSE-MIT) and [LICENSE-APACHE](../LICENSE-APACHE)).
