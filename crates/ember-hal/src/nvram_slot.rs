// SPDX-License-Identifier: MIT OR Apache-2.0

//! Wear-leveled 14-byte NVRAM slot framing and shared CRC-8 helpers.
//!
//! Used identically by on-target board EEPROM drivers and host tools (`ember-cli`) so slot
//! framing, sequence ordering, and commit validation stay in a single source of truth.

/// Magic header identifying an Ember wear-leveling NVRAM slot.
pub const SLOT_MAGIC: [u8; 2] = [0xE5, 0x5E];
/// Committed state written to byte 13 after body + CRC verification succeeds.
pub const SLOT_COMMIT_MARKER: u8 = 0xC3;
/// Total wire length of one wear-leveled NVRAM slot (`[magic(2), seq(2), payload(8), crc8, marker]`).
pub const SLOT_LEN: usize = 14;
/// Payload byte count stored inside each wear-leveled NVRAM slot.
pub const PAYLOAD_LEN: usize = 8;
/// Initial seed for outer slot CRC-8.
pub const SLOT_CRC_SEED: u8 = 0xA5;
/// Polynomial for outer slot CRC-8 (Maxim/Dallas `x^8 + x^5 + x^4 + 1`).
pub const SLOT_CRC_POLY: u8 = 0x31;

/// Computes an 8-bit MSB-first CRC with configurable initial seed and polynomial.
#[inline(never)]
#[must_use]
pub const fn crc8_poly(data: &[u8], mut crc: u8, poly: u8) -> u8 {
    let mut i = 0;
    while i < data.len() {
        crc ^= data[i];
        let mut b = 8u8;
        while b > 0 {
            if (crc & 0x80) != 0 {
                crc = (crc << 1) ^ poly;
            } else {
                crc <<= 1;
            }
            b -= 1;
        }
        i += 1;
    }
    crc
}

/// Computes the outer slot CRC-8 over the 12-byte slot header + payload slice.
#[must_use]
pub const fn slot_crc8(header_and_payload: &[u8]) -> u8 {
    crc8_poly(header_and_payload, SLOT_CRC_SEED, SLOT_CRC_POLY)
}

/// Returns `true` if `candidate` represents a strictly newer modulo-65536 sequence than `current`.
#[must_use]
pub const fn is_seq_newer(candidate: u16, current: u16) -> bool {
    candidate != current && candidate.wrapping_sub(current) < 0x8000
}

/// Encodes an 8-byte payload in-place into a 14-byte NVRAM slot (`committed = false` leaves byte 13 = `0xFF`).
pub fn encode_slot_into(
    seq: u16,
    payload: &[u8; PAYLOAD_LEN],
    committed: bool,
    out: &mut [u8; SLOT_LEN],
) {
    let [s0, s1] = seq.to_le_bytes();
    out[0] = SLOT_MAGIC[0];
    out[1] = SLOT_MAGIC[1];
    out[2] = s0;
    out[3] = s1;
    let mut i = 0u8;
    while i < 8 {
        out[4 + i as usize] = payload[i as usize];
        i += 1;
    }
    out[12] = slot_crc8(&out[..12]);
    out[13] = if committed { SLOT_COMMIT_MARKER } else { 0xFF };
}

/// Encodes an 8-byte payload into a 14-byte NVRAM slot (`committed = false` leaves byte 13 = `0xFF`).
#[must_use]
pub fn encode_slot(seq: u16, payload: &[u8; PAYLOAD_LEN], committed: bool) -> [u8; SLOT_LEN] {
    let mut out = [0xFFu8; SLOT_LEN];
    encode_slot_into(seq, payload, committed, &mut out);
    out
}

/// Validates magic, commit marker, and outer CRC-8 of a 14-byte NVRAM slot without copying payload.
#[must_use]
pub fn validate_slot_seq(raw: &[u8; SLOT_LEN]) -> Option<u16> {
    if raw[0] != SLOT_MAGIC[0] || raw[1] != SLOT_MAGIC[1] || raw[13] != SLOT_COMMIT_MARKER {
        return None;
    }
    if raw[12] != slot_crc8(&raw[..12]) {
        return None;
    }
    Some(u16::from_le_bytes([raw[2], raw[3]]))
}

/// Validates a committed 14-byte NVRAM slot in place, copying its 8-byte payload into `out_payload`.
#[must_use]
pub fn decode_slot_into(raw: &[u8; SLOT_LEN], out_payload: &mut [u8; PAYLOAD_LEN]) -> Option<u16> {
    let seq = validate_slot_seq(raw)?;
    let mut i = 0u8;
    while i < 8 {
        out_payload[i as usize] = raw[4 + i as usize];
        i += 1;
    }
    Some(seq)
}

/// Validates and decodes a committed 14-byte NVRAM slot into `(seq, payload)`.
#[must_use]
pub fn decode_slot(raw: &[u8; SLOT_LEN]) -> Option<(u16, [u8; PAYLOAD_LEN])> {
    let mut payload = [0u8; PAYLOAD_LEN];
    let seq = decode_slot_into(raw, &mut payload)?;
    Some((seq, payload))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_roundtrip_and_corruption_checks() {
        let payload = [0xEB, 0x45, 0x01, 42, 1, 2, 0x13, 0x7E];
        let mut raw = encode_slot(0x1234, &payload, true);
        assert_eq!(decode_slot(&raw), Some((0x1234, payload)));

        let uncommitted = encode_slot(0x1234, &payload, false);
        assert_eq!(uncommitted[13], 0xFF);
        assert_eq!(decode_slot(&uncommitted), None);

        raw[12] ^= 0x01;
        assert_eq!(decode_slot(&raw), None);
        raw[12] ^= 0x01;
        raw[5] ^= 0x80;
        assert_eq!(decode_slot(&raw), None);
    }

    #[test]
    fn wrapping_sequence_ordering() {
        assert!(is_seq_newer(2, 1));
        assert!(is_seq_newer(0x0002, 0xFFFE));
        assert!(!is_seq_newer(0xFFFE, 0x0002));
        assert!(!is_seq_newer(5, 5));
    }
}
