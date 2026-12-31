//! Surface lifecycle modes (`AltScreen` and `InlineDrawer`) and viewport geometry (RFC-0001 §3.3).

use core::fmt::Write as _;

/// Strictly positive viewport height (`>= 1` row).
#[tauten::refined(value >= 1, serde)]
#[tauten::persisted]
pub struct ViewportHeight(u16);

impl ViewportHeight {
    /// Minimum valid 1-row viewport.
    pub const ONE: Self = Self::lit::<1>();

    /// Clamp any raw `u16` to at least `1` row.
    #[must_use]
    pub const fn clamped(raw: u16) -> Self {
        let bounded = if raw < 1 { 1 } else { raw };
        match Self::try_new(bounded) {
            Some(v) => v,
            None => Self::ONE,
        }
    }

    /// Return the underlying row count (`>= 1`).
    #[must_use]
    pub const fn as_u16(self) -> u16 {
        self.0
    }
}

/// Terminal viewport dimensions in columns and rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewportGeom {
    pub cols: u16,
    pub rows: u16,
}

impl ViewportGeom {
    /// Construct a viewport geometry.
    #[must_use]
    pub const fn new(cols: u16, rows: u16) -> Self {
        Self { cols, rows }
    }
}

/// Presentation surface mode shared by Collet instruments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceMode {
    /// Full-screen alternate buffer (`\x1b[?1049h`) used by `gauge` and `seam`.
    AltScreen,
    /// Non-alt-screen inline drawer reserving `height` rows beneath the active prompt
    /// without clearing scrollback (used by `stride` `Ctrl-R`).
    InlineDrawer { height: ViewportHeight },
}

/// Final cursor position and visibility requested after painting a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CursorPlacement {
    pub col: u16,
    pub row: u16,
    pub visible: bool,
}

impl CursorPlacement {
    /// Hidden cursor at origin.
    pub const HIDDEN: Self = Self {
        col: 0,
        row: 0,
        visible: false,
    };

    /// Visible cursor at `(col, row)`.
    #[must_use]
    pub const fn visible_at(col: u16, row: u16) -> Self {
        Self {
            col,
            row,
            visible: true,
        }
    }
}

/// Emit the terminal enter sequence for `mode` into `out`.
pub fn enter_surface_sequence(mode: SurfaceMode, out: &mut Vec<u8>) {
    match mode {
        SurfaceMode::AltScreen => {
            out.extend_from_slice(
                b"\x1b[?1049h\x1b[?25l\x1b[?2004h\x1b[?1000h\x1b[?1002h\x1b[?1006h\x1b[2J\x1b[H",
            );
        }
        SurfaceMode::InlineDrawer { height } => {
            let rows = height.as_u16();
            out.extend_from_slice(b"\x1b[?25l\x1b[?2004h\r");
            let mut i: u16 = 1;
            while i < rows {
                out.extend_from_slice(b"\r\n");
                i += 1;
            }
            if rows > 1 {
                let mut seq = String::new();
                let _ = write!(seq, "\x1b[{}A\r", rows - 1);
                out.extend_from_slice(seq.as_bytes());
            }
        }
    }
}

/// Emit the terminal teardown sequence for `mode` into `out`, restoring cursor and modes.
pub fn leave_surface_sequence(mode: SurfaceMode, out: &mut Vec<u8>) {
    match mode {
        SurfaceMode::AltScreen => {
            out.extend_from_slice(
                b"\x1b[0m\x1b[?1006l\x1b[?1002l\x1b[?1000l\x1b[?2004l\x1b[?25h\x1b[?1049l",
            );
        }
        SurfaceMode::InlineDrawer { height } => {
            let rows = height.as_u16();
            out.extend_from_slice(b"\x1b[0m\r");
            let mut i: u16 = 0;
            while i < rows {
                out.extend_from_slice(b"\x1b[2K");
                if i + 1 < rows {
                    out.extend_from_slice(b"\r\n");
                }
                i += 1;
            }
            if rows > 1 {
                let mut seq = String::new();
                let _ = write!(seq, "\x1b[{}A\r", rows - 1);
                out.extend_from_slice(seq.as_bytes());
            }
            out.extend_from_slice(b"\x1b[?2004l\x1b[?25h");
        }
    }
}
