//! Canonical declarative [`KeyMap`] for `seam` (RFC-0009 §4.3, RFC-0014 §3, ADR-0003).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_tui::{
    BindingEntry, CANON_FOCUS_NEXT, CANON_FOCUS_PREV, CANON_FOLD, CANON_HALF_PAGE_DOWN,
    CANON_HALF_PAGE_UP, CANON_NEXT_CHANGE, CANON_NEXT_FILE, CANON_PREV_CHANGE, CANON_PREV_FILE,
    CANON_VISUAL_SELECT, CANON_YANK_REF, FooterHint, Intent, KeyCode, KeyMap, KeyPress, Posture,
    mode_bit,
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
/// Location lists and every `--locate` session: `e` / `Enter` hand off to the editor.
pub const MODE_LOCATIONS: u8 = 6;

const M_SPLIT: u8 = mode_bit(MODE_DIFF_SPLIT);
const M_UNIFIED: u8 = mode_bit(MODE_DIFF_UNIFIED);
const M_PICK: u8 = mode_bit(MODE_PICK_HUNK);
const M_HEX: u8 = mode_bit(MODE_HEX);
const M_JSON: u8 = mode_bit(MODE_JSON);
const M_PLAIN: u8 = mode_bit(MODE_PLAIN);
const M_LOC: u8 = mode_bit(MODE_LOCATIONS);
const M_REVIEW: u8 = M_SPLIT | M_UNIFIED;
const M_ALL: u8 = M_REVIEW | M_PICK | M_HEX | M_JSON | M_PLAIN | M_LOC;

/// Tool-local action IDs (`Intent::Local(id)`).
pub const ACT_TOGGLE_SPLIT: u8 = 1;
pub const ACT_TOGGLE_SIDEBAR: u8 = 2;
pub const ACT_TOGGLE_TABLE: u8 = 4;
pub const ACT_NEXT_FILE: u8 = 5;
pub const ACT_PREV_FILE: u8 = 6;
pub const ACT_EDIT_LOC: u8 = 7;
// Motions.
pub const ACT_LEFT: u8 = 20;
pub const ACT_RIGHT: u8 = 21;
pub const ACT_LINE_START: u8 = 22;
pub const ACT_FIRST_NONBLANK: u8 = 23;
pub const ACT_LINE_END: u8 = 24;
pub const ACT_WORD_NEXT: u8 = 25;
pub const ACT_WORD_NEXT_BIG: u8 = 26;
pub const ACT_WORD_PREV: u8 = 27;
pub const ACT_WORD_PREV_BIG: u8 = 28;
pub const ACT_WORD_END: u8 = 29;
pub const ACT_WORD_END_BIG: u8 = 30;
pub const ACT_WORD_BACK_END: u8 = 31;
pub const ACT_WORD_BACK_END_BIG: u8 = 32;
/// `f` / `F` / `t` / `T`: the next key is the character to find.
pub const ACT_CHAR_FIND: u8 = 33;
pub const ACT_FIND_NEXT: u8 = 34;
pub const ACT_FIND_PREV: u8 = 35;
pub const ACT_MATCH_BRACKET: u8 = 36;
pub const ACT_PARA_NEXT: u8 = 37;
pub const ACT_PARA_PREV: u8 = 38;
pub const ACT_SCREEN_TOP: u8 = 39;
pub const ACT_SCREEN_MIDDLE: u8 = 40;
pub const ACT_SCREEN_BOTTOM: u8 = 41;
// Viewport, search, and panes.
pub const ACT_ALIGN_CENTER: u8 = 42;
pub const ACT_ALIGN_TOP: u8 = 43;
pub const ACT_ALIGN_BOTTOM: u8 = 44;
pub const ACT_WORD_SEARCH: u8 = 45;
pub const ACT_WORD_SEARCH_BACK: u8 = 46;
pub const ACT_PANE_LEFT: u8 = 47;
pub const ACT_PANE_RIGHT: u8 = 48;
pub const ACT_PANE_OTHER: u8 = 49;
// Selection and yank.
pub const ACT_YANK_LINE: u8 = 50;
pub const ACT_YANK_OBJECT: u8 = 51;
pub const ACT_VISUAL_LINE: u8 = 52;
pub const ACT_VISUAL_SWAP: u8 = 53;
/// `i` / `a`: the next key names a text object (visual mode or after `y`).
pub const ACT_TEXT_OBJECT: u8 = 54;

/// Resolve the active Key Canon mode index for `state` at viewport width `cols`.
#[must_use]
pub fn seam_mode_for(state: &SeamState, cols: u16) -> u8 {
    if state.ui.locate.is_some() {
        return MODE_LOCATIONS;
    }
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

type Text = &'static str;

/// Canon binding active in every mode.
const fn all(key: KeyPress, intent: Intent, shown: Text, help: Text) -> BindingEntry {
    BindingEntry::canon(M_ALL, key, intent, shown, help)
}

/// Undocumented alias of another binding.
const fn alias(key: KeyPress, intent: Intent) -> BindingEntry {
    BindingEntry::canon(M_ALL, key, intent, "", "")
}

/// Canon single-character action active in every mode.
const fn act(key: char, id: u8, shown: Text, help: Text) -> BindingEntry {
    all(KeyPress::char(key), Intent::Local(id), shown, help)
}

const fn pair(modes: u8, keys: [char; 2], intent: Intent, shown: Text, help: Text) -> BindingEntry {
    let [first, second] = keys;
    BindingEntry::canon_pair(
        modes,
        KeyPress::char(first),
        KeyPress::char(second),
        intent,
        shown,
        help,
    )
}

/// Two-key chord running a local action in every mode.
const fn chord(keys: [char; 2], id: u8, shown: Text, help: Text) -> BindingEntry {
    pair(M_ALL, keys, Intent::Local(id), shown, help)
}

const fn window(second: char, id: u8) -> BindingEntry {
    BindingEntry::canon_pair(
        M_ALL,
        KeyPress::ctrl('w'),
        KeyPress::char(second),
        Intent::Local(id),
        "^W h/l/w",
        "pane",
    )
}

const fn hint(key: Text, label: Text, short: Option<Text>, rank: u8, modes: u8) -> FooterHint {
    FooterHint::new(key, label, short, rank, modes)
}

const fn search(modes: u8, footer: FooterHint) -> BindingEntry {
    BindingEntry::canon(modes, KeyPress::char('/'), Intent::Search, "/", "search")
        .with_footer(footer)
}

const fn fold(modes: u8, footer: FooterHint) -> BindingEntry {
    pair(modes, ['z', 'a'], FOLD, "za", "fold / gap")
        .with_next("fold / unfold")
        .with_footer(footer)
}

const fn split(modes: u8, footer: FooterHint) -> BindingEntry {
    BindingEntry::local(
        modes,
        KeyPress::char('s'),
        Intent::Local(ACT_TOGGLE_SPLIT),
        "s",
        "split / uni",
    )
    .with_footer(footer)
}

const fn yank_object(modes: u8, footer: FooterHint) -> BindingEntry {
    pair(modes, ['y', 'h'], YANK_OBJECT, "yh", "yank hunk").with_footer(footer)
}

const FOLD: Intent = Intent::Local(CANON_FOLD);
const YANK_OBJECT: Intent = Intent::Local(ACT_YANK_OBJECT);
const EDIT: Intent = Intent::Local(ACT_EDIT_LOC);

const SEAM_ENTRIES: &[BindingEntry] =
    &[
        // --- 2D motions (every one takes a count and may follow `y`) ---
        all(KeyPress::char('j'), Intent::MoveDown, "h j k l", "move").with_footer(hint(
            "j/k",
            "move",
            None,
            0,
            M_PLAIN | M_LOC,
        )),
        alias(KeyPress::char('k'), Intent::MoveUp),
        alias(KeyPress::char('h'), Intent::Local(ACT_LEFT)),
        alias(KeyPress::char('l'), Intent::Local(ACT_RIGHT)),
        alias(KeyPress::plain(KeyCode::Down), Intent::MoveDown),
        alias(KeyPress::plain(KeyCode::Up), Intent::MoveUp),
        alias(KeyPress::plain(KeyCode::Left), Intent::Local(ACT_LEFT)),
        alias(KeyPress::plain(KeyCode::Right), Intent::Local(ACT_RIGHT)),
        alias(KeyPress::ctrl('n'), Intent::MoveDown),
        alias(KeyPress::ctrl('p'), Intent::MoveUp),
        act('0', ACT_LINE_START, "0 ^ $", "line ends"),
        act('^', ACT_FIRST_NONBLANK, "", ""),
        act('$', ACT_LINE_END, "", ""),
        act('w', ACT_WORD_NEXT, "w b W B", "words"),
        act('W', ACT_WORD_NEXT_BIG, "", ""),
        act('b', ACT_WORD_PREV, "", ""),
        act('B', ACT_WORD_PREV_BIG, "", ""),
        BindingEntry::canon(
            M_ALL & !M_LOC,
            KeyPress::char('e'),
            Intent::Local(ACT_WORD_END),
            "e ge E gE",
            "word end",
        ),
        act('E', ACT_WORD_END_BIG, "", ""),
        chord(['g', 'e'], ACT_WORD_BACK_END, "", "").with_next("back to a word end"),
        chord(['g', 'E'], ACT_WORD_BACK_END_BIG, "", "").with_next("back to a WORD end"),
        act('f', ACT_CHAR_FIND, "f F t T", "find char"),
        act('F', ACT_CHAR_FIND, "", ""),
        act('t', ACT_CHAR_FIND, "", ""),
        act('T', ACT_CHAR_FIND, "", ""),
        act(';', ACT_FIND_NEXT, "; ,", "repeat find"),
        act(',', ACT_FIND_PREV, "", ""),
        act('%', ACT_MATCH_BRACKET, "%", "bracket"),
        act('}', ACT_PARA_NEXT, "{ }", "paragraph"),
        act('{', ACT_PARA_PREV, "", ""),
        // --- Screen & document ---
        act('H', ACT_SCREEN_TOP, "H M L", "screen row"),
        act('M', ACT_SCREEN_MIDDLE, "", ""),
        act('L', ACT_SCREEN_BOTTOM, "", ""),
        pair(M_ALL, ['g', 'g'], Intent::Top, "gg G 9G", "top/end/line")
            .with_next("top")
            .with_footer(hint("gg", "top", None, 2, M_HEX)),
        alias(KeyPress::char('G'), Intent::Bottom),
        alias(KeyPress::plain(KeyCode::Home), Intent::Top),
        alias(KeyPress::plain(KeyCode::End), Intent::Bottom),
        chord(['z', 'z'], ACT_ALIGN_CENTER, "zz zt zb", "align view")
            .with_next("line to the middle"),
        chord(['z', 't'], ACT_ALIGN_TOP, "", "").with_next("line to the top"),
        chord(['z', 'b'], ACT_ALIGN_BOTTOM, "", "").with_next("line to the bottom"),
        all(
            KeyPress::ctrl('d'),
            Intent::Local(CANON_HALF_PAGE_DOWN),
            "^D ^U",
            "half page",
        ),
        alias(KeyPress::ctrl('u'), Intent::Local(CANON_HALF_PAGE_UP)),
        all(KeyPress::ctrl('f'), Intent::PageDown, "^F ^B", "page"),
        alias(KeyPress::ctrl('b'), Intent::PageUp),
        alias(KeyPress::plain(KeyCode::PageDown), Intent::PageDown),
        alias(KeyPress::plain(KeyCode::PageUp), Intent::PageUp),
        // Space: Mark in pick-hunk, PageDown otherwise (RFC-0009 §4.2)
        BindingEntry::canon(
            M_PICK,
            KeyPress::char(' '),
            Intent::Mark,
            "Space",
            "mark hunk",
        )
        .with_footer(hint("Space", "mark hunk", Some("mark"), 0, M_PICK)),
        BindingEntry::canon(
            M_ALL & !M_PICK,
            KeyPress::char(' '),
            Intent::PageDown,
            "",
            "",
        ),
        // --- Stops, landmarks, search ---
        BindingEntry::canon(
            M_ALL & !M_PICK,
            KeyPress::char('n'),
            Intent::NextMatch,
            "n N",
            "hunk / hit",
        )
        .with_footer(hint("n/N", "hunk", None, 0, M_REVIEW)),
        BindingEntry::canon(
            M_PICK,
            KeyPress::char('n'),
            Intent::NextMatch,
            "n N",
            "hunk / hit",
        )
        .with_footer(hint("n/N", "next/prev", Some("hunk"), 0, M_PICK)),
        alias(KeyPress::char('N'), Intent::PrevMatch),
        chord([']', 'c'], CANON_NEXT_CHANGE, "]c [c", "hunk").with_next("next hunk"),
        chord(['[', 'c'], CANON_PREV_CHANGE, "", "").with_next("previous hunk"),
        chord([']', 'f'], CANON_NEXT_FILE, "]f [f", "file").with_next("next file"),
        chord(['[', 'f'], CANON_PREV_FILE, "", "").with_next("previous file"),
        chord([']', ']'], CANON_NEXT_CHANGE, "]] [[", "landmark").with_next("next landmark"),
        chord(['[', '['], CANON_PREV_CHANGE, "", "").with_next("previous landmark"),
        search(M_REVIEW, hint("/", "find", None, 1, M_REVIEW)),
        search(M_PICK, hint("/", "search", Some("find"), 1, M_PICK)),
        search(M_HEX, hint("/", "hex / ascii find", Some("find"), 0, M_HEX)),
        search(M_JSON, hint("/", "filter key", Some("find"), 1, M_JSON)),
        search(
            M_PLAIN | M_LOC,
            hint("/", "search", Some("find"), 0, M_PLAIN | M_LOC),
        ),
        act('*', ACT_WORD_SEARCH, "* #", "word search"),
        act('#', ACT_WORD_SEARCH_BACK, "", ""),
        // --- Folds & panes ---
        fold(
            M_REVIEW | M_PICK | M_PLAIN | M_LOC,
            hint("za", "expand gap", Some("gap"), 2, M_UNIFIED | M_PICK),
        ),
        fold(M_HEX, hint("za", "fold zero-runs", Some("fold"), 0, M_HEX)),
        fold(M_JSON, hint("za/↵", "fold/unfold", Some("fold"), 0, M_JSON)),
        window('h', ACT_PANE_LEFT).with_next("files"),
        window('l', ACT_PANE_RIGHT).with_next("diff"),
        window('w', ACT_PANE_OTHER).with_next("other pane"),
        all(
            KeyPress::plain(KeyCode::Tab),
            Intent::Local(CANON_FOCUS_NEXT),
            "Tab",
            "focus rail",
        )
        .with_footer(hint("Tab", "focus rail", Some("rail"), 2, M_SPLIT)),
        alias(
            KeyPress::plain(KeyCode::BackTab),
            Intent::Local(CANON_FOCUS_PREV),
        ),
        // --- Selection & yank ---
        act('v', CANON_VISUAL_SELECT, "v V", "select"),
        act('V', ACT_VISUAL_LINE, "", ""),
        act('o', ACT_VISUAL_SWAP, "o", "swap ends"),
        act('i', ACT_TEXT_OBJECT, "iw a\" i{", "text object"),
        act('a', ACT_TEXT_OBJECT, "", ""),
        pair(
            M_REVIEW | M_PICK | M_JSON,
            ['y', 'y'],
            YANK_LINE,
            "yy y…",
            "yank",
        ),
        pair(M_HEX, ['y', 'y'], YANK_LINE, "yy y…", "yank").with_footer(hint(
            "yy",
            "yank row",
            Some("yank"),
            1,
            M_HEX,
        )),
        pair(M_PLAIN | M_LOC, ['y', 'y'], YANK_LINE, "yy y…", "yank").with_footer(hint(
            "yy",
            "yank",
            None,
            1,
            M_PLAIN | M_LOC,
        )),
        yank_object(
            M_REVIEW | M_PICK | M_HEX | M_PLAIN | M_LOC,
            hint("yh", "yank hunk", Some("yank"), 2, M_REVIEW),
        ),
        yank_object(M_JSON, hint("yh", "yank path", Some("yank"), 2, M_JSON)),
        act('Y', CANON_YANK_REF, "Y", "yank ref"),
        // --- Confirm / Back / Help / Quit ---
        all(
            KeyPress::plain(KeyCode::Enter),
            Intent::Confirm,
            "Enter",
            "emit / fold",
        )
        .with_footer(hint("Enter", "emit patch", Some("emit"), 0, M_PICK)),
        all(
            KeyPress::plain(KeyCode::Escape),
            Intent::Back,
            "Esc",
            "back",
        ),
        all(KeyPress::char('?'), Intent::Help, "? F1", "help").with_footer(hint(
            "?",
            "all keys",
            Some("keys"),
            1,
            M_ALL,
        )),
        alias(KeyPress::plain(KeyCode::F(1)), Intent::Help),
        BindingEntry::canon(
            M_ALL & !M_PICK,
            KeyPress::char('q'),
            Intent::Quit,
            "q",
            "quit",
        )
        .with_footer(hint("q", "quit", None, 0, M_ALL & !M_PICK)),
        BindingEntry::canon(M_PICK, KeyPress::char('q'), Intent::Quit, "q", "quit")
            .with_footer(hint("q", "cancel", Some("quit"), 0, M_PICK)),
        alias(KeyPress::ctrl('c'), Intent::Quit),
        // --- Seam-local actions ---
        split(M_SPLIT, hint("s", "unified", Some("uni"), 0, M_SPLIT)),
        split(
            M_UNIFIED | M_HEX | M_JSON | M_PLAIN | M_LOC,
            hint("s", "split", None, 0, M_UNIFIED),
        ),
        split(M_PICK, hint("s", "split", None, 2, M_PICK)),
        chord(['g', 'b'], ACT_TOGGLE_SIDEBAR, "gb", "file rail").with_next("show / hide files"),
        pair(
            M_JSON,
            ['g', 't'],
            Intent::Local(ACT_TOGGLE_TABLE),
            "gt",
            "json table",
        )
        .with_next("JSON table")
        .with_footer(hint("gt", "auto-table", Some("tbl"), 0, M_JSON)),
        chord(['g', 'f'], ACT_EDIT_LOC, "gf", "edit / loc").with_next("open in $EDITOR"),
        BindingEntry::local(M_LOC, KeyPress::char('e'), EDIT, "", "")
            .with_footer(hint("e/↵", "edit", None, 0, M_LOC)),
        BindingEntry::local(
            M_ALL,
            KeyPress::char('J'),
            Intent::Local(ACT_NEXT_FILE),
            "J K",
            "next file",
        ),
        BindingEntry::local(
            M_ALL,
            KeyPress::char('K'),
            Intent::Local(ACT_PREV_FILE),
            "",
            "",
        ),
    ];

const YANK_LINE: Intent = Intent::Local(ACT_YANK_LINE);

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

        for mode in 0..=MODE_LOCATIONS {
            let bit = mode_bit(mode);
            assert!(
                !SEAM_KEYMAP.footer_chords(mode).is_empty(),
                "mode {mode} must derive footer chords"
            );
            for entry in SEAM_KEYMAP.entries {
                let Some(footer) = entry.footer else {
                    continue;
                };
                if (entry.modes & footer.footer_modes & bit) == 0 {
                    continue;
                }
                // Type the hint exactly as advertised: one key, or a two-key chord.
                let resolved = match entry.chord.second {
                    None => SEAM_KEYMAP.resolve(mode, None, entry.chord.first),
                    Some(second) => {
                        assert_eq!(
                            SEAM_KEYMAP.resolve(mode, None, entry.chord.first),
                            Resolution::Pending
                        );
                        SEAM_KEYMAP.resolve(mode, Some(entry.chord.first), second)
                    }
                };
                assert_eq!(resolved, Resolution::Intent(entry.intent), "{footer:?}");
            }
        }
    }

    #[test]
    fn every_chord_names_itself_in_the_next_key_panel() {
        for entry in SEAM_KEYMAP.entries {
            if entry.chord.second.is_some() {
                let label = [entry.next_label, entry.help_label].concat();
                assert!(!label.is_empty(), "{:?}", entry.chord);
            }
        }
    }
}
