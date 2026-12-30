//! Tier 0 pure terminal foundation crate (RFC-0001 §3.1).

#![forbid(unsafe_code)]

/// Bounded tab-stop width (`1..=16`).
#[tauten::refined(value >= 1 && value <= 16, serde)]
#[tauten::persisted]
pub struct TabWidth(u8);

impl TabWidth {
    /// Default 4-column tab stop.
    pub const DEFAULT: Self = Self::lit::<4>();
}
