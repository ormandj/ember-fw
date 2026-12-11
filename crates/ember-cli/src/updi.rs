// SPDX-License-Identifier: MIT OR Apache-2.0

//! Single-session, serial-locked UPDI transport abstraction backed by `avrdude` and `serial2`.

use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::boards::BoardSpec;

/// Raw target identification, fuses, and EEPROM contents read in a single UPDI session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RawProbeData {
    pub(crate) signature: [u8; 3],
    pub(crate) sernum: String,
    pub(crate) fuses: [u8; 7],
    pub(crate) eeprom: [u8; 256],
}

/// EEPROM action bundled into the single-session flash transaction.
#[derive(Debug, Clone, Copy)]
pub(crate) enum EepromFlashAction<'a> {
    Skip,
    Write(&'a [u8; 256]),
    Erase,
}

/// Hardware programmer transport used by `probe` and `flash` workflows.
pub(crate) trait UpdiTransport {
    fn probe_all(&mut self) -> Result<RawProbeData, String>;
    fn flash_bundle(
        &mut self,
        hex_path: &Path,
        bod_fuse: Option<u8>,
        eeprom: EepromFlashAction<'_>,
    ) -> Result<(), String>;

    fn wait_port_ready(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// Live `avrdude` `SerialUPDI` session protected by a per-port PID lockfile.
pub(crate) struct AvrdudeSession {
    part: &'static str,
    port: String,
    _lock: CleanupFileGuard,
}

struct CleanupFileGuard {
    path: PathBuf,
}

impl Drop for CleanupFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Returns `true` when `path` matches a typical USB-UART / `SerialUPDI` device name.
pub(crate) fn is_likely_updi_port(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    let win_name = raw.strip_prefix(r"\\.\").unwrap_or(&raw);
    let win_bytes = win_name.as_bytes();
    if let (Some(prefix), Some(digits)) = (win_bytes.get(..3), win_bytes.get(3..))
        && !digits.is_empty()
        && prefix.eq_ignore_ascii_case(b"COM")
        && digits.iter().all(u8::is_ascii_digit)
    {
        return true;
    }

    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_else(|| raw.as_ref());
    file_name.starts_with("cu.usbserial")
        || file_name.starts_with("cu.usbmodem")
        || file_name.starts_with("ttyUSB")
        || file_name.starts_with("ttyACM")
}

/// Select the unique likely `SerialUPDI` port from an enumerated list.
pub(crate) fn select_updi_port(ports: &[PathBuf]) -> Result<String, String> {
    let mut matches: Vec<String> = ports
        .iter()
        .filter(|path| is_likely_updi_port(path))
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    matches.sort();
    matches.dedup();

    match matches.len() {
        1 => Ok(matches.swap_remove(0)),
        2.. => Err(format!(
            "multiple SerialUPDI ports found ({}); pass --port <path>",
            matches.join(", ")
        )),
        0 if ports.is_empty() => Err("no serial ports found; pass --port <path>".to_owned()),
        0 => {
            let mut others: Vec<String> = ports
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            others.sort();
            Err(format!(
                "no likely SerialUPDI port found (available: {}); pass --port <path>",
                others.join(", ")
            ))
        }
    }
}

/// Enumerate all available serial ports via `serial2`, flagging likely `SerialUPDI` devices.
pub(crate) fn list_serial_ports() -> Result<Vec<(PathBuf, bool)>, String> {
    let mut ports = serial2::SerialPort::available_ports()
        .map_err(|e| format!("failed to enumerate serial ports: {e}"))?;
    ports.sort();
    Ok(ports
        .into_iter()
        .map(|path| {
            let likely = is_likely_updi_port(&path);
            (path, likely)
        })
        .collect())
}

/// Normalize or auto-detect the `SerialUPDI` USB-UART port path via `serial2`.
pub(crate) fn resolve_serial_port_path(explicit: Option<&str>) -> Result<String, String> {
    if let Some(port) = explicit {
        return Ok(port.to_owned());
    }
    let ports = serial2::SerialPort::available_ports()
        .map_err(|e| format!("failed to enumerate serial ports: {e}"))?;
    select_updi_port(&ports)
}

/// Compute deterministic lockfile path for a serial port.
pub(crate) fn port_lock_path(port: &str) -> PathBuf {
    let sanitized: String = port
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    std::env::temp_dir().join(format!("ember-updi-{sanitized}.lock"))
}

/// Acquire an exclusive advisory lockfile (`create_new(true)`) to block concurrent UPDI access.
pub(crate) fn acquire_file_lock(lock_path: &Path) -> Result<File, String> {
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(lock_path)
    {
        Ok(file) => Ok(file),
        Err(err) if err.kind() == ErrorKind::AlreadyExists => Err(format!(
            "UPDI port lock exists at {} (another flash/probe is active, or remove stale lock)",
            lock_path.display()
        )),
        Err(err) => Err(format!(
            "failed to create lock {}: {err}",
            lock_path.display()
        )),
    }
}

/// Parse space/comma-separated `0xHH` or bare hex bytes dumped by `avrdude -U ...:r:-:h`.
pub(crate) fn parse_avrdude_dump(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for token in text.split(|c: char| c.is_ascii_whitespace() || c == ',') {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            continue;
        }
        let hex = trimmed
            .strip_prefix("0x")
            .or_else(|| trimmed.strip_prefix("0X"))
            .unwrap_or(trimmed);
        let byte = u8::from_str_radix(hex, 16)
            .map_err(|e| format!("invalid hex byte '{trimmed}' in avrdude output: {e}"))?;
        out.push(byte);
    }
    Ok(out)
}

/// Parse the 9 lines emitted by the batched `avrdude` probe (`signature`, `sernum`, `fuse0..=8`).
pub(crate) fn parse_probe_stdout(stdout: &str) -> Result<([u8; 3], String, [u8; 7]), String> {
    let lines: Vec<&str> = stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.len() != 9 {
        return Err(format!(
            "expected 9 probe output lines from avrdude, got {}",
            lines.len()
        ));
    }

    let sig_bytes = parse_avrdude_dump(lines[0])?;
    if sig_bytes.len() < 3 {
        return Err(format!("short signature read ({} bytes)", sig_bytes.len()));
    }
    let signature = [sig_bytes[0], sig_bytes[1], sig_bytes[2]];

    let sernum_bytes = parse_avrdude_dump(lines[1])?;
    if sernum_bytes.is_empty() {
        return Err("empty sernum dump from avrdude".to_owned());
    }
    let mut sernum = String::with_capacity(sernum_bytes.len() * 2);
    for byte in sernum_bytes {
        let _ = write!(sernum, "{byte:02X}");
    }

    let mut fuses = [0u8; 7];
    for (idx, slot) in fuses.iter_mut().enumerate() {
        let bytes = parse_avrdude_dump(lines[idx + 2])?;
        *slot = *bytes
            .first()
            .ok_or_else(|| format!("empty fuse read at probe index {idx}"))?;
    }

    Ok((signature, sernum, fuses))
}

fn is_avrdude_config_noise(line: &str) -> bool {
    line.contains("avr_mem_order[]")
        || line.starts_with("Error: unable to locate ")
        || line.starts_with("Warning: revise fileio_mem_offset")
        || line.starts_with("Warning: config file version")
}

/// Filter known benign `avrdude.conf` XMEGA parse chatter while preserving real errors.
pub(crate) fn summarize_avrdude_stderr(stderr: &str) -> String {
    let filtered: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !is_avrdude_config_noise(line))
        .collect();
    if filtered.is_empty() {
        let raw: Vec<&str> = stderr
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        let skip = raw.len().saturating_sub(6);
        return raw.into_iter().skip(skip).collect::<Vec<_>>().join("\n");
    }
    let skip = filtered.len().saturating_sub(12);
    filtered
        .into_iter()
        .skip(skip)
        .collect::<Vec<_>>()
        .join("\n")
}

impl AvrdudeSession {
    /// Open a locked UPDI session targeting `spec` on `port`.
    pub(crate) fn open(spec: &BoardSpec, port: String) -> Result<Self, String> {
        let lock_path = port_lock_path(&port);
        let _file = acquire_file_lock(&lock_path)?;
        Ok(Self {
            part: spec.avrdude_part,
            port,
            _lock: CleanupFileGuard { path: lock_path },
        })
    }

    fn run_avrdude<S: AsRef<OsStr>>(&self, extra_args: &[S]) -> Result<String, String> {
        let mut cmd = Command::new("avrdude");
        cmd.args(["-c", "serialupdi", "-p", self.part, "-P", &self.port])
            .args(extra_args);
        let output = cmd
            .output()
            .map_err(|e| format!("failed to execute avrdude: {e}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let summary = summarize_avrdude_stderr(&stderr);
            return Err(format!("avrdude failed ({}): {summary}", output.status));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

impl UpdiTransport for AvrdudeSession {
    fn probe_all(&mut self) -> Result<RawProbeData, String> {
        let eeprom_tmp = CleanupFileGuard {
            path: std::env::temp_dir()
                .join(format!("ember-probe-eeprom-{}.bin", std::process::id())),
        };
        let eeprom_arg = format!("eeprom:r:{}:r", eeprom_tmp.path.display());
        let stdout = self.run_avrdude(&[
            "-U",
            "signature:r:-:h",
            "-U",
            "sernum:r:-:h",
            "-U",
            "fuse0:r:-:h",
            "-U",
            "fuse1:r:-:h",
            "-U",
            "fuse2:r:-:h",
            "-U",
            "fuse5:r:-:h",
            "-U",
            "fuse6:r:-:h",
            "-U",
            "fuse7:r:-:h",
            "-U",
            "fuse8:r:-:h",
            "-U",
            &eeprom_arg,
        ])?;

        let (signature, sernum, fuses) = parse_probe_stdout(&stdout)?;
        let raw_eeprom = fs::read(&eeprom_tmp.path).map_err(|e| {
            format!(
                "failed to read probed EEPROM {}: {e}",
                eeprom_tmp.path.display()
            )
        })?;
        if raw_eeprom.len() != 256 {
            return Err(format!(
                "expected 256 EEPROM bytes from probe, got {}",
                raw_eeprom.len()
            ));
        }
        let mut eeprom = [0xFFu8; 256];
        eeprom.copy_from_slice(&raw_eeprom);

        Ok(RawProbeData {
            signature,
            sernum,
            fuses,
            eeprom,
        })
    }

    fn wait_port_ready(&mut self) -> Result<(), String> {
        // Give the MCU/USB-UART bridge time to recover if target firmware ran a boot surge on UPDI exit.
        std::thread::sleep(Duration::from_millis(300));
        let mut last_err = String::new();
        for _ in 0..30 {
            match serial2::SerialPort::open(&self.port, 9600) {
                Ok(port) => {
                    drop(port);
                    std::thread::sleep(Duration::from_millis(50));
                    return Ok(());
                }
                Err(err) => {
                    last_err = err.to_string();
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
        Err(format!(
            "serial port {} did not become ready before flash: {last_err}",
            self.port
        ))
    }

    fn flash_bundle(
        &mut self,
        hex_path: &Path,
        bod_fuse: Option<u8>,
        eeprom: EepromFlashAction<'_>,
    ) -> Result<(), String> {
        let mut args = vec![
            "-e".to_owned(),
            "-U".to_owned(),
            format!("flash:w:{}:i", hex_path.display()),
        ];

        if let Some(bod) = bod_fuse {
            args.push("-U".to_owned());
            args.push(format!("fuse1:w:0x{bod:02x}:m"));
        }

        let _eeprom_guard = match eeprom {
            EepromFlashAction::Skip => None,
            EepromFlashAction::Write(data) => {
                let path = std::env::temp_dir()
                    .join(format!("ember-eeprom-write-{}.bin", std::process::id()));
                fs::write(&path, data)
                    .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
                args.push("-U".to_owned());
                args.push(format!("eeprom:w:{}:r", path.display()));
                Some(CleanupFileGuard { path })
            }
            EepromFlashAction::Erase => {
                let path = std::env::temp_dir()
                    .join(format!("ember-eeprom-erase-{}.bin", std::process::id()));
                fs::write(&path, [0xFFu8; 256])
                    .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
                args.push("-U".to_owned());
                args.push(format!("eeprom:w:{}:r", path.display()));
                Some(CleanupFileGuard { path })
            }
        };

        self.run_avrdude(&args).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::{
        acquire_file_lock, is_likely_updi_port, parse_avrdude_dump, parse_probe_stdout,
        port_lock_path, select_updi_port, summarize_avrdude_stderr,
    };

    #[test]
    fn lockfile_and_hex_dump_parser() {
        let lock = port_lock_path("/dev/cu.usbserial-test-only");
        let _ = fs::remove_file(&lock);
        assert!(acquire_file_lock(&lock).is_ok());
        assert!(acquire_file_lock(&lock).is_err());
        let _ = fs::remove_file(&lock);

        let parsed = parse_avrdude_dump("0x1e, 0x94 0x21\n00").expect("hex dump");
        assert_eq!(parsed, vec![0x1E, 0x94, 0x21, 0x00]);
        assert!(parse_avrdude_dump("0xZZ").is_err());
    }

    #[test]
    fn probe_stdout_and_stderr_summarizer() {
        let sample = "\
0x1e,0x94,0x21
0x01,0x02,0x03,0x04,0x05,0x06,0x07,0x08,0x09,0x0a
0x0
0x0
0x2
0xf6
0x7
0x0
0x0
";
        let (sig, sernum, fuses) = parse_probe_stdout(sample).expect("9-line probe");
        assert_eq!(sig, [0x1E, 0x94, 0x21]);
        assert_eq!(sernum, "0102030405060708090A");
        assert_eq!(fuses, [0x00, 0x00, 0x02, 0xF6, 0x07, 0x00, 0x00]);

        assert!(parse_probe_stdout("0x1e,0x94,0x21\n").is_err());

        let noisy_stderr = "\
Warning: avr_mem_order[] does not know data; add to array and recompile
Error: unable to locate ATtiny1616's data in multi-memory address space
Warning: revise fileio_mem_offset(), avrdude.conf entry or memory type assignment [/opt/homebrew/etc/avrdude.conf:15527]
Warning: config file version  does not match avrdude's 8.3
Error: UPDI link initialization failed
Error: initialization failed (rc = -1)
";
        let summary = summarize_avrdude_stderr(noisy_stderr);
        assert!(!summary.contains("avr_mem_order"));
        assert!(!summary.contains("unable to locate"));
        assert!(summary.contains("UPDI link initialization failed"));
    }

    #[test]
    fn serial_port_filtering_covers_macos_linux_and_windows() {
        assert!(is_likely_updi_port(Path::new("/dev/cu.usbserial-1410")));
        assert!(is_likely_updi_port(Path::new("/dev/cu.usbmodem01")));
        assert!(is_likely_updi_port(Path::new("/dev/ttyUSB0")));
        assert!(is_likely_updi_port(Path::new("/dev/ttyACM0")));
        assert!(is_likely_updi_port(Path::new("COM4")));
        assert!(is_likely_updi_port(Path::new(r"\\.\com12")));

        assert!(!is_likely_updi_port(Path::new(
            "/dev/cu.Bluetooth-Incoming-Port"
        )));
        assert!(!is_likely_updi_port(Path::new("/dev/tty.usbserial-1410")));
        assert!(!is_likely_updi_port(Path::new("/dev/ttyS0")));
        assert!(!is_likely_updi_port(Path::new("COM")));

        let selected = select_updi_port(&[
            PathBuf::from("/dev/cu.Bluetooth-Incoming-Port"),
            PathBuf::from("/dev/cu.usbserial-A1"),
        ])
        .expect("single UPDI port");
        assert_eq!(selected, "/dev/cu.usbserial-A1");

        assert!(
            select_updi_port(&[PathBuf::from("/dev/ttyUSB0"), PathBuf::from("/dev/ttyUSB1"),])
                .is_err()
        );
        assert!(select_updi_port(&[]).is_err());
        let no_match = select_updi_port(&[PathBuf::from("/dev/ttyS0")]).expect_err("no UPDI match");
        assert!(no_match.contains("/dev/ttyS0"));
    }
}
