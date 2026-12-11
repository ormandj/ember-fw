// SPDX-License-Identifier: MIT OR Apache-2.0

//! Minimal ELF32 loader, Intel HEX writer, and AVR CCP/vector binary verifier.

use std::fmt::Write as _;

use crate::boards::BoardSpec;

const ELF_MAGIC: [u8; 4] = [0x7F, b'E', b'L', b'F'];
const ELFCLASS32: u8 = 1;
const ELFDATA2LSB: u8 = 1;
const EM_AVR: u16 = 83;
const PT_LOAD: u32 = 1;
const SHT_PROGBITS: u32 = 1;
const SHT_NOBITS: u32 = 8;

/// Verified summary of a compiled AVR ELF image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ElfInfo {
    pub(crate) flash_bytes: usize,
    pub(crate) text_bytes: usize,
    pub(crate) rodata_bytes: usize,
    pub(crate) data_bytes: usize,
    pub(crate) bss_bytes: usize,
    pub(crate) ccp_seqs: usize,
    pub(crate) flash_image: Vec<u8>,
}

struct ElfSection<'a> {
    name: &'a str,
    sh_type: u32,
    sh_addr: u32,
    sh_offset: usize,
    sh_size: usize,
}

fn read_u16(bytes: &[u8], off: usize) -> Result<u16, String> {
    let slice = bytes
        .get(off..off + 2)
        .ok_or_else(|| format!("ELF truncated reading u16 at 0x{off:x}"))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(bytes: &[u8], off: usize) -> Result<u32, String> {
    let slice = bytes
        .get(off..off + 4)
        .ok_or_else(|| format!("ELF truncated reading u32 at 0x{off:x}"))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn cstr_at(table: &[u8], off: usize) -> &str {
    let tail = table.get(off..).unwrap_or(&[]);
    let len = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
    std::str::from_utf8(&tail[..len]).unwrap_or("")
}

fn validate_elf_header(elf: &[u8]) -> Result<(usize, u16, usize, usize, u16, usize), String> {
    if elf.len() < 52 {
        return Err("ELF smaller than 52-byte ELF32 header".to_owned());
    }
    if elf[0..4] != ELF_MAGIC {
        return Err("invalid ELF magic".to_owned());
    }
    if elf[4] != ELFCLASS32 || elf[5] != ELFDATA2LSB {
        return Err("ELF is not little-endian ELF32".to_owned());
    }
    let e_machine = read_u16(elf, 18)?;
    if e_machine != EM_AVR {
        return Err(format!("expected EM_AVR ({EM_AVR}), got {e_machine}"));
    }

    let phoff = read_u32(elf, 28)? as usize;
    let shoff = read_u32(elf, 32)? as usize;
    let phnum = read_u16(elf, 44)?;
    let shentsize = read_u16(elf, 46)? as usize;
    let shnum = read_u16(elf, 48)?;
    let shstrndx = read_u16(elf, 50)? as usize;
    Ok((phoff, phnum, shoff, shentsize, shnum, shstrndx))
}

fn parse_sections(
    elf: &[u8],
    shoff: usize,
    shentsize: usize,
    shnum: u16,
    shstrndx: usize,
) -> Result<Vec<ElfSection<'_>>, String> {
    if shentsize < 40 || shstrndx >= usize::from(shnum) {
        return Err("invalid ELF section header table".to_owned());
    }
    let shstr_hdr = shoff + shstrndx * shentsize;
    let shstr_off = read_u32(elf, shstr_hdr + 16)? as usize;
    let shstr_size = read_u32(elf, shstr_hdr + 20)? as usize;
    let shstrtab = elf
        .get(shstr_off..shstr_off + shstr_size)
        .ok_or_else(|| "ELF shstrtab out of bounds".to_owned())?;

    let mut sections = Vec::with_capacity(usize::from(shnum));
    for idx in 0..usize::from(shnum) {
        let base = shoff + idx * shentsize;
        let name_off = read_u32(elf, base)? as usize;
        let sh_type = read_u32(elf, base + 4)?;
        let sh_addr = read_u32(elf, base + 12)?;
        let sh_offset = read_u32(elf, base + 16)? as usize;
        let sh_size = read_u32(elf, base + 20)? as usize;
        sections.push(ElfSection {
            name: cstr_at(shstrtab, name_off),
            sh_type,
            sh_addr,
            sh_offset,
            sh_size,
        });
    }
    Ok(sections)
}

fn build_flash_image(
    elf: &[u8],
    phoff: usize,
    phnum: u16,
    flash_limit: usize,
) -> Result<Vec<u8>, String> {
    let mut image: Vec<(usize, &[u8])> = Vec::new();
    let mut end_addr = 0usize;

    for idx in 0..usize::from(phnum) {
        let base = phoff + idx * 32;
        let p_type = read_u32(elf, base)?;
        if p_type != PT_LOAD {
            continue;
        }
        let p_offset = read_u32(elf, base + 4)? as usize;
        let p_paddr = read_u32(elf, base + 12)? as usize;
        let p_filesz = read_u32(elf, base + 16)? as usize;
        if p_filesz == 0 {
            continue;
        }
        let seg_end = p_paddr
            .checked_add(p_filesz)
            .ok_or_else(|| "ELF segment paddr overflow".to_owned())?;
        if seg_end > flash_limit {
            return Err(format!(
                "ELF segment [0x{p_paddr:04x}..0x{seg_end:04x}] exceeds {flash_limit} B Flash"
            ));
        }
        let data = elf
            .get(p_offset..p_offset + p_filesz)
            .ok_or_else(|| "ELF PT_LOAD file range out of bounds".to_owned())?;
        end_addr = end_addr.max(seg_end);
        image.push((p_paddr, data));
    }

    let mut flat = vec![0xFFu8; end_addr];
    for (addr, data) in image {
        flat[addr..addr + data.len()].copy_from_slice(data);
    }
    Ok(flat)
}

/// Verify `ATtiny1616` 4-byte `JMP` interrupt vectors + adjacent CCP write sequences (`OUT 0x34, rX` + `ST Z, rY`).
fn verify_vectors_and_ccp(text: &[u8], spec: &BoardSpec) -> Result<usize, String> {
    // 1. `crt0.rs` emits 31 four-byte `jmp` slots (124 B).
    if text.len() < 124 {
        return Err(format!(
            ".text ({} B) is smaller than 124-byte interrupt vector table",
            text.len()
        ));
    }
    let words = text.len() / 2;
    for vec_idx in 0..31usize {
        let off = vec_idx * 4;
        let w0 = u16::from_le_bytes([text[off], text[off + 1]]);
        let w1 = u16::from_le_bytes([text[off + 2], text[off + 3]]);
        if (w0 & 0xFE0E) != 0x940C {
            return Err(format!(
                "vector {vec_idx} at 0x{off:04x} is not JMP (opcode 0x{w0:04x})"
            ));
        }
        let target_word = usize::from(w1);
        if target_word >= words {
            return Err(format!(
                "vector {vec_idx} JMP target word {target_word} out of .text ({words} words)"
            ));
        }
    }

    // 2. Scan post-vector code for `OUT 0x34, rD` (`(op & 0xFE0F) == 0xBE04`) followed immediately
    //    within the 4-cycle CCP window by `ST Z, rR` (`(next_op & 0xFE0F) == 0x8200`) or
    //    `OUT <io>, rR` (`(next_op & 0xF800) == 0xB800`).
    let mut ccp_seqs = 0usize;
    let mut w = 62usize;
    while w + 1 < words {
        let op = u16::from_le_bytes([text[w * 2], text[w * 2 + 1]]);
        if (op & 0xFE0F) == 0xBE04 {
            let next_op = u16::from_le_bytes([text[(w + 1) * 2], text[(w + 1) * 2 + 1]]);
            let is_st_z = (next_op & 0xFE0F) == 0x8200;
            let is_out = (next_op & 0xF800) == 0xB800;
            if !is_st_z && !is_out {
                return Err(format!(
                    "CCP unlock OUT 0x34 at 0x{:04x} not followed immediately by ST Z / OUT (got 0x{next_op:04x})",
                    w * 2
                ));
            }
            ccp_seqs += 1;
        }
        w += 1;
    }

    if spec.mcu == "attiny1616" && ccp_seqs < 4 {
        return Err(format!(
            "expected at least 4 CCP sequences in {}, found {ccp_seqs}",
            spec.id
        ));
    }
    Ok(ccp_seqs)
}

/// Parse and verify a compiled AVR ELF binary against `spec` memory bounds, profile tag,
/// vector table, and CCP sequence timing.
pub(crate) fn verify_elf(
    elf: &[u8],
    spec: &BoardSpec,
    safe_bringup: bool,
    otg: bool,
) -> Result<ElfInfo, String> {
    let (phoff, phnum, shoff, shentsize, shnum, shstrndx) = validate_elf_header(elf)?;
    let sections = parse_sections(elf, shoff, shentsize, shnum, shstrndx)?;

    let text_sec = sections
        .iter()
        .find(|s| s.name == ".text" && s.sh_type == SHT_PROGBITS)
        .ok_or_else(|| "missing .text PROGBITS section".to_owned())?;
    let rodata_sec = sections
        .iter()
        .find(|s| s.name == ".rodata" && s.sh_type == SHT_PROGBITS);
    let data_sec = sections
        .iter()
        .find(|s| s.name == ".data" && s.sh_type == SHT_PROGBITS);
    let bss_sec = sections
        .iter()
        .find(|s| s.name == ".bss" && s.sh_type == SHT_NOBITS);

    let text_bytes = text_sec.sh_size;
    let rodata_bytes = rodata_sec.map_or(0, |s| s.sh_size);
    let data_bytes = data_sec.map_or(0, |s| s.sh_size);
    let bss_bytes = bss_sec.map_or(0, |s| s.sh_size);

    if let Some(rodata) = rodata_sec {
        let expected_vma = spec.rodata_vma_offset + u32::try_from(text_bytes).unwrap_or(0);
        if rodata.sh_addr < spec.rodata_vma_offset || rodata.sh_addr > expected_vma + 4 {
            return Err(format!(
                ".rodata VMA 0x{:08x} unexpected (expected near 0x{expected_vma:08x})",
                rodata.sh_addr
            ));
        }
    }
    if let Some(data) = data_sec
        && data.sh_addr != spec.sram_base
    {
        return Err(format!(
            ".data VMA 0x{:08x} does not match SRAM base 0x{:08x}",
            data.sh_addr, spec.sram_base
        ));
    }

    let sram_used = data_bytes + bss_bytes;
    if sram_used > spec.sram_avail() {
        return Err(format!(
            "SRAM usage {sram_used} B exceeds {} B budget",
            spec.sram_avail()
        ));
    }

    let flash_image = build_flash_image(elf, phoff, phnum, spec.flash_size)?;
    let text_slice = elf
        .get(text_sec.sh_offset..text_sec.sh_offset + text_sec.sh_size)
        .ok_or_else(|| ".text bytes out of ELF bounds".to_owned())?;
    let ccp_seqs = verify_vectors_and_ccp(text_slice, spec)?;

    let expected_tag = spec.expected_profile_tag(safe_bringup, otg);
    let has_tag = flash_image
        .windows(expected_tag.len())
        .any(|w| w == expected_tag);
    if !has_tag {
        let tag_str = String::from_utf8_lossy(&expected_tag);
        return Err(format!(
            "missing EMBER_BUILD_PROFILE tag '{tag_str}' in Flash image"
        ));
    }

    Ok(ElfInfo {
        flash_bytes: flash_image.len(),
        text_bytes,
        rodata_bytes,
        data_bytes,
        bss_bytes,
        ccp_seqs,
        flash_image,
    })
}

/// Parse and validate an Intel HEX string into a flat Flash image bounded by `flash_limit`.
pub(crate) fn parse_intel_hex(hex_text: &str, flash_limit: usize) -> Result<Vec<u8>, String> {
    let mut upper_addr = 0usize;
    let mut saw_eof = false;
    let mut max_end = 0usize;
    let mut chunks: Vec<(usize, Vec<u8>)> = Vec::new();

    for (line_idx, raw_line) in hex_text.lines().enumerate() {
        let line_no = line_idx + 1;
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if saw_eof {
            return Err(format!(
                "Intel HEX line {line_no}: unexpected data after EOF record"
            ));
        }
        let Some(hex_body) = line.strip_prefix(':') else {
            return Err(format!("Intel HEX line {line_no}: missing leading ':'"));
        };
        if hex_body.len() < 10 || !hex_body.len().is_multiple_of(2) {
            return Err(format!("Intel HEX line {line_no}: invalid record length"));
        }
        let mut bytes = Vec::with_capacity(hex_body.len() / 2);
        for off in (0..hex_body.len()).step_by(2) {
            let b = u8::from_str_radix(&hex_body[off..off + 2], 16)
                .map_err(|e| format!("Intel HEX line {line_no}: invalid hex byte ({e})"))?;
            bytes.push(b);
        }
        let sum: u8 = bytes.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
        if sum != 0 {
            return Err(format!("Intel HEX line {line_no}: checksum mismatch"));
        }
        let count = usize::from(bytes[0]);
        if bytes.len() != count + 5 {
            return Err(format!("Intel HEX line {line_no}: byte count mismatch"));
        }
        let addr16 = usize::from(u16::from_be_bytes([bytes[1], bytes[2]]));
        let rec_type = bytes[3];
        let payload = &bytes[4..4 + count];
        match rec_type {
            0x00 => {
                let start = upper_addr + addr16;
                let end = start
                    .checked_add(count)
                    .ok_or_else(|| format!("Intel HEX line {line_no}: address overflow"))?;
                if end > flash_limit {
                    return Err(format!(
                        "Intel HEX line {line_no}: write [0x{start:04x}..0x{end:04x}] exceeds {flash_limit} B Flash"
                    ));
                }
                max_end = max_end.max(end);
                chunks.push((start, payload.to_vec()));
            }
            0x01 if count == 0 => saw_eof = true,
            0x02 if count == 2 => {
                upper_addr = usize::from(u16::from_be_bytes([payload[0], payload[1]])) << 4;
            }
            0x04 if count == 2 => {
                upper_addr = usize::from(u16::from_be_bytes([payload[0], payload[1]])) << 16;
            }
            other => {
                return Err(format!(
                    "Intel HEX line {line_no}: unsupported record type 0x{other:02X}"
                ));
            }
        }
    }
    if !saw_eof {
        return Err("Intel HEX missing EOF (:00000001FF) record".to_owned());
    }

    let mut image = vec![0xFFu8; max_end];
    for (start, data) in chunks {
        image[start..start + data.len()].copy_from_slice(&data);
    }
    Ok(image)
}

/// Verify an existing Intel HEX image (`--hex`) against Flash bounds, `EMBER_BUILD_PROFILE` tag,
/// `ATtiny1616` interrupt vector `JMP` slots, and adjacent CCP write sequences.
pub(crate) fn verify_hex(
    hex_text: &str,
    spec: &BoardSpec,
    safe_bringup: bool,
    otg: bool,
) -> Result<(usize, usize), String> {
    let image = parse_intel_hex(hex_text, spec.flash_size)?;
    let expected_tag = spec.expected_profile_tag(safe_bringup, otg);
    let profile_pos = image
        .windows(expected_tag.len())
        .position(|w| w == expected_tag)
        .ok_or_else(|| {
            let tag_str = String::from_utf8_lossy(&expected_tag);
            format!("missing EMBER_BUILD_PROFILE tag '{tag_str}' in HEX image")
        })?;
    let ccp_seqs = verify_vectors_and_ccp(&image[..profile_pos], spec)?;
    Ok((image.len(), ccp_seqs))
}

/// Encode a flat binary Flash image into standard 16-byte-per-record Intel HEX.
pub(crate) fn to_intel_hex(image: &[u8]) -> String {
    let mut out = String::with_capacity(image.len() * 3 + 32);
    let mut addr = 0usize;
    while addr < image.len() {
        let chunk = &image[addr..(addr + 16).min(image.len())];
        let len_u8 = u8::try_from(chunk.len()).unwrap_or(16);
        let hi = u8::try_from((addr >> 8) & 0xFF).unwrap_or(0);
        let lo = u8::try_from(addr & 0xFF).unwrap_or(0);
        let mut sum = u16::from(len_u8) + u16::from(hi) + u16::from(lo);
        let _ = write!(out, ":{len_u8:02X}{addr:04X}00");
        for &byte in chunk {
            sum += u16::from(byte);
            let _ = write!(out, "{byte:02X}");
        }
        let cksum = (!u8::try_from(sum & 0xFF).unwrap_or(0)).wrapping_add(1);
        let _ = writeln!(out, "{cksum:02X}");
        addr += chunk.len();
    }
    out.push_str(":00000001FF\n");
    out
}

#[cfg(test)]
mod tests {
    use super::{to_intel_hex, verify_elf, verify_hex};
    use crate::boards::LUME_X1_ATTINY1616;

    fn make_minimal_avr_elf(profile_tag: &[u8; 16], good_ccp: bool) -> Vec<u8> {
        let mut text = Vec::with_capacity(140);
        // 31 four-byte JMP entries (`jmp word 62` = byte 124).
        for _ in 0..31 {
            text.extend_from_slice(&0x940Cu16.to_le_bytes());
            text.extend_from_slice(&62u16.to_le_bytes());
        }
        // Append 4 valid (or 1 broken) CCP unlock sequences: OUT 0x34, r24 (0xBF84) + ST Z, r18 (0x8320)
        for idx in 0..4 {
            text.extend_from_slice(&0xBF84u16.to_le_bytes());
            let second = if !good_ccp && idx == 0 {
                0x0000u16 // NOP instead of ST Z -> breaks CCP window
            } else {
                0x8320u16
            };
            text.extend_from_slice(&second.to_le_bytes());
        }

        let rodata = profile_tag.to_vec();
        let text_off = 52usize + 32; // ELF header + 1 PT_LOAD + 4 sections after payload
        let rodata_off = text_off + text.len();
        let shstrtab = b"\0.text\0.rodata\0.shstrtab\0".to_vec();
        let shstr_off = rodata_off + rodata.len();
        let shoff = shstr_off + shstrtab.len();

        let total_flash = text.len() + rodata.len();
        let mut elf = Vec::new();
        // ELF32 header (52 B)
        elf.extend_from_slice(&[0x7F, b'E', b'L', b'F', 1, 1, 1, 0]);
        elf.extend_from_slice(&[0; 8]);
        elf.extend_from_slice(&2u16.to_le_bytes()); // ET_EXEC
        elf.extend_from_slice(&83u16.to_le_bytes()); // EM_AVR
        elf.extend_from_slice(&1u32.to_le_bytes());
        elf.extend_from_slice(&0u32.to_le_bytes());
        elf.extend_from_slice(&52u32.to_le_bytes()); // phoff
        elf.extend_from_slice(&u32::try_from(shoff).expect("shoff").to_le_bytes());
        elf.extend_from_slice(&0u32.to_le_bytes());
        elf.extend_from_slice(&52u16.to_le_bytes()); // ehsize
        elf.extend_from_slice(&32u16.to_le_bytes()); // phentsize
        elf.extend_from_slice(&1u16.to_le_bytes()); // phnum
        elf.extend_from_slice(&40u16.to_le_bytes()); // shentsize
        elf.extend_from_slice(&4u16.to_le_bytes()); // shnum
        elf.extend_from_slice(&3u16.to_le_bytes()); // shstrndx

        // 1 PT_LOAD covering text + rodata at paddr 0
        elf.extend_from_slice(&1u32.to_le_bytes()); // PT_LOAD
        elf.extend_from_slice(&u32::try_from(text_off).expect("off").to_le_bytes());
        elf.extend_from_slice(&0u32.to_le_bytes());
        elf.extend_from_slice(&0u32.to_le_bytes());
        elf.extend_from_slice(&u32::try_from(total_flash).expect("sz").to_le_bytes());
        elf.extend_from_slice(&u32::try_from(total_flash).expect("sz").to_le_bytes());
        elf.extend_from_slice(&5u32.to_le_bytes());
        elf.extend_from_slice(&2u32.to_le_bytes());

        elf.extend_from_slice(&text);
        elf.extend_from_slice(&rodata);
        elf.extend_from_slice(&shstrtab);

        // 4 section headers (40 B each)
        let write_sh = |dst: &mut Vec<u8>, name: u32, ty: u32, addr: u32, off: usize, sz: usize| {
            dst.extend_from_slice(&name.to_le_bytes());
            dst.extend_from_slice(&ty.to_le_bytes());
            dst.extend_from_slice(&0u32.to_le_bytes());
            dst.extend_from_slice(&addr.to_le_bytes());
            dst.extend_from_slice(&u32::try_from(off).expect("off").to_le_bytes());
            dst.extend_from_slice(&u32::try_from(sz).expect("sz").to_le_bytes());
            dst.extend_from_slice(&[0u8; 16]);
        };
        write_sh(&mut elf, 0, 0, 0, 0, 0);
        write_sh(&mut elf, 1, 1, 0, text_off, text.len());
        write_sh(
            &mut elf,
            7,
            1,
            0x0080_8000 + u32::try_from(text.len()).expect("len"),
            rodata_off,
            rodata.len(),
        );
        write_sh(&mut elf, 15, 3, 0, shstr_off, shstrtab.len());
        elf
    }

    #[test]
    fn elf_verifier_accepts_valid_and_rejects_broken_ccp_or_tag() {
        let good = make_minimal_avr_elf(b"EMBR:1001:SAFE  ", true);
        let info = verify_elf(&good, &LUME_X1_ATTINY1616, true, false).expect("valid elf");
        assert_eq!(info.ccp_seqs, 4);
        assert!(verify_elf(&good, &LUME_X1_ATTINY1616, false, false).is_err());

        let bad_ccp = make_minimal_avr_elf(b"EMBR:1001:FULL  ", false);
        assert!(verify_elf(&bad_ccp, &LUME_X1_ATTINY1616, false, false).is_err());

        let hex = to_intel_hex(&info.flash_image);
        assert!(verify_hex(&hex, &LUME_X1_ATTINY1616, true, false).is_ok());
        assert!(verify_hex(&hex, &LUME_X1_ATTINY1616, false, false).is_err());

        let bad_hex = hex.replace(":00000001FF", ":010000000000\n:00000001FF");
        assert!(verify_hex(&bad_hex, &LUME_X1_ATTINY1616, true, false).is_err());

        let bad_ccp_info = to_intel_hex(
            &verify_elf(
                &make_minimal_avr_elf(b"EMBR:1001:SAFE  ", true),
                &LUME_X1_ATTINY1616,
                true,
                false,
            )
            .expect("valid")
            .flash_image,
        );
        assert!(verify_hex(&bad_ccp_info, &LUME_X1_ATTINY1616, true, false).is_ok());
        // Corrupt the 2nd CCP instruction in a fresh HEX without breaking record checksum.
        let mut corrupt_img = info.flash_image;
        corrupt_img[126] = 0x00;
        corrupt_img[127] = 0x00;
        let corrupt_hex = to_intel_hex(&corrupt_img);
        assert!(verify_hex(&corrupt_hex, &LUME_X1_ATTINY1616, true, false).is_err());

        let short_hex = to_intel_hex(&[0x12, 0x34, 0xAB]);
        assert!(short_hex.starts_with(":030000001234AB0C\n:00000001FF\n"));
    }
}
