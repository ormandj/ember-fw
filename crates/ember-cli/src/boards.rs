// SPDX-License-Identifier: MIT OR Apache-2.0

//! Board definitions for Ember firmware targets.
//!
//! Naming scheme: `<driver>-<mcu>` (e.g. `lume-x1-attiny1616`).
//! Hardware ID (`HWID`) scheme (4 decimal digits by driver family):
//! - `1xxx`: boost drivers (`1001` = Lume-X1 40W `ATtiny1616`)
//! - `2xxx`: buck / buck+FET drivers
//! - `3xxx`: linear / FET+7135 drivers
//! - `4xxx`: multi-channel / tint-ramping drivers

/// Static target specification used by the builder, ELF verifier, simulator, and UPDI flasher.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct BoardSpec {
    pub(crate) id: &'static str,
    pub(crate) description: &'static str,
    pub(crate) mcu: &'static str,
    pub(crate) avrdude_part: &'static str,
    pub(crate) signature: [u8; 3],
    pub(crate) signature_desc: &'static str,
    pub(crate) hwid: &'static str,
    pub(crate) hwid_digits: [u8; 4],
    pub(crate) profile_prefix: &'static [u8],
    pub(crate) flash_size: usize,
    pub(crate) eeprom_size: usize,
    pub(crate) sram_size: usize,
    pub(crate) sram_stack_reserve: usize,
    pub(crate) sram_base: u32,
    pub(crate) rodata_vma_offset: u32,
    pub(crate) board_dir: &'static str,
    pub(crate) elf_rel: &'static str,
    pub(crate) out_prefix: &'static str,
    pub(crate) target: &'static str,
    pub(crate) target_bodcfg: u8,
    pub(crate) max_level: u8,
    pub(crate) safe_bringup_max_level: u8,
    pub(crate) default_level: u8,
    pub(crate) blinky_level: u8,
    pub(crate) sos_level: u8,
    pub(crate) sos_high_level: u8,
    pub(crate) stepped_levels: [u8; 5],
}

impl BoardSpec {
    /// Returns `true` if `bod` (`fuse1` / `BODCFG`) satisfies firmware startup requirements (`2.6 V` + sampled sleep).
    pub(crate) const fn bodcfg_valid(bod: u8) -> bool {
        (bod >> 5) == 2 && matches!(bod & 0x0F, 0x05 | 0x0D | 0x0E)
    }

    /// Available static `.data` + `.bss` SRAM budget after reserving call stack space.
    pub(crate) const fn sram_avail(&self) -> usize {
        self.sram_size.saturating_sub(self.sram_stack_reserve)
    }

    /// Expected 16-byte `.rodata.EMBER_BUILD_PROFILE` tag for the requested build profile.
    pub(crate) const fn expected_profile_tag(&self, safe_bringup: bool, otg: bool) -> [u8; 16] {
        let mut out = [b' '; 16];
        let mut i = 0usize;
        while i < self.profile_prefix.len() && i < 16 {
            out[i] = self.profile_prefix[i];
            i += 1;
        }
        let suffix: &[u8] = if safe_bringup {
            b"SAFE  "
        } else if otg {
            b"OTGFUL"
        } else {
            b"FULL  "
        };
        let mut j = 0usize;
        while j < suffix.len() && i + j < 16 {
            out[i + j] = suffix[j];
            j += 1;
        }
        out
    }
}

/// Loneoceans Lume-X1 40W boost driver on `ATtiny1616` (`HWID 1001`).
pub(crate) const LUME_X1_ATTINY1616: BoardSpec = BoardSpec {
    id: "lume-x1-attiny1616",
    description: "Loneoceans Lume-X1 40W boost driver (ATtiny1616, HWID 1001)",
    mcu: "attiny1616",
    avrdude_part: "t1616",
    signature: [0x1E, 0x94, 0x21],
    signature_desc: "ATtiny1616",
    hwid: "1001",
    hwid_digits: [1, 0, 0, 1],
    profile_prefix: b"EMBR:1001:",
    flash_size: 16_384,
    eeprom_size: 256,
    sram_size: 2048,
    sram_stack_reserve: 512,
    sram_base: 0x0080_3800,
    rodata_vma_offset: 0x0080_8000,
    board_dir: "boards/lume-x1-attiny1616",
    elf_rel: "boards/lume-x1-attiny1616/target/avr-none/release/lume-x1-attiny1616.elf",
    out_prefix: "target/ember-lume-x1-attiny1616",
    target: "avr-none",
    target_bodcfg: 0x5E,
    max_level: 136,
    safe_bringup_max_level: 31,
    default_level: 55,
    blinky_level: 19,
    sos_level: 64,
    sos_high_level: 97,
    stepped_levels: [13, 39, 65, 91, 117],
};

/// All supported hardware targets.
pub(crate) const BOARDS: &[&BoardSpec] = &[&LUME_X1_ATTINY1616];

/// Default target when `--board` is omitted.
pub(crate) const DEFAULT_BOARD: &BoardSpec = &LUME_X1_ATTINY1616;

/// Look up a board specification by its canonical `<driver>-<mcu>` identifier.
pub(crate) fn find_board(id: &str) -> Result<&'static BoardSpec, String> {
    if let Some(board) = BOARDS.iter().copied().find(|b| b.id == id) {
        return Ok(board);
    }
    let known: Vec<&str> = BOARDS.iter().map(|b| b.id).collect();
    Err(format!(
        "unknown board '{id}'; available boards: {}",
        known.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::{BOARDS, BoardSpec, DEFAULT_BOARD, LUME_X1_ATTINY1616, find_board};

    #[test]
    fn default_board_lookup_and_profile_tags() {
        assert_eq!(find_board(DEFAULT_BOARD.id).ok(), Some(&LUME_X1_ATTINY1616));
        assert!(find_board("nonexistent-board").is_err());
        assert_eq!(BOARDS.len(), 1);
        assert_eq!(DEFAULT_BOARD.sram_avail(), 1536);
        assert!(BoardSpec::bodcfg_valid(DEFAULT_BOARD.target_bodcfg));
        assert!(!BoardSpec::bodcfg_valid(0x00));
        assert_eq!(
            &DEFAULT_BOARD.expected_profile_tag(true, false),
            b"EMBR:1001:SAFE  "
        );
        assert_eq!(
            &DEFAULT_BOARD.expected_profile_tag(false, true),
            b"EMBR:1001:OTGFUL"
        );
        assert_eq!(
            &DEFAULT_BOARD.expected_profile_tag(false, false),
            b"EMBR:1001:FULL  "
        );
    }
}
