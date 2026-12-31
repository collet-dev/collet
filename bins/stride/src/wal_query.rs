//! Read-side SQLite WAL queries for `stride history`, `stride search`, and `stride jump`
//! (RFC-0004 §2.2, §4.3, Issue #20).

use std::path::Path;

use collet_index::{
    CandidateRankKey, HistoryItemWire, HistoryQueryReport, HistoryScopeWire, JumpItemWire,
    JumpQueryReport, LocalityCtx, RankInput, compare_candidates, eval_query, rank_candidate_score,
    score_directory_jump,
};
use rusqlite::{Connection, params};

use crate::fs_atomic::dir_exists;
use crate::git_probe::monotonic_us;
use crate::wal::{HistoryQueryParams, ScoredHistoryRow, WalTx};

struct LoadedCommand {
    cmd_id: u64,
    cmd_text: String,
    has_redaction: bool,
    exec_count: u32,
    frecency_q16: u64,
    last_seen_ms: u64,
    last_exit_code: i32,
    last_duration_ms: u64,
    last_cwd: String,
    last_repo_root: String,
    last_grove_id: String,
    ok_count: u32,
}

/// Query and rank history candidates using integer Smith-Waterman-Gotoh + Q16.16 frecency.
pub fn query_history(
    conn: &Connection,
    params_in: &HistoryQueryParams<'_>,
) -> Result<(HistoryQueryReport, Vec<ScoredHistoryRow>), String> {
    let t0 = monotonic_us();
    let rows = load_scoped_commands(conn, params_in)?;
    let ctx = LocalityCtx {
        cwd: params_in.cwd.to_string(),
        repo_root: params_in.repo_root.to_string(),
        grove_id: params_in.grove_id.to_string(),
    };
    let mut scored: Vec<ScoredHistoryRow> = Vec::new();

    for row in rows {
        if params_in.exit_zero_only && row.last_exit_code != 0 {
            continue;
        }
        let Some(m) = eval_query(params_in.query, &row.cmd_text) else {
            continue;
        };
        let dt_ms = params_in.now_ms.saturating_sub(row.last_seen_ms);
        let rank = rank_candidate_score(
            &RankInput {
                cmd_text: &row.cmd_text,
                fuzzy_pts: m.score,
                frecency_q16: row.frecency_q16,
                dt_ms,
                last_seen_unix_ms: row.last_seen_ms,
                last_exit_code: row.last_exit_code,
                last_cwd: &row.last_cwd,
                last_repo_root: &row.last_repo_root,
                last_grove_id: &row.last_grove_id,
            },
            &ctx,
        );
        let positions = m
            .positions
            .into_iter()
            .filter_map(|p| u16::try_from(p).ok())
            .collect();
        let wire = HistoryItemWire {
            cmd_id: row.cmd_id,
            cmd_text: row.cmd_text,
            has_redaction: row.has_redaction,
            rank_score: rank,
            frecency_q16: row.frecency_q16,
            exec_count: row.exec_count,
            last_exit_code: row.last_exit_code,
            last_duration_ms: row.last_duration_ms,
            last_seen_unix_ms: row.last_seen_ms,
            last_cwd: row.last_cwd,
        };
        scored.push(ScoredHistoryRow {
            wire,
            positions,
            ok_count: row.ok_count,
        });
    }

    scored.sort_by(|a, b| {
        let ka = CandidateRankKey {
            rank_score: a.wire.rank_score,
            last_seen_unix_ms: a.wire.last_seen_unix_ms,
            cmd_text: &a.wire.cmd_text,
        };
        let kb = CandidateRankKey {
            rank_score: b.wire.rank_score,
            last_seen_unix_ms: b.wire.last_seen_unix_ms,
            cmd_text: &b.wire.cmd_text,
        };
        compare_candidates(&ka, &kb)
    });
    let total_matched = u32::try_from(scored.len()).unwrap_or(u32::MAX);
    scored.truncate(params_in.limit.max(1));

    let items: Vec<HistoryItemWire> = scored.iter().map(|r| r.wire.clone()).collect();
    let elapsed_us = monotonic_us().saturating_sub(t0);
    let report = HistoryQueryReport {
        query: params_in.query.to_string(),
        scope: params_in.scope,
        exit_zero_only: params_in.exit_zero_only,
        total_matched,
        elapsed_us,
        items,
    };
    Ok((report, scored))
}

fn load_scoped_commands(
    conn: &Connection,
    p: &HistoryQueryParams<'_>,
) -> Result<Vec<LoadedCommand>, String> {
    let mut out = Vec::new();
    match p.scope {
        HistoryScopeWire::Session => {
            let sid = i64::try_from(p.session_id.unwrap_or(0)).unwrap_or(0);
            let mut stmt = conn
                .prepare(
                    "SELECT DISTINCT c.cmd_id, c.cmd_text, c.has_redaction, c.exec_count, \
                     c.frecency_q16, c.last_seen_ms, c.last_exit_code, c.last_duration_ms, \
                     c.last_cwd, c.last_repo_root, c.last_grove_id, c.ok_count \
                     FROM history_commands c \
                     INNER JOIN history_events e ON e.cmd_id = c.cmd_id \
                     WHERE e.session_id = ?1 \
                     ORDER BY c.last_seen_ms DESC",
                )
                .map_err(|e| format!("prepare session query failed: {e}"))?;
            collect_loaded(&mut stmt, params![sid], &mut out)?;
        }
        HistoryScopeWire::Cwd => {
            let mut stmt = conn
                .prepare(
                    "SELECT cmd_id, cmd_text, has_redaction, exec_count, frecency_q16, \
                     last_seen_ms, last_exit_code, last_duration_ms, last_cwd, \
                     last_repo_root, last_grove_id, ok_count \
                     FROM history_commands WHERE last_cwd = ?1 ORDER BY last_seen_ms DESC",
                )
                .map_err(|e| format!("prepare cwd query failed: {e}"))?;
            collect_loaded(&mut stmt, params![p.cwd], &mut out)?;
        }
        HistoryScopeWire::Repo => {
            let mut stmt = conn
                .prepare(
                    "SELECT cmd_id, cmd_text, has_redaction, exec_count, frecency_q16, \
                     last_seen_ms, last_exit_code, last_duration_ms, last_cwd, \
                     last_repo_root, last_grove_id, ok_count \
                     FROM history_commands WHERE last_repo_root = ?1 ORDER BY last_seen_ms DESC",
                )
                .map_err(|e| format!("prepare repo query failed: {e}"))?;
            collect_loaded(&mut stmt, params![p.repo_root], &mut out)?;
        }
        HistoryScopeWire::Global => {
            let mut stmt = conn
                .prepare(
                    "SELECT cmd_id, cmd_text, has_redaction, exec_count, frecency_q16, \
                     last_seen_ms, last_exit_code, last_duration_ms, last_cwd, \
                     last_repo_root, last_grove_id, ok_count \
                     FROM history_commands ORDER BY last_seen_ms DESC",
                )
                .map_err(|e| format!("prepare global query failed: {e}"))?;
            collect_loaded(&mut stmt, params![], &mut out)?;
        }
    }
    Ok(out)
}

fn collect_loaded<P: rusqlite::Params>(
    stmt: &mut rusqlite::Statement<'_>,
    p: P,
    out: &mut Vec<LoadedCommand>,
) -> Result<(), String> {
    let rows = stmt
        .query_map(p, |row| {
            Ok(LoadedCommand {
                cmd_id: u64::try_from(row.get::<_, i64>(0)?).unwrap_or(0),
                cmd_text: row.get(1)?,
                has_redaction: row.get::<_, i64>(2)? != 0,
                exec_count: u32::try_from(row.get::<_, i64>(3)?).unwrap_or(0),
                frecency_q16: u64::try_from(row.get::<_, i64>(4)?).unwrap_or(0),
                last_seen_ms: u64::try_from(row.get::<_, i64>(5)?).unwrap_or(0),
                last_exit_code: row.get(6)?,
                last_duration_ms: u64::try_from(row.get::<_, i64>(7)?).unwrap_or(0),
                last_cwd: row.get(8)?,
                last_repo_root: row.get(9)?,
                last_grove_id: row.get(10)?,
                ok_count: u32::try_from(row.get::<_, i64>(11)?).unwrap_or(0),
            })
        })
        .map_err(|e| format!("iterate history_commands failed: {e}"))?;
    for item in rows.flatten() {
        out.push(item);
    }
    Ok(())
}

/// Query frecency-ranked directories, optionally pruning stale non-existent paths.
pub fn query_directories(
    conn: &mut Connection,
    terms: &[String],
    now_ms: u64,
    limit: usize,
    prune_stale: bool,
) -> Result<JumpQueryReport, String> {
    let mut loaded = Vec::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT dir_path, frecency_q16, visit_count, last_seen_ms \
                 FROM directory_frecency ORDER BY last_seen_ms DESC",
            )
            .map_err(|e| format!("prepare directory query failed: {e}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    u64::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
                    u32::try_from(row.get::<_, i64>(2)?).unwrap_or(0),
                    u64::try_from(row.get::<_, i64>(3)?).unwrap_or(0),
                ))
            })
            .map_err(|e| format!("query directories failed: {e}"))?;
        for item in rows.flatten() {
            loaded.push(item);
        }
    }

    let term_refs: Vec<&str> = terms.iter().map(String::as_str).collect();
    let mut stale: Vec<String> = Vec::new();
    let mut matched: Vec<JumpItemWire> = Vec::new();

    for (path, frec, visits, seen) in loaded {
        if prune_stale && !dir_exists(Path::new(&path)) {
            stale.push(path);
            continue;
        }
        let dt_ms = now_ms.saturating_sub(seen);
        let Some(score) = score_directory_jump(&term_refs, &path, frec, dt_ms) else {
            continue;
        };
        matched.push(JumpItemWire {
            dir_path: path,
            rank_score: score,
            frecency_q16: frec,
            visit_count: visits,
            last_seen_unix_ms: seen,
        });
    }

    if !stale.is_empty() {
        let _ = WalTx::exec(conn, |tx| {
            for dir in &stale {
                let _ = tx.execute(
                    "DELETE FROM directory_frecency WHERE dir_path = ?1",
                    params![dir],
                );
            }
            Ok(())
        });
    }

    matched.sort_by(|a, b| {
        b.rank_score
            .cmp(&a.rank_score)
            .then_with(|| b.last_seen_unix_ms.cmp(&a.last_seen_unix_ms))
            .then_with(|| a.dir_path.cmp(&b.dir_path))
    });
    let total_matched = u32::try_from(matched.len()).unwrap_or(u32::MAX);
    matched.truncate(limit.max(1));

    Ok(JumpQueryReport {
        query_terms: terms.to_vec(),
        total_matched,
        items: matched,
    })
}
