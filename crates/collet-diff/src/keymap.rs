//! Canonical declarative [`KeyMap`] for `seam` (RFC-0009 §4.3, Issue #41).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_tui::{
    BindingEntry, CANON_FOCUS_NEXT, CANON_FOCUS_PREV, CANON_FOLD, CANON_HALF_PAGE_DOWN,
    CANON_HALF_PAGE_UP, CANON_NEXT_CHANGE, CANON_NEXT_FILE, CANON_PAN_LEFT, CANON_PAN_RESET,
    CANON_PAN_RIGHT, CANON_PREV_CHANGE, CANON_PREV_FILE, CANON_VISUAL_SELECT, CANON_YANK_REF,
    FooterHint, Intent, KeyCode, KeyMap, KeyPress, Posture, mode_bit,
};

use crate::reducer::SeamState;
use crate::virtual_index::{DocumentKind, ViewMode};

/// Mode indices for `seam`'s Command-posture surfaces.
pub const MODE_DIFF_SPLIT: u8 = 0;
pub const MODE_DIFF_UNIFIED: u8 = 1;
pub const MODE_PICK_HUNK: u8 = 2;
pub const MODE_HEX: u8 = 3;
pub const MODE_JSON: u8 = 4;
pub const MODE_PLAIN: u8 = 5;
pub const MODE_LOCATIONS: u8 = 6;

const M_SPLIT: u8 = mode_bit(MODE_DIFF_SPLIT);
const M_UNIFIED: u8 = mode_bit(MODE_DIFF_UNIFIED);
const M_PICK: u8 = mode_bit(MODE_PICK_HUNK);
const M_HEX: u8 = mode_bit(MODE_HEX);
const M_JSON: u8 = mode_bit(MODE_JSON);
const M_PLAIN: u8 = mode_bit(MODE_PLAIN);
const M_LOC: u8 = mode_bit(MODE_LOCATIONS);
const M_ALL: u8 = M_SPLIT | M_UNIFIED | M_PICK | M_HEX | M_JSON | M_PLAIN | M_LOC;

/// Tool-local action IDs (`Intent::Local(id)`).
pub const ACT_TOGGLE_SPLIT: u8 = 1;
pub const ACT_TOGGLE_SIDEBAR: u8 = 2;
pub const ACT_TOGGLE_WRAP: u8 = 3;
pub const ACT_TOGGLE_TABLE: u8 = 4;
pub const ACT_NEXT_FILE: u8 = 5;
pub const ACT_PREV_FILE: u8 = 6;
pub const ACT_EDIT_LOC: u8 = 7;

/// Resolve the active Key Canon mode index for `state` at viewport width `cols`.
#[must_use]
pub fn seam_mode_for(state: &SeamState, cols: u16) -> u8 {
    match &state.doc {
        DocumentKind::Diff(_) => {
            if state.ui.pick_hunk {
                MODE_PICK_HUNK
            } else if state.effective_mode_for(cols) == ViewMode::Split {
                MODE_DIFF_SPLIT
            } else {
                MODE_DIFF_UNIFIED
            }
        }
        DocumentKind::Hex(_) => MODE_HEX,
        DocumentKind::JsonStream(_) => MODE_JSON,
        DocumentKind::PlainText(_) => MODE_PLAIN,
        DocumentKind::Locations(_) => MODE_LOCATIONS,
    }
}

const SEAM_ENTRIES: &[BindingEntry] = &[
    // --- Canon motion & scrolling ---
    BindingEntry::canon(
        M_ALL,
        KeyPress::char('j'),
        Intent::MoveDown,
        "j/k",
        "scroll",
    )
    .with_footer(FooterHint::new("j/k", "scroll", None, 0, M_PLAIN | M_LOC)),
    BindingEntry::canon(M_ALL, KeyPress::char('k'), Intent::MoveUp, "j/k", "scroll"),
    BindingEntry::canon(
        M_ALL,
        KeyPress::plain(KeyCode::Down),
        Intent::MoveDown,
        "",
        "",
    ),
    BindingEntry::canon(M_ALL, KeyPress::plain(KeyCode::Up), Intent::MoveUp, "", ""),
    BindingEntry::canon(M_ALL, KeyPress::ctrl('n'), Intent::MoveDown, "", ""),
    BindingEntry::canon(M_ALL, KeyPress::ctrl('p'), Intent::MoveUp, "", ""),
    BindingEntry::canon(
        M_ALL,
        KeyPress::ctrl('d'),
        Intent::Local(CANON_HALF_PAGE_DOWN),
        "^D/^U",
        "half-page",
    ),
    BindingEntry::canon(
        M_ALL,
        KeyPress::ctrl('u'),
        Intent::Local(CANON_HALF_PAGE_UP),
        "",
        "",
    ),
    BindingEntry::canon(
        M_ALL,
        KeyPress::plain(KeyCode::PageDown),
        Intent::PageDown,
        "PgDn/Up",
        "page",
    ),
    BindingEntry::canon(
        M_ALL,
        KeyPress::plain(KeyCode::PageUp),
        Intent::PageUp,
        "",
        "",
    ),
    BindingEntry::canon(M_ALL, KeyPress::ctrl('f'), Intent::PageDown, "", ""),
    BindingEntry::canon(M_ALL, KeyPress::ctrl('b'), Intent::PageUp, "", ""),
    // Space: Mark in pick-hunk, PageDown otherwise (RFC-0009 §4.2)
    BindingEntry::canon(
        M_PICK,
        KeyPress::char(' '),
        Intent::Mark,
        "Space",
        "mark hunk",
    )
    .with_footer(FooterHint::new(
        "Space",
        "mark hunk",
        Some("mark"),
        0,
        M_PICK,
    )),
    BindingEntry::canon(
        M_ALL & !M_PICK,
        KeyPress::char(' '),
        Intent::PageDown,
        "",
        "",
    ),
    // --- Canon stops `n`/`N` ---
    BindingEntry::canon(
        M_SPLIT | M_UNIFIED | M_HEX | M_JSON | M_PLAIN | M_LOC,
        KeyPress::char('n'),
        Intent::NextMatch,
        "n/N",
        "hunk / hit",
    )
    .with_footer(FooterHint::new("n/N", "hunk", None, 0, M_SPLIT | M_UNIFIED)),
    BindingEntry::canon(
        M_PICK,
        KeyPress::char('n'),
        Intent::NextMatch,
        "n/N",
        "hunk / hit",
    )
    .with_footer(FooterHint::new("n/N", "next/prev", Some("hunk"), 0, M_PICK)),
    BindingEntry::canon(
        M_ALL,
        KeyPress::char('N'),
        Intent::PrevMatch,
        "n/N",
        "hunk / hit",
    ),
    // --- Canon 2-key landmark / file / change chords ---
    BindingEntry::canon_pair(
        M_ALL,
        KeyPress::char(']'),
        KeyPress::char('c'),
        Intent::Local(CANON_NEXT_CHANGE),
        "]c/[c",
        "hunk",
    ),
    BindingEntry::canon_pair(
        M_ALL,
        KeyPress::char('['),
        KeyPress::char('c'),
        Intent::Local(CANON_PREV_CHANGE),
        "]c/[c",
        "hunk",
    ),
    BindingEntry::canon_pair(
        M_ALL,
        KeyPress::char(']'),
        KeyPress::char('f'),
        Intent::Local(CANON_NEXT_FILE),
        "]f/[f",
        "file",
    ),
    BindingEntry::canon_pair(
        M_ALL,
        KeyPress::char('['),
        KeyPress::char('f'),
        Intent::Local(CANON_PREV_FILE),
        "]f/[f",
        "file",
    ),
    BindingEntry::canon_pair(
        M_ALL,
        KeyPress::char(']'),
        KeyPress::char(']'),
        Intent::Local(CANON_NEXT_CHANGE),
        "]]/[[",
        "landmark",
    ),
    BindingEntry::canon_pair(
        M_ALL,
        KeyPress::char('['),
        KeyPress::char('['),
        Intent::Local(CANON_PREV_CHANGE),
        "]]/[[",
        "landmark",
    ),
    // --- Canon fold `z` & local split/sidebar/table ---
    BindingEntry::canon(
        M_SPLIT | M_UNIFIED | M_PICK | M_PLAIN | M_LOC,
        KeyPress::char('z'),
        Intent::Local(CANON_FOLD),
        "z",
        "fold / gap",
    )
    .with_footer(FooterHint::new(
        "z",
        "expand gap",
        Some("gap"),
        2,
        M_UNIFIED | M_PICK,
    )),
    BindingEntry::canon(
        M_HEX,
        KeyPress::char('z'),
        Intent::Local(CANON_FOLD),
        "z",
        "fold / gap",
    )
    .with_footer(FooterHint::new(
        "z",
        "fold zero-runs",
        Some("fold"),
        0,
        M_HEX,
    )),
    BindingEntry::canon(
        M_JSON,
        KeyPress::char('z'),
        Intent::Local(CANON_FOLD),
        "z",
        "fold / gap",
    )
    .with_footer(FooterHint::new(
        "z/↵",
        "fold/unfold",
        Some("fold"),
        0,
        M_JSON,
    )),
    BindingEntry::local(
        M_SPLIT,
        KeyPress::char('s'),
        Intent::Local(ACT_TOGGLE_SPLIT),
        "s",
        "split / uni",
    )
    .with_footer(FooterHint::new("s", "unified", Some("uni"), 0, M_SPLIT)),
    BindingEntry::local(
        M_UNIFIED | M_HEX | M_JSON | M_PLAIN | M_LOC,
        KeyPress::char('s'),
        Intent::Local(ACT_TOGGLE_SPLIT),
        "s",
        "split / uni",
    )
    .with_footer(FooterHint::new("s", "split", None, 0, M_UNIFIED)),
    BindingEntry::local(
        M_PICK,
        KeyPress::char('s'),
        Intent::Local(ACT_TOGGLE_SPLIT),
        "s",
        "split / uni",
    )
    .with_footer(FooterHint::new("s", "split", None, 2, M_PICK)),
    BindingEntry::local(
        M_ALL,
        KeyPress::char('b'),
        Intent::Local(ACT_TOGGLE_SIDEBAR),
        "b",
        "file rail",
    )
    .with_footer(FooterHint::new("b", "files", None, 1, M_SPLIT | M_UNIFIED)),
    BindingEntry::local(
        M_ALL,
        KeyPress::char('t'),
        Intent::Local(ACT_TOGGLE_TABLE),
        "t",
        "json table",
    )
    .with_footer(FooterHint::new("t", "auto-table", Some("tbl"), 0, M_JSON)),
    BindingEntry::local(
        M_ALL,
        KeyPress::char('w'),
        Intent::Local(ACT_TOGGLE_WRAP),
        "w",
        "wrap",
    ),
    BindingEntry::local(
        M_ALL,
        KeyPress::char('J'),
        Intent::Local(ACT_NEXT_FILE),
        "J/K",
        "next/prev file",
    ),
    BindingEntry::local(
        M_ALL,
        KeyPress::char('K'),
        Intent::Local(ACT_PREV_FILE),
        "J/K",
        "next/prev file",
    ),
    BindingEntry::local(
        M_SPLIT | M_UNIFIED | M_LOC,
        KeyPress::char('e'),
        Intent::Local(ACT_EDIT_LOC),
        "e",
        "edit / loc",
    )
    .with_footer(FooterHint::new("e/↵", "edit", None, 0, M_LOC)),
    BindingEntry::canon(
        M_ALL,
        KeyPress::char('v'),
        Intent::Local(CANON_VISUAL_SELECT),
        "v/V",
        "visual select",
    ),
    BindingEntry::canon(
        M_ALL,
        KeyPress::char('V'),
        Intent::Local(CANON_VISUAL_SELECT),
        "v/V",
        "visual select",
    ),
    // --- Canon Focus / Pan / Top-Bottom ---
    BindingEntry::canon(
        M_ALL,
        KeyPress::plain(KeyCode::Tab),
        Intent::Local(CANON_FOCUS_NEXT),
        "Tab",
        "focus rail",
    )
    .with_footer(FooterHint::new(
        "Tab",
        "focus rail",
        Some("rail"),
        2,
        M_SPLIT,
    )),
    BindingEntry::canon(
        M_ALL,
        KeyPress::plain(KeyCode::BackTab),
        Intent::Local(CANON_FOCUS_PREV),
        "",
        "",
    ),
    BindingEntry::canon(
        M_ALL,
        KeyPress::char('h'),
        Intent::Local(CANON_PAN_LEFT),
        "h/l 0",
        "pan",
    ),
    BindingEntry::canon(
        M_ALL,
        KeyPress::char('l'),
        Intent::Local(CANON_PAN_RIGHT),
        "h/l 0",
        "pan",
    ),
    BindingEntry::canon(
        M_ALL,
        KeyPress::plain(KeyCode::Left),
        Intent::Local(CANON_PAN_LEFT),
        "",
        "",
    ),
    BindingEntry::canon(
        M_ALL,
        KeyPress::plain(KeyCode::Right),
        Intent::Local(CANON_PAN_RIGHT),
        "",
        "",
    ),
    BindingEntry::canon(
        M_ALL,
        KeyPress::char('0'),
        Intent::Local(CANON_PAN_RESET),
        "h/l 0",
        "pan",
    ),
    BindingEntry::canon(M_ALL, KeyPress::char('g'), Intent::Top, "g/G", "top/end")
        .with_footer(FooterHint::new("g", "top", None, 2, M_HEX)),
    BindingEntry::canon(M_ALL, KeyPress::char('G'), Intent::Bottom, "g/G", "top/end"),
    BindingEntry::canon(M_ALL, KeyPress::plain(KeyCode::Home), Intent::Top, "", ""),
    BindingEntry::canon(M_ALL, KeyPress::plain(KeyCode::End), Intent::Bottom, "", ""),
    // --- Canon Search `/` ---
    BindingEntry::canon(
        M_SPLIT | M_UNIFIED,
        KeyPress::char('/'),
        Intent::Search,
        "/",
        "search",
    )
    .with_footer(FooterHint::new("/", "find", None, 1, M_SPLIT | M_UNIFIED)),
    BindingEntry::canon(M_PICK, KeyPress::char('/'), Intent::Search, "/", "search")
        .with_footer(FooterHint::new("/", "search", Some("find"), 1, M_PICK)),
    BindingEntry::canon(M_HEX, KeyPress::char('/'), Intent::Search, "/", "search").with_footer(
        FooterHint::new("/", "hex / ascii find", Some("find"), 0, M_HEX),
    ),
    BindingEntry::canon(M_JSON, KeyPress::char('/'), Intent::Search, "/", "search")
        .with_footer(FooterHint::new("/", "filter key", Some("find"), 1, M_JSON)),
    BindingEntry::canon(
        M_PLAIN | M_LOC,
        KeyPress::char('/'),
        Intent::Search,
        "/",
        "search",
    )
    .with_footer(FooterHint::new(
        "/",
        "search",
        Some("find"),
        0,
        M_PLAIN | M_LOC,
    )),
    // --- Canon Confirm `Enter` & Yank `y` / `Y` ---
    BindingEntry::canon(
        M_ALL,
        KeyPress::plain(KeyCode::Enter),
        Intent::Confirm,
        "Enter",
        "emit / fold",
    )
    .with_footer(FooterHint::new(
        "Enter",
        "emit patch",
        Some("emit"),
        0,
        M_PICK,
    )),
    BindingEntry::canon(
        M_SPLIT | M_UNIFIED | M_PICK,
        KeyPress::char('y'),
        Intent::Yank,
        "y",
        "yank obj",
    )
    .with_footer(FooterHint::new("y", "yank", None, 2, M_SPLIT | M_UNIFIED)),
    BindingEntry::canon(M_HEX, KeyPress::char('y'), Intent::Yank, "y", "yank obj")
        .with_footer(FooterHint::new("y", "yank row", Some("yank"), 1, M_HEX)),
    BindingEntry::canon(M_JSON, KeyPress::char('y'), Intent::Yank, "y", "yank obj")
        .with_footer(FooterHint::new("y", "yank path", Some("yank"), 2, M_JSON)),
    BindingEntry::canon(
        M_PLAIN | M_LOC,
        KeyPress::char('y'),
        Intent::Yank,
        "y",
        "yank obj",
    )
    .with_footer(FooterHint::new("y", "yank", None, 1, M_PLAIN | M_LOC)),
    BindingEntry::canon(
        M_ALL,
        KeyPress::char('Y'),
        Intent::Local(CANON_YANK_REF),
        "Y",
        "yank ref",
    ),
    // --- Canon Back / Help / Quit ---
    BindingEntry::canon(
        M_ALL,
        KeyPress::plain(KeyCode::Escape),
        Intent::Back,
        "Esc",
        "back",
    ),
    BindingEntry::canon(M_ALL, KeyPress::char('?'), Intent::Help, "?/F1", "help"),
    BindingEntry::canon(M_ALL, KeyPress::plain(KeyCode::F(1)), Intent::Help, "", ""),
    BindingEntry::canon(
        M_ALL & !M_PICK,
        KeyPress::char('q'),
        Intent::Quit,
        "q",
        "quit",
    )
    .with_footer(FooterHint::new("q", "quit", None, 0, M_ALL & !M_PICK)),
    BindingEntry::canon(M_PICK, KeyPress::char('q'), Intent::Quit, "q", "quit")
        .with_footer(FooterHint::new("q", "cancel", Some("quit"), 0, M_PICK)),
    BindingEntry::canon(M_ALL, KeyPress::ctrl('c'), Intent::Quit, "", ""),
];

/// Canonical declarative [`KeyMap`] for `seam`.
pub const SEAM_KEYMAP: KeyMap<'static> = KeyMap {
    name: "seam",
    posture: Posture::Command,
    entries: SEAM_ENTRIES,
};

#[cfg(test)]
mod tests {
    use super::*;
    use collet_tui::{Resolution, check_keymap};

    #[test]
    fn seam_keymap_passes_canon_checker_and_footer_roundtrip() {
        assert_eq!(check_keymap(SEAM_KEYMAP.entries), Ok(()));
        assert_eq!(SEAM_KEYMAP.check(), Ok(()));

        for mode in [
            MODE_DIFF_SPLIT,
            MODE_DIFF_UNIFIED,
            MODE_PICK_HUNK,
            MODE_HEX,
            MODE_JSON,
            MODE_PLAIN,
            MODE_LOCATIONS,
        ] {
            let bit = mode_bit(mode);
            let chords = SEAM_KEYMAP.footer_chords(mode);
            assert!(!chords.is_empty(), "mode {mode} must derive footer chords");
            for entry in SEAM_KEYMAP.entries {
                if (entry.modes & bit) != 0
                    && entry.footer.is_some_and(|h| (h.footer_modes & bit) != 0)
                {
                    assert_eq!(
                        SEAM_KEYMAP.resolve(mode, None, entry.chord.first),
                        Resolution::Intent(entry.intent),
                        "footer hint {:?} must resolve in mode {mode}",
                        entry.footer
                    );
                }
            }
        }
    }
}
