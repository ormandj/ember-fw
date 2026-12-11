# Ember (`ember-fw`)

An **independent, Rust-native (`#![no_std]`)**, dual-licensed (**MIT OR Apache-2.0**) open firmware for flashlights, headlamps, and lanterns — built around an intuitive 1–4 click everyday UI, defense-in-depth hardware safety protections, zero external target crate dependencies, and hardware-agnostic HAL traits.

> **Important Hardware Safety Notice:** High-power Li-ion flashlights (up to `40 W`) can cause burns, cell damage, or fire if misconfigured. Always test new builds or hardware ports with `--safe-bringup` on a current-limited bench power supply before inserting an unprotected Li-ion cell, and **never** apply battery power after an interrupted UPDI flash until a complete, verified flash succeeds. See [docs/SAFETY.md](docs/SAFETY.md) and [docs/BENCH_TESTING.md](docs/BENCH_TESTING.md).

---

## What Is Ember?

Ember is a firmware and host-tooling workspace written in Rust from the ground up for 8-bit AVR microcontrollers (and future MCU targets) used in enthusiast and utility flashlights.

- **Pure `#![no_std]` Rust on Target, Zero External Crates:** `ember-hal`, `ember-core`, and `boards/lume-x1-attiny1616` have **zero external runtime or build dependencies** (`0` crates in `boards/lume-x1-attiny1616/Cargo.lock`), and `ember-hal` + `ember-core` contain **zero `unsafe` code**. Board register definitions (`regs.rs`) and startup (`crt0.rs` + `memory.x`) derive directly from MCU datasheets (`ATtiny1616` `DS40002204A`).
- **Built Without `avr-gcc`:** `ember-cli build` compiles directly with `rustc` (`avr-none`, `-Z build-std=core`, `rust-lld`), verifies `.text` / `.rodata` / `.data` / `.bss` bounds, checks all 31 four-byte `JMP` interrupt vectors, verifies every 4-cycle CCP (`OUT 0x34` + `ST Z`) sequence in the emitted machine code, verifies the `EMBER_BUILD_PROFILE` tag, and emits `.elf` and Intel `.hex`.
- **Interactive 64 Hz Simulator (`ember-cli sim`):** Try the complete UI state machine, thermal throttling, LVP/OVP cutoffs, diagnostics blink-outs, SOS, and NVRAM persistence right in your terminal (real-time `ratatui` TUI with sparklines + event log, or `--repl` for scripted/headless sessions) without any hardware attached.
- **Safety-First UPDI Workflow (`ember-cli probe` / `flash`):** Single-session UPDI probing checks chip signature, `SERNUM`, `BODCFG` brownout fuse, and `SYSCFG0` (`RSTPINCFG = UPDI`) before touching flash, pins flashes with `--expect-sernum`, backs up/preserves compatible wear-leveled EEPROM slots, and refuses incompatible NVRAM versions unless `--force-erase-nvram` is explicitly passed.
- **Defense-in-Depth Runtime Supervision:** Hardware ISR hard-overtemp output kill (`__isr_adc0`), 3-band soft thermal regulation, two-tier sag-adaptive LVP + OVP + stale/missing sensor latches, glitch-free UDR gear transitions (`lower -> 15 µs settle -> raise` with zero `DAC = 0` blanking), boot held-switch guard, and 3-phase atomic wear-leveled EEPROM commits (`8 × 32 B` pages with dual CRC-8).

---

## Everyday UI (Everything Fits in 1–4 Clicks)

| Gesture | From **Off** | While **On** | In **Lockout** |
|---|---|---|---|
| **1C** | Turn on at memorized level (default `55` / `~0.72 W`) | Save level & turn off | — *(ignored)* |
| **1H** | **Moonlight** (`level 1`); hold `> 0.34 s` to ramp up | **Ramp Up** (unconditional, up to `117`) | **Momentary Moonlight** (while held) |
| **2C** | **Turbo** (`level 136`, full `40 W`) | Toggle **Turbo** ↔ previous level | — *(ignored; safe in pocket)* |
| **2H** | — | **Ramp Down** (unconditional, from On or Turbo) | — *(ignored)* |
| **3C** | **Diagnostics** (`Battery → 2C Temp → 2C Version → 2C HWID`) | Toggle **Smooth** (`1` blink) ↔ **5-Step** (`2` blinks; `13, 39, 65, 91, 117`) | — *(ignored; safe in pocket)* |
| **4C** | **Lockout** (`0.50 s` Red aux) | Save level, cut main & **Lockout** (`0.50 s` Red aux) | **Unlock** to Off (`0.50 s` Green aux, zero main flash) |
| **5C** | **SOS Distress** (`···———···`; `2C` Endurance `64` ↔ High-Vis `97`) | Save level, cut main & start **SOS** | — *(ignored; safe in pocket)* |
| **6C** | **Aux Config** (`0.50 s` Cyan; `2C` Brightness, `3C` Mode/Color, `1C` Exit) | — | — *(ignored; safe in pocket)* |
| **7C** | USB-C OTG host *(disabled by default behind opt-in `otg` feature)* | — | — *(ignored; safe in pocket)* |

For the full illustrated visual flowchart, CW blink-out decoding guide, aux color legend, and electrical timing reference, see the 4-page **[User Manual (PDF)](docs/USER_GUIDE.pdf)** ([Typst source](docs/USER_GUIDE.typ)).

---

## Supported Hardware & Naming Scheme

Ember uses canonical `<driver>-<mcu>` board crate names and 4-digit family `HWID` codes (`1xxx` boost, `2xxx` buck / buck+FET, `3xxx` linear / FET+7135, `4xxx` multi-channel):

| HWID | Board Crate | Driver / MCU | Status |
|---|---|---|---|
| `1001` | [`boards/lume-x1-attiny1616`](boards/lume-x1-attiny1616) | Loneoceans Lume-X1 40W boost (`ATtiny1616`) | Verified release build (`16,324 / 16,384 B` full, `12,794 / 16,384 B` safe-bringup, `20 / 1,536 B` SRAM + `512 B` stack reserve, zero external crates) |
| `2001` | *(planned)* | Buck + discrete DD FET + RGB aux (`AVR32DD20`) | HAL & core guards ready (`regulated_ceil`, DD FET thermal + voltage-sag preemption, `next_ramp_level`, `BatteryLimits`) |

---

## Workspace Architecture

```text
ember-fw/
├── crates/
│   ├── ember-hal/             # #![no_std] HAL traits, BatteryLimits, UDR transition sequencer, NVRAM slot codec
│   ├── ember-core/            # #![no_std] UI state machine, button decoder, CW/SOS, thermal/LVP/OVP safety
│   └── ember-cli/             # Host AVR builder, ELF/HEX verifier, 64 Hz TUI simulator, UPDI probe/flasher
├── boards/
│   └── lume-x1-attiny1616/    # Zero-dep bare-metal ATtiny1616 board crate (HWID 1001), datasheet MMIO + crt0
└── docs/
    ├── USER_GUIDE.typ / .pdf  # 4-page illustrated User Manual & Technical Reference
    ├── SAFETY.md              # Layered protection model, unsafe audit, and provenance
    ├── BENCH_TESTING.md       # 8-step hardware bench qualification & calibration measurements
    └── PORTING.md             # Guide for porting Ember to a new driver/MCU board crate
```

---

## Getting Started

### Prerequisites

- **Rust toolchain `1.100.1`** — pinned automatically via [`rust-toolchain.toml`](rust-toolchain.toml) (includes `rustfmt`, `clippy`, `rust-src`, and `llvm-tools`).
- **`avrdude`** *(only needed when probing/flashing physical hardware via SerialUPDI)*.
- **`typst`** *(optional, only needed if editing and recompiling `docs/USER_GUIDE.typ`)*.

### 1. Try Ember Without Hardware (64 Hz Simulator)

```sh
# Launch the interactive real-time 64 Hz TUI simulator
cargo run -p ember-cli -- sim

# Or force the line-oriented REPL (useful for piped/headless runs)
cargo run -p ember-cli -- sim --repl
```

TUI controls: `[1-6]` click macro · `[h]` toggle hold · `[Space]` press/hold · `[↑/↓ or j/k]` ±2 °C · `[←/→ or [/]]` ±50 mV · `[p]` pause · `[.]` single-step · `[r]` reboot (tests NVRAM reload) · `[q/Esc]` quit.

### 2. Run Formatting, Lints, and Tests

```sh
cargo fmt --check
cargo fmt --manifest-path boards/lume-x1-attiny1616/Cargo.toml --check

cargo clippy --all-targets
cargo clippy --manifest-path boards/lume-x1-attiny1616/Cargo.toml --all-targets

cargo test
cargo test --manifest-path boards/lume-x1-attiny1616/Cargo.toml
```

### 3. Build Verified AVR Firmware Images

```sh
# Safe bring-up build (caps at level 31 / V055 only, 35 °C/45 °C limits, NVRAM save disabled)
cargo run -p ember-cli -- build --safe-bringup

# Full 40 W release build (emits target/ember-lume-x1-attiny1616.{elf,hex})
cargo run -p ember-cli -- build
```

*(Note: USB-C OTG host mode `7C` is compiled out by default because Lume-X1 ATtiny1616 hardware lacks VBUS sensing and dynamic USB-C `Rp`/DRP signaling. Pass `--otg` only if you understand the hardware risk.)*

### 4. Probe & Flash Hardware via SerialUPDI

```sh
# 1. List detected serial ports (highlights likely SerialUPDI adapters)
cargo run -p ember-cli -- ports

# 2. Read-only single-session probe (signature, SERNUM, fuses, EEPROM)
#    (`--port` may be omitted if exactly one likely SerialUPDI adapter is connected)
cargo run -p ember-cli -- probe --port /dev/cu.usbserial-XXXX

# 3. Dry-run safe bring-up flash using the SERNUM reported by `probe`
cargo run -p ember-cli -- flash --port /dev/cu.usbserial-XXXX --expect-sernum <HEX> --safe-bringup --dry-run

# 4. Flash safe bring-up first (add `--program-bod-fuse` if `probe` reported `BODCFG: NEEDS UPDATE`)
cargo run -p ember-cli -- flash --port /dev/cu.usbserial-XXXX --expect-sernum <HEX> --safe-bringup

# 5. After verifying safe bring-up on a current-limited bench supply, flash full 40 W firmware
cargo run -p ember-cli -- flash --port /dev/cu.usbserial-XXXX --expect-sernum <HEX>
```

---

## Documentation

- **[User Manual (PDF)](docs/USER_GUIDE.pdf)** ([Typst source](docs/USER_GUIDE.typ)) — Quick-reference gestures, state flowchart, diagnostics CW decoder, SOS modes, and technical envelope diagrams.
- **[Safety Architecture (`docs/SAFETY.md`)](docs/SAFETY.md)** — Thermal/LVP/OVP/ISR protections, UDR transition sequencing, and complete `unsafe` audit.
- **[Bench Testing Guide (`docs/BENCH_TESTING.md`)](docs/BENCH_TESTING.md)** — Pre-flash probe, 8-step bench qualification, and verified Lume-X1 shunt/thermal measurements.
- **[Board Porting Guide (`docs/PORTING.md`)](docs/PORTING.md)** — How to implement a new `<driver>-<mcu>` board crate on `ember-hal`.
- **[Contributing (`CONTRIBUTING.md`)](CONTRIBUTING.md)** · **[Security & Safety Policy (`SECURITY.md`)](SECURITY.md)** · **[Changelog (`CHANGELOG.md`)](CHANGELOG.md)** · **[Code of Conduct (`CODE_OF_CONDUCT.md`)](CODE_OF_CONDUCT.md)**

---

## Versioning

Ember uses 3-digit SemVer (`MAJOR.MINOR.PATCH`, currently `v0.2.5`), where each component stays within `0..=9` so Diagnostics `VersionCheck` encodes all three digits cleanly in CW. Persistent NVRAM format compatibility is tracked independently via `CONFIG_VERSION` (currently `v2`; pass `--force-erase-nvram` once when upgrading from an older incompatible slot format).

---

## Prior Art & Acknowledgements

- **Hardware & Datasheets:** Support for `lume-x1-attiny1616` (`HWID 1001`) is built from Microchip `ATtiny1616` datasheet specifications (`DS40002204A`), the Loneoceans Lume-X1 40W UDR boost driver hardware architecture, and direct bench measurements across hardware units.
- **Interaction Conventions:** Ember's single-button click/hold gesture family (`1C` on/off, `1H` moonlight/ramp, `2C` turbo, `3C` battery check / ramp-style toggle, `4C` lockout) builds on conventions widely used across modern enthusiast flashlights, including Selene ToyKeeper's Anduril (`GPL-3.0-or-later`). Ember is an independent Rust codebase containing no upstream source code, tables, or binary artifacts.

---

## License

Dual-licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT License ([LICENSE-MIT](LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in Ember by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
