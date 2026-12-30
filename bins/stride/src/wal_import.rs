//! One-shot history importers (`~/.bash_history` & legacy Atuin SQLite) with mandatory
//! secret redaction applied before persistence (RFC-0004 §4.3, Issue #20).

use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use crate::git_probe::read_file_bounded;
use crate::wal::StrideStore;

const MAX_BASH_HISTORY_BYTES: usize = 16 * 1024 * 1024;

/// Import a `~/.bash_history` file (supporting `#<epoch>` timestamp lines) through secret redaction.
pub fn import_bash_history(
    store: &mut StrideStore,
    path: &Path,
    default_now_ms: u64,
) -> Result<usize, String> {
    let bytes = read_file_bounded(path, MAX_BASH_HISTORY_BYTES)
        .ok_or_else(|| format!("unable to read {}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    let mut rows: Vec<(String, u64, String, i32)> = Vec::new();
    let mut pending_ts_ms: Option<u64> = None;

    for raw_line in text.lines() {
        if let Some(rest) = raw_line.strip_prefix('#')
            && !rest.is_empty()
            && rest.bytes().all(|b| b.is_ascii_digit())
            && let Ok(secs) = rest.parse::<u64>()
        {
            pending_ts_ms = Some(secs.saturating_mul(1_000));
            continue;
        }
        let ts = pending_ts_ms.take().unwrap_or(default_now_ms);
        rows.push((raw_line.to_string(), ts, String::new(), 0));
    }
    store.bulk_import(&rows, default_now_ms)
}

/// Import a legacy Atuin `history.db` SQLite database (read-only) through secret redaction.
pub fn import_atuin_sqlite(
    store: &mut StrideStore,
    atuin_db: &Path,
    default_now_ms: u64,
) -> Result<usize, String> {
    let conn = Connection::open_with_flags(atuin_db, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("open atuin db {} failed: {e}", atuin_db.display()))?;
    let mut stmt = conn
        .prepare("SELECT command, timestamp, cwd, exit FROM history WHERE deleted_at IS NULL")
        .map_err(|e| format!("prepare atuin query failed: {e}"))?;
    let mapped = stmt
        .query_map([], |row| {
            let cmd: String = row.get(0)?;
            let ts_ns: i64 = row.get(1)?;
            let cwd: String = row.get(2).unwrap_or_default();
            let exit_c: i32 = row.get(3).unwrap_or(0);
            let ts_ms = u64::try_from(ts_ns).unwrap_or(0) / 1_000_000;
            Ok((cmd, ts_ms, cwd, exit_c))
        })
        .map_err(|e| format!("query atuin history failed: {e}"))?;

    let mut rows = Vec::new();
    for r in mapped.flatten() {
        rows.push(r);
    }
    store.bulk_import(&rows, default_now_ms)
}
