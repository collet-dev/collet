//! Pure, total `KeyDecoder` byte-stream state machine (RFC-0001 §3.3).
//!
//! Decodes UTF-8 scalars, C0 control chords, xterm CSI/SS3 navigation & function keys,
//! SGR 1006 mouse events, bracketed paste (`200~`/`201~`), and Kitty CSI-u modifiers.

/// Keyboard modifier flags.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

impl Modifiers {
    pub const NONE: Self = Self {
        shift: false,
        alt: false,
        ctrl: false,
    };
    pub const CTRL: Self = Self {
        shift: false,
        alt: false,
        ctrl: true,
    };
    pub const ALT: Self = Self {
        shift: false,
        alt: true,
        ctrl: false,
    };
    pub const SHIFT: Self = Self {
        shift: true,
        alt: false,
        ctrl: false,
    };

    /// Decode xterm / Kitty CSI modifier code (`1 + bitmask`).
    #[must_use]
    pub const fn from_csi_code(code: u32) -> Self {
        let mask = code.saturating_sub(1);
        Self {
            shift: (mask & 1) != 0,
            alt: (mask & 2) != 0,
            ctrl: (mask & 4) != 0,
        }
    }
}

/// Decoded logical key code (16 variants, matching `max_enum_variants = 16`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyCode {
    Char(char),
    Enter,
    Tab,
    BackTab,
    Backspace,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Delete,
    F(u8),
}

/// Decoded SGR 1006 mouse event kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseKind {
    ScrollUp,
    ScrollDown,
    LeftDown,
    LeftDrag,
    LeftUp,
    RightDown,
}

/// Decoded terminal input event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputEvent {
    Key {
        code: KeyCode,
        mods: Modifiers,
    },
    Mouse {
        kind: MouseKind,
        col: u16,
        row: u16,
        mods: Modifiers,
    },
    Paste(String),
    Resize {
        cols: u16,
        rows: u16,
    },
}

const MAX_CSI_LEN: usize = 64;
const MAX_PASTE_BYTES: usize = 65_536;
const PASTE_END: &[u8] = b"\x1b[201~";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Ground,
    Esc,
    Csi,
    Ss3,
    Paste,
}

/// Total, allocation-bounded terminal byte-stream decoder.
#[derive(Debug, Clone)]
pub struct KeyDecoder {
    state: State,
    utf8_buf: [u8; 4],
    utf8_len: u8,
    utf8_expected: u8,
    csi_buf: Vec<u8>,
    paste_buf: Vec<u8>,
}

impl Default for KeyDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyDecoder {
    /// Construct a fresh decoder in ground state.
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: State::Ground,
            utf8_buf: [0; 4],
            utf8_len: 0,
            utf8_expected: 0,
            csi_buf: Vec::with_capacity(32),
            paste_buf: Vec::new(),
        }
    }

    /// Feed raw terminal bytes and collect all complete decoded events.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<InputEvent> {
        let mut events = Vec::new();
        for &b in bytes {
            self.step(b, &mut events);
        }
        events
    }

    /// Flush a lone pending `ESC` byte as [`KeyCode::Escape`] after a read timeout.
    pub fn flush_pending(&mut self) -> Option<InputEvent> {
        if self.state == State::Esc {
            self.state = State::Ground;
            Some(key_event(KeyCode::Escape, Modifiers::NONE))
        } else {
            None
        }
    }

    fn step(&mut self, b: u8, out: &mut Vec<InputEvent>) {
        match self.state {
            State::Ground => self.step_ground(b, out),
            State::Esc => self.step_esc(b, out),
            State::Csi => self.step_csi(b, out),
            State::Ss3 => self.step_ss3(b, out),
            State::Paste => self.step_paste(b, out),
        }
    }

    fn step_ground(&mut self, b: u8, out: &mut Vec<InputEvent>) {
        if self.utf8_expected > 0 {
            self.step_utf8_cont(b, out);
            return;
        }
        if b == 0x1B {
            self.state = State::Esc;
            return;
        }
        if b < 0x80 {
            if let Some(ev) = decode_ascii_byte(b) {
                out.push(ev);
            }
            return;
        }
        let expected = utf8_sequence_len(b);
        if expected > 1 {
            if let Some(slot) = self.utf8_buf.get_mut(0) {
                *slot = b;
            }
            self.utf8_len = 1;
            self.utf8_expected = expected;
        }
    }

    fn step_utf8_cont(&mut self, b: u8, out: &mut Vec<InputEvent>) {
        if (b & 0xC0) != 0x80 {
            self.utf8_len = 0;
            self.utf8_expected = 0;
            self.step_ground(b, out);
            return;
        }
        let idx = usize::from(self.utf8_len);
        if let Some(slot) = self.utf8_buf.get_mut(idx) {
            *slot = b;
        }
        self.utf8_len = self.utf8_len.saturating_add(1);
        if self.utf8_len >= self.utf8_expected {
            let len = usize::from(self.utf8_len);
            self.utf8_len = 0;
            self.utf8_expected = 0;
            if let Some(slice) = self.utf8_buf.get(..len)
                && let Ok(s) = core::str::from_utf8(slice)
                && let Some(ch) = s.chars().next()
            {
                out.push(key_event(KeyCode::Char(ch), Modifiers::NONE));
            }
        }
    }

    fn step_esc(&mut self, b: u8, out: &mut Vec<InputEvent>) {
        match b {
            b'[' => {
                self.csi_buf.clear();
                self.state = State::Csi;
            }
            b'O' => {
                self.state = State::Ss3;
            }
            0x1B => {
                out.push(key_event(KeyCode::Escape, Modifiers::NONE));
            }
            _ => {
                self.state = State::Ground;
                if let Some(InputEvent::Key { code, mut mods }) = decode_ascii_byte(b) {
                    mods.alt = true;
                    out.push(key_event(code, mods));
                }
            }
        }
    }

    fn step_ss3(&mut self, b: u8, out: &mut Vec<InputEvent>) {
        self.state = State::Ground;
        let code = match b {
            b'P' => Some(KeyCode::F(1)),
            b'Q' => Some(KeyCode::F(2)),
            b'R' => Some(KeyCode::F(3)),
            b'S' => Some(KeyCode::F(4)),
            b'A' => Some(KeyCode::Up),
            b'B' => Some(KeyCode::Down),
            b'C' => Some(KeyCode::Right),
            b'D' => Some(KeyCode::Left),
            b'H' => Some(KeyCode::Home),
            b'F' => Some(KeyCode::End),
            _ => None,
        };
        if let Some(c) = code {
            out.push(key_event(c, Modifiers::NONE));
        }
    }

    fn step_csi(&mut self, b: u8, out: &mut Vec<InputEvent>) {
        if (0x40..=0x7E).contains(&b) {
            self.state = State::Ground;
            let mut buf = Vec::new();
            core::mem::swap(&mut buf, &mut self.csi_buf);
            if buf.as_slice() == b"200" && b == b'~' {
                self.paste_buf.clear();
                self.state = State::Paste;
                return;
            }
            if let Some(ev) = decode_csi(&buf, b) {
                out.push(ev);
            }
            return;
        }
        if self.csi_buf.len() < MAX_CSI_LEN {
            self.csi_buf.push(b);
        } else {
            self.csi_buf.clear();
            self.state = State::Ground;
        }
    }

    fn step_paste(&mut self, b: u8, out: &mut Vec<InputEvent>) {
        if self.paste_buf.len() < MAX_PASTE_BYTES {
            self.paste_buf.push(b);
        }
        if self.paste_buf.ends_with(PASTE_END) {
            let keep = self.paste_buf.len().saturating_sub(PASTE_END.len());
            let slice = self.paste_buf.get(..keep).unwrap_or(&[]);
            let text = String::from_utf8_lossy(slice).into_owned();
            self.paste_buf.clear();
            self.state = State::Ground;
            out.push(InputEvent::Paste(text));
        }
    }
}

const fn key_event(code: KeyCode, mods: Modifiers) -> InputEvent {
    InputEvent::Key { code, mods }
}

const fn utf8_sequence_len(lead: u8) -> u8 {
    if (lead & 0xE0) == 0xC0 {
        2
    } else if (lead & 0xF0) == 0xE0 {
        3
    } else if (lead & 0xF8) == 0xF0 {
        4
    } else {
        0
    }
}

fn decode_ascii_byte(b: u8) -> Option<InputEvent> {
    match b {
        b'\r' | b'\n' => Some(key_event(KeyCode::Enter, Modifiers::NONE)),
        b'\t' => Some(key_event(KeyCode::Tab, Modifiers::NONE)),
        0x7F | 0x08 => Some(key_event(KeyCode::Backspace, Modifiers::NONE)),
        0x01..=0x1A => {
            let ch = char::from(b'a'.saturating_add(b.saturating_sub(1)));
            Some(key_event(KeyCode::Char(ch), Modifiers::CTRL))
        }
        0x20..=0x7E => Some(key_event(KeyCode::Char(char::from(b)), Modifiers::NONE)),
        _ => None,
    }
}

fn parse_u32_slice(bytes: &[u8]) -> Option<u32> {
    core::str::from_utf8(bytes).ok()?.parse::<u32>().ok()
}

fn split_params(params: &[u8]) -> Vec<u32> {
    if params.is_empty() {
        return Vec::new();
    }
    params
        .split(|&b| b == b';')
        .map(|part| parse_u32_slice(part).unwrap_or(0))
        .collect()
}

fn decode_csi(params: &[u8], final_byte: u8) -> Option<InputEvent> {
    if params.first() == Some(&b'<') {
        let rest = params.get(1..)?;
        return decode_sgr_mouse(rest, final_byte);
    }
    let nums = split_params(params);
    if final_byte == b'u' {
        return decode_kitty_csiu(&nums);
    }
    if final_byte == b'~' {
        return decode_csi_tilde(&nums);
    }
    let mods = nums
        .get(1)
        .copied()
        .map(Modifiers::from_csi_code)
        .unwrap_or(Modifiers::NONE);
    let code = match final_byte {
        b'A' => KeyCode::Up,
        b'B' => KeyCode::Down,
        b'C' => KeyCode::Right,
        b'D' => KeyCode::Left,
        b'H' => KeyCode::Home,
        b'F' => KeyCode::End,
        b'Z' => KeyCode::BackTab,
        _ => return None,
    };
    Some(key_event(code, mods))
}

fn decode_csi_tilde(nums: &[u32]) -> Option<InputEvent> {
    let first = nums.first().copied().unwrap_or(0);
    let mods = nums
        .get(1)
        .copied()
        .map(Modifiers::from_csi_code)
        .unwrap_or(Modifiers::NONE);
    let code = match first {
        1 | 7 => KeyCode::Home,
        3 => KeyCode::Delete,
        4 | 8 => KeyCode::End,
        5 => KeyCode::PageUp,
        6 => KeyCode::PageDown,
        15 => KeyCode::F(5),
        17 => KeyCode::F(6),
        18 => KeyCode::F(7),
        19 => KeyCode::F(8),
        20 => KeyCode::F(9),
        21 => KeyCode::F(10),
        23 => KeyCode::F(11),
        24 => KeyCode::F(12),
        _ => return None,
    };
    Some(key_event(code, mods))
}

fn decode_kitty_csiu(nums: &[u32]) -> Option<InputEvent> {
    let cp = nums.first().copied()?;
    let mods = nums
        .get(1)
        .copied()
        .map(Modifiers::from_csi_code)
        .unwrap_or(Modifiers::NONE);
    let code = match cp {
        13 => KeyCode::Enter,
        9 => KeyCode::Tab,
        27 => KeyCode::Escape,
        127 => KeyCode::Backspace,
        other => KeyCode::Char(char::from_u32(other)?),
    };
    Some(key_event(code, mods))
}

fn decode_sgr_mouse(params: &[u8], final_byte: u8) -> Option<InputEvent> {
    if final_byte != b'M' && final_byte != b'm' {
        return None;
    }
    let nums = split_params(params);
    let btn = nums.first().copied()?;
    let col = u16::try_from(nums.get(1).copied()?.saturating_sub(1)).ok()?;
    let row = u16::try_from(nums.get(2).copied()?.saturating_sub(1)).ok()?;
    let mods = Modifiers {
        shift: (btn & 4) != 0,
        alt: (btn & 8) != 0,
        ctrl: (btn & 16) != 0,
    };
    let kind = if (btn & 64) != 0 {
        if (btn & 1) == 0 {
            MouseKind::ScrollUp
        } else {
            MouseKind::ScrollDown
        }
    } else if final_byte == b'm' {
        MouseKind::LeftUp
    } else if (btn & 32) != 0 {
        if (btn & 3) == 0 {
            MouseKind::LeftDrag
        } else {
            return None;
        }
    } else if (btn & 3) == 2 {
        MouseKind::RightDown
    } else if (btn & 3) == 0 {
        MouseKind::LeftDown
    } else {
        return None;
    };
    Some(InputEvent::Mouse {
        kind,
        col,
        row,
        mods,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf8_controls_csi_ss3_mouse_paste_and_kitty_csiu() {
        let mut dec = KeyDecoder::new();
        let evs = dec.feed(b"\x12\x1b[A\x1bOP\x1b[<64;10;5M\x1b[200~hello\x1b[201~\x1b[105;5u");
        assert_eq!(
            evs,
            vec![
                InputEvent::Key {
                    code: KeyCode::Char('r'),
                    mods: Modifiers::CTRL,
                },
                InputEvent::Key {
                    code: KeyCode::Up,
                    mods: Modifiers::NONE,
                },
                InputEvent::Key {
                    code: KeyCode::F(1),
                    mods: Modifiers::NONE,
                },
                InputEvent::Mouse {
                    kind: MouseKind::ScrollUp,
                    col: 9,
                    row: 4,
                    mods: Modifiers::NONE,
                },
                InputEvent::Paste("hello".into()),
                InputEvent::Key {
                    code: KeyCode::Char('i'),
                    mods: Modifiers::CTRL,
                },
            ]
        );

        let utf8 = dec.feed("漢".as_bytes());
        assert_eq!(
            utf8,
            vec![InputEvent::Key {
                code: KeyCode::Char('漢'),
                mods: Modifiers::NONE,
            }]
        );
    }

    #[test]
    fn decodes_sgr_mouse_drag_and_release() {
        let mut dec = KeyDecoder::new();
        let evs = dec.feed(b"\x1b[<0;5;3M\x1b[<32;12;6M\x1b[<0;12;6m");
        assert_eq!(
            evs,
            vec![
                InputEvent::Mouse {
                    kind: MouseKind::LeftDown,
                    col: 4,
                    row: 2,
                    mods: Modifiers::NONE,
                },
                InputEvent::Mouse {
                    kind: MouseKind::LeftDrag,
                    col: 11,
                    row: 5,
                    mods: Modifiers::NONE,
                },
                InputEvent::Mouse {
                    kind: MouseKind::LeftUp,
                    col: 11,
                    row: 5,
                    mods: Modifiers::NONE,
                },
            ]
        );
    }

    #[test]
    fn bare_escape_flushes_on_timeout() {
        let mut dec = KeyDecoder::new();
        assert!(dec.feed(b"\x1b").is_empty());
        assert_eq!(
            dec.flush_pending(),
            Some(InputEvent::Key {
                code: KeyCode::Escape,
                mods: Modifiers::NONE,
            })
        );
    }
}
