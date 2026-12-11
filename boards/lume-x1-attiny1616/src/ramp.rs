// SPDX-License-Identifier: MIT OR Apache-2.0

//! Lume-X1 40W (`ATtiny1616`, HWID `1001`) physics-derived 136-level UDR ramp and gear mapping.
//!
//! Derived cleanly from an analytic Stevens `p = 5.0` perceptual power curve across three
//! cumulative current-sense paths (`1 : 100 : 11200` bench-calibrated shunt gains) and dual
//! internal DAC references (`0.55 V` and `2.50 V`).

pub use ember_hal::udr::{DacVref, UdrState};

/// 1-based ramp level thresholds for Lume-X1 cumulative UDR current-sense paths.
pub const PATH1_MIN_LEVEL: u8 = 1; // PA7 (moonlight)
pub const PATH2_MIN_LEVEL: u8 = 13; // PB5 (low)
pub const PATH3_MIN_LEVEL: u8 = 47; // PB4 (high)

/// Highest level selectable when `2.50 V` VREF is locked out (`V055` Path 2 max).
pub const SAFE_BRINGUP_MAX_LEVEL: u8 = 31;
/// Main emitter level for Diagnostics (`3C`) digits & cycle markers (Path 2 `V055`, `~13.2 mW`).
pub const BLINKY_LEVEL: u8 = 19;
/// Endurance SOS level (`5C`, Path 3 `V055`, `~1.38 W` peak / `~31–37 h` runtime on `21700`).
pub const SOS_LEVEL: u8 = 64;
/// High-Vis SOS level (`2C` in SOS, Path 3 `V055` max, `~8.52 W` / `~1,120 lm`).
pub const SOS_HIGH_LEVEL: u8 = 97;
/// Five discrete stepped levels evenly spanning `13..=117` (`+26` spacing).
pub const STEPPED_LEVELS: [u8; 5] = [13, 39, 65, 91, 117];

/// Analytic Stevens `p = 5.0` 8-bit DAC codes across levels `1..=136`.
#[rustfmt::skip]
pub static RAMP_DAC: [u8; 136] = [
    // Levels 1..=6: Path 1, V055 (DAC 40..=241)
    40, 61, 89, 127, 176, 241,
    // Levels 7..=12: Path 1, V250 (DAC 71..=248)
    71, 94, 122, 156, 198, 248,
    // Levels 13..=31: Path 2, V055 (DAC 14..=239)
    14, 17, 21, 25, 31, 37, 43, 51, 60, 70, 82, 95, 109, 126, 144, 164, 186, 211, 239,
    // Levels 32..=46: Path 2, V250 (DAC 59..=245)
    59, 66, 74, 83, 93, 103, 114, 126, 140, 154, 170, 186, 204, 224, 245,
    // Levels 47..=97: Path 3, V055 (DAC 11..=247)
    11, 12, 13, 14, 15, 16, 18, 19, 21, 22, 24, 26, 28, 30, 32, 35, 37, 40, 42, 45, 48, 51, 55, 58,
    62, 66, 70, 74, 79, 83, 88, 93, 99, 104, 110, 117, 123, 130, 137, 144, 152, 159, 168, 176, 185,
    195, 204, 214, 225, 236, 247,
    // Levels 98..=136: Path 3, V250 (DAC 57..=255)
    57, 60, 62, 65, 68, 71, 74, 78, 81, 85, 88, 92, 96, 100, 104, 109, 113, 118, 122, 127, 132, 138,
    143, 149, 154, 160, 166, 173, 179, 186, 193, 200, 207, 214, 222, 230, 238, 246, 255,
];

/// Returns the hardware [`UdrState`] for logical ramp level `0..=136` on Lume-X1.
#[must_use]
#[inline(never)]
pub const fn lume_x1_state(level: u8) -> UdrState {
    if level < PATH1_MIN_LEVEL {
        return UdrState::OFF;
    }
    let clamped = if level > 136 { 136 } else { level };
    let path_rank = if clamped >= PATH3_MIN_LEVEL {
        3
    } else if clamped >= PATH2_MIN_LEVEL {
        2
    } else {
        1
    };
    let vref = match clamped {
        1..=6 | 13..=31 | 47..=97 => DacVref::V055,
        _ => DacVref::V250,
    };
    UdrState {
        path_rank,
        vref,
        dac: RAMP_DAC[(clamped - 1) as usize],
    }
}

/// Clamps `level` to the highest `0.55 V` reference gear `<= level` when battery `VDD` is
/// below the `ATtiny1616` `2.50 V` VREF minimum headroom threshold.
#[must_use]
#[inline(never)]
pub const fn lume_x1_cap_no_v250(level: u8) -> u8 {
    match level {
        0 => 0,
        1..=6 | 13..=31 | 47..=97 => level,
        7..=12 => 6,
        32..=46 => 31,
        _ => 97,
    }
}

/// Computes the next smooth ramp level during a hold, skipping `V250` gears cleanly when
/// `!v250_allowed` so ramping never stalls on a capped boundary.
#[must_use]
pub const fn lume_x1_next_ramp_level(current: u8, dir: i8, ceil: u8, v250_allowed: bool) -> u8 {
    let min_lvl = PATH1_MIN_LEVEL;
    let raw = if dir >= 0 {
        if current < ceil { current + 1 } else { ceil }
    } else if current > min_lvl {
        current - 1
    } else {
        min_lvl
    };
    let capped = lume_x1_cap_no_v250(raw);
    if v250_allowed || capped == raw {
        return raw;
    }
    if dir < 0 {
        return capped;
    }
    match capped {
        6 if ceil >= 13 => 13,
        31 if ceil >= 47 => 47,
        _ => current,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ember_hal::udr::{UdrIo, execute_udr_transition};

    fn est_current(s: UdrState) -> u64 {
        let path_gain: u64 = match s.path_rank {
            0 => 0,
            1 => 1,
            2 => 100,
            _ => 11_200,
        };
        let vref_mv: u64 = match s.vref {
            DacVref::V055 => 550,
            DacVref::V250 => 2_500,
        };
        path_gain * vref_mv * u64::from(s.dac)
    }

    struct MockUdrIo {
        cur: UdrState,
        limit: u64,
        delays: u32,
        from_lvl: u8,
        to_lvl: u8,
    }

    impl MockUdrIo {
        fn check(&self, step: &str) {
            if self.from_lvl > 0 && self.to_lvl > 0 {
                assert!(
                    self.cur.dac > 0,
                    "active transition {}->{} blanked DAC to 0 at {step}",
                    self.from_lvl,
                    self.to_lvl
                );
            }
            let i = est_current(self.cur);
            assert!(
                i <= self.limit,
                "spike on transition {}->{}: {step} gave {:?} ({i}) > {}",
                self.from_lvl,
                self.to_lvl,
                self.cur,
                self.limit
            );
        }
    }

    impl UdrIo for MockUdrIo {
        fn set_dac(&mut self, dac: u8) {
            self.cur.dac = dac;
            self.check("SetDac");
        }
        fn set_vref(&mut self, vref: DacVref) {
            self.cur.vref = vref;
            self.check("SetVref");
        }
        fn set_path_rank(&mut self, rank: u8) {
            self.cur.path_rank = rank;
            self.check("SetPath");
        }
        fn delay_settle_us(&mut self, us: u8) {
            assert!(us >= 15);
            self.delays += u32::from(us);
        }
    }

    #[test]
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Host verification re-derives integer DAC table from continuous f64 Stevens power law"
    )]
    fn ramp_matches_analytic_stevens_p5_formula() {
        let path_gains = [(1u64, 1u8), (100, 2), (11_200, 3)];
        let vrefs = [(DacVref::V055, 550u64), (DacVref::V250, 2_500)];
        let i_min = 22_000f64;
        let i_max = (11_200u64 * 2_500 * 255) as f64;
        let r0 = i_min.powf(0.2);
        let r1 = i_max.powf(0.2);

        let mut prev_i = 0u64;
        for lvl in 1..=136u8 {
            let t = f64::from(lvl - 1) / 135.0;
            let target = (r0 + (r1 - r0) * t).powi(5);
            let mut want = UdrState::OFF;
            'outer: for &(gain, path_rank) in &path_gains {
                for &(vref, mv) in &vrefs {
                    let unit = gain * mv;
                    if (unit * 255) as f64 >= target || (path_rank == 3 && mv == 2_500) {
                        let mut dac =
                            ((target / (unit as f64)).round() as u16).clamp(10, 255) as u8;
                        while unit * u64::from(dac) <= prev_i && dac < 255 {
                            dac += 1;
                        }
                        want = UdrState {
                            path_rank,
                            vref,
                            dac,
                        };
                        prev_i = unit * u64::from(dac);
                        break 'outer;
                    }
                }
            }
            assert_eq!(lume_x1_state(lvl), want, "formula mismatch at level {lvl}");
        }
    }

    #[test]
    fn ramp_is_strictly_monotonic_and_transitions_are_spike_free() {
        for lvl in 2..=136u8 {
            assert!(est_current(lume_x1_state(lvl)) > est_current(lume_x1_state(lvl - 1)));
        }
        for from_lvl in 0..=136u8 {
            for to_lvl in 0..=136u8 {
                let from = lume_x1_state(from_lvl);
                let to = lume_x1_state(to_lvl);
                let mut io = MockUdrIo {
                    cur: from,
                    limit: est_current(from).max(est_current(to)),
                    delays: 0,
                    from_lvl,
                    to_lvl,
                };
                assert_eq!(execute_udr_transition(&mut io, from, to), to);
                assert_eq!(io.cur, to);
                if from.path_rank != to.path_rank || from.vref != to.vref {
                    assert!(io.delays >= 15);
                }
            }
        }
    }

    #[test]
    fn no_v250_cap_and_ramp_skip_never_select_v250() {
        for lvl in 1..=136u8 {
            let capped = lume_x1_cap_no_v250(lvl);
            assert!(capped <= lvl && capped >= 1);
            assert_eq!(lume_x1_state(capped).vref, DacVref::V055);
        }
        assert_eq!(lume_x1_cap_no_v250(0), 0);
        assert_eq!(lume_x1_next_ramp_level(6, 1, 117, false), 13);
        assert_eq!(lume_x1_next_ramp_level(31, 1, 117, false), 47);
        assert_eq!(lume_x1_next_ramp_level(13, -1, 117, false), 6);
        assert_eq!(lume_x1_next_ramp_level(47, -1, 117, false), 31);
        assert_eq!(lume_x1_next_ramp_level(6, 1, 117, true), 7);
    }
}
