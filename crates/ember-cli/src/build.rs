// SPDX-License-Identifier: MIT OR Apache-2.0

//! Cargo AVR release builder and post-build ELF/HEX emitter.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::boards::BoardSpec;
use crate::image::{to_intel_hex, verify_elf};

/// Built output artifact path.
#[derive(Debug)]
pub(crate) struct BuildArtifacts {
    pub(crate) hex_path: PathBuf,
}

fn has_repo_markers(dir: &Path) -> bool {
    dir.join("Cargo.toml").is_file() && dir.join("boards").is_dir()
}

fn walk_up_for_root(start: &Path) -> Option<PathBuf> {
    let mut cur = start;
    loop {
        if has_repo_markers(cur) {
            return Some(cur.to_path_buf());
        }
        cur = cur.parent()?;
    }
}

fn find_repo_root() -> Result<PathBuf, String> {
    if let Ok(cwd) = std::env::current_dir()
        && let Some(root) = walk_up_for_root(&cwd)
    {
        return Ok(root);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(root) = walk_up_for_root(&exe)
    {
        return Ok(root);
    }
    Err("must run inside ember-fw repository root or via workspace binary".to_owned())
}

fn run_cargo_avr_build(
    repo_root: &Path,
    spec: &BoardSpec,
    safe_bringup: bool,
    otg: bool,
) -> Result<(), String> {
    let board_dir = repo_root.join(spec.board_dir);
    let mut features = Vec::new();
    if safe_bringup {
        features.push("safe-bringup");
    } else if otg {
        features.push("otg");
    }

    let rustflags = format!(
        "-C target-cpu={} -C linker=rust-lld -C link-arg=-Tmemory.x",
        spec.mcu
    );
    let mut cmd = Command::new("cargo");
    cmd.current_dir(&board_dir)
        .env("RUSTC_BOOTSTRAP", "1")
        .env("RUSTFLAGS", &rustflags)
        .args([
            "build",
            "--locked",
            "--release",
            "--target",
            spec.target,
            "-Z",
            "build-std=core",
        ]);
    if !features.is_empty() {
        cmd.arg("--features").arg(features.join(","));
    }

    let status = cmd
        .status()
        .map_err(|e| format!("failed to invoke cargo for AVR build: {e}"))?;
    if !status.success() {
        return Err(format!("AVR build failed with status {status}"));
    }
    Ok(())
}

/// Build the target board in release mode, verify its ELF/vectors/CCP/tag, and write `.elf`/`.hex`.
pub(crate) fn cmd_build(
    spec: &'static BoardSpec,
    safe_bringup: bool,
    otg: bool,
) -> Result<BuildArtifacts, String> {
    let repo_root = find_repo_root()?;
    run_cargo_avr_build(&repo_root, spec, safe_bringup, otg)?;

    let elf_src = repo_root.join(spec.elf_rel);
    let elf_bytes =
        fs::read(&elf_src).map_err(|e| format!("failed to read ELF {}: {e}", elf_src.display()))?;
    let info = verify_elf(&elf_bytes, spec, safe_bringup, otg)?;

    let out_elf = repo_root.join(format!("{}.elf", spec.out_prefix));
    let out_hex = repo_root.join(format!("{}.hex", spec.out_prefix));
    if let Some(parent) = out_elf.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }
    fs::write(&out_elf, &elf_bytes)
        .map_err(|e| format!("failed to write {}: {e}", out_elf.display()))?;
    fs::write(&out_hex, to_intel_hex(&info.flash_image))
        .map_err(|e| format!("failed to write {}: {e}", out_hex.display()))?;

    let sram_used = info.data_bytes + info.bss_bytes;
    let profile = if safe_bringup {
        "safe-bringup"
    } else if otg {
        "otg"
    } else {
        "full"
    };
    println!(
        "Built {} ({profile}): Flash {}/{} B (text {} + rodata {} + data {}), SRAM {}/{} B (+{} B stack reserve), ccp_seqs={}",
        spec.id,
        info.flash_bytes,
        spec.flash_size,
        info.text_bytes,
        info.rodata_bytes,
        info.data_bytes,
        sram_used,
        spec.sram_avail(),
        spec.sram_stack_reserve,
        info.ccp_seqs,
    );
    println!("Artifacts: {} | {}", out_elf.display(), out_hex.display());

    Ok(BuildArtifacts { hex_path: out_hex })
}
