// SPDX-License-Identifier: MIT OR Apache-2.0

//! Command-line argument parsing via `clap` for `ember-cli`.

use std::fmt::Write as _;
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use crate::boards::{BOARDS, BoardSpec, DEFAULT_BOARD, find_board};

/// Parsed top-level command dispatched by `ember-cli`.
#[derive(Debug)]
pub(crate) enum ParsedCommand {
    Build(BuildArgs),
    Probe(ProbeArgs),
    Flash(FlashArgs),
    Sim(SimArgs),
    Ports,
}

/// Parsed options for `ember build`.
#[derive(Debug)]
pub(crate) struct BuildArgs {
    pub(crate) board: &'static BoardSpec,
    pub(crate) safe_bringup: bool,
    pub(crate) otg: bool,
}

/// Parsed options for `ember sim`.
#[derive(Debug)]
pub(crate) struct SimArgs {
    pub(crate) board: &'static BoardSpec,
    pub(crate) repl: bool,
}

/// Parsed options for `ember probe`.
#[derive(Debug)]
pub(crate) struct ProbeArgs {
    pub(crate) board: &'static BoardSpec,
    pub(crate) port: Option<String>,
}

/// Firmware build profile requested by `ember flash`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BuildProfile {
    Full,
    SafeBringup,
    Otg,
}

/// Parsed options for `ember flash`.
#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "validated CLI options map 1:1 to command-line flags"
)]
pub(crate) struct FlashArgs {
    pub(crate) board: &'static BoardSpec,
    pub(crate) port: Option<String>,
    pub(crate) hex: Option<PathBuf>,
    pub(crate) profile: BuildProfile,
    pub(crate) yes: bool,
    pub(crate) dry_run: bool,
    pub(crate) expect_sernum: Option<String>,
    pub(crate) force_incompatible_nvram: bool,
    pub(crate) program_bod_fuse: bool,
}

fn boards_help_text() -> String {
    let mut out = String::from("BOARDS:\n");
    for board in BOARDS {
        let _ = writeln!(
            out,
            "  {:<22} HWID {}  {}",
            board.id, board.hwid, board.description
        );
    }
    out
}

#[derive(Debug, Parser)]
#[command(
    name = "ember",
    version,
    about = "Ember firmware builder, verifier, simulator, and UPDI flasher",
    after_help = boards_help_text()
)]
struct Cli {
    #[command(subcommand)]
    command: CliSubcommand,
}

#[derive(Debug, Subcommand)]
enum CliSubcommand {
    /// Build AVR release image, run ELF/vector/CCP checks, and emit .elf/.hex.
    Build(RawBuildArgs),
    /// Inspect UPDI target signature, serial number, fuses, and NVRAM state.
    Probe(RawProbeArgs),
    /// Verify image & preflight checks, back up NVRAM, and flash via UPDI.
    Flash(RawFlashArgs),
    /// Launch interactive terminal flashlight simulator (real-time TUI or --repl).
    Sim(RawSimArgs),
    /// List detected host serial ports and highlight likely `SerialUPDI` devices.
    Ports,
}

#[derive(Debug, Args)]
struct RawBuildArgs {
    /// Target board identifier.
    #[arg(long, default_value = DEFAULT_BOARD.id, value_parser = find_board, value_name = "ID")]
    board: &'static BoardSpec,

    /// Bench bring-up cap (V250 off, NVRAM bypassed).
    #[arg(long, conflicts_with = "otg")]
    safe_bringup: bool,

    /// Enable opt-in USB-C OTG host mode.
    #[arg(long)]
    otg: bool,
}

#[derive(Debug, Args)]
struct RawProbeArgs {
    /// Target board identifier.
    #[arg(long, default_value = DEFAULT_BOARD.id, value_parser = find_board, value_name = "ID")]
    board: &'static BoardSpec,

    /// Serial port for UPDI programmer.
    #[arg(long, value_name = "PATH")]
    port: Option<String>,
}

#[derive(Debug, Args)]
struct RawSimArgs {
    /// Target board identifier.
    #[arg(long, default_value = DEFAULT_BOARD.id, value_parser = find_board, value_name = "ID")]
    board: &'static BoardSpec,

    /// Force the line-oriented REPL instead of the real-time TUI dashboard.
    #[arg(long)]
    repl: bool,
}

#[derive(Debug, Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "clap CLI flags map 1:1 to command-line options"
)]
struct RawFlashArgs {
    /// Target board identifier.
    #[arg(long, default_value = DEFAULT_BOARD.id, value_parser = find_board, value_name = "ID")]
    board: &'static BoardSpec,

    /// Serial port for UPDI programmer.
    #[arg(long, value_name = "PATH")]
    port: Option<String>,

    /// Flash an existing Intel HEX instead of building.
    #[arg(long, value_name = "PATH")]
    hex: Option<PathBuf>,

    /// Bench bring-up cap (V250 off, NVRAM bypassed).
    #[arg(long, conflicts_with = "otg")]
    safe_bringup: bool,

    /// Enable opt-in USB-C OTG host mode.
    #[arg(long)]
    otg: bool,

    /// Skip interactive confirmation prompt.
    #[arg(short = 'y', long)]
    yes: bool,

    /// Build/verify image and inspect probe plan without writing flash/EEPROM.
    #[arg(long)]
    dry_run: bool,

    /// Require matching target MCU SERNUM before erase/write.
    #[arg(long, value_name = "HEX", conflicts_with = "allow_any_sernum")]
    expect_sernum: Option<String>,

    /// Acknowledge flashing without a pinned target SERNUM.
    #[arg(long)]
    allow_any_sernum: bool,

    /// Erase incompatible NVRAM slot versions during flash.
    #[arg(long = "force-erase-nvram")]
    force_incompatible_nvram: bool,

    /// Program required BODCFG fuse (`fuse1`) on fresh factory-stock boards (never touches UPDI/`SYSCFG0`).
    #[arg(long)]
    program_bod_fuse: bool,
}

impl RawFlashArgs {
    fn validate(self) -> Result<FlashArgs, String> {
        if !self.dry_run && self.expect_sernum.is_none() && !self.allow_any_sernum {
            return Err(
                "flash requires `--expect-sernum <hex>` (use `ember probe` first) or `--allow-any-sernum`"
                    .to_owned(),
            );
        }

        let profile = if self.safe_bringup {
            BuildProfile::SafeBringup
        } else if self.otg {
            BuildProfile::Otg
        } else {
            BuildProfile::Full
        };

        Ok(FlashArgs {
            board: self.board,
            port: self.port,
            hex: self.hex,
            profile,
            yes: self.yes,
            dry_run: self.dry_run,
            expect_sernum: self.expect_sernum,
            force_incompatible_nvram: self.force_incompatible_nvram,
            program_bod_fuse: self.program_bod_fuse,
        })
    }
}

/// Parse process CLI arguments into a validated [`ParsedCommand`].
pub(crate) fn parse_cli() -> Result<ParsedCommand, String> {
    convert_cli(Cli::parse())
}

fn convert_cli(cli: Cli) -> Result<ParsedCommand, String> {
    match cli.command {
        CliSubcommand::Build(raw) => Ok(ParsedCommand::Build(BuildArgs {
            board: raw.board,
            safe_bringup: raw.safe_bringup,
            otg: raw.otg,
        })),
        CliSubcommand::Probe(raw) => Ok(ParsedCommand::Probe(ProbeArgs {
            board: raw.board,
            port: raw.port,
        })),
        CliSubcommand::Flash(raw) => Ok(ParsedCommand::Flash(raw.validate()?)),
        CliSubcommand::Sim(raw) => Ok(ParsedCommand::Sim(SimArgs {
            board: raw.board,
            repl: raw.repl,
        })),
        CliSubcommand::Ports => Ok(ParsedCommand::Ports),
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser as _;

    use super::{BuildProfile, Cli, ParsedCommand, convert_cli};
    use crate::boards::DEFAULT_BOARD;

    fn parse_from(args: &[&str]) -> Result<ParsedCommand, String> {
        let cli = Cli::try_parse_from(args).map_err(|e| e.to_string())?;
        convert_cli(cli)
    }

    #[test]
    fn subcommands_flag_equals_and_conflicts() {
        let ParsedCommand::Build(b) =
            parse_from(&["ember", "build", "--safe-bringup"]).expect("build")
        else {
            panic!("expected Build");
        };
        assert_eq!(b.board.id, DEFAULT_BOARD.id);
        assert!(b.safe_bringup);
        assert!(!b.otg);

        assert!(parse_from(&["ember", "build", "--safe-bringup", "--otg"]).is_err());
        assert!(parse_from(&["ember", "build", "--bogus"]).is_err());

        let ParsedCommand::Sim(s) =
            parse_from(&["ember", "sim", "--board=lume-x1-attiny1616", "--repl"]).expect("sim")
        else {
            panic!("expected Sim");
        };
        assert_eq!(s.board.id, "lume-x1-attiny1616");
        assert!(s.repl);

        assert!(matches!(
            parse_from(&["ember", "ports"]).expect("ports"),
            ParsedCommand::Ports
        ));
    }

    #[test]
    fn flash_sernum_guard_and_probe_enforced() {
        assert!(parse_from(&["ember", "flash"]).is_err());
        assert!(parse_from(&["ember", "flash", "--dry-run"]).is_ok());
        assert!(
            parse_from(&[
                "ember",
                "flash",
                "--expect-sernum=AABBCCDD",
                "--allow-any-sernum"
            ])
            .is_err()
        );

        let ParsedCommand::Flash(f) = parse_from(&[
            "ember",
            "flash",
            "--expect-sernum=AABB",
            "-y",
            "--otg",
            "--program-bod-fuse",
        ])
        .expect("flash") else {
            panic!("expected Flash");
        };
        assert_eq!(f.expect_sernum.as_deref(), Some("AABB"));
        assert!(f.yes);
        assert_eq!(f.profile, BuildProfile::Otg);
        assert!(f.program_bod_fuse);

        let ParsedCommand::Probe(p) =
            parse_from(&["ember", "probe", "--port=/dev/cu.usbserial-1"]).expect("probe")
        else {
            panic!("expected Probe");
        };
        assert_eq!(p.port.as_deref(), Some("/dev/cu.usbserial-1"));
    }
}
