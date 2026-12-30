//! Synchronized inline Readline overlay delta emitter (`InlineOverlayState`)
//! preventing stale ghost-text tail cells (`#31`, RFC-0006 §4.6, `Collet.Draw` Law VI).
//!
//! Tracks `prev_overlay_cols` across edits, wraps every delta in `DECSET 2026`,
//! emits mandatory `CSI 0K` (and wrapped continuation clears) whenever the rendered
//! buffer + ghost width shrinks, restores cursor to `cursor_col`, and sets `DECSCUSR`.
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use core::fmt::Write as _;

use collet_term::{ColorTier, SgrStyle, display_width_sanitized, sanitize};

use crate::diff::{SYNC_END, SYNC_START};

/// `DECSCUSR 2`: steady block hardware cursor (Vi Normal / Visual / Operator-Pending).
pub const DECSCUSR_STEADY_BLOCK: &[u8] = b"\x1b[2 q";

/// `DECSCUSR 6`: steady bar hardware cursor (Insert mode).
pub const DECSCUSR_STEADY_BAR: &[u8] = b"\x1b[6 q";

/// Hardware cursor shape emitted via `DECSCUSR`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    /// Steady block (`DECSCUSR 2`).
    SteadyBlock,
    /// Steady vertical bar (`DECSCUSR 6`).
    SteadyBar,
}

impl CursorShape {
    /// Return the raw `DECSCUSR` escape sequence bytes.
    #[must_use]
    pub const fn sequence(self) -> &'static [u8] {
        match self {
            Self::SteadyBlock => DECSCUSR_STEADY_BLOCK,
            Self::SteadyBar => DECSCUSR_STEADY_BAR,
        }
    }
}

/// Syntax-highlight byte span within `OverlayRequest::buf`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlaySpan {
    pub start_byte: usize,
    pub end_byte: usize,
    pub style: SgrStyle,
}

/// Input parameters for a single synchronized [`InlineOverlayState::render_delta`] call
/// (`10` fields <= 12).
#[derive(Debug, Clone, Copy)]
pub struct OverlayRequest<'a> {
    /// Visible column immediately after the line-2 prompt caret.
    pub prompt_col: usize,
    /// Current live Readline edit buffer.
    pub buf: &'a str,
    /// Optional non-overlapping syntax-highlight spans sorted by `start_byte`.
    pub spans: &'a [OverlaySpan],
    /// Current cursor byte offset into `buf` (clamped to a valid char boundary `<= buf.len()`).
    pub cursor_byte: usize,
    /// Optional faint ghost-text suffix painted after `buf`.
    pub ghost: Option<&'a str>,
    /// Style for ghost-text suffix (typically `inks.faint` + italic).
    pub ghost_style: SgrStyle,
    /// Fallback style for unspanned `buf` text (typically `inks.ink`).
    pub default_style: SgrStyle,
    /// Terminal width in columns (`>= 1`).
    pub term_cols: u16,
    /// Active hardware cursor shape (`SteadyBar` in Insert, `SteadyBlock` in Normal/Visual).
    pub cursor_shape: CursorShape,
    /// Terminal color capability tier.
    pub tier: ColorTier,
}

/// Stateful inline overlay renderer tracking previously painted columns across edits.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InlineOverlayState {
    prev_overlay_cols: usize,
}

fn clamp_char_boundary(s: &str, mut byte_idx: usize) -> usize {
    if byte_idx >= s.len() {
        return s.len();
    }
    while byte_idx > 0 && !s.is_char_boundary(byte_idx) {
        byte_idx -= 1;
    }
    byte_idx
}

fn row_of_pos(prompt_col: usize, cols: usize, offset: usize) -> usize {
    let abs = prompt_col.saturating_add(offset);
    if abs == 0 { 0 } else { abs / cols }
}

fn last_painted_row(prompt_col: usize, cols: usize, painted: usize) -> usize {
    if painted == 0 {
        return prompt_col / cols;
    }
    prompt_col.saturating_add(painted).saturating_sub(1) / cols
}

fn emit_styled_chunk(text: &str, style: SgrStyle, tier: ColorTier, out: &mut Vec<u8>) {
    let clean = sanitize(text);
    if clean.is_empty() {
        return;
    }
    let mut sgr = String::new();
    style.write_sgr(tier, &mut sgr);
    out.extend_from_slice(sgr.as_bytes());
    out.extend_from_slice(clean.as_bytes());
    out.extend_from_slice(b"\x1b[0m");
}

fn emit_highlighted_buf(req: &OverlayRequest<'_>, out: &mut Vec<u8>) {
    if req.buf.is_empty() {
        return;
    }
    let mut pos: usize = 0;
    for span in req.spans {
        let start = clamp_char_boundary(req.buf, span.start_byte);
        let end = clamp_char_boundary(req.buf, span.end_byte);
        if end <= start || start < pos {
            continue;
        }
        if start > pos
            && let Some(gap) = req.buf.get(pos..start)
        {
            emit_styled_chunk(gap, req.default_style, req.tier, out);
        }
        if let Some(seg) = req.buf.get(start..end) {
            emit_styled_chunk(seg, span.style, req.tier, out);
        }
        pos = end;
    }
    if pos < req.buf.len()
        && let Some(tail) = req.buf.get(pos..)
    {
        emit_styled_chunk(tail, req.default_style, req.tier, out);
    }
}

fn emit_csi_num(n: usize, final_byte: char, out: &mut Vec<u8>) {
    if n == 0 {
        return;
    }
    let mut seq = String::new();
    let _ = write!(seq, "\x1b[{n}{final_byte}");
    out.extend_from_slice(seq.as_bytes());
}

fn move_to_origin(prompt_col: usize, cols: usize, cursor_col: usize, out: &mut Vec<u8>) {
    let origin_row = prompt_col / cols;
    let cur_row = row_of_pos(prompt_col, cols, cursor_col);
    if cur_row > origin_row {
        emit_csi_num(cur_row.saturating_sub(origin_row), 'A', out);
        let origin_x_1based = (prompt_col % cols).saturating_add(1);
        emit_csi_num(origin_x_1based, 'G', out);
    } else if cursor_col > 0 {
        emit_csi_num(cursor_col, 'D', out);
    }
}

fn restore_cursor(
    prompt_col: usize,
    cols: usize,
    end_row: usize,
    next_total: usize,
    cursor_col: usize,
    cleared_wrapped: bool,
    out: &mut Vec<u8>,
) {
    let target_row = row_of_pos(prompt_col, cols, cursor_col);
    let target_x_1based = (prompt_col.saturating_add(cursor_col) % cols).saturating_add(1);
    if end_row > target_row {
        emit_csi_num(end_row.saturating_sub(target_row), 'A', out);
        emit_csi_num(target_x_1based, 'G', out);
    } else if cleared_wrapped {
        emit_csi_num(target_x_1based, 'G', out);
    } else {
        let back = next_total.saturating_sub(cursor_col);
        if back > 0 {
            emit_csi_num(back, 'D', out);
        }
    }
}

impl InlineOverlayState {
    /// Construct a fresh overlay tracker (zero previously painted columns).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            prev_overlay_cols: 0,
        }
    }

    /// Reset tracked overlay width (call on `on_prompt_start` and command submit).
    pub fn reset(&mut self) {
        self.prev_overlay_cols = 0;
    }

    /// Return the total display columns (`buf + ghost`) painted on the previous delta.
    #[must_use]
    pub const fn prev_overlay_cols(&self) -> usize {
        self.prev_overlay_cols
    }

    /// Emit a single `DECSET 2026`-synchronized ANSI delta into `out` (clears `out` first).
    ///
    /// Guarantees zero stale ghost-text tail glyphs across arbitrary buffer/ghost transitions,
    /// including when `ghost` transitions from `Some(suffix)` to `None` while `buf` grows
    /// shorter than `prev_overlay_cols` (Issue #31 `'gaugeog'`).
    pub fn render_delta(&mut self, req: &OverlayRequest<'_>, out: &mut Vec<u8>) {
        out.clear();
        let cols = usize::from(req.term_cols).max(1);
        let cur_byte = clamp_char_boundary(req.buf, req.cursor_byte);
        let prefix = req.buf.get(..cur_byte).unwrap_or("");
        let cursor_col = display_width_sanitized(prefix);
        let buf_cols = display_width_sanitized(req.buf);
        let ghost_clean = req.ghost.map(sanitize).unwrap_or_default();
        let ghost_cols = display_width_sanitized(&ghost_clean);
        let next_total = buf_cols.saturating_add(ghost_cols);

        let needs_erase = next_total < self.prev_overlay_cols || ghost_cols > 0;
        let has_content = next_total > 0 || self.prev_overlay_cols > 0;

        out.extend_from_slice(SYNC_START);
        if has_content {
            move_to_origin(req.prompt_col, cols, cursor_col, out);
            emit_highlighted_buf(req, out);
            if !ghost_clean.is_empty() {
                emit_styled_chunk(&ghost_clean, req.ghost_style, req.tier, out);
            }
            out.extend_from_slice(b"\x1b[0m");
            if needs_erase {
                out.extend_from_slice(b"\x1b[K");
            }

            let cur_end_row = row_of_pos(req.prompt_col, cols, next_total);
            let prev_end_row = last_painted_row(req.prompt_col, cols, self.prev_overlay_cols);
            let extra_rows = prev_end_row.saturating_sub(cur_end_row);
            if extra_rows > 0 {
                for _ in 0..extra_rows {
                    out.extend_from_slice(b"\r\n\x1b[2K");
                }
                emit_csi_num(extra_rows, 'A', out);
            }

            restore_cursor(
                req.prompt_col,
                cols,
                cur_end_row,
                next_total,
                cursor_col,
                extra_rows > 0,
                out,
            );
        }
        out.extend_from_slice(req.cursor_shape.sequence());
        out.extend_from_slice(SYNC_END);
        self.prev_overlay_cols = next_total;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinking_from_ghost_to_none_emits_csi_0k_and_tracks_prev_cols() {
        let mut st = InlineOverlayState::new();
        let mut out = Vec::new();
        st.render_delta(
            &OverlayRequest {
                prompt_col: 2,
                buf: "g",
                spans: &[],
                cursor_byte: 1,
                ghost: Some("it log"),
                ghost_style: SgrStyle::PLAIN.with_dim(),
                default_style: SgrStyle::PLAIN,
                term_cols: 80,
                cursor_shape: CursorShape::SteadyBar,
                tier: ColorTier::TrueColor,
            },
            &mut out,
        );
        assert_eq!(st.prev_overlay_cols(), 7);
        assert!(out.starts_with(SYNC_START));
        assert!(out.ends_with(SYNC_END));

        // Transition to "gauge" with no ghost (total 5 < prev 7) MUST emit CSI K.
        st.render_delta(
            &OverlayRequest {
                prompt_col: 2,
                buf: "gauge",
                spans: &[],
                cursor_byte: 5,
                ghost: None,
                ghost_style: SgrStyle::PLAIN.with_dim(),
                default_style: SgrStyle::PLAIN,
                term_cols: 80,
                cursor_shape: CursorShape::SteadyBar,
                tier: ColorTier::TrueColor,
            },
            &mut out,
        );
        let s = String::from_utf8(out).expect("utf8");
        assert!(s.contains("\x1b[K"), "must emit CSI 0K to clear stale 'og'");
        assert!(s.contains("\x1b[6 q"));
        assert_eq!(st.prev_overlay_cols(), 5);
    }
}
