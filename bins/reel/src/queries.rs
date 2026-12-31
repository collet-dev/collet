//! Zero-fork query subcommands (`last`, `out`, `list`, `locs`, `status`, RFC-0013 §6).
//!
//! Operates strictly on capability-bound descriptors (`parent_fd`, `proc_fd`) and startup
//! snapshots — ZERO ambient calls, ZERO forks, EPIPE-safe stdout output.

use std::io::{self, Read, Write};
use std::os::fd::{AsFd, BorrowedFd};

use collet_cli::{ColorChoice, Parsed, reel_flags};
use collet_reel::{
    BlockQueryNth, BlockSelector, OutputMode, extract_locs, format_block_output,
    format_block_table, parse_out_selector, resolve_blocks,
};
use collet_schema::{
    EXIT_FAILURE, EXIT_NEGATIVE, EXIT_OK, EXIT_USAGE, JsonEnvelope, Millis, ToolName,
    format_loc_text, to_canonical_json, to_jsonl_line,
};
use collet_term::{ColorTier, PaletteId, SemanticTokens, TermCaps, TermEnv};

use crate::ring_fs::{
    increment_queries_served, open_live_ring, read_block_raw, read_index, read_stats,
};

const MAX_STDIN_JSONL_BYTES: usize = 4 * 1024 * 1024;

/// Startup environment snapshot needed by query subcommands (`9` fields <= 12).
#[derive(Debug, Clone)]
pub struct QueryEnv {
    pub reel_key: Option<String>,
    pub my_pid: u32,
    pub now_ms: u64,
    pub cols: u16,
    pub stdout_is_tty: bool,
    pub no_color: bool,
    pub term: Option<String>,
    pub colorterm: Option<String>,
    pub theme_hint: Option<String>,
}

/// Write bytes to `stdout`, returning `Ok(())` cleanly on `BrokenPipe` (`EPIPE`).
pub fn write_stdout_epipe_safe(bytes: &[u8]) -> io::Result<()> {
    let mut out = io::stdout().lock();
    match out.write_all(bytes).and_then(|()| out.flush()) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(e) => Err(e),
    }
}

/// Resolve Carbon Canon tokens and effective [`ColorTier`] for `reel list` / `--help`.
#[must_use]
pub fn resolve_theme(env: &QueryEnv, parsed: Option<&Parsed>) -> (SemanticTokens, ColorTier) {
    let cli_palette = parsed
        .and_then(|p| p.value(reel_flags::THEME))
        .and_then(PaletteId::from_name);
    let palette = cli_palette
        .or_else(|| env.theme_hint.as_deref().and_then(PaletteId::from_name))
        .unwrap_or(PaletteId::StropCopper);
    let tokens = SemanticTokens::for_palette(palette);

    let no_color_flag = parsed.is_some_and(|p| p.has(reel_flags::NO_COLOR));
    let color_choice = if no_color_flag {
        ColorChoice::Never
    } else {
        match parsed.and_then(|p| p.value(reel_flags::COLOR)) {
            Some("always") => ColorChoice::Always,
            Some("never") => ColorChoice::Never,
            _ => ColorChoice::Auto,
        }
    };

    let suppress_color = no_color_flag || env.no_color;
    let caps = TermCaps::detect(&TermEnv {
        is_tty: env.stdout_is_tty,
        no_color: suppress_color,
        term: env.term.as_deref(),
        colorterm: env.colorterm.as_deref(),
        alder_theme: env.theme_hint.as_deref(),
    });
    let tier = color_choice.resolve_tier(suppress_color, caps.color_tier);
    (tokens, tier)
}

fn resolve_output_mode(parsed: &Parsed, stdout_is_tty: bool) -> OutputMode {
    if parsed.has(reel_flags::RAW) {
        OutputMode::Raw
    } else if parsed.has(reel_flags::STRIP) {
        OutputMode::Strip
    } else if stdout_is_tty {
        OutputMode::Raw
    } else {
        OutputMode::Strip
    }
}

/// Execute `reel last [-n K] [--raw | --strip]`.
pub fn cmd_last(
    parsed: &Parsed,
    parent_fd: BorrowedFd<'_>,
    proc_fd: BorrowedFd<'_>,
    env: &QueryEnv,
) -> i32 {
    let (ring_fd, session) = match open_live_ring(parent_fd, proc_fd, env.reel_key.as_deref()) {
        Ok(pair) => pair,
        Err(msg) => return fail_no_session(&msg),
    };
    let blocks = match read_index(ring_fd.as_fd()) {
        Ok(b) => b,
        Err(msg) => return fail_stderr(&msg, EXIT_FAILURE),
    };
    let k = parsed.u16_val(reel_flags::NTH).unwrap_or(1);
    let nth = BlockQueryNth::clamped(k);
    let matched = resolve_blocks(&blocks, &BlockSelector::LastNth(nth), None);
    let Some(block) = matched.first() else {
        return fail_stderr("no matching recorded command block", EXIT_NEGATIVE);
    };
    let _ = increment_queries_served(ring_fd.as_fd(), session.tty_nr, env.my_pid);
    let raw = match read_block_raw(ring_fd.as_fd(), block.seq) {
        Ok(bytes) => bytes,
        Err(msg) => return fail_stderr(&msg, EXIT_FAILURE),
    };
    let out = format_block_output(&raw, resolve_output_mode(parsed, env.stdout_is_tty));
    match write_stdout_epipe_safe(&out) {
        Ok(()) => EXIT_OK,
        Err(e) => fail_stderr(&format!("stdout write failed: {e}"), EXIT_FAILURE),
    }
}

/// Execute `reel out <SEQ | -K | --stdin-jsonl> [--raw | --strip]`.
pub fn cmd_out(
    parsed: &Parsed,
    parent_fd: BorrowedFd<'_>,
    proc_fd: BorrowedFd<'_>,
    env: &QueryEnv,
) -> i32 {
    let (selector, stdin_text) = if parsed.has(reel_flags::STDIN_JSONL) {
        let text = match read_stdin_bounded() {
            Ok(t) => t,
            Err(msg) => return fail_stderr(&msg, EXIT_FAILURE),
        };
        (BlockSelector::StdinJsonl, Some(text))
    } else {
        let Some(target) = parsed.positionals().first() else {
            return fail_stderr(
                "missing block target (expected SEQ, -K, or --stdin-jsonl)",
                EXIT_USAGE,
            );
        };
        match parse_out_selector(target) {
            Ok(sel) => (sel, None),
            Err(msg) => return fail_stderr(&msg, EXIT_USAGE),
        }
    };

    let (ring_fd, session) = match open_live_ring(parent_fd, proc_fd, env.reel_key.as_deref()) {
        Ok(pair) => pair,
        Err(msg) => return fail_no_session(&msg),
    };
    let blocks = match read_index(ring_fd.as_fd()) {
        Ok(b) => b,
        Err(msg) => return fail_stderr(&msg, EXIT_FAILURE),
    };
    let matched = resolve_blocks(&blocks, &selector, stdin_text.as_deref());
    if matched.is_empty() {
        return fail_stderr("no matching recorded command block", EXIT_NEGATIVE);
    }
    let _ = increment_queries_served(ring_fd.as_fd(), session.tty_nr, env.my_pid);
    let mode = resolve_output_mode(parsed, env.stdout_is_tty);
    for block in matched {
        let raw = match read_block_raw(ring_fd.as_fd(), block.seq) {
            Ok(bytes) => bytes,
            Err(msg) => return fail_stderr(&msg, EXIT_FAILURE),
        };
        let out = format_block_output(&raw, mode);
        if let Err(e) = write_stdout_epipe_safe(&out) {
            return fail_stderr(&format!("stdout write failed: {e}"), EXIT_FAILURE);
        }
    }
    EXIT_OK
}

/// Execute `reel list [-n N] [--jsonl | --json]`.
pub fn cmd_list(
    parsed: &Parsed,
    parent_fd: BorrowedFd<'_>,
    proc_fd: BorrowedFd<'_>,
    env: &QueryEnv,
) -> i32 {
    let (ring_fd, session) = match open_live_ring(parent_fd, proc_fd, env.reel_key.as_deref()) {
        Ok(pair) => pair,
        Err(msg) => return fail_no_session(&msg),
    };
    let blocks = match read_index(ring_fd.as_fd()) {
        Ok(b) => b,
        Err(msg) => return fail_stderr(&msg, EXIT_FAILURE),
    };
    let _ = increment_queries_served(ring_fd.as_fd(), session.tty_nr, env.my_pid);

    let slice = match parsed.usize_val(reel_flags::LIMIT) {
        Some(limit) if limit < blocks.len() => blocks
            .get(blocks.len().saturating_sub(limit)..)
            .unwrap_or(&blocks),
        _ => &blocks,
    };

    let output = if parsed.has(reel_flags::JSONL) {
        let mut buf = String::new();
        for b in slice {
            match to_jsonl_line(b) {
                Ok(line) => buf.push_str(&line),
                Err(e) => return fail_stderr(&e.to_string(), EXIT_FAILURE),
            }
        }
        buf
    } else if parsed.has(reel_flags::JSON) {
        let envelope = JsonEnvelope::v1(
            ToolName::Reel,
            "reel.list.v1",
            Millis::new(env.now_ms),
            slice.to_vec(),
        );
        match to_canonical_json(&envelope) {
            Ok(mut json) => {
                json.push('\n');
                json
            }
            Err(e) => return fail_stderr(&e.to_string(), EXIT_FAILURE),
        }
    } else {
        let (tokens, tier) = resolve_theme(env, Some(parsed));
        let cols = usize::from(env.cols);
        format_block_table(slice, cols, &tokens, tier, env.stdout_is_tty)
    };

    match write_stdout_epipe_safe(output.as_bytes()) {
        Ok(()) => EXIT_OK,
        Err(e) => fail_stderr(&format!("stdout write failed: {e}"), EXIT_FAILURE),
    }
}

/// Execute `reel locs [-n K] [--jsonl | --json]`.
pub fn cmd_locs(
    parsed: &Parsed,
    parent_fd: BorrowedFd<'_>,
    proc_fd: BorrowedFd<'_>,
    env: &QueryEnv,
) -> i32 {
    let (ring_fd, session) = match open_live_ring(parent_fd, proc_fd, env.reel_key.as_deref()) {
        Ok(pair) => pair,
        Err(msg) => return fail_no_session(&msg),
    };
    let blocks = match read_index(ring_fd.as_fd()) {
        Ok(b) => b,
        Err(msg) => return fail_stderr(&msg, EXIT_FAILURE),
    };
    let k = parsed.u16_val(reel_flags::NTH).unwrap_or(1);
    let nth = BlockQueryNth::clamped(k);
    let matched = resolve_blocks(&blocks, &BlockSelector::LastNth(nth), None);
    let Some(block) = matched.first() else {
        return fail_stderr("no matching recorded command block", EXIT_NEGATIVE);
    };
    let _ = increment_queries_served(ring_fd.as_fd(), session.tty_nr, env.my_pid);
    let raw = match read_block_raw(ring_fd.as_fd(), block.seq) {
        Ok(bytes) => bytes,
        Err(msg) => return fail_stderr(&msg, EXIT_FAILURE),
    };
    let locs = extract_locs(&raw);
    if locs.is_empty() {
        return EXIT_NEGATIVE;
    }

    let output = if parsed.has(reel_flags::JSON) {
        let envelope = JsonEnvelope::v1(
            ToolName::Reel,
            "reel.locs.v1",
            Millis::new(env.now_ms),
            locs,
        );
        match to_canonical_json(&envelope) {
            Ok(mut json) => {
                json.push('\n');
                json
            }
            Err(e) => return fail_stderr(&e.to_string(), EXIT_FAILURE),
        }
    } else if parsed.has(reel_flags::JSONL) {
        let mut buf = String::new();
        for loc in &locs {
            match to_jsonl_line(loc) {
                Ok(line) => buf.push_str(&line),
                Err(e) => return fail_stderr(&e.to_string(), EXIT_FAILURE),
            }
        }
        buf
    } else {
        let mut buf = String::new();
        for loc in &locs {
            buf.push_str(&format_loc_text(loc));
            buf.push('\n');
        }
        buf
    };

    match write_stdout_epipe_safe(output.as_bytes()) {
        Ok(()) => EXIT_OK,
        Err(e) => fail_stderr(&format!("stdout write failed: {e}"), EXIT_FAILURE),
    }
}

/// Execute `reel status [--json]`.
pub fn cmd_status(
    parsed: &Parsed,
    parent_fd: BorrowedFd<'_>,
    proc_fd: BorrowedFd<'_>,
    env: &QueryEnv,
) -> i32 {
    let (ring_fd, session) = match open_live_ring(parent_fd, proc_fd, env.reel_key.as_deref()) {
        Ok(pair) => pair,
        Err(msg) => return fail_no_session(&msg),
    };
    let stats = read_stats(ring_fd.as_fd(), session.tty_nr);

    let output = if parsed.has(reel_flags::JSON) {
        let envelope = JsonEnvelope::v1(
            ToolName::Reel,
            "reel.status.v1",
            Millis::new(env.now_ms),
            stats,
        );
        match to_canonical_json(&envelope) {
            Ok(mut json) => {
                json.push('\n');
                json
            }
            Err(e) => return fail_stderr(&e.to_string(), EXIT_FAILURE),
        }
    } else {
        format!(
            "reel active: tty={} pid={} blocks={} queries={} bytes={}\n",
            stats.tty_nr,
            session.relay_pid,
            stats.blocks_recorded,
            stats.queries_served,
            stats.total_bytes
        )
    };

    match write_stdout_epipe_safe(output.as_bytes()) {
        Ok(()) => EXIT_OK,
        Err(e) => fail_stderr(&format!("stdout write failed: {e}"), EXIT_FAILURE),
    }
}

fn read_stdin_bounded() -> Result<String, String> {
    let mut raw = Vec::new();
    let mut stdin = io::stdin().lock();
    let mut buf = [0u8; 8192];
    loop {
        match stdin.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if raw.len().saturating_add(n) > MAX_STDIN_JSONL_BYTES {
                    return Err("stdin JSONL input exceeds 4 MiB limit".to_string());
                }
                if let Some(chunk) = buf.get(..n) {
                    raw.extend_from_slice(chunk);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("stdin read failed: {e}")),
        }
    }
    String::from_utf8(raw).map_err(|e| format!("non-UTF-8 stdin JSONL: {e}"))
}

/// Report that there is no session to query, and how to start one.
pub fn fail_no_session(msg: &str) -> i32 {
    fail_stderr(&format!("{msg}\n{NO_SESSION_HINT}"), EXIT_FAILURE)
}

const NO_SESSION_HINT: &str =
    "start one with `reel exec`, which runs your shell inside a recording";

fn fail_stderr(msg: &str, code: i32) -> i32 {
    let _ = writeln!(io::stderr(), "reel: {msg}");
    code
}
