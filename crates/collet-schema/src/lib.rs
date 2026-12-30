//! Tier 0 pure schema-locked `--json` / `--jsonl` contract crate (RFC-0001 §3.2).

#![forbid(unsafe_code)]

/// Bounded basis points (`0..=10_000`, where `10_000 = 100.00%`).
#[tauten::refined(value <= 10_000, serde)]
#[tauten::persisted]
pub struct BasisPoints(u32);

impl BasisPoints {
    /// Zero basis points (`0.00%`).
    pub const ZERO: Self = Self::lit::<0>();
    /// Full scale (`100.00%`).
    pub const FULL: Self = Self::lit::<10_000>();
}
