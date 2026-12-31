//! Pure single-byte streaming OSC 133 & AltScreen segmenter (RFC-0013 §2.3, Laws R-I..R-III).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use std::collections::VecDeque;

/// Maximum buffered escape-sequence bytes before safe overflow ignore.
pub const MAX_ESC_LEN: usize = 8192;

/// Default maximum payload bytes retained per sealed command block (`4 MiB`).
pub const DEFAULT_MAX_BLOCK_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScanMode {
    Normal,
    Esc,
    Csi,
    Osc,
    OscEsc,
}

/// Bounded head+tail accumulator for one currently executing command span (`7` fields <= 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveBlock {
    pub cmd: String,
    pub cwd: String,
    pub t0_ms: u64,
    pub alt_screen_skipped: bool,
    head: Vec<u8>,
    tail: VecDeque<u8>,
    head_cap: usize,
    tail_cap: usize,
    truncated: bool,
}

impl ActiveBlock {
    /// Start an empty active block with `max_block_bytes` total head+tail budget.
    #[must_use]
    pub fn new(
        cmd: String,
        cwd: String,
        t0_ms: u64,
        max_block_bytes: usize,
        alt_screen_active: bool,
    ) -> Self {
        let head_cap = max_block_bytes / 2;
        let tail_cap = max_block_bytes.saturating_sub(head_cap);
        Self {
            cmd,
            cwd,
            t0_ms,
            alt_screen_skipped: alt_screen_active,
            head: Vec::new(),
            tail: VecDeque::new(),
            head_cap,
            tail_cap,
            truncated: false,
        }
    }

    /// Append one output byte obeying bounded head+circular-tail truncation.
    pub fn push_byte(&mut self, byte: u8) {
        if !self.truncated {
            if self.head.len() < self.head_cap {
                self.head.push(byte);
                return;
            }
            if self.tail.len() < self.tail_cap {
                self.tail.push_back(byte);
                return;
            }
            self.truncated = true;
        }
        if self.tail_cap > 0 {
            let _ = self.tail.pop_front();
            self.tail.push_back(byte);
        }
    }

    /// Append a byte slice into the head+tail accumulator.
    pub fn push_slice(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.push_byte(b);
        }
    }

    /// Current retained byte count (`<= head_cap + tail_cap`).
    #[must_use]
    pub fn retained_len(&self) -> usize {
        self.head.len().saturating_add(self.tail.len())
    }

    /// Whether input bytes exceeded the block cap.
    #[must_use]
    pub const fn is_truncated(&self) -> bool {
        self.truncated
    }

    /// Seal this active block into a finalized [`SealedSpan`].
    #[must_use]
    pub fn seal(self, exit: i32, t1_ms: u64) -> SealedSpan {
        let mut bytes = Vec::with_capacity(self.head.len().saturating_add(self.tail.len()));
        bytes.extend_from_slice(&self.head);
        let (a, b) = self.tail.as_slices();
        bytes.extend_from_slice(a);
        bytes.extend_from_slice(b);
        SealedSpan {
            cmd: self.cmd,
            cwd: self.cwd,
            exit,
            t0_ms: self.t0_ms,
            t1_ms,
            bytes,
            truncated: self.truncated,
            alt_screen_skipped: self.alt_screen_skipped,
        }
    }
}

/// Completed command output span sealed by a nonce-verified `OSC 133;D` (`8` fields <= 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SealedSpan {
    pub cmd: String,
    pub cwd: String,
    pub exit: i32,
    pub t0_ms: u64,
    pub t1_ms: u64,
    pub bytes: Vec<u8>,
    pub truncated: bool,
    pub alt_screen_skipped: bool,
}

/// Pure single-byte streaming OSC 133 & AltScreen finite-state machine (`8` fields <= 12).
#[derive(Debug, Clone)]
pub struct Osc133Segmenter {
    session_nonce: String,
    max_esc_len: usize,
    max_block_bytes: usize,
    mode: ScanMode,
    esc_buf: Vec<u8>,
    esc_overflow: bool,
    alt_screen: bool,
    active: Option<ActiveBlock>,
}

impl Osc133Segmenter {
    /// Construct a segmenter bound to `session_nonce` with default `8192` / `4 MiB` limits.
    #[must_use]
    pub fn new(session_nonce: impl Into<String>) -> Self {
        Self::with_limits(session_nonce, MAX_ESC_LEN, DEFAULT_MAX_BLOCK_BYTES)
    }

    /// Construct a segmenter with explicit `max_esc_len` and `max_block_bytes` limits.
    #[must_use]
    pub fn with_limits(
        session_nonce: impl Into<String>,
        max_esc_len: usize,
        max_block_bytes: usize,
    ) -> Self {
        Self {
            session_nonce: session_nonce.into(),
            max_esc_len,
            max_block_bytes,
            mode: ScanMode::Normal,
            esc_buf: Vec::new(),
            esc_overflow: false,
            alt_screen: false,
            active: None,
        }
    }

    /// Whether the PTY is currently inside an alternate-screen (`CSI ? 47/1047/1049 h`) span.
    #[must_use]
    pub const fn in_alt_screen(&self) -> bool {
        self.alt_screen
    }

    /// Current buffered escape length (always `<= max_esc_len`).
    #[must_use]
    pub fn esc_buf_len(&self) -> usize {
        self.esc_buf.len()
    }

    /// Currently recording active command block, if any.
    #[must_use]
    pub const fn active(&self) -> Option<&ActiveBlock> {
        self.active.as_ref()
    }

    /// Feed a byte slice, returning every span sealed during this chunk in order.
    pub fn feed_bytes(&mut self, bytes: &[u8], now_ms: u64) -> Vec<SealedSpan> {
        let mut sealed = Vec::new();
        for &b in bytes {
            if let Some(span) = self.step_byte(b, now_ms) {
                sealed.push(span);
            }
        }
        sealed
    }

    /// Advance the streaming FSM by exactly one byte.
    pub fn step_byte(&mut self, byte: u8, now_ms: u64) -> Option<SealedSpan> {
        match self.mode {
            ScanMode::Normal => {
                step_normal(self, byte);
                None
            }
            ScanMode::Esc => {
                step_esc(self, byte);
                None
            }
            ScanMode::Csi => {
                step_csi(self, byte);
                None
            }
            ScanMode::Osc => step_osc(self, byte, now_ms),
            ScanMode::OscEsc => step_osc_esc(self, byte, now_ms),
        }
    }
}

fn record_byte(seg: &mut Osc133Segmenter, byte: u8) {
    if let Some(ref mut active) = seg.active {
        if seg.alt_screen {
            active.alt_screen_skipped = true;
        } else {
            active.push_byte(byte);
        }
    }
}

fn record_slice(seg: &mut Osc133Segmenter, bytes: &[u8]) {
    if let Some(ref mut active) = seg.active {
        if seg.alt_screen {
            active.alt_screen_skipped = true;
        } else {
            active.push_slice(bytes);
        }
    }
}

fn push_esc_byte(seg: &mut Osc133Segmenter, byte: u8) {
    if seg.esc_buf.len() < seg.max_esc_len {
        seg.esc_buf.push(byte);
    } else {
        seg.esc_overflow = true;
    }
}

fn reset_esc(seg: &mut Osc133Segmenter, next: ScanMode) {
    seg.esc_buf.clear();
    seg.esc_overflow = false;
    seg.mode = next;
}

fn step_normal(seg: &mut Osc133Segmenter, byte: u8) {
    if byte == 0x1B {
        reset_esc(seg, ScanMode::Esc);
    } else {
        record_byte(seg, byte);
    }
}

fn step_esc(seg: &mut Osc133Segmenter, byte: u8) {
    if byte == b'[' {
        reset_esc(seg, ScanMode::Csi);
    } else if byte == b']' {
        reset_esc(seg, ScanMode::Osc);
    } else if byte == 0x1B {
        record_byte(seg, 0x1B);
        reset_esc(seg, ScanMode::Esc);
    } else {
        record_slice(seg, &[0x1B, byte]);
        reset_esc(seg, ScanMode::Normal);
    }
}

fn step_csi(seg: &mut Osc133Segmenter, byte: u8) {
    if (0x40..=0x7E).contains(&byte) {
        finish_csi(seg, byte);
        reset_esc(seg, ScanMode::Normal);
    } else if byte == 0x1B {
        reset_esc(seg, ScanMode::Esc);
    } else {
        push_esc_byte(seg, byte);
    }
}

fn finish_csi(seg: &mut Osc133Segmenter, final_byte: u8) {
    if !seg.esc_overflow && is_alt_screen_csi(&seg.esc_buf, final_byte) {
        seg.alt_screen = final_byte == b'h';
        if let Some(ref mut active) = seg.active {
            active.alt_screen_skipped = true;
        }
        return;
    }
    if !seg.esc_overflow && !seg.alt_screen {
        let buf = seg.esc_buf.clone();
        record_slice(seg, &[0x1B, b'[']);
        record_slice(seg, &buf);
        record_byte(seg, final_byte);
    } else if seg.alt_screen
        && let Some(ref mut active) = seg.active
    {
        active.alt_screen_skipped = true;
    }
}

fn step_osc(seg: &mut Osc133Segmenter, byte: u8, now_ms: u64) -> Option<SealedSpan> {
    if byte == 0x07 {
        let out = finish_osc(seg, b"\x07", now_ms);
        reset_esc(seg, ScanMode::Normal);
        out
    } else if byte == 0x1B {
        seg.mode = ScanMode::OscEsc;
        None
    } else {
        push_esc_byte(seg, byte);
        None
    }
}

fn step_osc_esc(seg: &mut Osc133Segmenter, byte: u8, now_ms: u64) -> Option<SealedSpan> {
    if byte == b'\\' {
        let out = finish_osc(seg, b"\x1b\\", now_ms);
        reset_esc(seg, ScanMode::Normal);
        out
    } else if byte == 0x1B {
        push_esc_byte(seg, 0x1B);
        None
    } else {
        push_esc_byte(seg, 0x1B);
        push_esc_byte(seg, byte);
        seg.mode = ScanMode::Osc;
        None
    }
}

fn finish_osc(seg: &mut Osc133Segmenter, terminator: &[u8], now_ms: u64) -> Option<SealedSpan> {
    if seg.esc_overflow {
        return None;
    }
    if let Some(payload) = seg.esc_buf.strip_prefix(b"133;") {
        let payload_owned = payload.to_vec();
        return handle_osc133(seg, &payload_owned, now_ms);
    }
    if !seg.alt_screen {
        let buf = seg.esc_buf.clone();
        record_slice(seg, &[0x1B, b']']);
        record_slice(seg, &buf);
        record_slice(seg, terminator);
    }
    None
}

fn handle_osc133(seg: &mut Osc133Segmenter, payload: &[u8], now_ms: u64) -> Option<SealedSpan> {
    let text = std::str::from_utf8(payload).ok()?;
    let mut fields = text.split(';');
    let kind = fields.next()?;
    match kind {
        "A" | "B" => {
            let (nonce, _, _) = parse_kv_fields(fields);
            if nonce_matches(&seg.session_nonce, nonce) {
                seg.active = None;
            }
            None
        }
        "C" => {
            let (nonce, cmd_b64, cwd_b64) = parse_kv_fields(fields);
            if !nonce_matches(&seg.session_nonce, nonce) {
                return None;
            }
            let cmd = cmd_b64.map(decode_base64_lossy).unwrap_or_default();
            let cwd = cwd_b64.map(decode_base64_lossy).unwrap_or_default();
            seg.active = Some(ActiveBlock::new(
                cmd,
                cwd,
                now_ms,
                seg.max_block_bytes,
                seg.alt_screen,
            ));
            None
        }
        "D" => {
            let exit_field = fields.next().unwrap_or("");
            let (nonce, _, _) = parse_kv_fields(fields);
            if !nonce_matches(&seg.session_nonce, nonce) {
                return None;
            }
            let exit = exit_field.parse::<i32>().unwrap_or(0);
            seg.active.take().map(|a| a.seal(exit, now_ms))
        }
        _ => None,
    }
}

fn nonce_matches(session_nonce: &str, candidate: Option<&str>) -> bool {
    if session_nonce.is_empty() {
        return true;
    }
    candidate == Some(session_nonce)
}

fn parse_kv_fields<'a>(
    fields: impl Iterator<Item = &'a str>,
) -> (Option<&'a str>, Option<&'a str>, Option<&'a str>) {
    let mut nonce = None;
    let mut cmd = None;
    let mut cwd = None;
    for field in fields {
        if let Some((k, v)) = field.split_once('=') {
            match k {
                "nonce" => nonce = Some(v),
                "cmd" => cmd = Some(v),
                "cwd" => cwd = Some(v),
                _ => {}
            }
        }
    }
    (nonce, cmd, cwd)
}

fn is_alt_screen_csi(params: &[u8], final_byte: u8) -> bool {
    if final_byte != b'h' && final_byte != b'l' {
        return false;
    }
    let Some(rest) = params.strip_prefix(b"?") else {
        return false;
    };
    rest.split(|&b| b == b';')
        .any(|p| matches!(p, b"47" | b"1047" | b"1049"))
}

/// Apply exact head+tail truncation matching [`ActiveBlock`] and `Collet.Reel.capHeadTail`.
#[must_use]
pub fn cap_head_tail(cap: usize, bytes: &[u8]) -> (Vec<u8>, bool) {
    if bytes.len() <= cap {
        return (bytes.to_vec(), false);
    }
    let head_cap = cap / 2;
    let tail_cap = cap.saturating_sub(head_cap);
    let mut out = Vec::with_capacity(cap);
    if let Some(head) = bytes.get(..head_cap) {
        out.extend_from_slice(head);
    }
    let tail_start = bytes.len().saturating_sub(tail_cap);
    if let Some(tail) = bytes.get(tail_start..) {
        out.extend_from_slice(tail);
    }
    (out, true)
}

/// Pure RFC 4648 Base64 decoder accepting both standard (`+/`) and URL-safe (`-_`) alphabets
/// with optional `=` padding, decoding bytes lossily as UTF-8.
#[must_use]
pub fn decode_base64_lossy(input: &str) -> String {
    let mut out = Vec::with_capacity(input.len());
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    for b in input.bytes() {
        if b == b'=' {
            break;
        }
        let Some(val) = decode_b64_digit(b) else {
            continue;
        };
        buf = (buf << 6) | u32::from(val);
        bits = bits.saturating_add(6);
        if bits >= 8 {
            bits = bits.saturating_sub(8);
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

const fn decode_b64_digit(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64_std(s: &str) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let bytes = s.as_bytes();
        let mut out = String::new();
        let mut i = 0;
        while i < bytes.len() {
            let b0 = bytes[i];
            let b1 = if i + 1 < bytes.len() { bytes[i + 1] } else { 0 };
            let b2 = if i + 2 < bytes.len() { bytes[i + 2] } else { 0 };
            let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
            out.push(char::from(TABLE[((n >> 18) & 63) as usize]));
            out.push(char::from(TABLE[((n >> 12) & 63) as usize]));
            if i + 1 < bytes.len() {
                out.push(char::from(TABLE[((n >> 6) & 63) as usize]));
            } else {
                out.push('=');
            }
            if i + 2 < bytes.len() {
                out.push(char::from(TABLE[(n & 63) as usize]));
            } else {
                out.push('=');
            }
            i += 3;
        }
        out
    }

    #[test]
    fn segments_osc133_bel_and_st_enforcing_nonce_and_preserving_sgr() {
        let mut seg = Osc133Segmenter::new("deadbeef");
        let cmd_b64 = b64_std("cargo test");
        let cwd_b64 = b64_std("/workspace/collet");
        let stream = format!(
            "\x1b]133;C;nonce=wrong;cmd={cmd_b64}\x07forged\x1b]133;D;1;nonce=wrong\x07\
             \x1b]133;C;nonce=deadbeef;cmd={cmd_b64};cwd={cwd_b64}\x07\
             \x1b[32mok\x1b[0m\n\
             \x1b]133;D;0;nonce=deadbeef\x1b\\"
        );
        let spans = seg.feed_bytes(stream.as_bytes(), 1000);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].cmd, "cargo test");
        assert_eq!(spans[0].cwd, "/workspace/collet");
        assert_eq!(spans[0].exit, 0);
        assert_eq!(spans[0].bytes, b"\x1b[32mok\x1b[0m\n");
        assert!(!spans[0].truncated);
        assert!(!spans[0].alt_screen_skipped);
    }

    #[test]
    fn excludes_alt_screen_subspans_and_marks_flag() {
        let mut seg = Osc133Segmenter::new("n1");
        let cmd = b64_std("hx file.rs");
        let stream = format!(
            "\x1b]133;C;nonce=n1;cmd={cmd}\x07before\
             \x1b[?1;1049hFULLSCREEN TUI NOISE\x1b[?1049l\
             after\x1b]133;D;0;nonce=n1\x07"
        );
        let spans = seg.feed_bytes(stream.as_bytes(), 42);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].bytes, b"beforeafter");
        assert!(spans[0].alt_screen_skipped);
    }

    #[test]
    fn head_tail_cap_matches_active_block_and_chunk_split_is_invariant() {
        let mut full = Osc133Segmenter::with_limits("k", 128, 8);
        let mut chunked = Osc133Segmenter::with_limits("k", 128, 8);
        let stream = b"\x1b]133;C;nonce=k;cmd=ZWNobw==\x070123456789abcdef\x1b]133;D;7;nonce=k\x07";
        let s1 = full.feed_bytes(stream, 10);
        let mut s2 = Vec::new();
        for ch in stream.chunks(3) {
            s2.extend(chunked.feed_bytes(ch, 10));
        }
        assert_eq!(s1, s2);
        assert_eq!(s1[0].bytes, b"0123cdef");
        assert!(s1[0].truncated);
        assert_eq!(
            cap_head_tail(8, b"0123456789abcdef"),
            (b"0123cdef".to_vec(), true)
        );
    }
}
