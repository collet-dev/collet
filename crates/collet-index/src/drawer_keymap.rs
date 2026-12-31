//! Canonical declarative Query-posture [`KeyMap`] for `stride` inline drawers
//! (RFC-0009 §5, Issue #41).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_tui::{
    BindingEntry, CANON_ACTIVATE_RUN, CANON_DELETE_WORD, CANON_MARK_ALL, FooterHint, Intent,
    KeyCode, KeyMap, KeyPress, Posture, mode_bit,
};

use crate::drawer::DrawerKind;

/// Mode indices for `stride`'s Query-posture inline drawers.
pub const MODE_HISTORY: u8 = 0;
pub const MODE_JUMP: u8 = 1;
pub const MODE_PICK_MULTI: u8 = 2;
pub const MODE_PICK_SINGLE: u8 = 3;

const M_HISTORY: u8 = mode_bit(MODE_HISTORY);
const M_JUMP: u8 = mode_bit(MODE_JUMP);
const M_PICK_MULTI: u8 = mode_bit(MODE_PICK_MULTI);
const M_PICK_SINGLE: u8 = mode_bit(MODE_PICK_SINGLE);
const M_ALL: u8 = M_HISTORY | M_JUMP | M_PICK_MULTI | M_PICK_SINGLE;

/// Tool-local action IDs (`Intent::Local(id)`).
pub const ACT_CYCLE_SCOPE: u8 = 1;
pub const ACT_TOGGLE_OK_ONLY: u8 = 2;

/// Resolve the active Key Canon mode index for `kind`.
#[must_use]
pub const fn drawer_mode_for(kind: DrawerKind) -> u8 {
    match kind {
        DrawerKind::History => MODE_HISTORY,
        DrawerKind::Jump => MODE_JUMP,
        DrawerKind::Pick { multi: true } => MODE_PICK_MULTI,
        DrawerKind::Pick { multi: false } => MODE_PICK_SINGLE,
    }
}

const DRAWER_ENTRIES: &[BindingEntry] = &[
    // --- Multi-select Tab / Alt-A ---
    BindingEntry::canon(
        M_PICK_MULTI,
        KeyPress::plain(KeyCode::Tab),
        Intent::Mark,
        "Tab",
        "mark",
    )
    .with_footer(FooterHint::new("Tab", "mark", None, 0, M_PICK_MULTI)),
    BindingEntry::canon(
        M_ALL & !M_PICK_MULTI,
        KeyPress::plain(KeyCode::Tab),
        Intent::Confirm,
        "",
        "",
    ),
    BindingEntry::canon(
        M_PICK_MULTI,
        KeyPress::alt(KeyCode::Char('a')),
        Intent::Local(CANON_MARK_ALL),
        "Alt+A",
        "mark all",
    )
    .with_footer(FooterHint::new("Alt+A", "all", None, 1, M_PICK_MULTI)),
    BindingEntry::canon(
        M_PICK_MULTI,
        KeyPress::alt(KeyCode::Char('A')),
        Intent::Local(CANON_MARK_ALL),
        "",
        "",
    ),
    // --- Confirm `Enter` & `Alt-Enter` ---
    BindingEntry::canon(
        M_HISTORY,
        KeyPress::plain(KeyCode::Enter),
        Intent::Confirm,
        "↵",
        "insert",
    )
    .with_footer(FooterHint::new("↵", "insert", Some("ok"), 0, M_HISTORY)),
    BindingEntry::canon(
        M_JUMP,
        KeyPress::plain(KeyCode::Enter),
        Intent::Confirm,
        "↵",
        "cd",
    )
    .with_footer(FooterHint::new("↵", "cd", None, 0, M_JUMP)),
    BindingEntry::canon(
        M_PICK_MULTI,
        KeyPress::plain(KeyCode::Enter),
        Intent::Confirm,
        "↵",
        "confirm",
    )
    .with_footer(FooterHint::new("↵", "confirm", Some("ok"), 0, M_PICK_MULTI)),
    BindingEntry::canon(
        M_PICK_SINGLE,
        KeyPress::plain(KeyCode::Enter),
        Intent::Confirm,
        "↵",
        "select",
    )
    .with_footer(FooterHint::new("↵", "select", Some("ok"), 0, M_PICK_SINGLE)),
    BindingEntry::canon(
        M_ALL,
        KeyPress::alt(KeyCode::Enter),
        Intent::Local(CANON_ACTIVATE_RUN),
        "Alt+↵",
        "run",
    )
    .with_footer(FooterHint::new("Alt+↵", "run", None, 1, M_HISTORY)),
    // --- Local History filters (`Ctrl-S`, `Ctrl-O`) ---
    BindingEntry::local(
        M_HISTORY,
        KeyPress::ctrl('s'),
        Intent::Local(ACT_CYCLE_SCOPE),
        "^S",
        "scope",
    )
    .with_footer(FooterHint::new("^S", "scope", Some("scp"), 1, M_HISTORY)),
    BindingEntry::local(
        M_HISTORY,
        KeyPress::ctrl('o'),
        Intent::Local(ACT_TOGGLE_OK_ONLY),
        "^O",
        "ok-only",
    )
    .with_footer(FooterHint::new("^O", "ok-only", Some("ok"), 2, M_HISTORY)),
    // --- Field delete-word (`Ctrl-W`) surfaced in History footer ---
    BindingEntry::canon(
        M_ALL,
        KeyPress::ctrl('w'),
        Intent::Local(CANON_DELETE_WORD),
        "^W",
        "del word",
    )
    .with_footer(FooterHint::new("^W", "del word", Some("del"), 2, M_HISTORY)),
    // --- Canon Cancel / Quit ---
    BindingEntry::canon(
        M_ALL,
        KeyPress::plain(KeyCode::Escape),
        Intent::Back,
        "Esc",
        "cancel",
    )
    .with_footer(FooterHint::new("Esc", "cancel", Some("esc"), 0, M_ALL)),
    BindingEntry::canon(M_ALL, KeyPress::ctrl('g'), Intent::Back, "^G", "cancel"),
    BindingEntry::canon(M_ALL, KeyPress::ctrl('c'), Intent::Quit, "^C", "quit"),
    // --- Canon Query motion ---
    BindingEntry::canon(
        M_ALL,
        KeyPress::plain(KeyCode::Down),
        Intent::MoveDown,
        "↓/^N",
        "down",
    ),
    BindingEntry::canon(
        M_ALL,
        KeyPress::plain(KeyCode::Up),
        Intent::MoveUp,
        "↑/^P",
        "up",
    ),
    BindingEntry::canon(M_ALL, KeyPress::ctrl('n'), Intent::MoveDown, "", ""),
    BindingEntry::canon(M_ALL, KeyPress::ctrl('p'), Intent::MoveUp, "", ""),
    BindingEntry::canon(M_ALL, KeyPress::ctrl('j'), Intent::MoveDown, "", ""),
    BindingEntry::canon(M_ALL, KeyPress::ctrl('k'), Intent::MoveUp, "", ""),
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
];

/// Canonical declarative Query-posture [`KeyMap`] for `stride` inline drawers.
pub const STRIDE_DRAWER_KEYMAP: KeyMap<'static> = KeyMap {
    name: "stride-drawer",
    posture: Posture::Query,
    entries: DRAWER_ENTRIES,
};

#[cfg(test)]
mod tests {
    use super::*;
    use collet_tui::{Resolution, check_keymap};

    #[test]
    fn stride_drawer_keymap_passes_canon_checker_and_footer_roundtrip() {
        assert_eq!(check_keymap(STRIDE_DRAWER_KEYMAP.entries), Ok(()));
        assert_eq!(STRIDE_DRAWER_KEYMAP.check(), Ok(()));

        for mode in [MODE_HISTORY, MODE_JUMP, MODE_PICK_MULTI, MODE_PICK_SINGLE] {
            let bit = mode_bit(mode);
            let chords = STRIDE_DRAWER_KEYMAP.footer_chords(mode);
            assert!(!chords.is_empty(), "mode {mode} must derive footer chords");
            for entry in STRIDE_DRAWER_KEYMAP.entries {
                if (entry.modes & bit) != 0
                    && entry.footer.is_some_and(|h| (h.footer_modes & bit) != 0)
                {
                    assert_eq!(
                        STRIDE_DRAWER_KEYMAP.resolve(mode, None, entry.chord.first),
                        Resolution::Intent(entry.intent),
                        "footer hint {:?} must resolve in mode {mode}",
                        entry.footer
                    );
                }
            }
        }
    }
}
