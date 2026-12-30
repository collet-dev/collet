//! Sovel `#[tauten::refined]` boundary types for `collet-index` (RFC-0004 §4.2).

/// Clamped half-life bit-shift exponent (`0..=31`).
#[tauten::refined(value <= 31, serde)]
#[tauten::persisted]
pub struct DecayShiftBits(u8);

impl DecayShiftBits {
    /// Zero half-lives elapsed (`0`).
    pub const ZERO: Self = Self::lit::<0>();
    /// Maximum shift exponent (`31`).
    pub const MAX: Self = Self::lit::<31>();

    /// Clamp any raw `u64` half-life count into `0..=31`.
    #[must_use]
    pub const fn clamped_u64(raw: u64) -> Self {
        let bounded = if raw > 31 { 31 } else { raw as u8 };
        match Self::try_new(bounded) {
            Some(v) => v,
            None => Self::MAX,
        }
    }

    /// Return the underlying shift count (`0..=31`).
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        self.0
    }
}

/// Q16.16 fractional decay LUT entry (`32768..=65536`, representing `0.5..=1.0`).
#[tauten::refined(value >= 32768 && value <= 65536, serde)]
#[tauten::persisted]
pub struct DecayLutFactorQ16(u32);

impl DecayLutFactorQ16 {
    /// Exact half (`0.5` in Q16.16).
    pub const HALF: Self = Self::lit::<32_768>();
    /// Exact unit (`1.0` in Q16.16).
    pub const ONE: Self = Self::lit::<65_536>();

    /// Clamp any raw `u32` into `32768..=65536`.
    #[must_use]
    pub const fn clamped(raw: u32) -> Self {
        let bounded = if raw < 32_768 {
            32_768
        } else if raw > 65_536 {
            65_536
        } else {
            raw
        };
        match Self::try_new(bounded) {
            Some(v) => v,
            None => Self::HALF,
        }
    }

    /// Return the underlying Q16.16 factor (`32768..=65536`).
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        self.0
    }
}

/// Terminal column budget for prompt line-1 fitting (`16..=2048` cols).
#[tauten::refined(value >= 16 && value <= 2048, serde)]
#[tauten::persisted]
pub struct PromptBudgetCols(u16);

impl PromptBudgetCols {
    /// Minimum supported prompt budget (`16` columns).
    pub const MIN: Self = Self::lit::<16>();
    /// Standard default terminal width (`80` columns).
    pub const DEFAULT: Self = Self::lit::<80>();
    /// Maximum supported prompt budget (`2048` columns).
    pub const MAX: Self = Self::lit::<2048>();

    /// Clamp any raw `u16` into `16..=2048`.
    #[must_use]
    pub const fn clamped(raw: u16) -> Self {
        let bounded = if raw < 16 {
            16
        } else if raw > 2048 {
            2048
        } else {
            raw
        };
        match Self::try_new(bounded) {
            Some(v) => v,
            None => Self::MIN,
        }
    }

    /// Return the underlying column budget (`16..=2048`).
    #[must_use]
    pub const fn as_u16(self) -> u16 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decay_refinements_enforce_exact_bounds() {
        assert_eq!(DecayShiftBits::clamped_u64(0).as_u8(), 0);
        assert_eq!(DecayShiftBits::clamped_u64(31).as_u8(), 31);
        assert_eq!(DecayShiftBits::clamped_u64(999).as_u8(), 31);
        assert!(DecayShiftBits::try_new(32).is_none());

        assert_eq!(DecayLutFactorQ16::clamped(0).as_u32(), 32_768);
        assert_eq!(DecayLutFactorQ16::clamped(65_536).as_u32(), 65_536);
        assert_eq!(DecayLutFactorQ16::clamped(70_000).as_u32(), 65_536);
        assert!(DecayLutFactorQ16::try_new(32_767).is_none());
        assert!(DecayLutFactorQ16::try_new(65_537).is_none());

        assert_eq!(PromptBudgetCols::clamped(0).as_u16(), 16);
        assert_eq!(PromptBudgetCols::clamped(80).as_u16(), 80);
        assert_eq!(PromptBudgetCols::clamped(9999).as_u16(), 2048);
        assert!(PromptBudgetCols::try_new(15).is_none());
        assert!(PromptBudgetCols::try_new(2049).is_none());
    }
}
