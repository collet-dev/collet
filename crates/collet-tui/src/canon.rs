//! Pure Key Canon interaction grammar, collision checker, modal dispatcher,
//! and derived chrome generators mirroring `Collet.Canon` Laws C-I..C-V
//! (RFC-0009, Issue #41).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use crate::chrome::KeyChord as ChromeKeyChord;
use crate::keys::{KeyCode, Modifiers};

/// Footer keycap chord emitted by [`derive_footer_chords`].
pub type KeycapChord = ChromeKeyChord<'static>;

/// Bitmask matching all 8 modes (`0..=7`).
pub const MODE_ALL: u8 = 0xFF;

/// Convert a 0-based mode index (`0..=7`) into its single-bit mode mask.
#[must_use]
pub const fn mode_bit(mode: u8) -> u8 {
    if mode < 8 { 1u8 << mode } else { 0 }
}

/// Canonical extended `Intent::Local` IDs (`240..=255`) reserved for shared Canon chords.
pub const CANON_HALF_PAGE_DOWN: u8 = 240;
pub const CANON_HALF_PAGE_UP: u8 = 241;
pub const CANON_PAN_LEFT: u8 = 242;
pub const CANON_PAN_RIGHT: u8 = 243;
pub const CANON_PAN_RESET: u8 = 244;
pub const CANON_FOLD: u8 = 245;
pub const CANON_FOCUS_NEXT: u8 = 246;
pub const CANON_FOCUS_PREV: u8 = 247;
pub const CANON_YANK_REF: u8 = 248;
pub const CANON_NEXT_CHANGE: u8 = 249;
pub const CANON_PREV_CHANGE: u8 = 250;
pub const CANON_NEXT_FILE: u8 = 251;
pub const CANON_PREV_FILE: u8 = 252;
pub const CANON_MARK_ALL: u8 = 253;
pub const CANON_ACTIVATE_RUN: u8 = 254;
pub const CANON_VISUAL_SELECT: u8 = 255;
pub const CANON_DELETE_WORD: u8 = 255;

/// Surface interaction posture (RFC-0009 §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Posture {
    /// Printable keys trigger commands (`gauge`, `seam`).
    Command,
    /// Printable keys edit a query `LineField` (`stride` drawers, `/` search).
    Query,
}

/// Canonical user intent (`16` variants, obeying `max_enum_variants = 16`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Intent {
    MoveDown,
    MoveUp,
    PageDown,
    PageUp,
    Top,
    Bottom,
    Search,
    NextMatch,
    PrevMatch,
    Mark,
    Confirm,
    Back,
    Help,
    Quit,
    Yank,
    Local(u8),
}

/// Single logical keystroke `(code, mods)` matching `Collet.Canon.KeyPress`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyPress {
    pub code: KeyCode,
    pub mods: Modifiers,
}

impl KeyPress {
    /// Construct a key press with explicit modifiers.
    #[must_use]
    pub const fn new(code: KeyCode, mods: Modifiers) -> Self {
        Self { code, mods }
    }

    /// Construct an unmodified key press.
    #[must_use]
    pub const fn plain(code: KeyCode) -> Self {
        Self {
            code,
            mods: Modifiers::NONE,
        }
    }

    /// Construct an unmodified character key press.
    #[must_use]
    pub const fn char(ch: char) -> Self {
        Self::plain(KeyCode::Char(ch))
    }

    /// Construct a `Ctrl+<char>` key press.
    #[must_use]
    pub const fn ctrl(ch: char) -> Self {
        Self::new(KeyCode::Char(ch), Modifiers::CTRL)
    }

    /// Construct an `Alt+<code >` key press.
    #[must_use]
    pub const fn alt(code: KeyCode) -> Self {
        Self::new(code, Modifiers::ALT)
    }
}

/// One-key or two-key chord matching `Collet.Canon.Chord`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyChord {
    pub first: KeyPress,
    pub second: Option<KeyPress>,
}

impl KeyChord {
    /// Single-keystroke chord.
    #[must_use]
    pub const fn single(first: KeyPress) -> Self {
        Self {
            first,
            second: None,
        }
    }

    /// Two-keystroke prefix chord (e.g. `]c`, `[f`).
    #[must_use]
    pub const fn pair(first: KeyPress, second: KeyPress) -> Self {
        Self {
            first,
            second: Some(second),
        }
    }
}

/// Footer rail presentation hint attached directly to a [`BindingEntry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FooterHint {
    pub key: &'static str,
    pub label: &'static str,
    pub short_label: Option<&'static str>,
    pub rank: u8,
    /// Bitmask of modes in which this hint is rendered in the footer rail.
    pub footer_modes: u8,
}

impl FooterHint {
    /// Construct a footer hint shown in every mode specified by `footer_modes`.
    #[must_use]
    pub const fn new(
        key: &'static str,
        label: &'static str,
        short_label: Option<&'static str>,
        rank: u8,
        footer_modes: u8,
    ) -> Self {
        Self {
            key,
            label,
            short_label,
            rank,
            footer_modes,
        }
    }
}

/// Single declarative binding entry in a surface [`KeyMap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BindingEntry {
    /// Bitmask of modes (`1 << mode`) in which this binding is active.
    pub modes: u8,
    pub chord: KeyChord,
    pub intent: Intent,
    pub is_canon: bool,
    pub key_display: &'static str,
    pub help_label: &'static str,
    pub footer: Option<FooterHint>,
    /// Label in the next-key panel, when `help_label` is empty or covers several chords.
    pub next_label: &'static str,
}

impl BindingEntry {
    /// Construct a Canon single-key binding with no footer hint.
    #[must_use]
    pub const fn canon(
        modes: u8,
        key: KeyPress,
        intent: Intent,
        key_display: &'static str,
        help_label: &'static str,
    ) -> Self {
        Self {
            modes,
            chord: KeyChord::single(key),
            intent,
            is_canon: true,
            key_display,
            help_label,
            footer: None,
            next_label: "",
        }
    }

    /// Construct a Canon two-key chord binding.
    #[must_use]
    pub const fn canon_pair(
        modes: u8,
        first: KeyPress,
        second: KeyPress,
        intent: Intent,
        key_display: &'static str,
        help_label: &'static str,
    ) -> Self {
        Self {
            modes,
            chord: KeyChord::pair(first, second),
            intent,
            is_canon: true,
            key_display,
            help_label,
            footer: None,
            next_label: "",
        }
    }

    /// Construct a tool-local single-key binding with no footer hint.
    #[must_use]
    pub const fn local(
        modes: u8,
        key: KeyPress,
        intent: Intent,
        key_display: &'static str,
        help_label: &'static str,
    ) -> Self {
        Self {
            modes,
            chord: KeyChord::single(key),
            intent,
            is_canon: false,
            key_display,
            help_label,
            footer: None,
            next_label: "",
        }
    }

    /// Attach a derived footer [`FooterHint`] to this binding.
    #[must_use]
    pub const fn with_footer(mut self, hint: FooterHint) -> Self {
        self.footer = Some(hint);
        self
    }

    /// Name this chord on its own for the next-key panel.
    #[must_use]
    pub const fn with_next(mut self, label: &'static str) -> Self {
        self.next_label = label;
        self
    }

    /// Whether this entry is active in `mode`.
    #[must_use]
    pub const fn active_in(self, mode: u8) -> bool {
        (self.modes & mode_bit(mode)) != 0
    }
}

/// Complete declarative keymap for an instrument surface.
#[derive(Debug, Clone, Copy)]
pub struct KeyMap<'a> {
    pub name: &'static str,
    pub posture: Posture,
    pub entries: &'a [BindingEntry],
}

impl<'a> KeyMap<'a> {
    /// Validate this keymap against all Key Canon laws (including reserved keys in Command posture).
    pub fn check(&self) -> Result<(), CanonConflict> {
        check_keymap_with_posture(self)
    }

    /// Resolve a keystroke with optional pending prefix key.
    #[must_use]
    pub fn resolve(&self, mode: u8, pending: Option<KeyPress>, key: KeyPress) -> Resolution {
        resolve_step(self.entries, mode, pending, key)
    }

    /// Derive footer chords for `mode`.
    #[must_use]
    pub fn footer_chords(&self, mode: u8) -> Vec<KeycapChord> {
        derive_footer_chords(self.entries, mode)
    }

    /// Derive help overlay entries (`(key, description)`), Canon bindings first.
    #[must_use]
    pub fn help_entries(&self) -> Vec<(&'static str, &'static str)> {
        derive_help_entries(self.entries)
    }
}

/// Outcome of one modal key resolution step matching `Collet.Canon.Resolution`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution {
    Intent(Intent),
    Pending,
    Unbound,
}

/// Defect detected by [`check_keymap`] or [`check_keymap_with_posture`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanonConflict {
    DuplicateChord { first_idx: usize, second_idx: usize },
    PrefixCollision { first_idx: usize, second_idx: usize },
    LocalShadowsCanon { canon_idx: usize, local_idx: usize },
    ReservedKey { idx: usize },
    InvalidModeMask { idx: usize },
}

/// Escape / `Back` layer unwind verdict matching `Collet.Canon.BackOutcome` (Law C-V).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackOutcome {
    Unwound(usize),
    AtBase,
}

/// Pure single-step `Esc` / `Back` unwind transition from modal `depth` (Law C-V).
#[must_use]
pub const fn back_step(depth: usize) -> BackOutcome {
    match depth {
        0 => BackOutcome::AtBase,
        d => BackOutcome::Unwound(d.saturating_sub(1)),
    }
}

/// Whether `key` is reserved in Command posture (`:`, `&`, `v`, `u`, `d`, `m`, `'`; RFC-0009 §4.2).
#[must_use]
pub const fn is_reserved_command_key(key: KeyPress) -> bool {
    if key.mods.ctrl || key.mods.alt || key.mods.shift {
        return false;
    }
    matches!(
        key.code,
        KeyCode::Char(':' | '&' | 'v' | 'u' | 'd' | 'm' | '\'')
    )
}

fn check_pair(i: usize, a: &BindingEntry, j: usize, b: &BindingEntry) -> Result<(), CanonConflict> {
    if (a.modes & b.modes) == 0 {
        return Ok(());
    }
    let same = a.chord == b.chord;
    let prefix = (a.chord.second.is_none()
        && b.chord.second.is_some()
        && a.chord.first == b.chord.first)
        || (b.chord.second.is_none() && a.chord.second.is_some() && a.chord.first == b.chord.first);
    if !same && !prefix {
        return Ok(());
    }
    if a.is_canon && !b.is_canon {
        return Err(CanonConflict::LocalShadowsCanon {
            canon_idx: i,
            local_idx: j,
        });
    }
    if !a.is_canon && b.is_canon {
        return Err(CanonConflict::LocalShadowsCanon {
            canon_idx: j,
            local_idx: i,
        });
    }
    if same {
        return Err(CanonConflict::DuplicateChord {
            first_idx: i,
            second_idx: j,
        });
    }
    Err(CanonConflict::PrefixCollision {
        first_idx: i,
        second_idx: j,
    })
}

/// Verify pairwise collision freedom, prefix disjointness, and Canon immutability (Laws C-I, C-II).
pub fn check_keymap(entries: &[BindingEntry]) -> Result<(), CanonConflict> {
    for (i, a) in entries.iter().enumerate() {
        if a.modes == 0 {
            return Err(CanonConflict::InvalidModeMask { idx: i });
        }
        let Some(rest) = entries.get(i.saturating_add(1)..) else {
            continue;
        };
        for (offset, b) in rest.iter().enumerate() {
            let j = i.saturating_add(1).saturating_add(offset);
            check_pair(i, a, j, b)?;
        }
    }
    Ok(())
}

/// Validate `map` using [`check_keymap`] plus Command-posture reserved-key checks.
pub fn check_keymap_with_posture(map: &KeyMap<'_>) -> Result<(), CanonConflict> {
    check_keymap(map.entries)?;
    if map.posture == Posture::Command {
        for (idx, e) in map.entries.iter().enumerate() {
            if !e.is_canon && is_reserved_command_key(e.chord.first) {
                return Err(CanonConflict::ReservedKey { idx });
            }
        }
    }
    Ok(())
}

fn find_exact(entries: &[BindingEntry], mode: u8, chord: KeyChord) -> Option<Intent> {
    let bit = mode_bit(mode);
    for e in entries {
        if (e.modes & bit) != 0 && e.chord == chord {
            return Some(e.intent);
        }
    }
    None
}

fn has_prefix(entries: &[BindingEntry], mode: u8, first: KeyPress) -> bool {
    let bit = mode_bit(mode);
    entries
        .iter()
        .any(|e| (e.modes & bit) != 0 && e.chord.first == first && e.chord.second.is_some())
}

/// Resolve one keystroke against `entries` in `(mode, pending)` (Law C-IV).
#[must_use]
pub fn resolve_step(
    entries: &[BindingEntry],
    mode: u8,
    pending: Option<KeyPress>,
    key: KeyPress,
) -> Resolution {
    if let Some(prev) = pending {
        return match find_exact(entries, mode, KeyChord::pair(prev, key)) {
            Some(intent) => Resolution::Intent(intent),
            None => Resolution::Unbound,
        };
    }
    if let Some(intent) = find_exact(entries, mode, KeyChord::single(key)) {
        return Resolution::Intent(intent);
    }
    if has_prefix(entries, mode, key) {
        Resolution::Pending
    } else {
        Resolution::Unbound
    }
}

/// Resolve a single-keystroke event directly to `Option<Intent>`.
#[must_use]
pub fn resolve_intent(
    entries: &[BindingEntry],
    mode: u8,
    code: KeyCode,
    mods: Modifiers,
) -> Option<Intent> {
    match resolve_step(entries, mode, None, KeyPress::new(code, mods)) {
        Resolution::Intent(intent) => Some(intent),
        Resolution::Pending | Resolution::Unbound => None,
    }
}

/// Derive bottom `KeycapRail` chords directly from `entries` for `mode` (Law C-III,
/// Canon bindings first, then Local bindings, matching `Collet.Canon.deriveKeycapRail`).
#[must_use]
pub fn derive_footer_chords(entries: &[BindingEntry], mode: u8) -> Vec<KeycapChord> {
    let bit = mode_bit(mode);
    let mut out = Vec::new();
    for want_canon in [true, false] {
        for e in entries {
            if e.is_canon != want_canon || (e.modes & bit) == 0 {
                continue;
            }
            if let Some(h) = e.footer
                && (h.footer_modes & bit) != 0
            {
                out.push(KeycapChord {
                    key: h.key,
                    label: h.label,
                    short_label: h.short_label,
                    rank: h.rank,
                });
            }
        }
    }
    out
}

/// Derive unique `(key_display, help_label)` rows from `entries` (Canon first, then Local).
#[must_use]
pub fn derive_help_entries(entries: &[BindingEntry]) -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&'static str, &'static str)> = Vec::new();
    for want_canon in [true, false] {
        for e in entries {
            if e.is_canon != want_canon || e.help_label.is_empty() || e.key_display.is_empty() {
                continue;
            }
            let pair = (e.key_display, e.help_label);
            if !out.contains(&pair) {
                out.push(pair);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_keymap_rejects_duplicates_prefixes_shadowing_and_reserved() {
        let ok = [
            BindingEntry::canon(MODE_ALL, KeyPress::char('j'), Intent::MoveDown, "j", "down")
                .with_footer(FooterHint::new("j", "down", None, 1, MODE_ALL)),
            BindingEntry::canon(MODE_ALL, KeyPress::char('q'), Intent::Quit, "q", "quit")
                .with_footer(FooterHint::new("q", "quit", None, 0, MODE_ALL)),
            BindingEntry::canon_pair(
                MODE_ALL,
                KeyPress::char(']'),
                KeyPress::char('c'),
                Intent::Local(CANON_NEXT_CHANGE),
                "]c",
                "next change",
            ),
            BindingEntry::local(MODE_ALL, KeyPress::char('x'), Intent::Local(1), "x", "act"),
        ];
        let km = KeyMap {
            name: "test",
            posture: Posture::Command,
            entries: &ok,
        };
        assert_eq!(km.check(), Ok(()));
        assert_eq!(
            resolve_intent(&ok, 0, KeyCode::Char('j'), Modifiers::NONE),
            Some(Intent::MoveDown)
        );
        assert_eq!(
            resolve_step(&ok, 0, None, KeyPress::char(']')),
            Resolution::Pending
        );
        assert_eq!(
            resolve_step(&ok, 0, Some(KeyPress::char(']')), KeyPress::char('c')),
            Resolution::Intent(Intent::Local(CANON_NEXT_CHANGE))
        );
        assert_eq!(km.footer_chords(0).len(), 2);
        assert_eq!(km.help_entries().len(), 4);

        // Local shadowing canon fails
        let shadow = [
            BindingEntry::canon(MODE_ALL, KeyPress::char('k'), Intent::MoveUp, "k", "up"),
            BindingEntry::local(MODE_ALL, KeyPress::char('k'), Intent::Local(9), "k", "kill"),
        ];
        assert_eq!(
            check_keymap(&shadow),
            Err(CanonConflict::LocalShadowsCanon {
                canon_idx: 0,
                local_idx: 1,
            })
        );

        // Prefix collision (`y` + `yf`) fails
        let prefix = [
            BindingEntry::canon(MODE_ALL, KeyPress::char('y'), Intent::Yank, "y", "yank"),
            BindingEntry::canon_pair(
                MODE_ALL,
                KeyPress::char('y'),
                KeyPress::char('f'),
                Intent::Local(CANON_YANK_REF),
                "yf",
                "yank file",
            ),
        ];
        assert_eq!(
            check_keymap(&prefix),
            Err(CanonConflict::PrefixCollision {
                first_idx: 0,
                second_idx: 1,
            })
        );

        // Reserved key (`v`) in local Command posture fails
        let reserved = [BindingEntry::local(
            MODE_ALL,
            KeyPress::char('v'),
            Intent::Local(1),
            "v",
            "visual",
        )];
        let rkm = KeyMap {
            name: "bad",
            posture: Posture::Command,
            entries: &reserved,
        };
        assert_eq!(rkm.check(), Err(CanonConflict::ReservedKey { idx: 0 }));
    }

    #[test]
    fn back_step_unwinds_exactly() {
        assert_eq!(back_step(0), BackOutcome::AtBase);
        assert_eq!(back_step(1), BackOutcome::Unwound(0));
        assert_eq!(back_step(3), BackOutcome::Unwound(2));
    }
}
