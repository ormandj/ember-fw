# Contributing to Ember (`ember-fw`)

Thank you for contributing to Ember! To keep the project safe for high-power hardware, cleanly dual-licensed under **MIT OR Apache-2.0**, and maintainable on tiny 8-bit MCUs, please follow the guidelines below.

---

## Independent Implementation & Licensing Policy (Strict)

- All Ember code, ramp tables, timing constants, documentation, and board drivers are dual-licensed under **MIT OR Apache-2.0** ([LICENSE-MIT](LICENSE-MIT) / [LICENSE-APACHE](LICENSE-APACHE)).
- **Contribution terms:** Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in Ember by you, as defined in the Apache-2.0 license, shall be dual licensed as above (`MIT OR Apache-2.0`), without any additional terms or conditions.
- **Never copy, port, or derive code or lookup tables from GPL/copyleft or incompatible firmware repositories**, and never include external firmware names or external firmware model-registry codes. (Physical hardware, IC, and test-host provenance names—such as driver or MCU designations—are permitted where technically relevant.)
- Derive new drivers strictly from component **datasheets**, schematics, bench measurements, and first-principles physics (e.g. Stevens power curves, datasheet ADC equations).
- Keep `crates/ember-hal`, `crates/ember-core`, and all `boards/*` crates free of external or copyleft target/build dependencies (`#![no_std]` zero-dependency target builds). Host crates in `crates/ember-cli` must use permissive licenses compatible with `MIT OR Apache-2.0`.

---

## Development Environment

- **Rust Toolchain:** Pinned to `1.100.1` via [`rust-toolchain.toml`](rust-toolchain.toml) (`rustfmt`, `clippy`, `rust-src`, `llvm-tools`).
- **Hardware Flashing (optional):** `avrdude` (`>= 7.x` / `8.x` with `serialupdi` support) for `ember-cli probe` and `ember-cli flash`.
- **Manual Compilation (optional):** `typst` (`0.15.1`+) for compiling `docs/USER_GUIDE.typ` to `docs/USER_GUIDE.pdf`, plus `pdffonts` (`poppler`) to verify only open-licensed fonts are embedded.

You can test UI changes, safety curves, and state transitions without hardware using the built-in 64 Hz terminal simulator:

```sh
cargo run -p ember-cli -- sim
```

---

## Code Quality & Safety Standards

- **Zero `unsafe` in Core & HAL:** `crates/ember-hal` and `crates/ember-core` contain zero `unsafe` code.
- **Documented `unsafe` in Board Crates:** Every `unsafe` block and `unsafe fn` in `boards/*` must carry an accurate `// SAFETY:` comment or `# Safety` doc section (enforced by `#![deny(clippy::undocumented_unsafe_blocks)]` and `#![deny(clippy::missing_safety_doc)]`).
- **Workspace Lints:** Both root and board manifests deny `clippy::all`, `clippy::pedantic`, `clippy::nursery`, `unwrap_used`, `expect_used`, `panic`, `todo`, `unimplemented`, and `dbg_macro` in non-test code.
- **Formatting:** Enforce [`rustfmt.toml`](rustfmt.toml) across both the root workspace and board crates.
- **Datasheet-Aligned Hardware Identifiers:** Name MCU peripheral, register, bitfield, command, flag, and calibration identifiers after their official datasheet designations (e.g., `SIGROW.TEMPSENSE0`/`TEMPSENSE1`, `sigrow_gain`/`sigrow_offset`, `CPU.CCP`, `NVMCTRL` `CMD_*`, `RSTCTRL` `BORF`/`WDRF`/`SWRF`, `WDT` `PERIOD_*`) wherever doing so does not hurt readability.

---

## Board Naming, Hardware IDs (`HWID`), & Versioning

See [`docs/PORTING.md`](docs/PORTING.md) for the complete board porting walkthrough. Summary invariants:

1. **Board directory & crate naming:** `<driver>-<mcu>` (for example, `boards/lume-x1-attiny1616`).
2. **4-digit Hardware IDs (`HWID`):** Assigned by driver topology family so Diagnostics `HwidCheck` remains unmistakable:
   - `1xxx`: Boost drivers (`1001` = Lume-X1 40W ATtiny1616)
   - `2xxx`: Buck and buck+FET drivers (`2001` = reserved for planned buck+FET `AVR32DD20` target)
   - `3xxx`: Linear / FET+7135 drivers
   - `4xxx`: Multi-channel / tint-ramping drivers
3. **Versioning (`MAJOR.MINOR.PATCH`):**
   - Each component MUST remain a single decimal digit `0..=9` (enforced at compile time for CW `VersionCheck` blink-out).
   - Keep `Cargo.toml` (`[workspace.package].version`) and every `boards/*/Cargo.toml` synchronized, and refresh lockfiles offline:
     ```sh
     cargo update --offline
     cargo update --offline --manifest-path boards/lume-x1-attiny1616/Cargo.toml
     ```
   - Bump `CONFIG_VERSION` in `crates/ember-core/src/config.rs` only when the serialized 8-byte NVRAM layout changes incompatibly.

---

## Mandatory Local Checks Before Opening a PR

Run all checks after your final edit and verify zero warnings and zero failures:

1. **Format check:**
   ```sh
   cargo fmt --check
   cargo fmt --manifest-path boards/lume-x1-attiny1616/Cargo.toml --check
   ```
2. **Strict Clippy lints:**
   ```sh
   cargo clippy --all-targets
   cargo clippy --manifest-path boards/lume-x1-attiny1616/Cargo.toml --all-targets
   ```
3. **Host unit & integration test suites:**
   ```sh
   cargo test
   cargo test --manifest-path boards/lume-x1-attiny1616/Cargo.toml
   ```
4. **AVR release builds & ELF/HEX verification (`< 16,384 B` Flash):**
   ```sh
   cargo run -p ember-cli -- build --safe-bringup
   cargo run -p ember-cli -- build
   ```
5. **Documentation & Manual Sync (when UI, safety thresholds, or versions change):**
   - Update `README.md`, `AGENTS.md`, `CHANGELOG.md`, `docs/BENCH_TESTING.md`, `docs/SAFETY.md`, and `docs/USER_GUIDE.typ`.
   - Recompile `docs/USER_GUIDE.pdf` with `typst compile --root . docs/USER_GUIDE.typ docs/USER_GUIDE.pdf`.
   - Confirm only open-licensed fonts (`PT Sans`, `PT Mono`, `Libertinus Serif`, `DejaVu Sans Mono`) are embedded using `pdffonts docs/USER_GUIDE.pdf`, and visually inspect rendered pages.
