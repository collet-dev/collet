//! Pure query selector, block resolution, output formatting, and Carbon Canon table
//! formatter for `reel last` / `reel out` / `reel list` (RFC-0013 §6).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_term::{ColorTier, SemanticTokens, SgrStyle, display_width, sanitize};

use crate::schema::{BlockQueryNth, ReelBlockV1};

/// Target selector for `reel last` / `reel out`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockSelector {
    /// `K`-th most recent block (`1` = most recent, `2` = previous, ..., `<= 256`).
    LastNth(BlockQueryNth),
    /// Exact monotonic block sequence number (`seq >= 1`).
    Seq(u64),
    /// Select blocks whose `seq` appears in `reel.block.v1` JSONL lines read from `stdin`.
    StdinJsonl,
}

/// Output rendering mode for `reel last` / `reel out`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputMode {
    /// Emit recorded bytes verbatim (preserving ANSI SGR for `seam`).
    Raw,
    /// Collapse VT line overwrites and strip escapes via `collet_term::vt_line`.
    Strip,
}

/// Parse a `reel out <SEQ | -K>` target argument into a [`BlockSelector`].
pub fn parse_out_selector(arg: &str) -> Result<BlockSelector, String> {
    if let Some(neg) = arg.strip_prefix('-') {
        let k = neg
            .parse::<u16>()
            .map_err(|_| format!("invalid relative offset '{arg}' (expected -1..-256)"))?;
        let nth = BlockQueryNth::try_new(k)
            .ok_or_else(|| format!("relative offset '{arg}' out of range 1..=256"))?;
        return Ok(BlockSelector::LastNth(nth));
    }
    let seq = arg
        .parse::<u64>()
        .map_err(|_| format!("invalid block target '{arg}' (expected SEQ or -K)"))?;
    if seq == 0 {
        return Err("block sequence number must be >= 1".to_string());
    }
    Ok(BlockSelector::Seq(seq))
}

/// Resolve matching blocks from `blocks` (oldest-first order) according to `selector`.
#[must_use]
pub fn resolve_blocks<'a>(
    blocks: &'a [ReelBlockV1],
    selector: &BlockSelector,
    stdin_jsonl: Option<&str>,
) -> Vec<&'a ReelBlockV1> {
    match selector {
        BlockSelector::LastNth(nth) => blocks
            .len()
            .checked_sub(nth.as_usize())
            .and_then(|idx| blocks.get(idx))
            .into_iter()
            .collect(),
        BlockSelector::Seq(seq) => blocks.iter().find(|b| b.seq == *seq).into_iter().collect(),
        BlockSelector::StdinJsonl => resolve_from_stdin_jsonl(blocks, stdin_jsonl.unwrap_or("")),
    }
}

fn resolve_from_stdin_jsonl<'a>(blocks: &'a [ReelBlockV1], text: &str) -> Vec<&'a ReelBlockV1> {
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(rec) = serde_json::from_str::<ReelBlockV1>(trimmed)
            && let Some(found) = blocks.iter().find(|b| b.seq == rec.seq)
        {
            out.push(found);
        }
    }
    out
}

/// Format raw block bytes according to [`OutputMode`] (`--raw` vs `--strip`).
#[must_use]
pub fn format_block_output(raw: &[u8], mode: OutputMode) -> Vec<u8> {
    match mode {
        OutputMode::Raw => raw.to_vec(),
        OutputMode::Strip => collet_term::vt_line::strip_vt_bytes(raw).into_bytes(),
    }
}

/// One `reel list` row as text.
struct TableRow {
    /// `-n` value selecting this block in `reel last` / `reel locs`.
    nth: String,
    seq: String,
    exit: String,
    time: String,
    output: String,
}

const TABLE_HEADER: [&str; 5] = ["-n", "SEQ", "EXIT", "TIME", "OUTPUT"];

impl TableRow {
    fn cells(&self) -> [&str; 5] {
        [&self.nth, &self.seq, &self.exit, &self.time, &self.output]
    }
}

fn table_row(nth: usize, b: &ReelBlockV1) -> TableRow {
    TableRow {
        nth: nth.to_string(),
        seq: b.seq.to_string(),
        // The mark, not only the colour, says the command failed.
        exit: if b.exit == 0 {
            "0".to_string()
        } else {
            format!("✗ {}", b.exit)
        },
        time: format_duration_ms(b.t1_ms.saturating_sub(b.t0_ms)),
        output: if b.bytes == 0 {
            "none".to_string()
        } else {
            format_byte_size(b.bytes)
        },
    }
}

/// Format a Carbon Canon TTY table for `reel list`, honoring `ColorTier::NoColor`.
///
/// `blocks` must be the newest blocks of the ring, oldest first, so that the `-n` column counts
/// back from the last one exactly as [`resolve_blocks`] does, however many older ones are left
/// out. `hint` appends the next commands to try, for a terminal.
#[must_use]
pub fn format_block_table(
    blocks: &[ReelBlockV1],
    max_cols: usize,
    tokens: &SemanticTokens,
    tier: ColorTier,
    hint: bool,
) -> String {
    let cols = max_cols.max(40);
    let rows: Vec<TableRow> = blocks
        .iter()
        .enumerate()
        .map(|(i, b)| table_row(blocks.len().saturating_sub(i), b))
        .collect();
    let mut widths = TABLE_HEADER.map(display_width);
    for row in &rows {
        for (width, cell) in widths.iter_mut().zip(row.cells()) {
            *width = (*width).max(display_width(cell));
        }
    }
    let prefix_w: usize = widths.iter().map(|w| w.saturating_add(2)).sum();
    let cmd_budget = cols.saturating_sub(prefix_w).max(8);

    let mut out = String::new();
    let mut header = String::new();
    for (width, title) in widths.iter().zip(TABLE_HEADER) {
        header.push_str(&right_align(title, *width));
        header.push_str("  ");
    }
    header.push_str("COMMAND");
    push_styled(&mut out, &header, tier, tokens.inks.muted, true);
    out.push('\n');

    for (row, b) in rows.iter().zip(blocks) {
        let (exit_color, failed) = if b.exit == 0 {
            (tokens.inks.muted, false)
        } else {
            (tokens.accents.danger, true)
        };
        let styles = [
            (tokens.inks.ink, true),
            (tokens.inks.muted, false),
            (exit_color, failed),
            (tokens.inks.secondary, false),
            (tokens.inks.secondary, false),
        ];
        for ((cell, width), (color, bold)) in row.cells().into_iter().zip(widths).zip(styles) {
            push_styled(&mut out, &right_align(cell, width), tier, color, bold);
            out.push_str("  ");
        }
        let safe_cmd = truncate_display(&sanitize(&b.cmd), cmd_budget);
        push_styled(&mut out, &safe_cmd, tier, tokens.inks.ink, false);
        out.push('\n');
    }
    if hint && !blocks.is_empty() {
        push_next_steps(&mut out, cols, tokens, tier);
    }
    out
}

fn right_align(text: &str, width: usize) -> String {
    let pad = width.saturating_sub(display_width(text));
    format!("{}{text}", " ".repeat(pad))
}

/// The two commands that lead on from the list, side by side when they fit.
fn push_next_steps(out: &mut String, cols: usize, tokens: &SemanticTokens, tier: ColorTier) {
    const STEPS: [(&str, &str); 2] = [
        ("reel last -n 1 | seam", "read that output again"),
        ("reel locs -n 1", "list the file:line places in it"),
    ];
    let one_line: usize = STEPS
        .iter()
        .map(|(cmd, what)| cmd.len().saturating_add(what.len()).saturating_add(5))
        .sum();
    for (i, (cmd, what)) in STEPS.into_iter().enumerate() {
        let last = i.saturating_add(1) == STEPS.len();
        out.push_str(if i == 0 || one_line > cols {
            "  "
        } else {
            "    "
        });
        push_styled(out, cmd, tier, tokens.inks.ink, false);
        out.push_str("  ");
        push_styled(out, what, tier, tokens.inks.muted, false);
        if last || one_line > cols {
            out.push('\n');
        }
    }
}

fn push_styled(
    out: &mut String,
    text: &str,
    tier: ColorTier,
    color: collet_term::TermColor,
    bold: bool,
) {
    if matches!(tier, ColorTier::NoColor) {
        out.push_str(text);
        return;
    }
    let style = if bold {
        SgrStyle::fg(color).with_bold()
    } else {
        SgrStyle::fg(color)
    };
    style.write_sgr(tier, out);
    out.push_str(text);
    out.push_str("\x1b[0m");
}

fn format_duration_ms(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms}ms")
    } else if ms < 60_000 {
        let secs = ms / 1000;
        let tenths = (ms % 1000) / 100;
        format!("{secs}.{tenths}s")
    } else {
        let mins = ms / 60_000;
        let secs = (ms % 60_000) / 1000;
        format!("{mins}m {secs:02}s")
    }
}

fn format_byte_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes}B")
    } else if bytes < 1024 * 1024 {
        let kib = bytes / 1024;
        let rem = ((bytes % 1024) * 10) / 1024;
        format!("{kib}.{rem}K")
    } else {
        let mib = bytes / (1024 * 1024);
        let rem = ((bytes % (1024 * 1024)) * 10) / (1024 * 1024);
        format!("{mib}.{rem}M")
    }
}

fn truncate_display(s: &str, max_w: usize) -> String {
    if display_width(s) <= max_w {
        return s.to_string();
    }
    let mut out = String::new();
    let mut used = 0usize;
    let limit = max_w.saturating_sub(1);
    for ch in s.chars() {
        let w = collet_term::char_cell_width(ch);
        if used.saturating_add(w) > limit {
            break;
        }
        out.push(ch);
        used = used.saturating_add(w);
    }
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use collet_term::PaletteId;

    use super::*;
    use crate::schema::REEL_BLOCK_SCHEMA_V1;

    fn mk_block(seq: u64, exit: i32, cmd: &str) -> ReelBlockV1 {
        ReelBlockV1 {
            schema: REEL_BLOCK_SCHEMA_V1.to_string(),
            seq,
            rdev: 34819,
            cmd: cmd.to_string(),
            cwd: "/workspace".to_string(),
            exit,
            t0_ms: 1000,
            t1_ms: 2350,
            bytes: 2048,
            truncated: false,
            alt_screen_skipped: false,
        }
    }

    #[test]
    fn parses_selectors_and_resolves_blocks() {
        assert_eq!(
            parse_out_selector("-1"),
            Ok(BlockSelector::LastNth(BlockQueryNth::ONE))
        );
        assert_eq!(parse_out_selector("42"), Ok(BlockSelector::Seq(42)));
        assert!(parse_out_selector("0").is_err());
        assert!(parse_out_selector("-0").is_err());
        assert!(parse_out_selector("-257").is_err());

        let blocks = vec![
            mk_block(1, 0, "cargo check"),
            mk_block(2, 101, "cargo test"),
            mk_block(3, 0, "git status"),
        ];
        assert_eq!(
            resolve_blocks(&blocks, &BlockSelector::LastNth(BlockQueryNth::ONE), None),
            vec![&blocks[2]]
        );
        assert_eq!(
            resolve_blocks(
                &blocks,
                &BlockSelector::LastNth(BlockQueryNth::clamped(2)),
                None
            ),
            vec![&blocks[1]]
        );
        assert_eq!(
            resolve_blocks(&blocks, &BlockSelector::Seq(1), None),
            vec![&blocks[0]]
        );
        let jsonl = format!(
            "{}\n{}\n",
            serde_json::to_string(&blocks[2]).expect("ser"),
            serde_json::to_string(&blocks[0]).expect("ser")
        );
        assert_eq!(
            resolve_blocks(&blocks, &BlockSelector::StdinJsonl, Some(&jsonl)),
            vec![&blocks[2], &blocks[0]]
        );
    }

    #[test]
    fn formats_raw_vs_strip_and_nocolor_table() {
        let raw = b"\x1b[32m10%\r100%\x1b[0m\n";
        assert_eq!(format_block_output(raw, OutputMode::Raw), raw);
        assert_eq!(format_block_output(raw, OutputMode::Strip), b"100%\n");

        let blocks = vec![mk_block(7, 0, "cargo test --workspace")];
        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
        let plain = format_block_table(&blocks, 80, &tokens, ColorTier::NoColor, false);
        assert!(!plain.contains('\x1b'));
        assert!(plain.contains("cargo test --workspace"));
        assert!(plain.contains("1.3s"));
        assert!(plain.contains("2.0K"));
    }

    #[test]
    fn table_numbers_count_back_from_the_newest_block_even_when_older_ones_are_left_out() {
        let blocks: Vec<ReelBlockV1> = (41..=44)
            .map(|seq| mk_block(seq, i32::from(seq == 44) * 101, &format!("cmd{seq}")))
            .collect();
        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
        for shown in 1..=blocks.len() {
            let tail = &blocks[blocks.len() - shown..];
            let table = format_block_table(tail, 80, &tokens, ColorTier::NoColor, false);
            for line in table.lines().skip(1) {
                let mut words = line.split_whitespace();
                let nth: u16 = words.next().expect("nth").parse().expect("number");
                let seq: u64 = words.next().expect("seq").parse().expect("number");
                let picked = resolve_blocks(
                    &blocks,
                    &BlockSelector::LastNth(BlockQueryNth::clamped(nth)),
                    None,
                );
                assert_eq!(picked[0].seq, seq, "{line}");
            }
        }
    }

    #[test]
    fn table_marks_failures_in_text_aligns_columns_and_hints_only_when_asked() {
        let mut empty = mk_block(9, 1, "false");
        empty.bytes = 0;
        let mut slow = mk_block(1000, 0, "cargo build");
        slow.t1_ms = slow.t0_ms + 72_000;
        let blocks = vec![slow, empty];
        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
        let table = format_block_table(&blocks, 120, &tokens, ColorTier::NoColor, false);
        let lines: Vec<&str> = table.lines().collect();
        assert_eq!(
            lines,
            [
                "-n   SEQ  EXIT    TIME  OUTPUT  COMMAND",
                " 2  1000     0  1m 12s    2.0K  cargo build",
                " 1     9   ✗ 1    1.3s    none  false",
            ]
        );

        let wide = format_block_table(&blocks, 120, &tokens, ColorTier::NoColor, true);
        assert_eq!(wide.lines().count(), 4);
        assert!(wide.contains("reel last -n 1 | seam  read that output again    reel locs -n 1"));
        let narrow = format_block_table(&blocks, 60, &tokens, ColorTier::NoColor, true);
        assert_eq!(narrow.lines().count(), 5);
        assert!(narrow.lines().all(|l| display_width(l) <= 60), "{narrow}");
        let none = format_block_table(&[], 80, &tokens, ColorTier::NoColor, true);
        assert_eq!(none.lines().count(), 1);
    }
}
