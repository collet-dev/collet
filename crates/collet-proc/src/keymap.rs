//! Canonical declarative [`KeyMap`] for `gauge` (RFC-0009 §4.3, Issue #41).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_tui::{
    BindingEntry, CANON_FOCUS_NEXT, CANON_FOCUS_PREV, CANON_HALF_PAGE_DOWN, CANON_HALF_PAGE_UP,
    CANON_YANK_REF, FooterHint, Intent, KeyCode, KeyMap, KeyPress, Posture, mode_bit,
};

use crate::state::GaugeTab;

/// Mode indices for `gauge`'s Command-posture surfaces.
pub const MODE_FLAT: u8 = 0;
pub const MODE_DOSSIER: u8 = 1;
pub const MODE_GROVES: u8 = 2;
pub const MODE_PORTS: u8 = 3;
pub const MODE_TREE: u8 = 4;

const M_FLAT: u8 = mode_bit(MODE_FLAT);
const M_DOSSIER: u8 = mode_bit(MODE_DOSSIER);
const M_GROVES: u8 = mode_bit(MODE_GROVES);
const M_PORTS: u8 = mode_bit(MODE_PORTS);
const M_TREE: u8 = mode_bit(MODE_TREE);
const M_ALL: u8 = M_FLAT | M_DOSSIER | M_GROVES | M_PORTS | M_TREE;
/// Modes whose rows are processes.
const M_PROCS: u8 = M_FLAT | M_TREE;

/// Tool-local action IDs (`Intent::Local(id)`).
pub const ACT_SIGNAL: u8 = 1;
pub const ACT_GROVE_FOCUS: u8 = 2;
pub const ACT_GROVE_FOLD: u8 = 3;
pub const ACT_TREE: u8 = 4;
pub const ACT_PORTS: u8 = 5;
pub const ACT_FREEZE: u8 = 6;
pub const ACT_SORT_CPU: u8 = 7;
pub const ACT_SORT_MEM: u8 = 8;
pub const ACT_SORT_IO: u8 = 9;
pub const ACT_SORT_TIME: u8 = 10;
pub const ACT_SORT_PREV: u8 = 11;
pub const ACT_SORT_NEXT: u8 = 12;
pub const ACT_SORT_REVERSE: u8 = 13;
pub const ACT_THREADS: u8 = 14;
pub const ACT_KERNEL_THREADS: u8 = 15;
pub const ACT_SOLARIS: u8 = 16;
pub const ACT_CORES: u8 = 17;
pub const ACT_FASTER: u8 = 18;
pub const ACT_SLOWER: u8 = 19;
pub const ACT_PROCS: u8 = 20;
pub const ACT_SCREEN_TOP: u8 = 39;
pub const ACT_SCREEN_MIDDLE: u8 = 40;
pub const ACT_SCREEN_BOTTOM: u8 = 41;
pub const ACT_ALIGN_CENTER: u8 = 42;
pub const ACT_ALIGN_TOP: u8 = 43;
pub const ACT_ALIGN_BOTTOM: u8 = 44;

/// Resolve the active Key Canon mode index from `(tab, dossier_open)`.
#[must_use]
pub const fn gauge_mode_for(tab: GaugeTab, dossier_open: bool) -> u8 {
    if dossier_open {
        return MODE_DOSSIER;
    }
    match tab {
        GaugeTab::Groups => MODE_GROVES,
        GaugeTab::Ports => MODE_PORTS,
        GaugeTab::Flat => MODE_FLAT,
        GaugeTab::Tree => MODE_TREE,
    }
}

/// Canon single-character list action active in every mode.
const fn act(key: char, id: u8, shown: &'static str, help: &'static str) -> BindingEntry {
    BindingEntry::canon(M_ALL, KeyPress::char(key), Intent::Local(id), shown, help)
}

/// Two-key chord active in every mode.
const fn chord(
    keys: [char; 2],
    intent: Intent,
    shown: &'static str,
    help: &'static str,
    next: &'static str,
) -> BindingEntry {
    let [first, second] = keys;
    BindingEntry::canon_pair(
        M_ALL,
        KeyPress::char(first),
        KeyPress::char(second),
        intent,
        shown,
        help,
    )
    .with_next(next)
}

/// Key that opens a view; the masthead tab shows the same key.
const fn view(key: KeyPress, id: u8, shown: &'static str, help: &'static str) -> BindingEntry {
    BindingEntry::local(M_ALL, key, Intent::Local(id), shown, help)
}

/// `Esc` with the footer label that says what it closes in `modes`.
const fn back(modes: u8, footer: FooterHint) -> BindingEntry {
    BindingEntry::canon(
        modes,
        KeyPress::plain(KeyCode::Escape),
        Intent::Back,
        "Esc",
        "back",
    )
    .with_footer(footer)
}

const fn filter(modes: u8, footer: FooterHint) -> BindingEntry {
    BindingEntry::canon(modes, KeyPress::char('/'), Intent::Search, "/", "filter")
        .with_footer(footer)
}

const fn signal(modes: u8, footer: FooterHint) -> BindingEntry {
    BindingEntry::local(
        modes,
        KeyPress::char('x'),
        Intent::Local(ACT_SIGNAL),
        "x/F9",
        "signal",
    )
    .with_footer(footer)
}

const fn confirm(modes: u8, footer: FooterHint) -> BindingEntry {
    BindingEntry::canon(
        modes,
        KeyPress::plain(KeyCode::Enter),
        Intent::Confirm,
        "↵",
        "dossier",
    )
    .with_footer(footer)
}

const fn hint(
    key: &'static str,
    label: &'static str,
    short: Option<&'static str>,
    rank: u8,
    modes: u8,
) -> FooterHint {
    FooterHint::new(key, label, short, rank, modes)
}

const SORT: &str = "s c/m/i/t";

const GAUGE_ENTRIES: &[BindingEntry] = &[
    // --- Way back, first in every footer that needs one ---
    back(M_FLAT, hint("Esc", "back", None, 3, 0)),
    back(
        M_DOSSIER,
        hint("Esc", "close dossier", Some("close"), 0, M_DOSSIER),
    ),
    back(
        M_TREE | M_GROVES | M_PORTS,
        hint(
            "Esc",
            "back to Procs",
            Some("Procs"),
            0,
            M_TREE | M_GROVES | M_PORTS,
        ),
    ),
    // --- Canon motion & navigation ---
    BindingEntry::canon(M_ALL, KeyPress::char('j'), Intent::MoveDown, "j/k", "move")
        .with_footer(FooterHint::new("j/k", "select", Some("nav"), 1, M_DOSSIER)),
    BindingEntry::canon(M_ALL, KeyPress::char('k'), Intent::MoveUp, "j/k", "move"),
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
    chord(
        ['g', 'g'],
        Intent::Top,
        "gg/G",
        "top/end",
        "top of the list",
    ),
    BindingEntry::canon(
        M_ALL,
        KeyPress::char('G'),
        Intent::Bottom,
        "gg/G",
        "top/end",
    ),
    act('H', ACT_SCREEN_TOP, "H/M/L", "screen row"),
    act('M', ACT_SCREEN_MIDDLE, "", ""),
    act('L', ACT_SCREEN_BOTTOM, "", ""),
    chord(
        ['z', 'z'],
        Intent::Local(ACT_ALIGN_CENTER),
        "zz/zt/zb",
        "align",
        "row to the middle",
    ),
    chord(
        ['z', 't'],
        Intent::Local(ACT_ALIGN_TOP),
        "",
        "",
        "row to the top",
    ),
    chord(
        ['z', 'b'],
        Intent::Local(ACT_ALIGN_BOTTOM),
        "",
        "",
        "row to the bottom",
    ),
    BindingEntry::canon(
        M_ALL,
        KeyPress::char('y'),
        Intent::Yank,
        "y/Y",
        "copy pid/cmd",
    ),
    act('Y', CANON_YANK_REF, "", ""),
    BindingEntry::canon(M_ALL, KeyPress::plain(KeyCode::Home), Intent::Top, "", ""),
    BindingEntry::canon(M_ALL, KeyPress::plain(KeyCode::End), Intent::Bottom, "", ""),
    // --- Canon Find `/` (mode-specific footer rank/label) ---
    filter(M_PROCS, hint("/", "filter", Some("find"), 0, M_PROCS)),
    filter(M_DOSSIER, hint("/", "filter", Some("find"), 2, M_DOSSIER)),
    filter(M_GROVES, hint("/", "filter", Some("find"), 1, M_GROVES)),
    filter(M_PORTS, hint("/", "filter port", Some("find"), 1, M_PORTS)),
    // --- Views: one key each, `Tab` steps through them ---
    view(KeyPress::char('p'), ACT_PROCS, "p", "procs"),
    view(KeyPress::char('t'), ACT_TREE, "t/F5", "tree"),
    view(KeyPress::plain(KeyCode::F(5)), ACT_TREE, "t/F5", "tree"),
    view(KeyPress::char('F'), ACT_GROVE_FOLD, "F", "groves"),
    view(KeyPress::char('o'), ACT_PORTS, "o/F6", "ports"),
    view(KeyPress::plain(KeyCode::F(6)), ACT_PORTS, "o/F6", "ports"),
    BindingEntry::local(
        M_FLAT | M_DOSSIER | M_GROVES,
        KeyPress::char('f'),
        Intent::Local(ACT_GROVE_FOCUS),
        "f",
        "my-grove",
    )
    .with_footer(FooterHint::new("f", "my-grove", Some("mine"), 1, M_GROVES)),
    BindingEntry::local(
        M_PORTS,
        KeyPress::char('f'),
        Intent::Local(ACT_GROVE_FOCUS),
        "f",
        "my-grove",
    )
    .with_footer(FooterHint::new("f", "my-grove", Some("mine"), 2, M_PORTS)),
    // --- Local Signal `x` / `F9` ---
    signal(
        M_PROCS | M_GROVES,
        hint("x", "signal", Some("sig"), 0, M_PROCS),
    ),
    signal(
        M_DOSSIER,
        hint("x", "pidfd signal", Some("sig"), 0, M_DOSSIER),
    ),
    signal(M_PORTS, hint("x", "signal owner", Some("sig"), 0, M_PORTS)),
    BindingEntry::local(
        M_ALL,
        KeyPress::plain(KeyCode::F(9)),
        Intent::Local(ACT_SIGNAL),
        "x/F9",
        "signal",
    ),
    // --- Canon Confirm `Enter` ---
    confirm(
        M_PROCS | M_DOSSIER,
        hint("↵", "dossier", Some("info"), 0, M_PROCS),
    ),
    confirm(
        M_GROVES,
        hint("↵", "expand/fold", Some("fold"), 0, M_GROVES),
    ),
    confirm(M_PORTS, hint("↵", "open dossier", Some("info"), 1, M_PORTS)),
    BindingEntry::canon(
        M_ALL,
        KeyPress::plain(KeyCode::Tab),
        Intent::Local(CANON_FOCUS_NEXT),
        "Tab",
        "next view",
    )
    .with_footer(hint(
        "Tab",
        "next view",
        Some("view"),
        1,
        M_ALL & !M_DOSSIER,
    )),
    BindingEntry::canon(
        M_ALL,
        KeyPress::plain(KeyCode::BackTab),
        Intent::Local(CANON_FOCUS_PREV),
        "S-Tab",
        "prev view",
    ),
    // --- Canon Mark `Space` & Local Freeze `Z` ---
    BindingEntry::canon(M_ALL, KeyPress::char(' '), Intent::Mark, "␣", "mark"),
    BindingEntry::local(
        M_ALL,
        KeyPress::char('Z'),
        Intent::Local(ACT_FREEZE),
        "Z",
        "freeze",
    ),
    // --- Local sort & display toggles ---
    chord(
        ['s', 'c'],
        Intent::Local(ACT_SORT_CPU),
        SORT,
        "sort",
        "by CPU",
    ),
    chord(['s', 'm'], Intent::Local(ACT_SORT_MEM), "", "", "by memory"),
    chord(
        ['s', 'i'],
        Intent::Local(ACT_SORT_IO),
        "",
        "",
        "by disk I/O",
    ),
    chord(
        ['s', 't'],
        Intent::Local(ACT_SORT_TIME),
        "",
        "",
        "by CPU time",
    ),
    BindingEntry::local(
        M_ALL,
        KeyPress::char('P'),
        Intent::Local(ACT_SORT_CPU),
        "",
        "",
    ),
    BindingEntry::local(
        M_ALL,
        KeyPress::char('I'),
        Intent::Local(ACT_SORT_IO),
        "",
        "",
    ),
    BindingEntry::local(
        M_ALL,
        KeyPress::char('T'),
        Intent::Local(ACT_SORT_TIME),
        "",
        "",
    ),
    chord(
        ['g', 'h'],
        Intent::Local(ACT_THREADS),
        "gh/K",
        "threads",
        "show threads",
    ),
    BindingEntry::local(
        M_ALL,
        KeyPress::char('<'),
        Intent::Local(ACT_SORT_PREV),
        "</>",
        "sort col",
    ),
    BindingEntry::local(
        M_ALL,
        KeyPress::char('>'),
        Intent::Local(ACT_SORT_NEXT),
        "</>",
        "sort col",
    ),
    BindingEntry::local(
        M_ALL,
        KeyPress::char('r'),
        Intent::Local(ACT_SORT_REVERSE),
        "r",
        "reverse",
    ),
    BindingEntry::local(
        M_ALL,
        KeyPress::char('K'),
        Intent::Local(ACT_KERNEL_THREADS),
        "gh/K",
        "threads",
    ),
    BindingEntry::local(
        M_ALL,
        KeyPress::char('S'),
        Intent::Local(ACT_SOLARIS),
        "S",
        "solaris",
    ),
    BindingEntry::local(
        M_ALL,
        KeyPress::char('C'),
        Intent::Local(ACT_CORES),
        "C",
        "cores",
    ),
    BindingEntry::local(
        M_ALL,
        KeyPress::char('+'),
        Intent::Local(ACT_FASTER),
        "+/-",
        "interval",
    ),
    BindingEntry::local(
        M_ALL,
        KeyPress::char('-'),
        Intent::Local(ACT_SLOWER),
        "+/-",
        "interval",
    ),
    // --- Canon Help / Quit + Local F10 Quit alias ---
    BindingEntry::canon(M_ALL, KeyPress::char('?'), Intent::Help, "?/F1", "help")
        .with_footer(hint("?", "all keys", Some("keys"), 0, M_ALL)),
    BindingEntry::canon(M_ALL, KeyPress::plain(KeyCode::F(1)), Intent::Help, "", ""),
    BindingEntry::canon(M_ALL, KeyPress::char('q'), Intent::Quit, "q", "quit")
        .with_footer(FooterHint::new("q", "quit", None, 0, M_ALL)),
    BindingEntry::canon(M_ALL, KeyPress::ctrl('c'), Intent::Quit, "", ""),
    BindingEntry::local(
        M_ALL,
        KeyPress::plain(KeyCode::F(10)),
        Intent::Quit,
        "F10",
        "quit",
    ),
];

/// Canonical declarative [`KeyMap`] for `gauge`.
pub const GAUGE_KEYMAP: KeyMap<'static> = KeyMap {
    name: "gauge",
    posture: Posture::Command,
    entries: GAUGE_ENTRIES,
};

#[cfg(test)]
mod tests {
    use super::*;
    use collet_tui::{Resolution, check_keymap};

    #[test]
    fn gauge_keymap_passes_canon_checker_and_footer_roundtrip() {
        assert_eq!(check_keymap(GAUGE_KEYMAP.entries), Ok(()));
        assert_eq!(GAUGE_KEYMAP.check(), Ok(()));

        for mode in [MODE_FLAT, MODE_DOSSIER, MODE_GROVES, MODE_PORTS, MODE_TREE] {
            let bit = mode_bit(mode);
            let chords = GAUGE_KEYMAP.footer_chords(mode);
            assert!(!chords.is_empty(), "mode {mode} must derive footer chords");
            for entry in GAUGE_KEYMAP.entries {
                if (entry.modes & bit) != 0
                    && entry.footer.is_some_and(|h| (h.footer_modes & bit) != 0)
                {
                    assert_eq!(
                        GAUGE_KEYMAP.resolve(mode, None, entry.chord.first),
                        Resolution::Intent(entry.intent),
                        "footer hint {:?} must resolve in mode {mode}",
                        entry.footer
                    );
                }
            }
        }
    }

    #[test]
    fn every_chord_names_itself_in_the_next_key_panel() {
        for entry in GAUGE_KEYMAP.entries {
            if entry.chord.second.is_some() {
                assert!(!entry.next_label.is_empty(), "{:?}", entry.chord);
            }
        }
    }
}
