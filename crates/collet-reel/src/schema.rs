//! Persisted wire schemas & Sovel `#[tauten::refined]` types for `reel` (RFC-0013 §4).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, `#[tauten::persisted]`-locked.

use serde::{Deserialize, Serialize};

/// Canonical schema identifier for `reel.block.v1` JSONL records.
pub const REEL_BLOCK_SCHEMA_V1: &str = "reel.block.v1";

/// Canonical schema identifier for `reel.stats.v1` telemetry records.
pub const REEL_STATS_SCHEMA_V1: &str = "reel.stats.v1";

/// Bounded 1-based reverse block offset (`1..=256`) for `reel last -n K` / `reel out -K`.
#[tauten::refined(value >= 1 && value <= 256, serde)]
#[tauten::persisted]
pub struct BlockQueryNth(u16);

impl BlockQueryNth {
    /// Most recent block (`1`).
    pub const ONE: Self = Self::lit::<1>();
    /// Maximum supported reverse offset (`256`).
    pub const MAX: Self = Self::lit::<256>();

    /// Clamp any raw `u16` offset into `1..=256`.
    #[must_use]
    pub const fn clamped(raw: u16) -> Self {
        let bounded = if raw < 1 {
            1
        } else if raw > 256 {
            256
        } else {
            raw
        };
        match Self::try_new(bounded) {
            Some(v) => v,
            None => Self::ONE,
        }
    }

    /// Return the underlying 1-based offset (`1..=256`).
    #[must_use]
    pub const fn as_u16(self) -> u16 {
        self.0
    }

    /// Return the underlying 1-based offset as `usize`.
    #[must_use]
    pub const fn as_usize(self) -> usize {
        self.0 as usize
    }
}

/// Canonical `reel.block.v1` transcript metadata record (`11` fields <= 12).
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReelBlockV1 {
    pub schema: String,
    pub seq: u64,
    pub rdev: u32,
    pub cmd: String,
    pub cwd: String,
    pub exit: i32,
    pub t0_ms: u64,
    pub t1_ms: u64,
    pub bytes: u64,
    pub truncated: bool,
    pub alt_screen_skipped: bool,
}

/// Lightweight per-PTY relay telemetry (`5` fields <= 12) read by `stride doctor`.
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReelStatsV1 {
    pub schema: String,
    pub tty_nr: u32,
    pub blocks_recorded: u64,
    pub queries_served: u64,
    pub total_bytes: u64,
}

impl ReelStatsV1 {
    /// Construct initial zeroed telemetry for a PTY device number.
    #[must_use]
    pub fn new(tty_nr: u32) -> Self {
        Self {
            schema: REEL_STATS_SCHEMA_V1.to_string(),
            tty_nr,
            blocks_recorded: 0,
            queries_served: 0,
            total_bytes: 0,
        }
    }
}

/// Session identity descriptor for a live `reel exec` PTY relay (`3` fields <= 12).
#[tauten::persisted]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReelSessionV1 {
    pub relay_pid: u32,
    pub tty_nr: u32,
    pub start_ticks: u64,
}

impl ReelSessionV1 {
    /// Canonical session directory key (`<tty_nr>-<start_ticks>`).
    #[must_use]
    pub fn key(&self) -> String {
        format!("{}-{}", self.tty_nr, self.start_ticks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_query_nth_bounds_and_serde() {
        assert_eq!(BlockQueryNth::ONE.as_u16(), 1);
        assert_eq!(BlockQueryNth::clamped(0).as_u16(), 1);
        assert_eq!(BlockQueryNth::clamped(1).as_u16(), 1);
        assert_eq!(BlockQueryNth::clamped(256).as_u16(), 256);
        assert_eq!(BlockQueryNth::clamped(999).as_u16(), 256);
        assert!(BlockQueryNth::try_new(0).is_none());
        assert!(BlockQueryNth::try_new(257).is_none());

        let json = serde_json::to_string(&BlockQueryNth::clamped(42)).expect("serialize");
        let back: BlockQueryNth = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.as_u16(), 42);
    }

    #[test]
    fn persisted_structs_roundtrip_json() {
        let block = ReelBlockV1 {
            schema: REEL_BLOCK_SCHEMA_V1.to_string(),
            seq: 42,
            rdev: 34819,
            cmd: "cargo test".to_string(),
            cwd: "/workspace/collet".to_string(),
            exit: 101,
            t0_ms: 1_798_699_520_000,
            t1_ms: 1_798_699_523_410,
            bytes: 18_420,
            truncated: false,
            alt_screen_skipped: false,
        };
        let b_json = serde_json::to_string(&block).expect("serialize block");
        let b_back: ReelBlockV1 = serde_json::from_str(&b_json).expect("deserialize block");
        assert_eq!(b_back, block);

        let stats = ReelStatsV1::new(34819);
        let s_json = serde_json::to_string(&stats).expect("serialize stats");
        let s_back: ReelStatsV1 = serde_json::from_str(&s_json).expect("deserialize stats");
        assert_eq!(s_back, stats);

        let sess = ReelSessionV1 {
            relay_pid: 1234,
            tty_nr: 34819,
            start_ticks: 987_654,
        };
        assert_eq!(sess.key(), "34819-987654");
        let se_json = serde_json::to_string(&sess).expect("serialize session");
        let se_back: ReelSessionV1 = serde_json::from_str(&se_json).expect("deserialize session");
        assert_eq!(se_back, sess);
    }
}
