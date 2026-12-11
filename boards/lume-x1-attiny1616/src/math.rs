// SPDX-License-Identifier: MIT OR Apache-2.0

//! Pure `ATtiny1616` datasheet (`DS40002204A`) ADC conversion and watchdog policy helpers.

use crate::regs::wdt;

/// Numerator for `VDD` measurement against internal `1.500 V` reference in 12-bit `ACC4` mode:
/// `4 * 1024 * 1500 = 6_144_000` (`DS40002204A` §30.3.2.5).
const BATT_ADC_NUMERATOR: u32 = 6_144_000;

/// Converts a 4×-accumulated (`ACC4`, 12-bit effective) `ADC0` reading of the internal `1.500 V`
/// bandgap reference against `VDD` into millivolts, clamped at `6500 mV`.
///
/// Uses rounded `round(6_144_000 / RES)` via restoring binary division so AVR targets do not link
/// `libgcc` `__udivmodsi4`.
#[must_use]
pub const fn batt_mv_from_adc(res: u16) -> u16 {
    if res <= 945 {
        return 6500;
    }
    let adjusted = BATT_ADC_NUMERATOR + ((res >> 1) as u32);
    let mut hi = (adjusted >> 16) as u16;
    let mut lo = (adjusted & 0xFFFF) as u16;
    let mut i: u8 = 16;
    while i > 0 {
        let hi_msb = hi.cast_signed() < 0;
        hi = (hi << 1) | ((lo.cast_signed() < 0) as u16);
        lo <<= 1;
        if hi_msb || hi >= res {
            hi = hi.wrapping_sub(res);
            lo |= 1;
        }
        i -= 1;
    }
    lo
}

/// Converts a 4×-accumulated (`ACC4`) `TEMPSENSE` reading (`1.1 V` intref) into °C (`DS40002204A` §30.3.2.6).
///
/// Uses factory `SIGROW.TEMPSENSE0` (`gain`) and `SIGROW.TEMPSENSE1` (`offset`); returns `None` if
/// calibration is unprogrammed (`0x00`/`0xFF`) or the reading is out of range.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "Intentional low-byte extraction splits 16-bit adjusted sample into 8x8->16-bit products"
)]
pub const fn temp_c_from_adc(res: u16, sigrow_gain: u8, sigrow_offset: i8) -> Option<i16> {
    if sigrow_gain == 0 || sigrow_gain == 0xFF {
        return None;
    }
    let adj = res.cast_signed() - ((sigrow_offset as i16) << 2);
    if adj <= 0 {
        return None;
    }
    let adj_u16 = adj.cast_unsigned();
    let gain_u16 = sigrow_gain as u16;
    let lo = ((adj_u16 as u8) as u16) * gain_u16;
    let hi = (adj_u16 >> 8) * gain_u16;
    let temp_c = (((hi + (lo >> 8) + 2) >> 2).cast_signed()) - 273;
    if temp_c < -40 {
        None
    } else if temp_c > 125 {
        Some(150)
    } else {
        Some(temp_c)
    }
}

/// Validates a fuse-locked watchdog configuration: non-windowed, valid `256 ms..=1024 ms` period.
#[must_use]
pub const fn wdt_locked_period_ok(ctrla: u8) -> bool {
    (ctrla & wdt::WINDOW_MASK) == 0
        && matches!(
            ctrla & wdt::PERIOD_MASK,
            wdt::PERIOD_256CLK..=wdt::PERIOD_1KCLK
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batt_mv_matches_exact_u32_division_across_full_12bit_range() {
        assert_eq!(batt_mv_from_adc(0), 6500);
        assert_eq!(batt_mv_from_adc(945), 6500);
        for res in 946..=4095u16 {
            let expected = (6_144_000u32 + u32::from(res >> 1)) / u32::from(res);
            assert_eq!(
                u32::from(batt_mv_from_adc(res)),
                expected,
                "mismatch at ADC res={res}"
            );
        }
        assert_eq!(batt_mv_from_adc(1536), 4000);
    }

    #[test]
    fn temp_conversion_covers_subzero_room_hot_and_invalid_sigrow() {
        assert_eq!(temp_c_from_adc(1200, 0, 0), None);
        assert_eq!(temp_c_from_adc(1200, 0xFF, 0), None);
        assert_eq!(temp_c_from_adc(1192, 0xFE, 0), Some(23));
        assert_eq!(temp_c_from_adc(1072, 0xFE, 0), Some(-7));
        assert_eq!(temp_c_from_adc(100, 0xFE, 0), None);
        assert_eq!(temp_c_from_adc(2000, 0xFE, 0), Some(150));
    }

    #[test]
    fn wdt_locked_period_validation() {
        assert!(wdt_locked_period_ok(0x06));
        assert!(wdt_locked_period_ok(0x07));
        assert!(wdt_locked_period_ok(0x08));
        assert!(!wdt_locked_period_ok(0x05));
        assert!(!wdt_locked_period_ok(0x17));
    }
}
