# Ember Safety Architecture & Hardware Provenance

Ember enforces safety invariants in two layers: hardware-agnostic policies in `ember-core` (`#![no_std]`) and direct, zero-dependency MCU fail-safes in each board crate under `MIT OR Apache-2.0`.

## 1. Layered Protection Model (`lume-x1-attiny1616`, HWID `1001`)

- **Zero-Dependency Datasheet MMIO & Reset Guard (`src/regs.rs`, `src/crt0.rs`, `src/hw/power.rs`):**
  - `src/regs.rs` encodes the verified `ATtiny1616` (`DS40002204A`) register addresses and bitfields directly (reading `ADC0.RESL` before `ADC0.RESH` per `DS40002204A` §7.5.6 and managing `SREG` critical sections in `regs::irq`), leaving **zero external crates** in `boards/lume-x1-attiny1616/Cargo.lock`.
  - `_start` immediately clears `TCD0.CTRLA` & `TCD0.FAULTCTRL` (under CCP) and drives boost (`PB3`), OTG (`PA4`), `DAC0`, UDR paths, and aux outputs LOW before RAM initialization.
  - `LumeX1Board::init()` sets `5 MHz` (`OSC20M / 4`, in-spec down to `1.8 V`) and validates `WDTCFG`, `BODCFG` (`2.6 V`), `OSCCFG` (`OSCLOCK = 0`), `TCD0CFG`, `SYSCFG0`, `APPEND`, `BOOTEND`, and `RTC_PIT` sync before enabling interrupts; invalid fuse/clock state enters `halt_fault_polled()`.
  - `ButtonDecoder` requires a debounced switch release after boot or fault reset before arming gestures.
- **Timing, ADC, & Aux Engineering Rationale:**
  - **`64 Hz` Active / `8 Hz` Standby (`RTC_PIT` `CYC512` / `CYC4096`):** Only power-of-two `32.768 kHz` dividers exist on `ATtiny1616` (`CYC256` = `128 Hz` doubles wakeups and forces 16-bit timers for `2–4 s` pauses; `CYC1024` = `32 Hz` adds click-debounce latency and choppy ramping), making `64 Hz` optimal (`~1.83 s` full ramp across `117` levels, `> 95%` `Idle` sleep per tick, `u8` timers up to `3.98 s`). `PowerDown` disables `RTC_PIT` completely when aux/fault sleep allows; `8 Hz` standby updates Rainbow/Voltage aux cleanly with negligible MCU overhead (`~1–2 µA` vs `~40–100 µA` aux LED current).
  - **Low-Current Aux Drive:** `AuxLeds` preloads `OUT` before switching `DIR` and uses internal `~35 kΩ` GPIO pull-ups (`PINCTRL.PULLUPEN`) for `Low` standby brightness so aux LEDs remain visible overnight at microamp draw; `PowerDown` sleep engages when `AuxBrightness::Off`.
  - **ADC Acquisition & Smoothing:** Alternating single-shot `ACC4` conversions use `CLK_PER / 8` (`625 kHz`), `DLY32` stabilization, `SAMPLEN=4` (`VDD` vs `1.5 V` intref) and `SAMPLEN=22` (`TEMPSENSE` vs `1.1 V` intref, meeting datasheet sample-hold time), discarding sample #1 after every mux change. Protection evaluates raw readings while display uses a `3/4 old + 1/4 new` IIR filter (`VDD`) and quarter-weight IIR filter (`TEMPSENSE`).
- **Boost & UDR Sequencing (`crates/ember-hal/src/udr.rs`, `src/hw/emitter.rs`, `src/ramp.rs`, `src/supply.rs`):**
  - Cold boost start establishes `DAC0 = 0`, asserts `PB3`, waits `9 ms` nominal (`>= 8.55 ms` across oscillator tolerance for boost soft-start settle), tests a `V055` pilot (`<= 6`), and stages progressive loads (`31`, `68`, `97`, `98`, `116`) with loaded ADC verification.
  - Active UDR gear transitions sequence strictly monotonic `lower -> 15 us settle -> raise` without blanking `DAC0` to `0`. Across `1..=136` Stevens `p = 5.0` levels (`2.7%` max DAC quantization error, `0` forced bumps), relative path gains (`1 : 100 : 11,200`) are bench-calibrated from `4.0 V` / `4.2 V` DP832 supply measurements across two Lume-X1 units (`4–5 mA` quiescent, `~1.8%` Path 3 slope agreement, `-1.0` to `-5.2 mV` normal `ATtiny1616` DAC/op-amp zero-offset spread), placing `Path 2 -> Path 3` at `level 46 -> 47` (`V055 DAC 11`).
  - `2.50 V` VREF (`V250`) boots locked out, requires `< 3.25 V` off / `>= 3.35 V` rearm hysteresis, and imposes `~2 s` backoff on sag rollback.
- **LVP, OVP, DD FET Sag, & Stale Voltage Guard (`crates/ember-core/src/safety.rs`):**
  - Thresholds account for ATtiny1616 internal `1.5 V` VREF `±5%` tolerance around a nominal `1S Li-ion` cell: mild sag stepdown `< 3.15 V` (`8` fresh samples, `-12` levels = `~50%` wattage cut every `2.50 s`), heavy sag rescue `< 3.05 V` (`2` consecutive fresh samples before cutoff, bypassing cooldown for `-24` levels = `~75–80%` wattage cut), sustained cutoff `< 3.05 V` (`×4`), 2-sample critical cutoff `< 2.95 V`, 2-sample OVP `> 4.50 V`, 4-sample rearm `3.30..=4.45 V`, ceiling restore `>= 3.45 V`, and `2 s` stale / `0.25 s` missing-sensor cutoff.
  - On boards with a discrete direct-drive FET (`regulated_ceil < max_level`, e.g. Lume10), turning on below `3.45 V` (`dd_fet_rearm_mv`) or missing battery caps output at `regulated_ceil`, and 2 consecutive active samples `< 3.30 V` (`dd_fet_sag_mv`) drop immediately back to `regulated_ceil` and lock out the DD FET until idle recovery `>= 3.45 V` without delaying regulated-stage LVP stepdown.
- **Thermal Regulation & ISR Trip (`src/hw/adc.rs`, `crates/ember-core/src/safety.rs`):**
  - Soft throttling above `50 °C` MCU die (`35 °C` in `safe-bringup`), regulating down to `min_therm_level = 61` (`~1.1 W` continuous output on Lume-X1) and immediately preempting discrete DD FET (`current_target > regulated_ceil`) without cooldown lockout when `regulated_ceil < max_level`.
  - 1-sample hard overtemperature cutoff at `65 °C` (`45 °C` in `safe-bringup`) executes `safe_kill_outputs()` directly inside `__isr_adc0`, latches `HARD_TEMP_LATCHED`, and requires 4 consecutive cool readings (`<= 45 °C` / `<= 30 °C`) before clearing.
  - **Thermal Design Decisions & Bench Correlation:** During cold `40 W` Turbo bursts, copper MCPCB temperature beside the LED leads the ATtiny1616 die on the driver PCB by `~20–25 °C`. Keeping the die soft ceiling at `50 °C` (with `<= 47 °C` release hysteresis and 3 progressive bands: `Band 1` gradual `-4`/`-2` per `0.75 s`, `Band 2` `+4 °C` immediate `-6`, `Band 3` `+8 °C` immediate `-12`) intentionally allows short full-power Turbo bursts without nuisance early stepdowns, while ramping aggressively as heat soaks the driver. On `lume-x1-attiny1616` X1S bench hardware (`40 W` cold Turbo with a thermocouple mounted beside the emitter), the front MCPCB peaked at **`77 °C`** (well within typical `85–105 °C` solder-point / `150 °C` junction ratings) before Band 2/3 throttling rapidly dropped output and settled head/MCPCB temperatures into the **`~50 °C` range**.
  - **Physical Caveat:** The ATtiny1616 internal sensor measures MCU die temperature, which can lag emitter/MCPCB/head heating during rapid high-wattage bursts. Correlate with an external thermocouple on bench hardware.
- **Atomic Wear-Leveled EEPROM (`crates/ember-hal/src/nvram_slot.rs`, `src/hw/eeprom.rs`):**
  - 3-phase commit across `8 × 32 B` pages (`ER` marker -> `ERWP` body + dual CRC-8 -> fresh battery check -> `WP` `0xC3` marker + byte-by-byte readback), never executed while the main emitter or OTG is active.

## 2. Complete `unsafe` Inventory (`boards/lume-x1-attiny1616/src/`)

`crates/ember-hal` and `crates/ember-core` contain **zero `unsafe` code** (`#[forbid(unsafe_code)]`-compatible pure `#![no_std]`). Every `unsafe` block in the board crate is documented via `// SAFETY:` comments (enforced by `#![deny(clippy::undocumented_unsafe_blocks)]` and `#![deny(clippy::missing_safety_doc)]`):

| Module | `unsafe` Responsibility | Safety Invariant Enforced |
|---|---|---|
| `src/regs.rs` | Datasheet MMIO `read8`/`write8`/`modify8`, `adc0_read_res()` (`RESL` before `RESH`), and `SREG`-preserving `irq::{disable,enable,free}` | Valid static `ATtiny1616` (`DS40002204A`) addresses (`>= 0x0005`), compiler memory fences across critical sections, and strict 16-bit `TEMP` latch read order. |
| `src/crt0.rs` | `_start` startup ASM, `memcpy`/`memset`, CCP 4-cycle inline asm (`ccp_write_raw`), `sbi`/`cbi`/`in` VPORT bit ops, `safe_kill_outputs()`, `poll_addr_bits`, `__unexpected_isr` | Runs single-core with IRQs disabled or inside `irq::free`; addresses strictly target static ATtiny1616 MMIO/VPORT offsets with zero Rust aliasing references to bit-banged ports. |
| `src/hw/mod.rs` | `IrqCell<T>` (`get_raw`/`set_raw`), `VPORTA` PA4 OTG bit clear/set/read, `HARD_TEMP_LATCHED` / `HARD_TEMP_TRIP_EVENT` sync, `__isr_portc`, `__isr_rtc_pit` | Single-core AVR non-nested ISR discipline: all foreground accesses run inside `irq::free`; ISRs run with hardware `SREG.I = 0`. |
| `src/hw/adc.rs` | `SIGROW` factory temp calibration read, `ADC0` single-shot/async register init, `__isr_adc0` hard overtemp `safe_kill_outputs()` | Single-core critical-section isolation of ADC state cells; ISR clears interrupt flags and latches fault flags atomically. |
| `src/hw/aux.rs` | Direct `PORTB`/`PORTC` `PINCTRL`, `OUTSET`/`OUTCLR`, `DIRSET`/`DIRCLR` writes via `port::PORTB_BASE` / `PORTC_BASE` | Runs inside `irq::free`; indices masked `0..=3` strictly map to `PC0`, `PB0`, `PB1`, `PC1`. |
| `src/hw/eeprom.rs` | `read_volatile`/`write_volatile` in ATtiny1616 mapped EEPROM `0x1400..0x1500` & `ccp_spm_write` | Page `0..8` × 32 B offsets strictly bounded inside 256-byte EEPROM; SPM CCP runs inside `irq::free` after `NVMCTRL.STATUS` idle poll. |
| `src/hw/emitter.rs` | `DAC0.DATA`, `VREF.CTRLA`/`CTRLB`, `PA7`/`PB3`/`PB4`/`PB5` updates guarded by `HARD_TEMP_LATCHED` | Every energize step re-checks `!HARD_TEMP_LATCHED` inside `irq::free` before enabling `PB3` or setting DAC/path outputs. |
| `src/hw/power.rs` | Register init, `CCP` clock/BOD/WDT writes, `irq::disable` check before atomic `sei; sleep` | Runs before interrupts are enabled or with interrupts disabled; AVR guarantees instruction after `sei` (`sleep`) executes atomically prior to pending IRQs. |

## 3. Bench Qualification Scope

Automated CI tests validate all state transitions, LVP/OVP/thermal curves, discrete DD FET preemption, EEPROM serialization/wear-leveling framing, ELF/HEX vector & CCP opcodes, datasheet MMIO addresses, and UPDI preflight logic on host. Final hardware qualification (ADC VREF variance, 2.6 V BOD brownout behavior, analog settling waveforms, and thermal correlation) must always be verified on target hardware using [docs/BENCH_TESTING.md](BENCH_TESTING.md).

## License

Dual-licensed under `MIT OR Apache-2.0` (see [LICENSE-MIT](../LICENSE-MIT) and [LICENSE-APACHE](../LICENSE-APACHE)).
