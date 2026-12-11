# Security & Hardware Safety Policy

Ember drives high-power Li-ion flashlights (up to `40 W`). Software defects in regulation, ADC sensing, fuse checks, sleep wakeups, or UPDI flashing can cause thermal runaway, battery over-discharge, overvoltage damage, unintended activation, or bricked microcontrollers. We take both software security and physical safety bugs seriously.

---

## Supported Versions

| Version | Supported | Notes |
|---|---|---|
| `0.2.x` (`v0.2.5`) | Yes | Current `main` branch (`lume-x1-attiny1616`, HWID `1001`) |
| `< 0.2.0` | No | Pre-refactor prototypes |

---

## Reporting a Vulnerability or Safety Bug

If you discover a safety flaw (for example: LVP/OVP bypass, thermal trip failure, unintended emitter activation, ISR/critical-section race, or UPDI fuse hazard):

1. **Do not open a public issue with exploit/repro details first** if the bug creates an immediate physical safety hazard on deployed hardware.
2. Report it privately to the repository maintainer via a GitHub Security Advisory (or private direct contact if hosted on a private/self-hosted forge).
3. Include as much of the following as possible:
   - Affected board (`--board`), `HWID`, and firmware version (`vX.Y.Z` + build profile: `full`, `safe-bringup`, or `otg`).
   - Hardware setup (bench power supply vs Li-ion cell, voltage/current limit, probe/serial output).
   - Step-by-step reproduction (in hardware or in `ember-cli sim` / `cargo test`).
   - Observed behavior vs expected safe behavior.

We aim to acknowledge reports promptly, reproduce via unit tests or bench hardware, and ship a version-bumped fix with regression tests.

---

## Bench & Flashing Safety Reminders

- **Bring up unknown changes with `--safe-bringup`** on a current-limited bench power supply before flashing full-power profiles.
- **Never apply battery or main power after an interrupted UPDI flash** until a complete, byte-verified flash succeeds (`ember-cli flash` checks signature, `SERNUM`, `SYSCFG0` UPDI-active fuse, and `BODCFG` before writing).
- **Keep USB-C OTG disabled on hardware without VBUS sensing** (`lume-x1-attiny1616` keeps `PA4` permanently LOW unless explicitly built with `--otg`).

---

## License

Dual-licensed under `MIT OR Apache-2.0` (see [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE)).
