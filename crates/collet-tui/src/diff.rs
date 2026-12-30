//! Row-damage ANSI frame differ wrapped in `DECSET 2026` synchronized updates (RFC-0001 §3.3).

use core::fmt::Write as _;

use collet_term::{ColorTier, SgrStyle};

use crate::cell::CellWidth;
use crate::grid::CellGrid;
use crate::surface::{CursorPlacement, SurfaceMode};

/// Begin synchronized output (`DECSET 2026`).
pub const SYNC_START: &[u8] = b"\x1b[?2026h";
/// End synchronized output (`DECSET 2026`).
pub const SYNC_END: &[u8] = b"\x1b[?2026l";

fn emit_style_delta(
    target: SgrStyle,
    current: &mut Option<SgrStyle>,
    tier: ColorTier,
    out: &mut Vec<u8>,
) {
    if *current == Some(target) {
        return;
    }
    out.extend_from_slice(b"\x1b[0m");
    let mut seq = String::new();
    target.write_sgr(tier, &mut seq);
    out.extend_from_slice(seq.as_bytes());
    *current = Some(target);
}

fn emit_move_abs(row: u16, col: u16, out: &mut Vec<u8>) {
    let mut seq = String::new();
    let _ = write!(
        seq,
        "\x1b[{};{}H",
        row.saturating_add(1),
        col.saturating_add(1)
    );
    out.extend_from_slice(seq.as_bytes());
}

fn cell_changed(prev: Option<&CellGrid>, next: &CellGrid, col: u16, row: u16) -> bool {
    let Some(prev_grid) = prev else {
        return true;
    };
    if prev_grid.cols() != next.cols() || prev_grid.rows() != next.rows() {
        return true;
    }
    let Some(nc) = next.get(col, row) else {
        return false;
    };
    let Some(pc) = prev_grid.get(col, row) else {
        return true;
    };
    pc.style != nc.style || pc.width != nc.width || prev_grid.cell_str(pc) != next.cell_str(nc)
}

fn diff_alt_screen(
    prev: Option<&CellGrid>,
    next: &CellGrid,
    tier: ColorTier,
    cursor: CursorPlacement,
    out: &mut Vec<u8>,
) {
    let mut active_style: Option<SgrStyle> = None;
    let mut row: u16 = 0;
    while row < next.rows() {
        emit_alt_row(prev, next, row, tier, &mut active_style, out);
        row += 1;
    }
    out.extend_from_slice(b"\x1b[0m");
    if cursor.visible {
        let cr = cursor.row.min(next.rows().saturating_sub(1));
        let cc = cursor.col.min(next.cols().saturating_sub(1));
        emit_move_abs(cr, cc, out);
        out.extend_from_slice(b"\x1b[?25h");
    } else {
        out.extend_from_slice(b"\x1b[?25l");
    }
}

fn emit_alt_row(
    prev: Option<&CellGrid>,
    next: &CellGrid,
    row: u16,
    tier: ColorTier,
    active_style: &mut Option<SgrStyle>,
    out: &mut Vec<u8>,
) {
    let mut cursor_col: Option<u16> = None;
    let mut col: u16 = 0;
    while col < next.cols() {
        let Some(cell) = next.get(col, row) else {
            break;
        };
        if cell.width == CellWidth::WideContinuation {
            col += 1;
            continue;
        }
        let step: u16 = if cell.width == CellWidth::WideLead {
            2
        } else {
            1
        };
        let dirty = cell_changed(prev, next, col, row)
            || (step == 2 && cell_changed(prev, next, col.saturating_add(1), row));
        if dirty {
            if cursor_col != Some(col) {
                emit_move_abs(row, col, out);
            }
            emit_style_delta(cell.style, active_style, tier, out);
            out.extend_from_slice(next.cell_str(cell).as_bytes());
            cursor_col = Some(col.saturating_add(step));
        }
        col = col.saturating_add(step);
    }
}

fn diff_inline_drawer(
    next: &CellGrid,
    drawer_rows: u16,
    tier: ColorTier,
    cursor: CursorPlacement,
    out: &mut Vec<u8>,
) {
    let rows = drawer_rows.min(next.rows());
    let mut active_style: Option<SgrStyle> = None;
    out.extend_from_slice(b"\r");
    let mut row: u16 = 0;
    while row < rows {
        out.extend_from_slice(b"\x1b[2K");
        emit_inline_row(next, row, tier, &mut active_style, out);
        if row + 1 < rows {
            out.extend_from_slice(b"\x1b[0m\r\n");
            active_style = None;
        }
        row += 1;
    }
    out.extend_from_slice(b"\x1b[0m");
    if rows > 1 {
        let mut seq = String::new();
        let _ = write!(seq, "\x1b[{}A\r", rows - 1);
        out.extend_from_slice(seq.as_bytes());
    } else {
        out.extend_from_slice(b"\r");
    }
    if cursor.visible {
        let cr = cursor.row.min(rows.saturating_sub(1));
        if cr > 0 {
            let mut seq = String::new();
            let _ = write!(seq, "\x1b[{cr}B");
            out.extend_from_slice(seq.as_bytes());
        }
        if cursor.col > 0 {
            let mut seq = String::new();
            let _ = write!(seq, "\x1b[{}C", cursor.col);
            out.extend_from_slice(seq.as_bytes());
        }
        out.extend_from_slice(b"\x1b[?25h");
    } else {
        out.extend_from_slice(b"\x1b[?25l");
    }
}

fn emit_inline_row(
    next: &CellGrid,
    row: u16,
    tier: ColorTier,
    active_style: &mut Option<SgrStyle>,
    out: &mut Vec<u8>,
) {
    let mut col: u16 = 0;
    while col < next.cols() {
        let Some(cell) = next.get(col, row) else {
            break;
        };
        if cell.width == CellWidth::WideContinuation {
            col += 1;
            continue;
        }
        let step: u16 = if cell.width == CellWidth::WideLead {
            2
        } else {
            1
        };
        emit_style_delta(cell.style, active_style, tier, out);
        out.extend_from_slice(next.cell_str(cell).as_bytes());
        col = col.saturating_add(step);
    }
}

/// Emit a synchronized `DECSET 2026` frame diff from `prev` to `next` into `out`.
pub fn diff_frames(
    prev: Option<&CellGrid>,
    next: &CellGrid,
    mode: SurfaceMode,
    tier: ColorTier,
    cursor: CursorPlacement,
    out: &mut Vec<u8>,
) {
    out.extend_from_slice(SYNC_START);
    match mode {
        SurfaceMode::AltScreen => diff_alt_screen(prev, next, tier, cursor, out),
        SurfaceMode::InlineDrawer { height } => {
            diff_inline_drawer(next, height.as_u16(), tier, cursor, out);
        }
    }
    out.extend_from_slice(SYNC_END);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::ViewportHeight;

    #[test]
    fn alt_screen_diff_brackets_decset_2026_and_skips_unchanged_cells() {
        let mut a = CellGrid::new(10, 2);
        a.put_str(0, 0, 10, "hello", SgrStyle::PLAIN);
        let mut b = a.clone();
        b.put_str(0, 1, 10, "world", SgrStyle::PLAIN);

        let mut out = Vec::new();
        diff_frames(
            Some(&a),
            &b,
            SurfaceMode::AltScreen,
            ColorTier::TrueColor,
            CursorPlacement::HIDDEN,
            &mut out,
        );
        assert!(out.starts_with(SYNC_START));
        assert!(out.ends_with(SYNC_END));
        let s = String::from_utf8(out).unwrap();
        assert!(!s.contains("hello"));
        assert!(s.contains("world"));
    }

    #[test]
    fn inline_drawer_never_emits_alt_screen_or_clear_screen() {
        let mut g = CellGrid::new(20, 4);
        g.put_str(0, 0, 20, "search> git", SgrStyle::PLAIN);
        let mut out = Vec::new();
        diff_frames(
            None,
            &g,
            SurfaceMode::InlineDrawer {
                height: ViewportHeight::clamped(4),
            },
            ColorTier::Ansi256,
            CursorPlacement::visible_at(11, 0),
            &mut out,
        );
        let s = String::from_utf8(out).unwrap();
        assert!(s.starts_with("\x1b[?2026h"));
        assert!(s.ends_with("\x1b[?2026l"));
        assert!(!s.contains("\x1b[?1049"));
        assert!(!s.contains("\x1b[2J"));
        assert!(s.contains("search> git"));
    }
}
