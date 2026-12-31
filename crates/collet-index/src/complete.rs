//! Pure 3-tier completion parser, ranker, quote-aware escaper, and multi-column
//! inline drawer renderer (RFC-0004 §2.3, Issue #21).
//!
//! Locked at `effects = []`, `#![forbid(unsafe_code)]`, zero panics or slice indexing.
//! Every untrusted candidate is sanitized through `collet_term::sanitize` before rendering
//! or buffer insertion.

use collet_term::{SemanticTokens, SgrStyle, sanitize};
use collet_tui::{CellGrid, CutMode, cut};

use crate::complete_specs::{UserCommandSpec, lookup_collet_completion_spec, lookup_static_spec};
use crate::fuzzy::score_single;

/// Built-in Bash 5.x shell commands eligible at word position 0.
pub const BASH_BUILTINS: &[&str] = &[
    "alias",
    "bg",
    "bind",
    "builtin",
    "cd",
    "command",
    "compgen",
    "complete",
    "declare",
    "dirs",
    "disown",
    "echo",
    "enable",
    "eval",
    "exec",
    "exit",
    "export",
    "fc",
    "fg",
    "hash",
    "help",
    "history",
    "jobs",
    "kill",
    "local",
    "mapfile",
    "popd",
    "printf",
    "pushd",
    "pwd",
    "read",
    "readarray",
    "readonly",
    "return",
    "set",
    "shift",
    "shopt",
    "source",
    "suspend",
    "test",
    "times",
    "trap",
    "type",
    "typeset",
    "ulimit",
    "umask",
    "unalias",
    "unset",
    "wait",
];

/// Semantic category of a completion candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionKind {
    Command,
    Builtin,
    Path,
    Dir,
    EnvVar,
    GitRef,
    Subcommand,
    Flag,
    Custom,
}

/// One ranked completion candidate ready for buffer insertion or drawer display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionItem {
    pub insert: String,
    pub display: String,
    pub desc: String,
    pub kind: CompletionKind,
    pub score: u32,
}

/// Parsed shell completion context at the active cursor position (8 fields <= 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionContext {
    pub token_start: usize,
    pub token_end: usize,
    pub prefix: String,
    pub word_index: usize,
    pub cmd_name: String,
    pub prev_word: String,
    pub is_var: bool,
    pub is_path_like: bool,
}

/// Parse `line` up to `cursor_byte` into the active shell word & command context.
#[must_use]
pub fn parse_completion_context(line: &str, cursor_byte: usize) -> CompletionContext {
    let clamped = snap_char_boundary(line, cursor_byte.min(line.len()));
    let head = line.get(..clamped).unwrap_or("");
    let seg_start = find_segment_start(head);
    let seg = head.get(seg_start..).unwrap_or("");
    let tokens = split_shell_words(seg);

    let ends_with_ws = seg
        .as_bytes()
        .last()
        .is_some_and(|b| b.is_ascii_whitespace());

    let (token_start, prefix, word_index, cmd_name, prev_word) =
        if ends_with_ws || tokens.is_empty() {
            let cmd = tokens.first().map_or(String::new(), |t| t.1.clone());
            let prev = tokens.last().map_or(String::new(), |t| t.1.clone());
            (clamped, String::new(), tokens.len(), cmd, prev)
        } else {
            let last_idx = tokens.len().saturating_sub(1);
            let (rel_start, tok) = tokens
                .get(last_idx)
                .cloned()
                .unwrap_or((seg.len(), String::new()));
            let cmd = tokens.first().map_or(String::new(), |t| t.1.clone());
            let prev = if last_idx > 0 {
                tokens
                    .get(last_idx.saturating_sub(1))
                    .map_or(String::new(), |t| t.1.clone())
            } else {
                String::new()
            };
            (
                seg_start.saturating_add(rel_start),
                tok,
                last_idx,
                cmd,
                prev,
            )
        };

    let is_var = prefix.starts_with('$');
    let is_path_like = prefix.contains('/') || prefix.starts_with('.') || prefix.starts_with('~');

    CompletionContext {
        token_start,
        token_end: clamped,
        prefix,
        word_index,
        cmd_name,
        prev_word,
        is_var,
        is_path_like,
    }
}

fn snap_char_boundary(s: &str, mut pos: usize) -> usize {
    while pos > 0 && !s.is_char_boundary(pos) {
        pos = pos.saturating_sub(1);
    }
    pos
}

fn find_segment_start(head: &str) -> usize {
    let bytes = head.as_bytes();
    let mut in_sq = false;
    let mut in_dq = false;
    let mut esc = false;
    let mut seg_start: usize = 0;

    for (i, &b) in bytes.iter().enumerate() {
        if esc {
            esc = false;
            continue;
        }
        if in_sq {
            if b == b'\'' {
                in_sq = false;
            }
            continue;
        }
        if b == b'\\' {
            esc = true;
            continue;
        }
        if b == b'"' {
            in_dq = !in_dq;
            continue;
        }
        if !in_dq && b == b'\'' {
            in_sq = true;
            continue;
        }
        if !in_dq && matches!(b, b'|' | b';' | b'&' | b'\n') {
            seg_start = i.saturating_add(1);
        }
    }
    seg_start
}

fn split_shell_words(seg: &str) -> Vec<(usize, String)> {
    let bytes = seg.as_bytes();
    let mut out = Vec::new();
    let mut i: usize = 0;
    while i < bytes.len() {
        while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
            i = i.saturating_add(1);
        }
        if i >= bytes.len() {
            break;
        }
        let start = i;
        let (end, word) = scan_one_word(seg, bytes, i);
        out.push((start, word));
        i = end;
    }
    out
}

fn scan_one_word(seg: &str, bytes: &[u8], mut i: usize) -> (usize, String) {
    let mut in_sq = false;
    let mut in_dq = false;
    let mut esc = false;
    let start = i;
    while let Some(&b) = bytes.get(i) {
        if esc {
            esc = false;
            i = i.saturating_add(1);
            continue;
        }
        if in_sq {
            i = i.saturating_add(1);
            if b == b'\'' {
                in_sq = false;
            }
            continue;
        }
        if b == b'\\' {
            esc = true;
            i = i.saturating_add(1);
            continue;
        }
        if b == b'"' {
            in_dq = !in_dq;
            i = i.saturating_add(1);
            continue;
        }
        if !in_dq && b == b'\'' {
            in_sq = true;
            i = i.saturating_add(1);
            continue;
        }
        if !in_dq && b.is_ascii_whitespace() {
            break;
        }
        i = i.saturating_add(1);
    }
    let slice = seg.get(start..i).unwrap_or("");
    (i, slice.to_string())
}

/// Sanitize an untrusted candidate via `collet_term::sanitize` and escape shell metacharacters.
#[must_use]
pub fn quote_shell_candidate(raw: &str, is_dir: bool) -> String {
    let clean = sanitize(raw);
    let mut out = String::with_capacity(clean.len().saturating_add(4));
    for ch in clean.chars() {
        if matches!(
            ch,
            ' ' | '\t'
                | '\''
                | '"'
                | '\\'
                | '$'
                | '`'
                | ';'
                | '|'
                | '&'
                | '<'
                | '>'
                | '('
                | ')'
                | '*'
                | '?'
                | '['
                | ']'
                | '#'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    if is_dir && !out.ends_with('/') {
        out.push('/');
    }
    out
}

/// Collect declarative `.stride-spec` subcommand/flag candidates for `ctx`.
#[must_use]
pub fn collect_spec_candidates(
    ctx: &CompletionContext,
    user_specs: &[UserCommandSpec],
) -> (Vec<CompletionItem>, bool) {
    if ctx.word_index == 0 {
        return (Vec::new(), false);
    }
    let mut out = Vec::new();
    let mut wants_git = false;

    if let Some(user) = user_specs.iter().find(|s| s.name == ctx.cmd_name) {
        wants_git = user.completes_git_refs;
        push_spec_pairs(
            &mut out,
            &ctx.prefix,
            ctx.word_index,
            &user.subcommands,
            &user.flags,
        );
    }
    if let Some(gen_spec) = lookup_collet_completion_spec(&ctx.cmd_name) {
        wants_git = wants_git || gen_spec.completes_git_refs;
        push_generated_spec(&mut out, ctx, &gen_spec);
    }
    if let Some(st) = lookup_static_spec(&ctx.cmd_name) {
        wants_git = wants_git || st.completes_git_refs;
        push_static_spec(&mut out, ctx, st);
    }
    (out, wants_git)
}

fn push_generated_spec(
    out: &mut Vec<CompletionItem>,
    ctx: &CompletionContext,
    gen_spec: &collet_cli::GeneratedCompletionSpec,
) {
    if ctx.word_index == 1 && !ctx.prefix.starts_with('-') {
        for e in &gen_spec.subcommands {
            out.push(make_spec_item(&e.label, e.desc, CompletionKind::Subcommand));
        }
    }
    if ctx.prefix.starts_with('-') || ctx.word_index > 1 || gen_spec.subcommands.is_empty() {
        for e in &gen_spec.flags {
            out.push(make_spec_item(&e.label, e.desc, CompletionKind::Flag));
        }
    }
}

fn push_static_spec(
    out: &mut Vec<CompletionItem>,
    ctx: &CompletionContext,
    st: &crate::complete_specs::StaticCommandSpec,
) {
    if ctx.word_index == 1 && !ctx.prefix.starts_with('-') {
        for e in st.subcommands {
            out.push(make_spec_item(e.label, e.desc, CompletionKind::Subcommand));
        }
    }
    if ctx.prefix.starts_with('-') || ctx.word_index > 1 || st.subcommands.is_empty() {
        for e in st.flags {
            out.push(make_spec_item(e.label, e.desc, CompletionKind::Flag));
        }
    }
}

fn push_spec_pairs(
    out: &mut Vec<CompletionItem>,
    prefix: &str,
    word_index: usize,
    subs: &[(String, String)],
    flags: &[(String, String)],
) {
    if word_index == 1 && !prefix.starts_with('-') {
        for (lbl, desc) in subs {
            out.push(make_spec_item(lbl, desc, CompletionKind::Subcommand));
        }
    }
    if prefix.starts_with('-') || word_index > 1 || subs.is_empty() {
        for (lbl, desc) in flags {
            out.push(make_spec_item(lbl, desc, CompletionKind::Flag));
        }
    }
}

fn make_spec_item(label: &str, desc: &str, kind: CompletionKind) -> CompletionItem {
    let clean_lbl = sanitize(label);
    CompletionItem {
        insert: clean_lbl.clone(),
        display: clean_lbl,
        desc: sanitize(desc),
        kind,
        score: 0,
    }
}

/// Filter, deduplicate, and rank completion candidates against `prefix`.
#[must_use]
pub fn rank_completions(
    prefix: &str,
    candidates: Vec<CompletionItem>,
    limit: usize,
) -> Vec<CompletionItem> {
    let mut ranked = Vec::new();
    let needle = prefix.trim_start_matches(['"', '\'']);

    for mut item in candidates {
        item.display = sanitize(&item.display);
        item.desc = sanitize(&item.desc);
        let score = if needle.is_empty() {
            100
        } else if item.display.starts_with(needle) {
            1_000u32.saturating_sub(u32::try_from(item.display.len().min(500)).unwrap_or(500))
        } else if let Some(m) = score_single(needle, &item.display) {
            m.score
        } else {
            continue;
        };
        let demotion = if item.kind == CompletionKind::Command && is_windows_exe(&item.display) {
            WINDOWS_EXE_DEMOTION
        } else {
            0
        };
        item.score = score
            .saturating_add(kind_bonus(item.kind))
            .saturating_sub(demotion);
        ranked.push(item);
    }

    ranked.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.display.len().cmp(&b.display.len()))
            .then_with(|| a.display.cmp(&b.display))
    });
    ranked.dedup_by(|a, b| a.insert == b.insert);
    ranked.truncate(limit.max(1));
    ranked
}

/// Score taken from a Windows `.exe` command, so it ranks below every native prefix match
/// but stays above fuzzy-only matches (WSL interop runs it, yet it is rarely the intent).
const WINDOWS_EXE_DEMOTION: u32 = 400;

/// `true` when `name` carries a Windows `.exe` extension (ASCII case-insensitive).
#[must_use]
pub fn is_windows_exe(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("exe"))
}

const fn kind_bonus(kind: CompletionKind) -> u32 {
    match kind {
        CompletionKind::Subcommand => 64,
        CompletionKind::Flag => 48,
        CompletionKind::GitRef => 40,
        CompletionKind::Dir => 32,
        CompletionKind::Command => 24,
        CompletionKind::Builtin => 16,
        CompletionKind::EnvVar => 16,
        CompletionKind::Path => 12,
        CompletionKind::Custom => 0,
    }
}

/// Render a multi-column completion drawer grid (`height <= 6`) with 1-line description footer.
#[must_use]
pub fn render_completion_grid(
    items: &[CompletionItem],
    selected: usize,
    cols: u16,
    max_rows: u16,
    tokens: &SemanticTokens,
) -> CellGrid {
    let rows = max_rows.clamp(2, 6);
    let width = cols.max(16);
    let base = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.surface);
    let mut grid = CellGrid::new(width, rows);
    grid.clear(base);

    let list_rows = rows.saturating_sub(1).max(1);
    let max_item_w = items
        .iter()
        .map(|i| i.display.chars().count())
        .max()
        .unwrap_or(8)
        .clamp(8, 28);
    let col_w = u16::try_from(max_item_w.saturating_add(3)).unwrap_or(16);
    let num_cols = (width / col_w).max(1);
    let page_cap = usize::from(list_rows).saturating_mul(usize::from(num_cols));
    let page = selected / page_cap.max(1);
    let offset = page.saturating_mul(page_cap);

    for slot in 0..page_cap {
        let idx = offset.saturating_add(slot);
        let Some(item) = items.get(idx) else {
            break;
        };
        let r = u16::try_from(slot % usize::from(list_rows)).unwrap_or(0);
        let c = u16::try_from(slot / usize::from(list_rows)).unwrap_or(0);
        let x = c.saturating_mul(col_w);
        let is_sel = idx == selected;
        let style = if is_sel {
            SgrStyle::fg(tokens.accents.focus)
                .with_bg(tokens.planes.selection)
                .with_bold()
        } else if item.kind == CompletionKind::Dir {
            SgrStyle::fg(tokens.accents.info).with_bg(tokens.planes.surface)
        } else {
            base
        };
        let fitted = cut::fit(
            CutMode::Back,
            usize::from(col_w.saturating_sub(1)),
            &item.display,
        );
        grid.put_str(x, r, col_w.saturating_sub(1), &fitted, style);
    }

    let footer_row = rows.saturating_sub(1);
    let footer_style = SgrStyle::fg(tokens.inks.muted).with_bg(tokens.planes.raised);
    grid.fill_row(footer_row, footer_style);
    if let Some(sel) = items.get(selected) {
        let summary = if sel.desc.is_empty() {
            format!(
                "{} ({}/{})",
                sel.display,
                selected.saturating_add(1),
                items.len()
            )
        } else {
            format!(
                "{}: {} ({}/{})",
                sel.display,
                sel.desc,
                selected.saturating_add(1),
                items.len()
            )
        };
        let fitted = cut::fit(CutMode::Back, usize::from(width), &summary);
        grid.put_str(0, footer_row, width, &fitted, footer_style);
    }
    grid
}

#[cfg(test)]
mod tests {
    use super::*;
    use collet_term::PaletteId;

    #[test]
    fn parses_context_ranks_specs_and_sanitizes_ansi_filenames() {
        let ctx = parse_completion_context("git sw", 6);
        assert_eq!(ctx.cmd_name, "git");
        assert_eq!(ctx.word_index, 1);
        assert_eq!(ctx.prefix, "sw");
        let (cands, wants_git) = collect_spec_candidates(&ctx, &[]);
        assert!(wants_git);
        let ranked = rank_completions(&ctx.prefix, cands, 10);
        assert_eq!(ranked.first().map(|c| c.display.as_str()), Some("switch"));

        let evil = quote_shell_candidate("bad\x1b[31m file;rm.txt", false);
        assert!(!evil.contains('\x1b'));
        assert!(evil.contains("\\ "));
        assert!(evil.contains("\\;"));

        let tokens = SemanticTokens::for_palette(PaletteId::ColletDark);
        let grid = render_completion_grid(&ranked, 0, 80, 6, &tokens);
        assert!(grid.is_well_formed());
    }

    #[test]
    fn windows_exe_commands_rank_below_native_prefix_matches_but_above_fuzzy() {
        let cmd = |name: &str| CompletionItem {
            insert: name.to_string(),
            display: name.to_string(),
            desc: "command".to_string(),
            kind: CompletionKind::Command,
            score: 0,
        };
        let cands = [
            "wsl.exe",
            "wslview-with-a-rather-long-name",
            "wslpath",
            "wget-ssl",
        ];
        let ranked = rank_completions("wsl", cands.into_iter().map(cmd).collect(), 10);
        let order: Vec<&str> = ranked.iter().map(|c| c.display.as_str()).collect();
        assert_eq!(
            order,
            [
                "wslpath",
                "wslview-with-a-rather-long-name",
                "wsl.exe",
                "wget-ssl"
            ]
        );
        assert!(
            is_windows_exe("NOTEPAD.EXE") && !is_windows_exe("exe") && !is_windows_exe("a.dll")
        );
    }
}
