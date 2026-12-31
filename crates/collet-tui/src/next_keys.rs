//! Next-key panel: what can follow a pending chord prefix, read from the live key table
//! (RFC-0009 §6.4). It paints at once; no timer is involved.
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_term::{SemanticTokens, SgrStyle, display_width_sanitized};

use crate::canon::{BindingEntry, KeyMap, KeyPress, mode_bit};
use crate::chrome::HankoStamp;
use crate::grid::CellGrid;
use crate::keys::KeyCode;
use crate::layout::cut;

/// Narrowest useful `key label` column.
const MIN_ITEM_COLS: u16 = 22;
/// Fewest rows that must stay visible above the panel.
const MIN_ROWS_ABOVE: u16 = 6;

/// Where the panel was painted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NextKeysPanel {
    /// First covered row; the panel ends just above the footer.
    pub top: u16,
    /// `(start, len)` of the prefix stamp on `top`.
    pub stamp: (u16, u16),
}

/// Printable name of one key (`g`, `^W`), or `None` for keys that never start a chord.
fn key_text(key: KeyPress) -> Option<String> {
    let KeyCode::Char(c) = key.code else {
        return None;
    };
    Some(if key.mods.ctrl {
        format!("^{}", c.to_ascii_uppercase())
    } else {
        c.to_string()
    })
}

impl KeyMap<'_> {
    /// `(key, label)` of every chord that `prefix` can still complete in `mode`, in table order.
    #[must_use]
    pub fn next_keys(&self, mode: u8, prefix: KeyPress) -> Vec<(String, &'static str)> {
        let bit = mode_bit(mode);
        self.entries
            .iter()
            .filter(|e| (e.modes & bit) != 0 && e.chord.first == prefix)
            .filter_map(|e| Some((key_text(e.chord.second?)?, next_label(e))))
            .collect()
    }
}

/// Label of a chord in the panel: its own `next_label`, else its help label.
const fn next_label(entry: &BindingEntry) -> &'static str {
    if entry.next_label.is_empty() {
        entry.help_label
    } else {
        entry.next_label
    }
}

/// Paint the keys that can follow `prefix` just above the footer row.
///
/// Returns `None` and paints nothing when `items` is empty or the window is too short.
pub fn paint_next_keys(
    grid: &mut CellGrid,
    prefix: KeyPress,
    items: &[(String, &'static str)],
    tokens: &SemanticTokens,
) -> Option<NextKeysPanel> {
    let (cols, rows) = (grid.cols(), grid.rows());
    let prefix = key_text(prefix).filter(|_| !items.is_empty() && cols >= MIN_ITEM_COLS)?;
    let per_row = (cols.saturating_sub(2) / MIN_ITEM_COLS).clamp(1, 4);
    let lines = u16::try_from(items.len().div_ceil(usize::from(per_row))).ok()?;
    let top = rows.checked_sub(lines.saturating_add(2))?;
    if top < MIN_ROWS_ABOVE {
        return None;
    }

    let bg = tokens.planes.raised;
    let base = SgrStyle::fg(tokens.inks.ink).with_bg(bg);
    let quiet = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);
    let rule = SgrStyle::fg(tokens.inks.border).with_bg(bg);
    for r in top..rows.saturating_sub(1) {
        grid.fill_row(r, base);
    }
    for c in 0..cols {
        grid.set(c, top, "─", rule);
    }
    let stamp_w = HankoStamp::focus(&prefix, tokens).paint(grid, 2, top);
    let after = 2u16.saturating_add(stamp_w);
    grid.put_str(after, top, 6, " then ", quiet);
    let cancel = " Esc cancels ";
    let cancel_w = u16::try_from(display_width_sanitized(cancel)).unwrap_or(0);
    if cols >= after.saturating_add(cancel_w).saturating_add(12) {
        let x = cols.saturating_sub(cancel_w.saturating_add(2));
        grid.put_str(x, top, cancel_w, cancel, quiet);
    }

    let item_w = cols.saturating_sub(2) / per_row;
    let key_st = SgrStyle::fg(tokens.accents.focus).with_bg(bg).with_bold();
    let label_w = item_w.saturating_sub(6);
    let mut row = top;
    for line in items.chunks(usize::from(per_row)) {
        row = row.saturating_add(1);
        let mut x = 3u16;
        for (key, label) in line {
            grid.put_str(x, row, 2, key, key_st);
            let text = cut::fit_back(usize::from(label_w), label);
            grid.put_str(x.saturating_add(4), row, label_w, &text, base);
            x = x.saturating_add(item_w);
        }
    }
    Some(NextKeysPanel {
        top,
        stamp: (2, stamp_w),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canon::{Intent, MODE_ALL, Posture};
    use collet_term::PaletteId;

    const ENTRIES: &[BindingEntry] = &[
        BindingEntry::canon_pair(
            MODE_ALL,
            KeyPress::char('g'),
            KeyPress::char('g'),
            Intent::Top,
            "gg/G",
            "top/end",
        )
        .with_next("top"),
        BindingEntry::canon_pair(
            0b10,
            KeyPress::char('g'),
            KeyPress::char('b'),
            Intent::Local(1),
            "gb",
            "rail",
        ),
        BindingEntry::canon(MODE_ALL, KeyPress::char('q'), Intent::Quit, "q", "quit"),
    ];

    #[test]
    fn lists_only_live_followers_and_never_covers_a_short_window() {
        let map = KeyMap {
            name: "t",
            posture: Posture::Command,
            entries: ENTRIES,
        };
        let g = KeyPress::char('g');
        assert_eq!(map.next_keys(0, g), vec![("g".to_string(), "top")]);
        let both = map.next_keys(1, g);
        assert_eq!(both.last(), Some(&("b".to_string(), "rail")));
        assert!(map.next_keys(0, KeyPress::char('q')).is_empty());

        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
        let mut grid = CellGrid::new(80, 24);
        let panel = paint_next_keys(&mut grid, g, &both, &tokens).expect("panel fits");
        assert_eq!(panel.top, 21);
        assert!(paint_next_keys(&mut CellGrid::new(80, 7), g, &both, &tokens).is_none());
        assert!(paint_next_keys(&mut grid, g, &[], &tokens).is_none());
    }
}
