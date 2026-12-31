//! Synchronous SQLite WAL persistence engine & atomic `stride-index.bin` snapshot publisher
//! (RFC-0004 §4.3, Issue #20).
//!
//! Enforces `0600` regular-file permissions via `rustix::fs`, mandatory pre-write
//! `collet_index::redact::decide_persist` secret scrubbing, and linear `#[tauten::must_finish]`
//! transaction commits via [`WalTx`]. Zero background threads, zero `unsafe`, zero `"process"`.

use std::path::{Path, PathBuf};

use collet_index::{
    HistoryItemWire, HistoryQueryReport, HistoryScopeWire, JumpQueryReport, PersistDecision,
    PrefixEntry, SNAPSHOT_MAX_ENTRIES, blake3_128_bytes, decide_persist, encode_snapshot,
    step_frecency,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, params};

use crate::fs_atomic::{
    ensure_parent_dir_0700, ensure_regular_file_0600, tighten_sidecar_perms, write_atomic_0600,
};
use crate::wal_query;

const SCHEMA_VERSION: i32 = 1;
pub const DEFAULT_MAX_EVENTS: u64 = 50_000;

const SCHEMA_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS history_commands (
    cmd_id INTEGER PRIMARY KEY AUTOINCREMENT,
    cmd_hash BLOB NOT NULL UNIQUE,
    cmd_text TEXT NOT NULL,
    has_redaction INTEGER NOT NULL DEFAULT 0,
    exec_count INTEGER NOT NULL DEFAULT 1,
    ok_count INTEGER NOT NULL DEFAULT 0,
    frecency_q16 INTEGER NOT NULL DEFAULT 65536,
    first_seen_ms INTEGER NOT NULL,
    last_seen_ms INTEGER NOT NULL,
    last_exit_code INTEGER NOT NULL DEFAULT 0,
    last_duration_ms INTEGER NOT NULL DEFAULT 0,
    last_cwd TEXT NOT NULL DEFAULT '',
    last_repo_root TEXT NOT NULL DEFAULT '',
    last_grove_id TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_hist_cmds_last_seen ON history_commands(last_seen_ms DESC);

CREATE TABLE IF NOT EXISTS history_events (
    event_id INTEGER PRIMARY KEY AUTOINCREMENT,
    cmd_id INTEGER NOT NULL REFERENCES history_commands(cmd_id) ON DELETE CASCADE,
    started_ms INTEGER NOT NULL,
    duration_ms INTEGER NOT NULL,
    exit_code INTEGER NOT NULL,
    cwd TEXT NOT NULL,
    session_id INTEGER NOT NULL,
    grove_id TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_hist_events_started ON history_events(started_ms DESC);
CREATE INDEX IF NOT EXISTS idx_hist_events_session ON history_events(session_id);

CREATE TABLE IF NOT EXISTS directory_frecency (
    dir_path TEXT PRIMARY KEY,
    frecency_q16 INTEGER NOT NULL,
    visit_count INTEGER NOT NULL,
    last_seen_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_dir_frec_last_seen ON directory_frecency(last_seen_ms DESC);
"#;

/// Linearly checked SQLite WAL transaction guard (`#[tauten::must_finish]`).
#[tauten::must_finish]
pub struct WalTx<'a> {
    inner: Option<Transaction<'a>>,
}

impl<'a> WalTx<'a> {
    fn begin(conn: &'a mut Connection) -> Result<Self, String> {
        let tx = conn
            .transaction()
            .map_err(|e| format!("begin WAL tx failed: {e}"))?;
        Ok(Self { inner: Some(tx) })
    }

    /// Run `f` inside a linear `WalTx`, guaranteeing `commit` or `rollback` on every exit path.
    pub fn exec<T>(
        conn: &'a mut Connection,
        f: impl FnOnce(&Transaction<'_>) -> Result<T, String>,
    ) -> Result<T, String> {
        let tx = Self::begin(conn)?;
        let res = match tx.inner.as_ref() {
            Some(c) => f(c),
            None => Err("WAL transaction already finished".to_string()),
        };
        match res {
            Ok(val) => {
                tx.commit()?;
                Ok(val)
            }
            Err(err) => {
                let _ = tx.rollback();
                Err(err)
            }
        }
    }

    /// Commit the transaction and consume the linear guard.
    pub fn commit(mut self) -> Result<(), String> {
        let res = match self.inner.take() {
            Some(tx) => tx
                .commit()
                .map_err(|e| format!("commit WAL tx failed: {e}")),
            None => Ok(()),
        };
        core::mem::forget(self);
        res
    }

    /// Roll back the transaction and consume the linear guard.
    pub fn rollback(mut self) -> Result<(), String> {
        let res = match self.inner.take() {
            Some(tx) => tx
                .rollback()
                .map_err(|e| format!("rollback WAL tx failed: {e}")),
            None => Ok(()),
        };
        core::mem::forget(self);
        res
    }
}

/// Parameters describing one executed command to record.
#[derive(Debug, Clone)]
pub struct RecordInput<'a> {
    pub raw_cmd: &'a str,
    pub exit_code: i32,
    pub duration_ms: u64,
    pub cwd: &'a str,
    pub repo_root: &'a str,
    pub grove_id: &'a str,
    pub session_id: u64,
    pub now_ms: u64,
    pub env_skip: bool,
    pub max_events: u64,
}

/// Parameters for querying deduplicated history candidates.
#[derive(Debug, Clone)]
pub struct HistoryQueryParams<'a> {
    pub query: &'a str,
    pub scope: HistoryScopeWire,
    pub exit_zero_only: bool,
    pub cwd: &'a str,
    pub repo_root: &'a str,
    pub grove_id: &'a str,
    pub session_id: Option<u64>,
    pub now_ms: u64,
    pub limit: usize,
}

/// One scored history match with fuzzy highlight byte positions.
#[derive(Debug, Clone)]
pub struct ScoredHistoryRow {
    pub wire: HistoryItemWire,
    pub positions: Vec<u16>,
    /// Runs that exited `0`; `exec_count - ok_count` runs failed.
    pub ok_count: u32,
}

/// Synchronous SQLite WAL history & directory-frecency store.
pub struct StrideStore {
    conn: Connection,
    index_path: Option<PathBuf>,
    pid: u32,
}

impl StrideStore {
    /// Open or create `db_path` enforcing `0600` regular-file permissions and WAL PRAGMAs.
    pub fn open(db_path: &Path, index_path: Option<PathBuf>, pid: u32) -> Result<Self, String> {
        ensure_parent_dir_0700(db_path)?;
        ensure_regular_file_0600(db_path)?;
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(db_path, flags)
            .map_err(|e| format!("open sqlite {} failed: {e}", db_path.display()))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;\
             PRAGMA synchronous = NORMAL;\
             PRAGMA foreign_keys = ON;\
             PRAGMA busy_timeout = 50;",
        )
        .map_err(|e| format!("configure WAL pragmas failed: {e}"))?;
        let ver: i32 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|e| format!("read user_version failed: {e}"))?;
        if ver < SCHEMA_VERSION {
            conn.execute_batch(SCHEMA_DDL)
                .map_err(|e| format!("migrate stride schema failed: {e}"))?;
            conn.pragma_update(None, "user_version", SCHEMA_VERSION)
                .map_err(|e| format!("update user_version failed: {e}"))?;
        }
        tighten_sidecar_perms(db_path);
        Ok(Self {
            conn,
            index_path,
            pid,
        })
    }

    /// Record a command (through mandatory secret redaction) and publish `stride-index.bin`.
    pub fn record_command(&mut self, input: &RecordInput<'_>) -> Result<bool, String> {
        let (text, has_redaction) = match decide_persist(input.raw_cmd, input.env_skip) {
            PersistDecision::Drop => return Ok(false),
            PersistDecision::Store {
                cmd_text,
                redaction_count,
            } => (cmd_text, redaction_count > 0),
        };
        WalTx::exec(&mut self.conn, |tx| {
            upsert_command_and_event(tx, &text, has_redaction, input)
        })?;
        self.publish_index_snapshot(input.now_ms)?;
        Ok(true)
    }

    /// Record a directory visit into `directory_frecency`.
    pub fn touch_directory(&mut self, dir_path: &str, now_ms: u64) -> Result<(), String> {
        if dir_path.is_empty() {
            return Ok(());
        }
        WalTx::exec(&mut self.conn, |tx| upsert_directory(tx, dir_path, now_ms))
    }

    /// Bulk-record `(raw_cmd, timestamp_ms, cwd, exit_code)` rows through secret redaction.
    pub fn bulk_import(
        &mut self,
        rows: &[(String, u64, String, i32)],
        now_ms: u64,
    ) -> Result<usize, String> {
        let imported = WalTx::exec(&mut self.conn, |tx| {
            let mut count: usize = 0;
            for (raw_cmd, ts_ms, cwd, exit_code) in rows {
                let PersistDecision::Store {
                    cmd_text,
                    redaction_count,
                } = decide_persist(raw_cmd, false)
                else {
                    continue;
                };
                let rec = RecordInput {
                    raw_cmd,
                    exit_code: *exit_code,
                    duration_ms: 0,
                    cwd,
                    repo_root: "",
                    grove_id: "",
                    session_id: 0,
                    now_ms: *ts_ms,
                    env_skip: false,
                    max_events: DEFAULT_MAX_EVENTS,
                };
                upsert_command_and_event(tx, &cmd_text, redaction_count > 0, &rec)?;
                count = count.saturating_add(1);
            }
            Ok(count)
        })?;
        self.publish_index_snapshot(now_ms)?;
        Ok(imported)
    }

    /// Atomically write `$XDG_RUNTIME_DIR/collet/stride-index.bin` (0600, lock-free).
    pub fn publish_index_snapshot(&self, now_ms: u64) -> Result<(), String> {
        let Some(ref path) = self.index_path else {
            return Ok(());
        };
        let mut stmt = self
            .conn
            .prepare(
                "SELECT cmd_id, cmd_text, has_redaction, frecency_q16, last_seen_ms, \
                 last_duration_ms, last_exit_code, exec_count, last_cwd, last_repo_root, \
                 last_grove_id \
                 FROM history_commands \
                 WHERE has_redaction = 0 \
                 ORDER BY last_seen_ms DESC \
                 LIMIT ?1",
            )
            .map_err(|e| format!("prepare snapshot query failed: {e}"))?;
        let limit_i64 = i64::try_from(SNAPSHOT_MAX_ENTRIES).unwrap_or(8_192);
        let mapped = stmt
            .query_map(params![limit_i64], |row| {
                Ok(PrefixEntry {
                    cmd_id: u64::try_from(row.get::<_, i64>(0)?).unwrap_or(0),
                    cmd_text: row.get(1)?,
                    has_redaction: row.get::<_, i64>(2)? != 0,
                    frecency_q16: u64::try_from(row.get::<_, i64>(3)?).unwrap_or(0),
                    last_seen_unix_ms: u64::try_from(row.get::<_, i64>(4)?).unwrap_or(0),
                    last_duration_ms: u64::try_from(row.get::<_, i64>(5)?).unwrap_or(0),
                    last_exit_code: row.get(6)?,
                    exec_count: u32::try_from(row.get::<_, i64>(7)?).unwrap_or(0),
                    last_cwd: row.get(8)?,
                    last_repo_root: row.get(9)?,
                    last_grove_id: row.get(10)?,
                })
            })
            .map_err(|e| format!("query snapshot failed: {e}"))?;

        let mut entries = Vec::new();
        for entry in mapped.flatten() {
            entries.push(entry);
        }
        let bytes = encode_snapshot(&entries, now_ms);
        write_atomic_0600(path, &bytes, self.pid)
    }

    /// Query and rank history candidates using integer Smith-Waterman-Gotoh + Q16.16 frecency.
    pub fn query_history(
        &self,
        params_in: &HistoryQueryParams<'_>,
    ) -> Result<(HistoryQueryReport, Vec<ScoredHistoryRow>), String> {
        wal_query::query_history(&self.conn, params_in)
    }

    /// Query frecency-ranked directories, optionally pruning stale non-existent paths.
    pub fn query_directories(
        &mut self,
        terms: &[String],
        now_ms: u64,
        limit: usize,
        prune_stale: bool,
    ) -> Result<JumpQueryReport, String> {
        wal_query::query_directories(&mut self.conn, terms, now_ms, limit, prune_stale)
    }
}

fn upsert_command_and_event(
    tx: &Transaction<'_>,
    redacted_cmd: &str,
    has_redaction: bool,
    input: &RecordInput<'_>,
) -> Result<(), String> {
    let hash = blake3_128_bytes(redacted_cmd.as_bytes());
    let existing: Option<(i64, i64, i64, i64, i64)> = tx
        .query_row(
            "SELECT cmd_id, exec_count, ok_count, frecency_q16, last_seen_ms \
             FROM history_commands WHERE cmd_hash = ?1",
            params![hash.as_slice()],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()
        .map_err(|e| format!("select history_commands failed: {e}"))?;

    let ok_inc: i64 = if input.exit_code == 0 { 1 } else { 0 };
    let now_i64 = i64::try_from(input.now_ms).unwrap_or(i64::MAX);
    let dur_i64 = i64::try_from(input.duration_ms).unwrap_or(i64::MAX);
    let red_i64: i64 = if has_redaction { 1 } else { 0 };

    let cmd_id: i64 = if let Some((id, exec_c, ok_c, old_frec, old_seen)) = existing {
        let old_f = u64::try_from(old_frec).unwrap_or(0);
        let old_s = u64::try_from(old_seen).unwrap_or(0);
        let dt = input.now_ms.saturating_sub(old_s);
        let next_f = step_frecency(old_f, dt);
        let next_f_i64 = i64::try_from(next_f).unwrap_or(i64::MAX);
        tx.execute(
            "UPDATE history_commands \
             SET exec_count = ?1, ok_count = ?2, frecency_q16 = ?3, last_seen_ms = ?4, \
                 last_exit_code = ?5, last_duration_ms = ?6, last_cwd = ?7, \
                 last_repo_root = ?8, last_grove_id = ?9, has_redaction = has_redaction | ?10 \
             WHERE cmd_id = ?11",
            params![
                exec_c.saturating_add(1),
                ok_c.saturating_add(ok_inc),
                next_f_i64,
                now_i64,
                input.exit_code,
                dur_i64,
                input.cwd,
                input.repo_root,
                input.grove_id,
                red_i64,
                id
            ],
        )
        .map_err(|e| format!("update history_commands failed: {e}"))?;
        id
    } else {
        let init_f = i64::try_from(collet_index::ONE_Q16).unwrap_or(65_536);
        tx.execute(
            "INSERT INTO history_commands \
             (cmd_hash, cmd_text, has_redaction, exec_count, ok_count, frecency_q16, \
              first_seen_ms, last_seen_ms, last_exit_code, last_duration_ms, \
              last_cwd, last_repo_root, last_grove_id) \
             VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                hash.as_slice(),
                redacted_cmd,
                red_i64,
                ok_inc,
                init_f,
                now_i64,
                input.exit_code,
                dur_i64,
                input.cwd,
                input.repo_root,
                input.grove_id
            ],
        )
        .map_err(|e| format!("insert history_commands failed: {e}"))?;
        tx.last_insert_rowid()
    };

    let sid_i64 = i64::try_from(input.session_id).unwrap_or(0);
    tx.execute(
        "INSERT INTO history_events \
         (cmd_id, started_ms, duration_ms, exit_code, cwd, session_id, grove_id) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            cmd_id,
            now_i64,
            dur_i64,
            input.exit_code,
            input.cwd,
            sid_i64,
            input.grove_id
        ],
    )
    .map_err(|e| format!("insert history_events failed: {e}"))?;

    if input.max_events > 0 {
        let cap = i64::try_from(input.max_events).unwrap_or(50_000);
        let _ = tx.execute(
            "DELETE FROM history_events WHERE event_id <= (SELECT MAX(event_id) - ?1 FROM history_events)",
            params![cap],
        );
    }
    Ok(())
}

fn upsert_directory(tx: &Transaction<'_>, dir_path: &str, now_ms: u64) -> Result<(), String> {
    let existing: Option<(i64, i64, i64)> = tx
        .query_row(
            "SELECT frecency_q16, visit_count, last_seen_ms \
             FROM directory_frecency WHERE dir_path = ?1",
            params![dir_path],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|e| format!("select directory_frecency failed: {e}"))?;

    let now_i64 = i64::try_from(now_ms).unwrap_or(i64::MAX);
    if let Some((old_f, visits, old_s)) = existing {
        let dt = now_ms.saturating_sub(u64::try_from(old_s).unwrap_or(0));
        let next_f = step_frecency(u64::try_from(old_f).unwrap_or(0), dt);
        let next_f_i64 = i64::try_from(next_f).unwrap_or(i64::MAX);
        tx.execute(
            "UPDATE directory_frecency SET frecency_q16 = ?1, visit_count = ?2, last_seen_ms = ?3 \
             WHERE dir_path = ?4",
            params![next_f_i64, visits.saturating_add(1), now_i64, dir_path],
        )
        .map_err(|e| format!("update directory_frecency failed: {e}"))?;
    } else {
        let init_f = i64::try_from(collet_index::ONE_Q16).unwrap_or(65_536);
        tx.execute(
            "INSERT INTO directory_frecency (dir_path, frecency_q16, visit_count, last_seen_ms) \
             VALUES (?1, ?2, 1, ?3)",
            params![dir_path, init_f, now_i64],
        )
        .map_err(|e| format!("insert directory_frecency failed: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use collet_index::{IndexSnapshotView, LocalityCtx};
    use rustix::fs::{AtFlags, CWD, statat};
    use tempfile::TempDir;

    #[test]
    fn wal_store_enforces_0600_redacts_secrets_and_publishes_index() {
        let td = TempDir::new().expect("tempdir");
        let db = td.path().join("stride-v1.sqlite");
        let idx = td.path().join("stride-index.bin");
        let mut store = StrideStore::open(&db, Some(idx.clone()), 42).expect("open");

        let st = statat(CWD, &db, AtFlags::empty()).expect("stat db");
        assert_eq!(st.st_mode & 0o777, 0o600);

        let now = 1_700_000_000_000u64;
        assert!(
            !store
                .record_command(&RecordInput {
                    raw_cmd: " echo hidden",
                    exit_code: 0,
                    duration_ms: 5,
                    cwd: "/tmp",
                    repo_root: "",
                    grove_id: "",
                    session_id: 1,
                    now_ms: now,
                    env_skip: false,
                    max_events: 100,
                })
                .expect("ignorespace")
        );

        let secret = "GITHUB_TOKEN=ghp_1234567890abcdef1234567890abcdef1234 cargo publish";
        assert!(
            store
                .record_command(&RecordInput {
                    raw_cmd: secret,
                    exit_code: 0,
                    duration_ms: 120,
                    cwd: "/workspace",
                    repo_root: "/workspace",
                    grove_id: "",
                    session_id: 1,
                    now_ms: now,
                    env_skip: false,
                    max_events: 100,
                })
                .expect("record secret")
        );
        assert!(
            store
                .record_command(&RecordInput {
                    raw_cmd: "cargo test --workspace",
                    exit_code: 0,
                    duration_ms: 450,
                    cwd: "/workspace",
                    repo_root: "/workspace",
                    grove_id: "",
                    session_id: 1,
                    now_ms: now + 1000,
                    env_skip: false,
                    max_events: 100,
                })
                .expect("record clean")
        );

        let snap_bytes = crate::git_probe::read_file_bounded(&idx, 1024 * 1024).expect("read idx");
        let view = IndexSnapshotView::parse(&snap_bytes).expect("parse idx");
        let ctx = LocalityCtx {
            cwd: "/workspace".to_string(),
            repo_root: "/workspace".to_string(),
            grove_id: String::new(),
        };
        assert_eq!(view.suggest("GITHUB_TOKEN", &ctx), None);
        assert_eq!(view.suggest("cargo", &ctx), Some(" test --workspace"));

        let (rep, _) = store
            .query_history(&HistoryQueryParams {
                query: "cargo",
                scope: HistoryScopeWire::Global,
                exit_zero_only: false,
                cwd: "/workspace",
                repo_root: "/workspace",
                grove_id: "",
                session_id: Some(1),
                now_ms: now + 2000,
                limit: 10,
            })
            .expect("query");
        assert_eq!(rep.total_matched, 2);
        assert!(rep.items.iter().all(|i| !i.cmd_text.contains("ghp_")));
    }
}
