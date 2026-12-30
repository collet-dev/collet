//! Explicit clock capability and deterministic `--json`/`--jsonl`/`-F` stdout writers
//! for `seam` (RFC-0003 §3).

use std::io::{self, Write};

use collet_diff::{
    DiffSourceV1, DocumentKind, FileDiff, build_diff_envelope, build_file_envelope,
    build_totals_envelope, compute_totals, format_hunk_as_patch,
};
use collet_schema::{to_canonical_json, to_jsonl_line};
use rustix::time::{ClockId, clock_gettime};

/// Explicit wall + monotonic clock capability minted at `#[tauten::startup]`.
#[derive(Clone, Copy, Debug)]
pub struct SeamClock {
    _private: (),
}

impl SeamClock {
    /// Mint clock capability (call only from `#[tauten::startup]`).
    #[must_use]
    pub const fn mint() -> Self {
        Self { _private: () }
    }

    /// Unix epoch timestamp in milliseconds (`CLOCK_REALTIME`).
    #[must_use]
    pub fn now_unix_ms(&self) -> u64 {
        let ts = clock_gettime(ClockId::Realtime);
        let secs = u64::try_from(ts.tv_sec).unwrap_or(0);
        let nsec = u64::try_from(ts.tv_nsec).unwrap_or(0);
        secs.saturating_mul(1000).saturating_add(nsec / 1_000_000)
    }

    /// Monotonic timestamp in microseconds (`CLOCK_MONOTONIC`).
    #[must_use]
    pub fn monotonic_us(&self) -> u64 {
        let ts = clock_gettime(ClockId::Monotonic);
        let secs = u64::try_from(ts.tv_sec).unwrap_or(0);
        let nsec = u64::try_from(ts.tv_nsec).unwrap_or(0);
        secs.saturating_mul(1_000_000).saturating_add(nsec / 1000)
    }
}

/// Write bytes to `stdout`, returning `Ok(false)` cleanly on `BrokenPipe` (`EPIPE`).
pub fn write_stdout_epipe_safe(bytes: &[u8]) -> io::Result<bool> {
    let mut out = io::stdout().lock();
    match out.write_all(bytes).and_then(|()| out.flush()) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(false),
        Err(e) => Err(e),
    }
}

/// Emit `seam.diff.v1` JSON envelope to `stdout`.
pub fn emit_diff_json(
    source: DiffSourceV1,
    files: &[FileDiff],
    include_lines: bool,
    clock: SeamClock,
) -> io::Result<()> {
    let env = build_diff_envelope(source, files, include_lines, clock.now_unix_ms());
    let mut json = to_canonical_json(&env)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    json.push('\n');
    let _ = write_stdout_epipe_safe(json.as_bytes())?;
    Ok(())
}

/// Emit streaming `seam.file_diff.v1` records terminated by `seam.totals.v1` to `stdout`.
pub fn emit_diff_jsonl(
    files: &[FileDiff],
    include_lines: bool,
    clock: SeamClock,
) -> io::Result<()> {
    let ts = clock.now_unix_ms();
    for file in files {
        let env = build_file_envelope(file, include_lines, ts);
        let line = to_jsonl_line(&env)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        if !write_stdout_epipe_safe(line.as_bytes())? {
            return Ok(());
        }
    }
    let totals = compute_totals(files);
    let tot_env = build_totals_envelope(totals, clock.now_unix_ms());
    let tot_line = to_jsonl_line(&tot_env)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    let _ = write_stdout_epipe_safe(tot_line.as_bytes())?;
    Ok(())
}

/// Print a small document directly to `stdout` for `-F` / `--quit-if-one-screen`.
pub fn print_one_screen_plain(doc: &DocumentKind) -> io::Result<()> {
    let mut out = String::new();
    match doc {
        DocumentKind::PlainText(p) => {
            for line in &p.lines {
                out.push_str(&String::from_utf8_lossy(line));
                out.push('\n');
            }
        }
        DocumentKind::Diff(d) => {
            for f in &d.files {
                for h in f.hunks() {
                    out.push_str(&format_hunk_as_patch(f, h));
                }
            }
        }
    }
    let _ = write_stdout_epipe_safe(out.as_bytes())?;
    Ok(())
}
