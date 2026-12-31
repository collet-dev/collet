//! Dual-capped FIFO transcript ring (`ReelRing`, RFC-0013 §3, Laws R-III & R-IV).
//!
//! Enforces per-block cap (`4 MiB`), total ring byte cap (`64 MiB`), and max block count
//! (`256`) with strict FIFO eviction, `ignorespace` drop (`0` bytes retained), seal-time
//! ANSI-aware secret redaction, and sticky `degraded` blast-radius isolation.
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use std::collections::VecDeque;

use collet_term::redact::{is_ignorespace_or_empty, redact_ansi_bytes, redact_command};

use crate::schema::{REEL_BLOCK_SCHEMA_V1, ReelBlockV1};
use crate::segmenter::{SealedSpan, cap_head_tail};

/// Maximum retained output bytes per sealed block (`4 MiB`).
pub const MAX_BLOCK_BYTES: usize = 4 * 1024 * 1024;

/// Maximum total retained output bytes across the ring (`64 MiB`).
pub const MAX_TOTAL_BYTES: usize = 64 * 1024 * 1024;

/// Maximum number of retained blocks in one PTY ring (`256`).
pub const MAX_BLOCKS: usize = 256;

/// Dual-cap limits governing a [`ReelRing`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReelRingLimits {
    pub max_block_bytes: usize,
    pub max_total_bytes: usize,
    pub max_blocks: usize,
}

impl ReelRingLimits {
    /// Production RFC-0013 limits (`4 MiB` per block, `64 MiB` total, `256` blocks).
    pub const DEFAULT: Self = Self {
        max_block_bytes: MAX_BLOCK_BYTES,
        max_total_bytes: MAX_TOTAL_BYTES,
        max_blocks: MAX_BLOCKS,
    };
}

impl Default for ReelRingLimits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// One retained transcript block (`reel.block.v1` metadata + redacted output bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReelBlockEntry {
    pub meta: ReelBlockV1,
    pub raw_bytes: Vec<u8>,
}

/// Bounded in-memory transcript ring mirroring the on-`tmpfs` session ring (`7` fields <= 12).
#[derive(Debug, Clone)]
pub struct ReelRing {
    limits: ReelRingLimits,
    entries: VecDeque<ReelBlockEntry>,
    total_bytes: usize,
    next_seq: u64,
    blocks_recorded: u64,
    degraded: bool,
    last_evicted: Vec<u64>,
}

impl Default for ReelRing {
    fn default() -> Self {
        Self::new()
    }
}

impl ReelRing {
    /// Create an empty ring with default RFC-0013 dual-cap limits.
    #[must_use]
    pub const fn new() -> Self {
        Self::with_limits(ReelRingLimits::DEFAULT)
    }

    /// Create an empty ring with custom dual-cap limits.
    #[must_use]
    pub const fn with_limits(limits: ReelRingLimits) -> Self {
        Self {
            limits,
            entries: VecDeque::new(),
            total_bytes: 0,
            next_seq: 0,
            blocks_recorded: 0,
            degraded: false,
            last_evicted: Vec::new(),
        }
    }

    /// Mark this ring sticky-degraded (e.g., after `ENOSPC`/`EACCES`), disabling future recording.
    pub const fn mark_degraded(&mut self) {
        self.degraded = true;
    }

    /// Whether the ring has entered sticky degraded mode.
    #[must_use]
    pub const fn is_degraded(&self) -> bool {
        self.degraded
    }

    /// Current total retained payload bytes across all blocks in the ring.
    #[must_use]
    pub const fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    /// Current number of retained blocks in the ring.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the ring currently holds zero blocks.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Monotonic total count of blocks ever recorded into this ring.
    #[must_use]
    pub const fn blocks_recorded(&self) -> u64 {
        self.blocks_recorded
    }

    /// Iterate over retained blocks in FIFO order (oldest first, newest last).
    pub fn iter(&self) -> impl Iterator<Item = &ReelBlockEntry> {
        self.entries.iter()
    }

    /// Drain sequence numbers evicted by the most recent [`Self::push_sealed`] call
    /// so the edge relay can unlink their `<seq>.raw` files from `tmpfs`.
    pub fn take_evicted_seqs(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.last_evicted)
    }

    /// Seal and insert `span` into the ring, returning the recorded [`ReelBlockEntry`]
    /// and every FIFO-evicted sequence number (or `None` if degraded or dropped by `ignorespace`).
    pub fn push_sealed_evicting(
        &mut self,
        span: SealedSpan,
        rdev: u32,
    ) -> Option<(ReelBlockEntry, Vec<u64>)> {
        self.last_evicted.clear();
        if self.degraded || self.limits.max_blocks == 0 || is_ignorespace_or_empty(&span.cmd) {
            return None;
        }

        let cmd = redact_command(&span.cmd).sanitized;
        let (redacted_body, _count) = redact_ansi_bytes(&span.bytes);
        let eff_block_cap = self.limits.max_block_bytes.min(self.limits.max_total_bytes);
        let (capped_body, cap_truncated) = cap_head_tail(eff_block_cap, &redacted_body);
        let truncated = span.truncated || cap_truncated;
        let new_len = capped_body.len();

        let evicted = self.evict_fifo_for(new_len);
        self.next_seq = self.next_seq.saturating_add(1);
        let seq = self.next_seq;
        self.blocks_recorded = self.blocks_recorded.saturating_add(1);
        self.total_bytes = self.total_bytes.saturating_add(new_len);

        let entry = ReelBlockEntry {
            meta: ReelBlockV1 {
                schema: REEL_BLOCK_SCHEMA_V1.to_string(),
                seq,
                rdev,
                cmd,
                cwd: span.cwd,
                exit: span.exit,
                t0_ms: span.t0_ms,
                t1_ms: span.t1_ms,
                bytes: new_len as u64,
                truncated,
                alt_screen_skipped: span.alt_screen_skipped,
            },
            raw_bytes: capped_body,
        };
        self.entries.push_back(entry.clone());
        self.last_evicted.clone_from(&evicted);
        Some((entry, evicted))
    }

    /// Seal and insert `span` into the ring, returning the recorded [`ReelBlockEntry`].
    /// Evicted sequence numbers are available via [`Self::take_evicted_seqs`].
    pub fn push_sealed(&mut self, span: SealedSpan, rdev: u32) -> Option<ReelBlockEntry> {
        self.push_sealed_evicting(span, rdev)
            .map(|(entry, _)| entry)
    }

    fn evict_fifo_for(&mut self, incoming_len: usize) -> Vec<u64> {
        let mut evicted = Vec::new();
        while !self.entries.is_empty()
            && (self.entries.len() >= self.limits.max_blocks
                || self.total_bytes.saturating_add(incoming_len) > self.limits.max_total_bytes)
        {
            if let Some(old) = self.entries.pop_front() {
                self.total_bytes = self.total_bytes.saturating_sub(old.raw_bytes.len());
                evicted.push(old.meta.seq);
            }
        }
        evicted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_span(cmd: &str, body: &[u8]) -> SealedSpan {
        SealedSpan {
            cmd: cmd.to_string(),
            cwd: "/workspace".to_string(),
            exit: 0,
            t0_ms: 100,
            t1_ms: 200,
            bytes: body.to_vec(),
            truncated: false,
            alt_screen_skipped: false,
        }
    }

    #[test]
    fn ignorespace_empty_and_degraded_drop_cleanly() {
        let mut ring = ReelRing::new();
        assert!(
            ring.push_sealed(mk_span(" secret cmd", b"leaked"), 1)
                .is_none()
        );
        assert!(ring.push_sealed(mk_span("", b"leaked"), 1).is_none());
        assert!(ring.push_sealed(mk_span("\tfoo", b"leaked"), 1).is_none());
        assert_eq!(ring.len(), 0);
        assert_eq!(ring.total_bytes(), 0);

        ring.mark_degraded();
        assert!(ring.is_degraded());
        assert!(ring.push_sealed(mk_span("cargo test", b"ok"), 1).is_none());
        assert_eq!(ring.len(), 0);
    }

    #[test]
    fn redacts_command_and_colored_output_at_seal() {
        let mut ring = ReelRing::new();
        let entry = ring
            .push_sealed(
                mk_span(
                    "export TOKEN=ghp_1234567890abcdef",
                    b"\x1b[32mghp_1234567890abcdef\x1b[0m\n",
                ),
                34819,
            )
            .expect("recorded");
        assert_eq!(entry.meta.cmd, "export TOKEN=<REDACTED>");
        assert_eq!(entry.raw_bytes, b"\x1b[32m<REDACTED>\x1b[0m\n");
        assert_eq!(entry.meta.seq, 1);
    }

    #[test]
    fn dual_cap_fifo_evicts_and_isolates_flood() {
        let mut ring = ReelRing::with_limits(ReelRingLimits {
            max_block_bytes: 8,
            max_total_bytes: 24,
            max_blocks: 4,
        });
        for i in 0..3 {
            let e = ring
                .push_sealed(mk_span(&format!("cmd{i}"), b"12345678"), 1)
                .expect("stored");
            assert_eq!(e.meta.seq, (i + 1) as u64);
        }
        assert_eq!(ring.total_bytes(), 24);

        // Single huge flood block (> max_total_bytes) is capped to 8 bytes and only evicts seq 1!
        let flood = vec![b'X'; 100];
        let (entry, evicted) = ring
            .push_sealed_evicting(mk_span("flood", &flood), 1)
            .expect("flood stored");
        assert_eq!(entry.raw_bytes.len(), 8);
        assert!(entry.meta.truncated);
        assert_eq!(evicted, vec![1]);
        assert_eq!(ring.total_bytes(), 24);
        let seqs: Vec<u64> = ring.iter().map(|e| e.meta.seq).collect();
        assert_eq!(seqs, vec![2, 3, 4]);
    }
}
