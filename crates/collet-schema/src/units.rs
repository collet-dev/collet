//! Integer-only wire quantity newtypes prohibiting IEEE-754 floats on the wire (RFC-0001 §3.2).

use serde::{Deserialize, Serialize};

/// Bounded basis points (`0..=10_000`, where `10_000 = 100.00%`).
#[tauten::refined(value <= 10_000, serde)]
#[tauten::persisted]
pub struct BasisPoints(u32);

impl BasisPoints {
    /// `0.00%` (`0` bps).
    pub const ZERO: Self = Self::lit::<0>();
    /// `100.00%` (`10_000` bps).
    pub const FULL: Self = Self::lit::<10_000>();

    /// Clamp any raw `u32` into `0..=10_000`.
    #[must_use]
    pub const fn clamped(raw: u32) -> Self {
        let bounded = if raw > 10_000 { 10_000 } else { raw };
        match Self::try_new(bounded) {
            Some(v) => v,
            None => Self::FULL,
        }
    }

    /// Compute a clamped basis-point ratio `floor(num * 10_000 / den)` (`0` if `den == 0`).
    #[must_use]
    pub const fn from_ratio(num: u64, den: u64) -> Self {
        if den == 0 {
            return Self::ZERO;
        }
        let capped = if num > den { den } else { num };
        let bps = (capped as u128 * 10_000u128) / (den as u128);
        Self::clamped(bps as u32)
    }

    /// Return the underlying basis-point count (`0..=10_000`).
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        self.0
    }
}

/// Strictly positive monotonic wire schema version (`>= 1`).
#[tauten::refined(value >= 1, serde)]
#[tauten::persisted]
pub struct SchemaVersion(u32);

impl SchemaVersion {
    /// Schema version `1`.
    pub const V1: Self = Self::lit::<1>();

    /// Clamp any raw `u32` to at least `1`.
    #[must_use]
    pub const fn clamped(raw: u32) -> Self {
        let bounded = if raw < 1 { 1 } else { raw };
        match Self::try_new(bounded) {
            Some(v) => v,
            None => Self::V1,
        }
    }

    /// Return the underlying positive version integer.
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        self.0
    }
}

/// Integer duration in microseconds (`_us`).
#[tauten::persisted]
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Micros(pub u64);

impl Micros {
    /// Construct from microseconds.
    #[must_use]
    pub const fn new(us: u64) -> Self {
        Self(us)
    }

    /// Return underlying microseconds.
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0
    }

    /// Saturating addition.
    #[must_use]
    pub const fn saturating_add(self, rhs: Self) -> Self {
        Self(self.0.saturating_add(rhs.0))
    }

    /// Saturating subtraction.
    #[must_use]
    pub const fn saturating_sub(self, rhs: Self) -> Self {
        Self(self.0.saturating_sub(rhs.0))
    }
}

/// Integer duration or Unix epoch timestamp in milliseconds (`_ms`).
#[tauten::persisted]
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Millis(pub u64);

impl Millis {
    /// Construct from milliseconds.
    #[must_use]
    pub const fn new(ms: u64) -> Self {
        Self(ms)
    }

    /// Return underlying milliseconds.
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0
    }

    /// Saturating addition.
    #[must_use]
    pub const fn saturating_add(self, rhs: Self) -> Self {
        Self(self.0.saturating_add(rhs.0))
    }

    /// Saturating subtraction.
    #[must_use]
    pub const fn saturating_sub(self, rhs: Self) -> Self {
        Self(self.0.saturating_sub(rhs.0))
    }
}

/// Integer byte count (`_bytes`).
#[tauten::persisted]
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct ByteCount(pub u64);

impl ByteCount {
    /// Construct from byte count.
    #[must_use]
    pub const fn new(bytes: u64) -> Self {
        Self(bytes)
    }

    /// Return underlying byte count.
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0
    }

    /// Saturating addition.
    #[must_use]
    pub const fn saturating_add(self, rhs: Self) -> Self {
        Self(self.0.saturating_add(rhs.0))
    }

    /// Saturating subtraction.
    #[must_use]
    pub const fn saturating_sub(self, rhs: Self) -> Self {
        Self(self.0.saturating_sub(rhs.0))
    }
}
