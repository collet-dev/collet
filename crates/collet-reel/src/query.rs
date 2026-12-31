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

/// Format a Carbon Canon TTY table for `reel list`, honoring `ColorTier::NoColor`.
#[must_use]
pub fn format_block_table(
    blocks: &[ReelBlockV1],
    max_cols: usize,
    tokens: &SemanticTokens,
    tier: ColorTier,
) -> String {
    let cols = max_cols.max(40);
    let mut out = String::new();
    let header = format!(
        "{:>5}  {:>4}  {:>7}  {:>8}  {}",
        "SEQ", "EXIT", "DUR", "BYTES", "COMMAND"
    );
    push_styled(&mut out, &header, tier, tokens.inks.muted, true);
    out.push('\n');

    let prefix_w: usize = 32;
    let cmd_budget = cols.saturating_sub(prefix_w).max(8);

    for b in blocks {
        let dur = format_duration_ms(b.t1_ms.saturating_sub(b.t0_ms));
        let sz = format_byte_size(b.bytes);
        let safe_cmd = truncate_display(&sanitize(&b.cmd), cmd_budget);
        let exit_str = format!("{:>4}", b.exit);
        let seq_str = format!("{:>5}", b.seq);
        let dur_str = format!("{dur:>7}");
        let sz_str = format!("{sz:>8}");

        push_styled(&mut out, &seq_str, tier, tokens.inks.secondary, false);
        out.push_str("  ");
        let exit_color = if b.exit == 0 {
            tokens.accents.ok
        } else {
            tokens.accents.danger
        };
        push_styled(&mut out, &exit_str, tier, exit_color, false);
        out.push_str("  ");
        push_styled(&mut out, &dur_str, tier, tokens.inks.muted, false);
        out.push_str("  ");
        push_styled(&mut out, &sz_str, tier, tokens.inks.muted, false);
        out.push_str("  ");
        push_styled(&mut out, &safe_cmd, tier, tokens.inks.ink, false);
        out.push('\n');
    }
    out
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
        format!("{mins}m{secs:02}s")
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
        let plain = format_block_table(&blocks, 80, &tokens, ColorTier::NoColor);
        assert!(!plain.contains('\x1b'));
        assert!(plain.contains("cargo test --workspace"));
        assert!(plain.contains("1.3s"));
        assert!(plain.contains("2.0K"));
    }
}
