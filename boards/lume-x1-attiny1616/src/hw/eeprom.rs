// SPDX-License-Identifier: MIT OR Apache-2.0

//! Wear-leveled 3-phase atomic EEPROM persistence (`8 × 32 B` ring pages) on `ATtiny1616`.

use core::ptr::{read_volatile, write_volatile};

use ember_hal::nvram_slot::{
    SLOT_COMMIT_MARKER, SLOT_LEN, encode_slot_into, is_seq_newer, validate_slot_seq,
};
use ember_hal::{MainEmitter, Nvram, NvramLoad, PowerControl};

use super::{HW_ALLOW_NVRAM_SAVE, HW_IS_SAFE_BRINGUP, HW_THERM_HARD_TRIP_C, LumeX1Board};
use crate::crt0::{ccp_spm_write, poll_addr_bits};
use crate::regs::{irq, mmio, nvmctrl};
use crate::supply::LVP_V25_MIN_MV;

const EEPROM_BASE: usize = 0x1400;
const EEPROM_PAGES: usize = 8;
const EEPROM_PAGE_BYTES: usize = 32;
const NVM_SPIN_LIMIT: u16 = 25_000;

#[derive(Copy, Clone, Default)]
pub(super) struct EepromRingState {
    pub(super) last_page: u8,
    pub(super) last_seq: u16,
    pub(super) has_record: bool,
    pub(super) scan_ok: bool,
    pub(super) bad_mask: u8,
}

impl LumeX1Board {
    fn nvm_is_busy() -> bool {
        // SAFETY: Valid `NVMCTRL.STATUS` register read.
        (unsafe { mmio::read8(nvmctrl::STATUS) } & nvmctrl::BUSY_MASK) != 0
    }

    #[inline(never)]
    fn wait_nvm_idle() -> bool {
        poll_addr_bits(nvmctrl::STATUS, nvmctrl::BUSY_MASK, false, NVM_SPIN_LIMIT)
    }

    #[inline(never)]
    fn nvm_cmd(cmd: u8) -> bool {
        if !Self::wait_nvm_idle() {
            return false;
        }
        irq::free(|_| {
            // SAFETY: Runs inside `irq::free`; `NVMCTRL.CTRLA` is SPM-CCP protected.
            unsafe { ccp_spm_write(nvmctrl::CTRLA as *mut u8, cmd) };
        });
        if !Self::wait_nvm_idle() {
            return false;
        }
        // SAFETY: Valid `NVMCTRL.STATUS` register read.
        cmd == nvmctrl::CMD_PBC || (unsafe { mmio::read8(nvmctrl::STATUS) } & nvmctrl::WRERROR) == 0
    }

    fn read_eeprom_slot(&self, page: u8) -> Option<u16> {
        let base = EEPROM_BASE + usize::from(page) * EEPROM_PAGE_BYTES;
        let mut raw = [0u8; SLOT_LEN];
        let mut i = 0u8;
        while i < 14 {
            // SAFETY: Reading within mapped ATtiny1616 256-byte EEPROM (`0x1400..0x1500`).
            raw[i as usize] = unsafe { read_volatile((base + i as usize) as *const u8) };
            i += 1;
        }
        let seq = validate_slot_seq(&raw)?;
        ember_core::config::Config::from_bytes(&raw[4..12])?;
        Some(seq)
    }

    #[inline(never)]
    fn scan_eeprom_pages(&mut self, out: Option<&mut [u8; 8]>) -> Result<bool, ()> {
        if !Self::wait_nvm_idle() {
            return Err(());
        }
        let mut best: Option<(u8, u16)> = None;
        for page in 0..(EEPROM_PAGES as u8) {
            if let Some(seq) = self.read_eeprom_slot(page)
                && best.is_none_or(|(_, best_seq)| is_seq_newer(seq, best_seq))
            {
                best = Some((page, seq));
            }
        }
        self.eeprom.scan_ok = true;
        if let Some((page, seq)) = best {
            self.eeprom.last_page = page;
            self.eeprom.last_seq = seq;
            self.eeprom.has_record = true;
            if let Some(dst) = out {
                let base = EEPROM_BASE + usize::from(page) * EEPROM_PAGE_BYTES + 4;
                let mut i = 0u8;
                while i < 8 {
                    // SAFETY: Reading 8-byte payload within mapped ATtiny1616 EEPROM (`0x1400..0x1500`).
                    dst[i as usize] = unsafe { read_volatile((base + i as usize) as *const u8) };
                    i += 1;
                }
            }
            Ok(true)
        } else {
            self.eeprom.has_record = false;
            Ok(false)
        }
    }

    #[inline(never)]
    fn verify_eeprom_bytes(base: usize, slot: &[u8; SLOT_LEN]) -> bool {
        let mut i = 0u8;
        while i < 14 {
            // SAFETY: Reading within mapped ATtiny1616 EEPROM (`0x1400..0x1500`).
            if unsafe { read_volatile((base + i as usize) as *const u8) } != slot[i as usize] {
                return false;
            }
            i += 1;
        }
        true
    }

    #[inline(never)]
    fn eeprom_byte_cmd(addr: usize, val: u8, cmd: u8) -> bool {
        if !Self::nvm_cmd(nvmctrl::CMD_PBC) {
            return false;
        }
        // SAFETY: `addr` points inside the ATtiny1616 EEPROM page buffer window (`0x1400..0x1500`).
        unsafe { write_volatile(addr as *mut u8, val) };
        Self::nvm_cmd(cmd)
    }

    fn try_save_slot(&mut self, payload: &[u8; 8], target_page: u8, next_seq: u16) -> bool {
        let mut slot = [0xFFu8; SLOT_LEN];
        encode_slot_into(next_seq, payload, false, &mut slot);
        let base = EEPROM_BASE + usize::from(target_page) * EEPROM_PAGE_BYTES;

        // Phase 1: erase ONLY destination marker byte 13 to 0xFF (ER = 0x02) and verify 0xFF.
        // SAFETY: Byte 13 of `target_page` lies within `0x1400..0x1500`.
        if !Self::eeprom_byte_cmd(base + 13, 0x00, nvmctrl::CMD_ER)
            || unsafe { read_volatile((base + 13) as *const u8) } != 0xFF
        {
            return false;
        }

        // Phase 2: erase/write ONLY body + CRC bytes 0..13 (ERWP = 0x03), leaving byte 13 = 0xFF.
        if !Self::nvm_cmd(nvmctrl::CMD_PBC) {
            return false;
        }
        let mut j = 0u8;
        while j < 13 {
            // SAFETY: Writing bytes 0..13 of `target_page` into EEPROM page buffer.
            unsafe { write_volatile((base + j as usize) as *mut u8, slot[j as usize]) };
            j += 1;
        }
        if !Self::nvm_cmd(nvmctrl::CMD_ERWP) || !Self::verify_eeprom_bytes(base, &slot) {
            return false;
        }

        // Phase 3: take a fresh supply reading, verify headroom, then program 0xC3 (WP = 0x01).
        self.sample_battery_blocking();
        if !self.batt_in_range(LVP_V25_MIN_MV) {
            return false;
        }
        slot[13] = SLOT_COMMIT_MARKER;
        let _ = Self::eeprom_byte_cmd(base + 13, SLOT_COMMIT_MARKER, nvmctrl::CMD_WP);
        !Self::nvm_is_busy() && Self::verify_eeprom_bytes(base, &slot)
    }
}

impl Nvram for LumeX1Board {
    fn load(&mut self, buf: &mut [u8]) -> NvramLoad {
        if HW_IS_SAFE_BRINGUP {
            return NvramLoad::Empty;
        }
        let Some(dst) = buf.first_chunk_mut::<8>() else {
            return NvramLoad::Error;
        };
        match self.scan_eeprom_pages(Some(dst)) {
            Ok(true) => NvramLoad::Found,
            Ok(false) => NvramLoad::Empty,
            Err(()) => NvramLoad::Error,
        }
    }

    fn save(&mut self, buf: &[u8]) -> bool {
        let Some(payload) = buf.first_chunk::<8>() else {
            return false;
        };
        if !HW_ALLOW_NVRAM_SAVE
            || !self.hw_ok
            || self.is_output_active()
            || self.powerbank_host_enabled()
        {
            return false;
        }
        self.sample_battery_blocking();
        if !self.batt_in_range(LVP_V25_MIN_MV) || !self.temp_under(HW_THERM_HARD_TRIP_C - 5) {
            return false;
        }
        if !self.eeprom.scan_ok && self.scan_eeprom_pages(None).is_err() {
            return false;
        }

        let (base_page, next_seq) = if self.eeprom.has_record {
            (
                (self.eeprom.last_page + 1) & ((EEPROM_PAGES as u8) - 1),
                self.eeprom.last_seq.wrapping_add(1),
            )
        } else {
            (0, 1)
        };

        let mut cand = base_page;
        let mut bit = 1u8 << base_page;
        for _ in 0..(EEPROM_PAGES as u8) {
            if !((self.eeprom.has_record && cand == self.eeprom.last_page)
                || (self.eeprom.bad_mask & bit) != 0)
            {
                if self.try_save_slot(payload, cand, next_seq) {
                    self.eeprom.last_page = cand;
                    self.eeprom.last_seq = next_seq;
                    self.eeprom.has_record = true;
                    return true;
                }
                self.eeprom.scan_ok = false;
                if !self.batt_in_range(LVP_V25_MIN_MV) || Self::nvm_is_busy() {
                    return false;
                }
                self.eeprom.bad_mask |= bit;
            }
            cand = (cand + 1) & ((EEPROM_PAGES as u8) - 1);
            bit = bit.rotate_left(1);
        }
        false
    }
}
