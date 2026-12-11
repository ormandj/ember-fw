// SPDX-License-Identifier: MIT OR Apache-2.0

//! Pre-flight UPDI probe, fuse/signature/SERNUM/EEPROM validation, and safe single-session flash workflow.

use std::io::{self, Write as _};
use std::path::Path;

use ember_core::config::CONFIG_VERSION;

use crate::args::{BuildProfile, FlashArgs, ProbeArgs};
use crate::boards::BoardSpec;
use crate::build::cmd_build;
use crate::eeprom::{EepromOutcome, inspect_eeprom_backup};
use crate::image::verify_hex;
use crate::updi::{AvrdudeSession, EepromFlashAction, UpdiTransport, resolve_serial_port_path};

/// Probe result captured before any erase/write operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProbeSummary {
    pub(crate) signature: [u8; 3],
    pub(crate) sernum: String,
    pub(crate) fuses: [u8; 7],
    pub(crate) eeprom: EepromOutcome,
}

/// Validate MCU silicon signature, fuse configuration, and optional pinned `SERNUM`.
///
/// Crucially, `SYSCFG0` (`fuses[3]` -> fuse5) MUST have `RSTPINCFG = UPDI` (`(syscfg0 & 0x0C) == 0x04`);
/// changing it to GPIO would permanently brick standard UPDI reprogramming without high-voltage pulse recovery.
pub(crate) fn validate_preflight_fuses(
    spec: &BoardSpec,
    signature: [u8; 3],
    fuses: [u8; 7],
    sernum: &str,
    expect_sernum: Option<&str>,
) -> Result<(), String> {
    if signature != spec.signature {
        return Err(format!(
            "unexpected signature {:02X}{:02X}{:02X}; expected {} ({:02X}{:02X}{:02X})",
            signature[0],
            signature[1],
            signature[2],
            spec.signature_desc,
            spec.signature[0],
            spec.signature[1],
            spec.signature[2],
        ));
    }
    let syscfg0 = fuses[3];
    if (syscfg0 & 0x0C) != 0x04 {
        return Err(format!(
            "refusing to proceed: fuse5/SYSCFG0=0x{syscfg0:02x} does not keep UPDI pin active ((syscfg0 & 0x0C) != 0x04)"
        ));
    }
    if let Some(expected) = expect_sernum
        && !sernum.eq_ignore_ascii_case(expected)
    {
        return Err(format!(
            "target SERNUM '{sernum}' does not match expected '{expected}'"
        ));
    }
    Ok(())
}

/// Run single-session probe checks over any `UpdiTransport` implementation.
pub(crate) fn probe_in_session<T: UpdiTransport>(
    transport: &mut T,
    spec: &BoardSpec,
) -> Result<ProbeSummary, String> {
    let raw = transport.probe_all()?;
    validate_preflight_fuses(spec, raw.signature, raw.fuses, &raw.sernum, None)?;
    let eeprom = inspect_eeprom_backup(&raw.eeprom);
    Ok(ProbeSummary {
        signature: raw.signature,
        sernum: raw.sernum,
        fuses: raw.fuses,
        eeprom,
    })
}

/// Execute probe command (`ember probe`).
pub(crate) fn cmd_probe(args: &ProbeArgs) -> Result<(), String> {
    let port = resolve_serial_port_path(args.port.as_deref())?;
    let mut session = AvrdudeSession::open(args.board, port.clone())?;
    let summary = probe_in_session(&mut session, args.board)?;
    println!("Port:      {port}");
    println!(
        "Board:     {} ({}, HWID {})",
        args.board.id, args.board.signature_desc, args.board.hwid
    );
    println!(
        "Signature: {:02X} {:02X} {:02X}",
        summary.signature[0], summary.signature[1], summary.signature[2]
    );
    println!("SERNUM:    {}", summary.sernum);
    println!(
        "Fuses:     0={:02X} 1={:02X} 2={:02X} 5={:02X} 6={:02X} 7={:02X} 8={:02X}",
        summary.fuses[0],
        summary.fuses[1],
        summary.fuses[2],
        summary.fuses[3],
        summary.fuses[4],
        summary.fuses[5],
        summary.fuses[6],
    );
    if BoardSpec::bodcfg_valid(summary.fuses[1]) {
        println!("BODCFG:    OK (0x{:02X})", summary.fuses[1]);
    } else {
        println!(
            "BODCFG:    NEEDS UPDATE (0x{:02X} != 0x{:02X}; pass --program-bod-fuse on first flash)",
            summary.fuses[1], args.board.target_bodcfg
        );
    }
    match &summary.eeprom {
        EepromOutcome::Blank => println!("EEPROM:    blank / unformatted"),
        EepromOutcome::Compatible { seq, config, .. } => {
            println!(
                "EEPROM:    compatible v{CONFIG_VERSION} slot seq={seq} (last_level={}, stepped={}, aux={:?}/{:?})",
                config.last_level, config.stepped, config.aux_brightness, config.aux_mode
            );
        }
        EepromOutcome::Incompatible { seq, version } => {
            println!("EEPROM:    INCOMPATIBLE slot seq={seq} (config version {version})");
        }
    }
    Ok(())
}

struct FlashPlan<'a> {
    bod_fuse: Option<u8>,
    eeprom_action: EepromFlashAction<'a>,
}

fn resolve_flash_plan<'a>(
    spec: &BoardSpec,
    summary: &'a ProbeSummary,
    expect_sernum: Option<&str>,
    force_incompatible_nvram: bool,
    program_bod_fuse: bool,
) -> Result<FlashPlan<'a>, String> {
    validate_preflight_fuses(
        spec,
        summary.signature,
        summary.fuses,
        &summary.sernum,
        expect_sernum,
    )?;

    let bod_fuse = if BoardSpec::bodcfg_valid(summary.fuses[1]) {
        None
    } else if program_bod_fuse {
        Some(spec.target_bodcfg)
    } else {
        return Err(format!(
            "fuse1/BODCFG=0x{:02X} disables brownout detection (Ember requires 2.6 V BOD, e.g. 0x{:02X}); pass --program-bod-fuse to program fuse1 safely",
            summary.fuses[1], spec.target_bodcfg
        ));
    };

    let eeprom_action = match &summary.eeprom {
        EepromOutcome::Blank => EepromFlashAction::Skip,
        EepromOutcome::Compatible { raw, .. } => EepromFlashAction::Write(raw),
        EepromOutcome::Incompatible { .. } if force_incompatible_nvram => EepromFlashAction::Erase,
        EepromOutcome::Incompatible { .. } => {
            return Err(
                "existing EEPROM contains incompatible config version; pass --force-erase-nvram to proceed"
                    .to_owned(),
            );
        }
    };

    Ok(FlashPlan {
        bod_fuse,
        eeprom_action,
    })
}

fn confirm_flash(
    spec: &BoardSpec,
    sernum: &str,
    hex_path: &Path,
    bod_fuse: Option<u8>,
) -> Result<(), String> {
    let fuse_note = bod_fuse.map_or_else(String::new, |bod| {
        format!(" (+ program fuse1/BODCFG=0x{bod:02X})")
    });
    print!(
        "Flash {} (HWID {}) SERNUM={sernum}{fuse_note} with {}? [y/N]: ",
        spec.id,
        spec.hwid,
        hex_path.display()
    );
    io::stdout()
        .flush()
        .map_err(|e| format!("stdout flush failed: {e}"))?;
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .map_err(|e| format!("failed reading confirmation: {e}"))?;
    if !matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
        return Err("aborted by user".to_owned());
    }
    Ok(())
}

/// Execute `ember flash`.
pub(crate) fn cmd_flash(args: &FlashArgs) -> Result<(), String> {
    let (safe_bringup, otg) = match args.profile {
        BuildProfile::Full => (false, false),
        BuildProfile::SafeBringup => (true, false),
        BuildProfile::Otg => (false, true),
    };
    let hex_path = match &args.hex {
        Some(path) => {
            if !path.is_file() {
                return Err(format!("HEX image not found: {}", path.display()));
            }
            let hex_text = std::fs::read_to_string(path)
                .map_err(|e| format!("failed to read HEX {}: {e}", path.display()))?;
            let (flash_bytes, ccp_seqs) = verify_hex(&hex_text, args.board, safe_bringup, otg)?;
            println!(
                "Verified HEX {}: Flash {}/{} B, ccp_seqs={ccp_seqs}",
                path.display(),
                flash_bytes,
                args.board.flash_size
            );
            path.clone()
        }
        None => cmd_build(args.board, safe_bringup, otg)?.hex_path,
    };

    let port = resolve_serial_port_path(args.port.as_deref())?;
    let mut session = AvrdudeSession::open(args.board, port.clone())?;
    let summary = probe_in_session(&mut session, args.board)?;
    let plan = resolve_flash_plan(
        args.board,
        &summary,
        args.expect_sernum.as_deref(),
        args.force_incompatible_nvram,
        args.program_bod_fuse,
    )?;

    if args.dry_run {
        let bod_note = plan.bod_fuse.map_or_else(
            || format!("OK (0x{:02X})", summary.fuses[1]),
            |bod| format!("would program 0x{:02X} -> 0x{bod:02X}", summary.fuses[1]),
        );
        println!(
            "Dry run passed on {port}: {} SERNUM={}, BODCFG={bod_note}, image={}",
            args.board.id,
            summary.sernum,
            hex_path.display()
        );
        return Ok(());
    }

    if !args.yes {
        confirm_flash(args.board, &summary.sernum, &hex_path, plan.bod_fuse)?;
    }

    session.wait_port_ready()?;
    session.flash_bundle(&hex_path, plan.bod_fuse, plan.eeprom_action)?;
    if let Some(bod) = plan.bod_fuse {
        println!(
            "Flashed {} SERNUM={} (BODCFG=0x{bod:02X}) successfully via {port}",
            args.board.id, summary.sernum
        );
    } else {
        println!(
            "Flashed {} SERNUM={} successfully via {port}",
            args.board.id, summary.sernum
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{
        ProbeSummary, UpdiTransport, probe_in_session, resolve_flash_plan, validate_preflight_fuses,
    };
    use crate::boards::LUME_X1_ATTINY1616;
    use crate::updi::{EepromFlashAction, RawProbeData};
    use ember_core::config::{CONFIG_MAGIC, Config};
    use ember_hal::nvram_slot::{SLOT_LEN, encode_slot};

    struct MockTransport {
        signature: [u8; 3],
        sernum: String,
        fuses: [u8; 7],
        eeprom: [u8; 256],
        flashed: bool,
        programmed_bod: Option<u8>,
        wrote_eeprom: bool,
        erased_eeprom: bool,
    }

    impl Default for MockTransport {
        fn default() -> Self {
            Self {
                signature: LUME_X1_ATTINY1616.signature,
                sernum: "112233445566".to_owned(),
                fuses: [0x00, 0x5E, 0x02, 0xF6, 0x07, 0x00, 0x00],
                eeprom: [0xFF; 256],
                flashed: false,
                programmed_bod: None,
                wrote_eeprom: false,
                erased_eeprom: false,
            }
        }
    }

    impl UpdiTransport for MockTransport {
        fn probe_all(&mut self) -> Result<RawProbeData, String> {
            Ok(RawProbeData {
                signature: self.signature,
                sernum: self.sernum.clone(),
                fuses: self.fuses,
                eeprom: self.eeprom,
            })
        }

        fn flash_bundle(
            &mut self,
            _hex_path: &Path,
            bod_fuse: Option<u8>,
            eeprom: EepromFlashAction<'_>,
        ) -> Result<(), String> {
            self.flashed = true;
            self.programmed_bod = bod_fuse;
            match eeprom {
                EepromFlashAction::Skip => {}
                EepromFlashAction::Write(data) => {
                    self.wrote_eeprom = true;
                    self.eeprom = *data;
                }
                EepromFlashAction::Erase => {
                    self.erased_eeprom = true;
                    self.eeprom = [0xFF; 256];
                }
            }
            Ok(())
        }
    }

    fn run_mock_flash(
        t: &mut MockTransport,
        expect_sernum: Option<&str>,
        force_nvram: bool,
        program_bod: bool,
        dry_run: bool,
    ) -> Result<ProbeSummary, String> {
        let summary = probe_in_session(t, &LUME_X1_ATTINY1616)?;
        let plan = resolve_flash_plan(
            &LUME_X1_ATTINY1616,
            &summary,
            expect_sernum,
            force_nvram,
            program_bod,
        )?;
        if !dry_run {
            t.wait_port_ready()?;
            t.flash_bundle(Path::new("dummy.hex"), plan.bod_fuse, plan.eeprom_action)?;
        }
        Ok(summary)
    }

    #[test]
    fn fuse_and_sernum_preflight_blocks_unsafe_targets() {
        let mut t = MockTransport::default();
        assert!(probe_in_session(&mut t, &LUME_X1_ATTINY1616).is_ok());

        // Unsafe SYSCFG0 (RSTPINCFG != UPDI) must fail even if everything else matches.
        let mut unsafe_fuses = t.fuses;
        unsafe_fuses[3] = 0xF0;
        assert!(
            validate_preflight_fuses(
                &LUME_X1_ATTINY1616,
                t.signature,
                unsafe_fuses,
                &t.sernum,
                None
            )
            .is_err()
        );

        // Wrong signature must fail.
        assert!(
            validate_preflight_fuses(
                &LUME_X1_ATTINY1616,
                [0x1E, 0x95, 0x0F],
                t.fuses,
                &t.sernum,
                None
            )
            .is_err()
        );

        // Mismatched expected sernum must fail.
        assert!(run_mock_flash(&mut t, Some("DEADBEEF"), false, false, false).is_err());
        assert!(!t.flashed);

        // Factory-stock BODCFG=0x00 is rejected without --program-bod-fuse and programmed with it.
        t.fuses[1] = 0x00;
        assert!(run_mock_flash(&mut t, Some("112233445566"), false, false, false).is_err());
        assert!(!t.flashed);

        run_mock_flash(&mut t, Some("112233445566"), false, true, false)
            .expect("flash with BOD update");
        assert!(t.flashed);
        assert_eq!(t.programmed_bod, Some(0x5E));
    }

    #[test]
    fn compatible_nvram_preserved_and_incompatible_requires_force() {
        let mut t = MockTransport::default();
        let cfg = Config {
            last_level: 88,
            ..Config::default()
        };
        t.eeprom[0..SLOT_LEN].copy_from_slice(&encode_slot(5, &cfg.to_bytes(), true));
        run_mock_flash(&mut t, Some("112233445566"), false, false, false).expect("flash succeeds");
        assert!(t.flashed);
        assert_eq!(t.programmed_bod, None);
        assert!(t.wrote_eeprom);
        assert!(!t.erased_eeprom);

        // Inject incompatible future v9 slot.
        let mut future = [0u8; 8];
        future[0..2].copy_from_slice(&CONFIG_MAGIC);
        future[2] = 9;
        t.eeprom[SLOT_LEN..2 * SLOT_LEN].copy_from_slice(&encode_slot(6, &future, true));
        t.flashed = false;
        t.wrote_eeprom = false;

        assert!(run_mock_flash(&mut t, None, false, false, false).is_err());
        assert!(!t.flashed);

        run_mock_flash(&mut t, None, true, false, false).expect("forced flash succeeds");
        assert!(t.flashed);
        assert!(t.erased_eeprom);
        assert_eq!(t.eeprom, [0xFF; 256]);
    }
}
