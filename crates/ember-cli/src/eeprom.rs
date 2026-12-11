// SPDX-License-Identifier: MIT OR Apache-2.0

//! Host-side inspection of AVR EEPROM slot backups using the shared `ember_hal::nvram_slot` codec.

use ember_core::config::{CONFIG_MAGIC, CONFIG_VERSION, Config};
use ember_hal::nvram_slot::{SLOT_LEN, decode_slot, is_seq_newer};

/// Classification of an EEPROM dump inspected prior to flashing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EepromOutcome {
    /// No valid committed slots present (erased or unformatted).
    Blank,
    /// Latest valid committed slot matches the current firmware format and decoded cleanly.
    Compatible {
        seq: u16,
        config: Config,
        raw: Box<[u8; 256]>,
    },
    /// Latest valid committed slot uses an incompatible magic/version and will not decode safely.
    Incompatible { seq: u16, version: u8 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlotKind {
    Compatible(Config),
    Incompatible(u8),
}

/// Inspect raw 256-byte `ATtiny1616` EEPROM contents for valid wear-leveled config slots.
///
/// Scans every 14-byte slot independently so a newer incompatible slot (e.g. from a future
/// firmware version) always outranks an older compatible slot rather than being masked by it.
pub(crate) fn inspect_eeprom_backup(eeprom: &[u8]) -> EepromOutcome {
    let mut best: Option<(u16, SlotKind)> = None;

    for slot_arr in eeprom.as_chunks::<SLOT_LEN>().0 {
        let Some((seq, payload)) = decode_slot(slot_arr) else {
            continue;
        };

        let kind = if let Some(cfg) = Config::from_bytes(&payload) {
            SlotKind::Compatible(cfg)
        } else {
            let ver = if payload[0..2] == CONFIG_MAGIC {
                payload[2]
            } else {
                0
            };
            if ver == CONFIG_VERSION {
                // Magic+version matched yet CRC/bounds failed -> treat as corrupt slot.
                continue;
            }
            SlotKind::Incompatible(ver)
        };

        let replace = match best {
            None => true,
            Some((best_seq, _)) => is_seq_newer(seq, best_seq),
        };
        if replace {
            best = Some((seq, kind));
        }
    }

    match best {
        None => EepromOutcome::Blank,
        Some((seq, SlotKind::Incompatible(version))) => {
            EepromOutcome::Incompatible { seq, version }
        }
        Some((seq, SlotKind::Compatible(config))) => {
            let mut raw = [0xFFu8; 256];
            let copy_len = eeprom.len().min(raw.len());
            raw[..copy_len].copy_from_slice(&eeprom[..copy_len]);
            EepromOutcome::Compatible {
                seq,
                config,
                raw: Box::new(raw),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{EepromOutcome, inspect_eeprom_backup};
    use ember_core::config::{CONFIG_MAGIC, Config};
    use ember_hal::nvram_slot::{SLOT_LEN, encode_slot};

    #[test]
    fn blank_compatible_and_newer_incompatible_precedence() {
        let blank = [0xFFu8; 256];
        assert_eq!(inspect_eeprom_backup(&blank), EepromOutcome::Blank);

        let mut eeprom = [0xFFu8; 256];
        let cfg = Config {
            last_level: 55,
            ..Config::default()
        };
        let slot0 = encode_slot(10, &cfg.to_bytes(), true);
        eeprom[0..SLOT_LEN].copy_from_slice(&slot0);

        match inspect_eeprom_backup(&eeprom) {
            EepromOutcome::Compatible { seq, config, .. } => {
                assert_eq!(seq, 10);
                assert_eq!(config.last_level, 55);
            }
            other => panic!("expected Compatible, got {other:?}"),
        }

        // Write a newer slot (seq 11) with an incompatible config version (v3).
        // It MUST outrank the older compatible v2 slot at seq 10.
        let mut future_payload = [0u8; 8];
        future_payload[0..2].copy_from_slice(&CONFIG_MAGIC);
        future_payload[2] = 3;
        let slot1 = encode_slot(11, &future_payload, true);
        eeprom[SLOT_LEN..2 * SLOT_LEN].copy_from_slice(&slot1);

        assert_eq!(
            inspect_eeprom_backup(&eeprom),
            EepromOutcome::Incompatible {
                seq: 11,
                version: 3
            }
        );
    }
}
