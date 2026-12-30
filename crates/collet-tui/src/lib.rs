//! Tier 1 pure presentation & layout kernel crate (RFC-0001 §3.3).

#![forbid(unsafe_code)]

/// Strictly positive viewport height (`>= 1` row).
#[tauten::refined(value >= 1, serde)]
#[tauten::persisted]
pub struct ViewportHeight(u16);

impl ViewportHeight {
    /// Minimum valid 1-row viewport.
    pub const ONE: Self = Self::lit::<1>();
}
