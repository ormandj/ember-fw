# Ember Bench Testing & Validation Guide (`lume-x1-attiny1616`, HWID `1001`)

This document defines the complete hardware verification procedure for Ember firmware on **Loneoceans Lume-X1 40W boost (`ATtiny1616`, HWID `1001`, `--board lume-x1-attiny1616`)**—from safe bring-up through full-power validation.

> **Important Safety Notes**
> - **Never enable `7C` (opt-in `otg` feature) USB-C OTG host mode with a charger or USB power source connected.** There is no VBUS-sense pin on the Lume-X1 `ATtiny1616` wiring.
> - **Never trust an uncalibrated power supply without current limiting during initial bring-up.** Use a current-limited bench supply (e.g. Rigol DP832 at `~4.0–4.2 V`, initially limited low for bring-up, `>= 3 A` once full-power Turbo tests begin).
> - **MCU die sensor vs external temperature:** On-chip thermal thresholds (`50 °C` stepdown / `65 °C` hard trip in full mode; `35 °C` / `45 °C` in `--safe-bringup`) read the ATtiny1616 die, which lags external head/MCPCB temperature under rapid bursts.

---

## 1. Pre-Flash Probe, Safe Bring-Up, & Build Checks

Run host tests, inspect target identity/fuses read-only, dry-run, and flash with pinned `SERNUM`:

```sh
# 1. Host test suites (workspace + board crate)
cargo test
cargo test --manifest-path boards/lume-x1-attiny1616/Cargo.toml

# 2. Read-only target probe (signature, SERNUM, fuses, EEPROM inspection)
cargo run -p ember-cli -- probe --port /dev/cu.usbserial-XXXX

# 3. Safe bring-up dry-run & flash (caps output <= level 31 V055-only, NVRAM save disabled;
#    add `--program-bod-fuse` on fresh factory boards when `probe` reports `BODCFG: NEEDS UPDATE`)
cargo run -p ember-cli -- flash --port /dev/cu.usbserial-XXXX --expect-sernum <HEX> --safe-bringup --dry-run
cargo run -p ember-cli -- flash --port /dev/cu.usbserial-XXXX --expect-sernum <HEX> --safe-bringup

# 4. After bench verification passes, flash full 40W profile
cargo run -p ember-cli -- flash --port /dev/cu.usbserial-XXXX --expect-sernum <HEX>
```

Expected healthy fuses after probing/programming:
- `WDTCFG = 0x00`
- `BODCFG = 0x5E` (`2.6 V`, active `ENWAKE` + `125 Hz` sampled sleep BOD)
- `OSCCFG = 0x02` (`20 MHz`, `OSCLOCK = 0`)
- `TCD0CFG = 0x00`
- `SYSCFG0` with `(syscfg0 & 0x0C) == 0x04` (`RSTPINCFG = UPDI`)
- `APPEND = 0x00`, `BOOTEND = 0x00`

---

## 2. 8-Step Interactive Bench Qualification Process (`v0.2.5`, Full 40W Build)

When validating a new release on hardware, run these **8 sequential steps** in order (`1`–`6` on bench supply or cell, `7` power-cycled, `8` on bench supply `>= 3 A` limit):

### Step 1: Power-On, Held-Switch Guard, & Fault Boot Behavior
1. **Normal power-on:** Connect bench supply at `4.0 V` (`3 A+` limit) or tighten tailcap cleanly without pressing the e-switch.
   - **Expect:** Clean standby with aux in the memorized mode/brightness (default `Low / Voltage`). No unintended main-LED flash. *(If contact bounce caused a brownout reset during insertion, expect a `1.00 s` Red aux blink first before standby settles.)*
2. **Held-switch at boot:** Hold the e-switch down while applying power for `1 s`, then release.
   - **Expect:** Main emitter never turns on while held or immediately upon release (`ButtonDecoder` requires a debounced release before arming). Subsequent `1C` works normally.

### Step 2: Everyday Lighting (`1C`, `1H`, `2H`, `2C`, `3C`)
1. **Memory On/Off (`1C`):** Press `1C` -> turns on at last memorized level (default `55` / `~0.72 W`). Press `1C` -> Off.
2. **Moonlight & Up-Ramp (`1H` from Off):** Press & hold `1H` from Off.
   - **Expect:** Enters Moonlight (`level 1`) immediately, holds `~0.34 s` (`22` ticks), then ramps smoothly up to Ramp Ceiling (`level 117` / `~20 W`). Release before `0.34 s` to stay at Moonlight.
3. **Unconditional Ramp Up (`1H` while On) & Ramp Down (`2H` while On):**
   - Stop mid-ramp and `1H` -> **always ramps Up**. `2H` -> **always ramps Down** smoothly to Moonlight (`level 1`).
   - Observe UDR gear transitions (`DAC` lower → `15 µs` settle → raise without `DAC = 0` blanking) both up and down: no flicker/jolt across `V055` ↔ `V250` paths.
4. **Turbo (`2C`):**
   - `2C` from Off or On -> enters `Turbo` (`level 136`, full `40 W`).
   - `2C` while in Turbo -> returns to the pre-turbo memorized/On level (`1C` turns Off); `2H` from Turbo -> ramps smoothly down.
5. **Smooth ↔ Stepped (`3C` while On):**
   - `3C` while On -> **2 crisp `125 ms` main-LED blinks** and snaps/operates across 5 steps (`13, 39, 65, 91, 117`).
   - `1H` steps Up every `0.50 s` (`32` ticks); `2H` steps Down every `0.50 s`.
   - `3C` toggles back to Smooth mode (**1 crisp `125 ms` main-LED blink**); `1C` Off memorizes level and ramp style.

### Step 3: Strict Lockout (`4C`) & Aux Config (`Off → 6C`)
1. **Lockout (`4C` from Off or On):** Memorizes the current `On` level (preserving `pre_turbo_level` if in Turbo), turns main LED off immediately, and displays **`0.50 s` (`32` ticks) Red aux confirmation**.
   - **Verify strict lockout:** Confirm `1C`, `2C`, `3C`, `5C`, `6C`, and `7C` in Lockout do **not** turn on the main emitter or alter aux settings/modes.
2. **Momentary Moonlight (`1H` in Lockout):** Lights Moonlight (`level 1`) only while held; turns off on release.
3. **Unlock (`4C` from Lockout):** Exits to Off with **`0.50 s` (`32` ticks) Green aux confirmation** and **zero main-LED flash**; `1C` recalls the level memorized before locking out.
4. **Aux Config Mode (`Off → 6C`):**
   - From Off, press **`6C`** -> enters `AuxConfig` (`0.50 s` Cyan aux confirmation).
   - **`2C` in AuxConfig:** Cycles **`Off → Low → High → Off → Low`** immediately (button LED mirrors brightness).
   - **`3C` in AuxConfig:** Cycles **`Voltage → Red → Amber → Green → Cyan → Blue → Magenta → White → Rainbow`** with a **`~1.48 s` (`95`-tick) High preview** (`3×` Voltage blink / 6-channel Rainbow swirl). If aux was `Off`, `3C` auto-bumps to `Low`.
   - **`1C` (or `1H`) exits** to Off; **`4C` locks out** cleanly.

### Step 4: Diagnostics Mode (`Off → 3C`, `2C` Mode Switch)
1. From **Off**, press **`3C`**:
   - RGB aux immediately shows live battery voltage (`Blue ≥ 4.0 V`, `Cyan ≥ 3.8 V`, `Green ≥ 3.55 V`, `Amber ≥ 3.25 V`, `Red < 3.25 V`).
   - **Lead-in & gaps:** `2.00 s` (`128` ticks) dark on entry, `2C` switches, between digits, and on both sides of the **3 rapid marker flashes (`~0.31 s`)**.
   - **Digits:** `0.25 s` dit (`16` ticks) / `0.50 s` off (`32` ticks) for `1`–`9` at **level `19`** (`V055` Path 2, `~13.2 mW`); **`0` blinks as a `0.75 s` (`48`-tick) `3:1` CW dah**.
2. Press **`2C`** inside Diagnostics mode to cycle:
   - **Battery Voltage** (`Voltage` aux) → **Die Temp °C** (`Amber` aux `>= 0 °C`, `Blue` aux `< 0 °C`) → **FW Version `0.2.5`** (`Cyan` aux: dah, `2`, `5`) → **HW ID `1001`** (`Magenta` aux: `1`, dah, dah, `1`) → wrap.
3. `1C` (or `1H`) exits to Off; `4C` enters Lockout (`0.50 s` Red aux).

### Step 5: SOS Distress Mode (`Off / On → 5C`, `2C` Tier Toggle)
1. Press **`5C` from Off**: emits **`···———···`** CW distress pattern at **Endurance level `64`** (`V055` Path 3, `~1.38 W` peak, `~4.0 s` repeat pause) with **`Low` Red aux + button LED**.
2. Press **`2C` inside SOS**: toggles to **High-Vis level `97`** (`~8.52 W` peak / `~1,120 lm`, **`2.00 s` repeat pause**); press **`2C`** again to return to **`level 64`**.
3. **Mode memory preservation (`On → 5C`):** Ramp to a new mid/high level (`1H`), press **`5C`** to enter SOS, press **`1C`** to exit to Off, then press **`1C`** -> confirms the newly ramped level (not an older level or Moonlight) is recalled (`Turbo → 5C` preserves `pre_turbo_level`).
4. Verify `4C` from SOS enters Lockout (`0.50 s` Red aux), and **`5C` in Lockout is ignored**.

### Step 6: USB-C Charging & Disabled OTG Guard (`Off → 7C`)
> Default `lume-x1-attiny1616` builds leave USB-C OTG disabled (`PA4` permanently LOW; opt-in via `--otg` only).

1. **`7C` from Off (default build):** No Cyan flash, no aux change, `PA4` stays LOW.
2. **In-light USB-C charging:** Connect a `5 V` USB-C charger; the hardware charger `STAT` LED under the switch lights Red while charging (independent of MCU firmware).
3. *(Opt-in `--otg` builds only)* At `V >= 3.50 V` and cool die (`<= 45 °C`) with no USB power source attached: **`7C` from Off** -> **`0.50 s` High Cyan aux**, ongoing **`0.50 s` Low button-LED pulse every `4.0 s`** (`4 h` silent timeout), **`7C`** off -> **`0.50 s` Amber**, and `< 3.50 V` **`7C`** -> **`0.50 s` Red** refusal.

---

## 3. Step 7–8 Bench Supply Protection & Persistence Checks

### Step 7: EEPROM Persistence
1. Set a distinct memorized level, toggle **`3C`** into Stepped mode (**2 blinks**), then turn Off (`1C`).
2. Press **`Off → 6C`** (`AuxConfig`) and change Aux Brightness (`2C`) and Aux Mode (`3C`) to something distinct (e.g. `High / Green`), then press **`1C`** to exit and wait `~1 s`.
3. Remove power completely (`> 5 s`), reconnect `4.0 V`, and verify aux configuration, `1C` level, and `3C` Stepped style are intact.
4. Run `ember-cli probe` and confirm `EEPROM: compatible v2 slot` decodes your saved state.

### Step 8: LVP, OVP, & Thermal Regulation
1. **LVP Stepdown, Cutoff, & Rearm:**
   - Turn light **On** (low/medium) at `4.00 V` and slowly dial voltage down:
   - **Mild Sag Stepdown (`< 3.15 V`):** Brightness steps down automatically (`-12` levels ≈ `-50%` wattage every `2.50 s`) toward Moonlight.
   - **Heavy Sag Rescue & Cutoff (`< 3.05 V` ×2 `-24` levels; `< 3.05 V` ×4 / `< 2.95 V` ×2 cutoff):** Immediate `-24` level wattage rescue at sample #2 if collapsing, then Main LED snaps **Off**, LVP latches, and RGB aux turns **Off** (`PowerDown` sleep).
   - **Latch check (`< 3.30 V`):** Dial up to **`3.20 V`** and press `1C` -> main LED refuses to turn on.
   - **Rearm (`>= 3.45 V`):** Dial up to **`3.50 V`**, press **`1C`** to wake from `PowerDown` sleep -> 4 fresh samples clear the latch and normal aux + turn-on resume.
2. **OVP Cutoff & Rearm:**
   - At `4.00 V`, turn light **On** (low/mid) and dial voltage slowly up toward `4.55 V`: around `4.50 V` (`±5%` internal VREF tolerance), main LED and aux snap **Off** (`OVP` latched).
   - Keep at **`4.55 V`** and press `1C` -> main LED remains **Off**.
   - Dial down to **`4.20 V`**, press `1C` to wake -> 4 fresh samples `<= 4.45 V` rearm cleanly.
3. **Thermal Regulation & Bench Correlation (`50 °C` MCU Die):**
   - **Full build Turbo (`2C`):** Let the head warm past `50 °C` die ceiling -> monotonic thermal stepdowns, holding cool-down hysteresis until `<= 47 °C` and blocking upward gestures above ceiling.
   - **Bench thermocouple correlation:** On a cold `40 W` Turbo burst on X1S (`lume-x1-attiny1616`), a probe beside the emitter on the front MCPCB peaks around **`~77 °C`** (due to thermal lag from the MCPCB to the driver MCU die) before Band 2/3 regulation aggressively pulls output back and settles head/MCPCB temperatures into the **`~50 °C` range**.
   - **Hard overtemp (`>= 65 °C` die in full mode, `>= 45 °C` in `--safe-bringup`):** Main LED and aux cut immediately inside `__isr_adc0`, remaining latched until `4` consecutive cool readings `<= 45 °C` (`<= 30 °C` safe-bringup).

---

## 4. Verified Hardware Bench Measurements (`v0.2.3`, `lume-x1-attiny1616`, HWID `1001`)

### A. UDR Shunt-Ratio Calibration (Rigol DP832, `3.0 A` Limit)
Measured in 5-step Stepped mode across two Lume-X1 units:

**Unit 1 (`X1L`, `v0.2.2` pre-calibration table, `4.20 V` & `4.00 V`):**

| Level / Step | Path / VREF | DAC Code | Measured @ `4.20 V` | Measured @ `4.00 V` | Notes |
|---|---|---|---|---|---|
| Moonlight (`level 1`) | Path 1 `V055` | `40` | `5 mA` (`0.005 A`) | `5 mA` (`0.005 A`) | Boost quiescent baseline (`I_q`) |
| Step 1 (`level 15`) | Path 2 `V055` | `14` | `5 mA` (`0.005 A`) | `6 mA` (`0.006 A`) | `~1 mA` net (`~0.9 mA` predicted) |
| Step 2 (`level 42`) | Path 2 `V250` | `91` | `30 mA` (`25 mA` net) | `31 mA` (`26 mA` net) | Path 2 calibration anchor (`0.2857 mA/DAC` @ `4.00 V`) |
| Step 3 (`level 70`) | Path 3 `V055` | `39` | `282 mA` (`277 mA` net) | `298 mA` (`293 mA` net) | Path 3 low-DAC (`~7.10–7.51 mA/DAC`) |
| Step 4 (`level 100`) | Path 3 `V055` | `185` | `1.335 A` (`1.330 A` net) | `1.408 A` (`1.403 A` net) | Path 3 slope `7.603 mA/DAC` @ `4.00 V` |
| Step 5 (`level 130`) | Path 3 `V250` | `128` | Clean shutdown (`3.0 A` limit) | Clean shutdown (`3.0 A` limit) | Confirmed supply-collapse LVP cutoff |

**Unit 2 (`X1S`, `v0.2.3` `1 : 100 : 11,200` table, `4.00 V`):**

| Level / Step | Path / VREF | DAC Code | Measured @ `4.00 V` | Notes |
|---|---|---|---|---|
| Moonlight (`level 1`) | Path 1 `V055` | `40` | `4 mA` (`0.004 A`) | Boost quiescent baseline (`I_q`) |
| Step 1 (`level 15`) | Path 2 `V055` | `16` | `5 mA` (`0.005 A`) | `1 mA` net |
| Step 2 (`level 42`) | Path 2 `V250` | `116` | `38 mA` (`34 mA` net) | Path 2 slope `0.2931 mA/DAC` |
| Step 3 (`level 70`) | Path 3 `V055` | `38` | `270 mA` (`266 mA` net) | Path 3 low-DAC |
| Step 4 (`level 100`) | Path 3 `V055` | `183` | `1.353 A` (`1.349 A` net) | Path 3 slope `7.469 mA/DAC` |

- **Consistent physical shunt ratio across units:** Path 2 `V250` slopes (`0.2857` vs `0.2931 mA/DAC`) and Path 3 `V055` slopes (`7.603` vs `7.469 mA/DAC` at `4.00 V`, `7.212 mA/DAC` on `X1L` at `4.20 V`) match within `~1.8–2.6%` across both units, confirming a nominal **`~112:1`** physical Path 3 / Path 2 gain ratio (`1 : 100 : 11,200` relative gains) after `~3–5%` LED `V_f` / efficiency change between `25 mA` and `293 mA`.
- **Unit-to-unit `V_os` spread at `L51 ↔ L52`:** Path 3 `V055` linear fits yield `-0.46 DAC` (`-1.0 mV`) zero-offset on `X1L` (`-0.59 DAC` at `4.20 V`) vs `-2.39 DAC` (`-5.2 mV`) on `X1S`, well within `ATtiny1616` DAC offset (`±10 mV`), op-amp `V_os`, and independent `0.55 V` / `2.50 V` internal VREF tolerances. Because `level 51` drives `V250 DAC 251` (`2,461 mV`) while `level 52` drops to `V055 DAC 11` (`23.7 mV`), a `-5.2 mV` offset is invisible at `level 51` (`-0.2%`) but represents `-21.7%` at `level 52`.
- **Smoothness & design choice:** Re-solving the analytic Stevens `p = 5.0` curve in `ramp.rs` for the unbiased `1 : 100 : 11,200` ratio (`v0.2.3` `level 51 → 52`, `v0.2.4` `1..=136` `level 46 DAC 245 → level 47 DAC 11`) eliminated the `+44%` `v0.2.2` jump at `54 → 55`: `X1L` (`+10.6–11.7%` predicted) ramps seamlessly, while `X1S` exhibits only a faint `-12.5%` dip at `-5.2 mV` offset before climbing monotonically. The curve intentionally stays at the unbiased `11,200` fleet median rather than biasing Path 3 upward for a single negative-offset unit (which would re-introduce a `+30%+` forward jump on positive-offset boards).

### B. Observed Voltage, Supply-Collapse, & Thermal Points
- **LVP behavior:** Soft stepdown began at **`~3.13 V`** (threshold `< 3.15 V`), stepped monotonically down to lowest Moonlight, cut off + entered `PowerDown` sleep with aux Off at **`~3.03 V`** (`< 3.05 V` ×4 / `< 2.95 V` ×2), stayed latched at **`3.20 V`**, and rearmed cleanly on `1C` wake at **`3.50 V`** (`>= 3.45 V`).
- **OVP behavior:** Tripped at **`4.48–4.49 V`** (within `±5%` internal VREF tolerance around `4.50 V`), blocked turn-on while high, and rearmed cleanly at **`4.20 V`** on `1C` wake.
- **Supply collapse:** Pushing Step 5 (`level 130` on `v0.2.2`, `~20 W`) into a `3.0 A` current-limited supply tripped clean shutdown without brownout hangs.
- **Thermal correlation (`40 W` cold Turbo):** External thermocouple beside the emitter on the front MCPCB peaked at **`77 °C`**, then aggressive Band 2/3 throttling dropped output rapidly and settled head/MCPCB temperatures into the **`~50 °C` range**.

### C. Verified Release Footprint (`v0.2.5`, Rust `1.100.1`, zero external crates)
- **Full 40W build:** `Flash 16,324 / 16,384 B` (`text 16,136 + rodata 184 + data 4`), `SRAM 20 / 1,536 B` (`+512 B` stack reserve), `ccp_seqs=9`.
- **Safe bring-up build:** `Flash 12,794 / 16,384 B` (`text 12,606 + rodata 184 + data 4`), `SRAM 20 / 1,536 B` (`+512 B` stack reserve), `ccp_seqs=8`.

---

## License

Dual-licensed under `MIT OR Apache-2.0` (see [LICENSE-MIT](../LICENSE-MIT) and [LICENSE-APACHE](../LICENSE-APACHE)).
