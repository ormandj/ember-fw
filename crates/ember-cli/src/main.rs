// SPDX-License-Identifier: MIT OR Apache-2.0

//! Ember CLI: pure-Rust build, ELF/CCP verification, interactive simulator, and UPDI flasher.

#![expect(
    clippy::redundant_pub_crate,
    reason = "conflicts with rustc unreachable_pub in binary-only crate modules"
)]

mod args;
mod boards;
mod build;
mod eeprom;
mod flash;
mod image;
mod sim;
mod updi;

use std::process::ExitCode;

use crate::args::{ParsedCommand, parse_cli};
use crate::build::cmd_build;
use crate::flash::{cmd_flash, cmd_probe};
use crate::sim::cmd_sim;
use crate::updi::list_serial_ports;

fn cmd_ports() -> Result<(), String> {
    let ports = list_serial_ports()?;
    if ports.is_empty() {
        println!("No serial ports detected.");
        return Ok(());
    }
    println!("Detected serial ports:");
    for (path, likely_updi) in ports {
        if likely_updi {
            println!("  {}  [likely SerialUPDI]", path.display());
        } else {
            println!("  {}", path.display());
        }
    }
    Ok(())
}

fn run() -> Result<(), String> {
    match parse_cli()? {
        ParsedCommand::Build(opts) => {
            cmd_build(opts.board, opts.safe_bringup, opts.otg)?;
            Ok(())
        }
        ParsedCommand::Probe(opts) => cmd_probe(&opts),
        ParsedCommand::Flash(opts) => cmd_flash(&opts),
        ParsedCommand::Sim(opts) => cmd_sim(opts.board, opts.repl),
        ParsedCommand::Ports => cmd_ports(),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}
