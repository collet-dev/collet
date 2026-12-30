//! Pure-integer Q16.16 half-life frecency decay, locality boost, and total ranking
//! (RFC-0004 §2.2.4, §2.2.6, Law III).
//!
//! Zero IEEE-754 floats (`f32`/`f64`): uses an exact 16-entry dyadic LUT + clamped
//! bit-shift over a 7-day half-life (`604_800_000 ms`).

use core::cmp::Ordering;

use crate::types::{DecayLutFactorQ16, DecayShiftBits};

/// 7-day half-life in milliseconds (`7 * 86_400 * 1_000`).
pub const HALF_LIFE_MS: u64 = 604_800_000;

/// Exact `1.0` in Q16.16 fixed-point representation.
pub const ONE_Q16: u64 = 65_536;

/// Saturation ceiling (`10_000.0` in Q16.16) preventing unbounded score growth.
pub const F_MAX_Q16: u64 = 65_536 * 10_000;

/// Monotone decreasing 16-entry LUT for `round(65536 * 2^(-k/16))`, `k in 0..=15`.
pub const DECAY_LUT_16: [u32; 16] = [
    65_536, 62_757, 60_097, 57_549, 55_109, 52_773, 50_535, 48_393, 46_341, 44_376, 42_495, 40_693,
    38_968, 37_316, 35_734, 34_219,
];

/// Current shell locality context used to boost CWD / repo / grove matches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalityCtx {
    pub cwd: String,
    pub repo_root: String,
    pub grove_id: String,
}

/// Candidate metadata scored for `Ctrl-R` history ranking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankInput<'a> {
    pub cmd_text: &'a str,
    pub fuzzy_pts: u32,
    pub frecency_q16: u64,
    pub dt_ms: u64,
    pub last_seen_unix_ms: u64,
    pub last_exit_code: i32,
    pub last_cwd: &'a str,
    pub last_repo_root: &'a str,
    pub last_grove_id: &'a str,
}

/// Ranked candidate key with deterministic total tie-breaking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CandidateRankKey<'a> {
    pub rank_score: u64,
    pub last_seen_unix_ms: u64,
    pub cmd_text: &'a str,
}

/// Lookup the refined Q16.16 LUT entry for fractional slot `k` (`0..=15`).
#[must_use]
pub const fn lut_factor(slot: usize) -> DecayLutFactorQ16 {
    let raw = match slot {
        0 => 65_536,
        1 => 62_757,
        2 => 60_097,
        3 => 57_549,
        4 => 55_109,
        5 => 52_773,
        6 => 50_535,
        7 => 48_393,
        8 => 46_341,
        9 => 44_376,
        10 => 42_495,
        11 => 40_693,
        12 => 38_968,
        13 => 37_316,
        14 => 35_734,
        _ => 34_219,
    };
    DecayLutFactorQ16::clamped(raw)
}

/// Pure-integer Q16.16 decay factor `decay_q16(dt_ms) in 0..=65536`.
///
/// Globally antitone: `dt1 <= dt2 ==> decay_q16(dt2) <= decay_q16(dt1)`,
/// and exact unit at zero elapsed time: `decay_q16(0) == 65536`.
#[must_use]
pub const fn decay_q16(dt_ms: u64) -> u32 {
    let q = dt_ms / HALF_LIFE_MS;
    let rem = dt_ms % HALF_LIFE_MS;
    let shift = DecayShiftBits::clamped_u64(q);
    let slot = ((rem as u128 * 16) / (HALF_LIFE_MS as u128)) as usize;
    lut_factor(slot).as_u32() >> shift.as_u8()
}

/// Apply half-life decay to `f_old` over elapsed `dt_ms`, clamped to `F_MAX_Q16`.
#[must_use]
pub const fn decay_frecency(f_old: u64, dt_ms: u64) -> u64 {
    let clamped_old = if f_old > F_MAX_Q16 { F_MAX_Q16 } else { f_old };
    let factor = decay_q16(dt_ms) as u128;
    ((clamped_old as u128 * factor) >> 16) as u64
}

/// Update frecency on a new execution after `dt_ms`: `min(decay(f_old, dt) + 65536, F_MAX_Q16)`.
#[must_use]
pub const fn step_frecency(f_old: u64, dt_ms: u64) -> u64 {
    let decayed = decay_frecency(f_old, dt_ms);
    let added = decayed.saturating_add(ONE_Q16);
    if added > F_MAX_Q16 { F_MAX_Q16 } else { added }
}

/// Monotone pure-integer Q8 fixed-point approximation to `256 * log2(val)`.
#[must_use]
pub const fn ilog2_q8(val: u64) -> u64 {
    if val == 0 {
        return 0;
    }
    let msb = 63 - val.leading_zeros();
    let frac = if msb >= 8 {
        (val >> (msb - 8)) & 0xFF
    } else {
        (val << (8 - msb)) & 0xFF
    };
    ((msb as u64) << 8) | frac
}

/// Locality weight (`+320` exact CWD, `+160` same repo, `+80` ancestor/child dir, else `0`).
#[must_use]
pub fn locality_bonus(last_cwd: &str, last_repo_root: &str, ctx: &LocalityCtx) -> u64 {
    if !ctx.cwd.is_empty() && last_cwd == ctx.cwd {
        return 320;
    }
    if !ctx.repo_root.is_empty() && last_repo_root == ctx.repo_root {
        return 160;
    }
    if !ctx.cwd.is_empty()
        && !last_cwd.is_empty()
        && (is_path_prefix(&ctx.cwd, last_cwd) || is_path_prefix(last_cwd, &ctx.cwd))
    {
        return 80;
    }
    0
}

fn is_path_prefix(prefix: &str, path: &str) -> bool {
    if let Some(rest) = path.strip_prefix(prefix) {
        return rest.is_empty() || rest.starts_with('/') || prefix.ends_with('/');
    }
    false
}

/// Compute composite history rank score combining fuzzy points, decayed frecency,
/// locality, grove affinity, and exit-zero bonus.
#[must_use]
pub fn rank_candidate_score(input: &RankInput<'_>, ctx: &LocalityCtx) -> u64 {
    let f_decayed = decay_frecency(input.frecency_q16, input.dt_ms);
    let fuzzy_term = u64::from(input.fuzzy_pts).saturating_mul(64);
    let frec_term = ilog2_q8(f_decayed).saturating_mul(8);
    let w_loc = locality_bonus(input.last_cwd, input.last_repo_root, ctx);
    let w_grove = if !ctx.grove_id.is_empty() && input.last_grove_id == ctx.grove_id {
        64
    } else {
        0
    };
    let w_ok = if input.last_exit_code == 0 { 48 } else { 0 };
    fuzzy_term
        .saturating_add(frec_term)
        .saturating_add(w_loc)
        .saturating_add(w_grove)
        .saturating_add(w_ok)
}

/// Deterministic strict total ordering for history candidates:
/// `(rank_score DESC, last_seen_unix_ms DESC, cmd_len ASC, cmd_bytes ASC)`.
#[must_use]
pub fn compare_candidates(a: &CandidateRankKey<'_>, b: &CandidateRankKey<'_>) -> Ordering {
    b.rank_score
        .cmp(&a.rank_score)
        .then_with(|| b.last_seen_unix_ms.cmp(&a.last_seen_unix_ms))
        .then_with(|| a.cmd_text.len().cmp(&b.cmd_text.len()))
        .then_with(|| a.cmd_text.as_bytes().cmp(b.cmd_text.as_bytes()))
}

/// Score a directory path for `stride jump` (`z` / `zi`) against ordered query terms.
///
/// Returns `None` if any query term fails to appear in order (case-smart), or `Some(score)`
/// combining decayed frecency with a `+24` bonus when the final term matches the basename.
#[must_use]
pub fn score_directory_jump(
    query_terms: &[&str],
    dir_path: &str,
    frecency_q16: u64,
    dt_ms: u64,
) -> Option<u64> {
    let mut cursor: usize = 0;
    for term in query_terms {
        if term.is_empty() {
            continue;
        }
        let haystack = dir_path.get(cursor..)?;
        let found = find_smart_case(haystack, term)?;
        cursor = cursor.saturating_add(found).saturating_add(term.len());
    }
    let f_decayed = decay_frecency(frecency_q16, dt_ms);
    let mut score = ilog2_q8(f_decayed).saturating_mul(8);
    if let Some(last_term) = query_terms.iter().rev().find(|t| !t.is_empty()) {
        let basename = dir_path
            .rsplit('/')
            .find(|seg| !seg.is_empty())
            .unwrap_or("");
        if find_smart_case(basename, last_term).is_some() {
            score = score.saturating_add(24);
        }
    }
    Some(score)
}

fn find_smart_case(haystack: &str, needle: &str) -> Option<usize> {
    let case_sensitive = needle.bytes().any(|b| b.is_ascii_uppercase());
    if case_sensitive {
        return haystack.find(needle);
    }
    let h_lower = haystack.to_ascii_lowercase();
    let n_lower = needle.to_ascii_lowercase();
    h_lower.find(&n_lower)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decay_q16_is_unit_at_zero_and_antitone_across_half_life_boundaries() {
        assert_eq!(decay_q16(0), 65_536);
        assert_eq!(decay_q16(HALF_LIFE_MS), 32_768);
        assert_eq!(decay_q16(HALF_LIFE_MS * 2), 16_384);
        assert_eq!(decay_q16(HALF_LIFE_MS * 17), 0);

        let samples = [
            0,
            1,
            HALF_LIFE_MS / 16 - 1,
            HALF_LIFE_MS / 16,
            HALF_LIFE_MS - 1,
            HALF_LIFE_MS,
            HALF_LIFE_MS + 1,
            HALF_LIFE_MS * 3 - 1,
            HALF_LIFE_MS * 3,
            HALF_LIFE_MS * 32,
        ];
        for pair in samples.windows(2) {
            let a = pair[0];
            let b = pair[1];
            assert!(decay_q16(b) <= decay_q16(a), "not antitone: {a} -> {b}");
        }
    }

    #[test]
    fn step_frecency_strictly_increases_below_cap_and_clamps_at_fmax() {
        assert_eq!(step_frecency(0, 0), ONE_Q16);
        assert!(step_frecency(ONE_Q16, 1000) > decay_frecency(ONE_Q16, 1000));
        assert_eq!(step_frecency(F_MAX_Q16, 0), F_MAX_Q16);
    }

    #[test]
    fn directory_jump_rewards_basename_match() {
        let base = score_directory_jump(&["collet"], "/home/t/workspace/collet", ONE_Q16, 0)
            .expect("matches");
        let mid =
            score_directory_jump(&["collet"], "/home/t/collet/sub", ONE_Q16, 0).expect("matches");
        assert_eq!(base, mid + 24);
        assert!(score_directory_jump(&["Collet"], "/home/t/collet", ONE_Q16, 0).is_none());
    }
}
