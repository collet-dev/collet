//! Smart-case subsequence prefilter and integer Smith-Waterman-Gotoh affine-gap
//! fuzzy scorer (RFC-0004 §2.2.3, Law IV).
//!
//! 100% pure integer (`i32` / `u32`, zero IEEE-754 floats), zero panics, zero slice indexing.

/// Base score awarded for every matched character.
pub const S_MATCH: i32 = 16;
/// Affine gap-open penalty.
pub const P_OPEN: i32 = 3;
/// Affine gap-extend penalty.
pub const P_EXT: i32 = 1;
/// Exact-case match bonus.
pub const B_EXACT_CASE: i32 = 2;
/// Minimum consecutive-match carry bonus.
pub const B_CONSEC_MIN: i32 = 4;

const MAX_DP_QUERY: usize = 64;
const MAX_DP_WINDOW: usize = 512;
const NEG_INF: i32 = -1_000_000;

/// Successful fuzzy alignment score and matched byte offsets in the candidate string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzyMatch {
    pub score: u32,
    pub positions: Vec<usize>,
}

/// Returns `true` iff query character `q` matches candidate character `c` under smart-case.
///
/// Uppercase ASCII query bytes require exact match; lowercase ASCII query bytes match
/// either uppercase or lowercase candidate bytes.
#[must_use]
pub const fn smart_case_byte_eq(q: u8, c: u8) -> bool {
    if q.is_ascii_uppercase() {
        q == c
    } else if q.is_ascii_lowercase() {
        q == c.to_ascii_lowercase()
    } else {
        q == c
    }
}

/// Word / delimiter boundary bonus for candidate byte `cur` preceded by `prev`.
#[must_use]
pub const fn boundary_bonus(prev: Option<u8>, cur: u8) -> i32 {
    match prev {
        None => 12,
        Some(b'/' | b' ' | b'\t' | b'\n') => 10,
        Some(b'-' | b'_' | b'.' | b':' | b'=') => 8,
        Some(p) => {
            if (p.is_ascii_lowercase() && cur.is_ascii_uppercase())
                || (p.is_ascii_alphabetic() && cur.is_ascii_digit())
            {
                6
            } else {
                0
            }
        }
    }
}

/// $O(n)$ smart-case subsequence prefilter returning tight `(first_match, last_match)` bounds.
///
/// Returns `Some((0, 0))` for an empty query, `None` when `query` is not a smart-case
/// subsequence of `cand`.
#[must_use]
pub fn subsequence_window(query: &[u8], cand: &[u8]) -> Option<(usize, usize)> {
    if query.is_empty() {
        return Some((0, 0));
    }
    let first = find_first_subseq_start(query, cand)?;
    let last = find_last_subseq_end(query, cand, first);
    Some((first, last))
}

fn find_first_subseq_start(query: &[u8], cand: &[u8]) -> Option<usize> {
    let mut qi: usize = 0;
    let mut first_match: Option<usize> = None;
    for (ci, &cb) in cand.iter().enumerate() {
        let &qb = query.get(qi)?;
        if smart_case_byte_eq(qb, cb) {
            first_match.get_or_insert(ci);
            qi = qi.saturating_add(1);
            if qi == query.len() {
                return first_match;
            }
        }
    }
    None
}

fn find_last_subseq_end(query: &[u8], cand: &[u8], first: usize) -> usize {
    let mut rqi = query.len();
    let mut last_match = first;
    for (ci, &cb) in cand.iter().enumerate().rev() {
        if ci < first {
            break;
        }
        let next_idx = rqi.saturating_sub(1);
        let Some(&qb) = query.get(next_idx) else {
            break;
        };
        if smart_case_byte_eq(qb, cb) {
            if rqi == query.len() {
                last_match = ci;
            }
            rqi = next_idx;
            if rqi == 0 {
                break;
            }
        }
    }
    last_match
}

/// Compute integer Smith-Waterman-Gotoh affine-gap score and matched byte positions
/// for a single non-empty query token against `cand`.
#[must_use]
pub fn score_single(query: &str, cand: &str) -> Option<FuzzyMatch> {
    let qb = query.as_bytes();
    let cb = cand.as_bytes();
    if qb.is_empty() {
        return Some(FuzzyMatch {
            score: 0,
            positions: Vec::new(),
        });
    }
    let (win_lo, win_hi) = subsequence_window(qb, cb)?;
    let win_len = win_hi.saturating_sub(win_lo).saturating_add(1);
    if qb.len() > MAX_DP_QUERY || win_len > MAX_DP_WINDOW {
        return Some(greedy_score(qb, cb, win_lo));
    }
    dp_score_window(qb, cb, win_lo, win_len)
}

#[derive(Debug, Clone, Copy)]
struct CellState {
    m_score: i32,
    run_bonus: i32,
    g_score: i32,
    from_match: bool,
}

fn dp_score_window(qb: &[u8], cb: &[u8], win_lo: usize, win_len: usize) -> Option<FuzzyMatch> {
    let m = qb.len();
    let mut table: Vec<CellState> = Vec::with_capacity(m.saturating_mul(win_len));
    let init = CellState {
        m_score: NEG_INF,
        run_bonus: 0,
        g_score: NEG_INF,
        from_match: false,
    };
    table.resize(m.saturating_mul(win_len), init);

    for i in 0..m {
        let q = qb.get(i).copied()?;
        let row_off = i.saturating_mul(win_len);
        let prev_row_off = i.saturating_sub(1).saturating_mul(win_len);
        for j in 0..win_len {
            let abs_c = win_lo.saturating_add(j);
            let c = cb.get(abs_c).copied()?;
            let prev_c = abs_c.checked_sub(1).and_then(|k| cb.get(k).copied());
            let b_bonus = boundary_bonus(prev_c, c);

            let g_score = compute_gap_score(&table, row_off, j);
            let (m_score, run_bonus, from_match) = if smart_case_byte_eq(q, c) {
                compute_match_score(i, j, q, c, b_bonus, &table, prev_row_off)
            } else {
                (NEG_INF, 0, false)
            };
            if let Some(cell) = table.get_mut(row_off.saturating_add(j)) {
                *cell = CellState {
                    m_score,
                    run_bonus,
                    g_score,
                    from_match,
                };
            }
        }
    }

    reconstruct_best(&table, m, win_lo, win_len)
}

fn compute_gap_score(table: &[CellState], row_off: usize, j: usize) -> i32 {
    let Some(prev_j) = j.checked_sub(1) else {
        return NEG_INF;
    };
    let Some(left) = table.get(row_off.saturating_add(prev_j)) else {
        return NEG_INF;
    };
    let open = if left.m_score > NEG_INF / 2 {
        left.m_score.saturating_sub(P_OPEN)
    } else {
        NEG_INF
    };
    let ext = if left.g_score > NEG_INF / 2 {
        left.g_score.saturating_sub(P_EXT)
    } else {
        NEG_INF
    };
    if open >= ext { open } else { ext }
}

fn compute_match_score(
    i: usize,
    j: usize,
    q: u8,
    c: u8,
    b_bonus: i32,
    table: &[CellState],
    prev_row_off: usize,
) -> (i32, i32, bool) {
    let exact = if q == c { B_EXACT_CASE } else { 0 };
    if i == 0 {
        let sc = S_MATCH.saturating_add(b_bonus).saturating_add(exact);
        return (sc, b_bonus, false);
    }
    let Some(prev_j) = j.checked_sub(1) else {
        return (NEG_INF, 0, false);
    };
    let Some(diag) = table.get(prev_row_off.saturating_add(prev_j)) else {
        return (NEG_INF, 0, false);
    };
    let carry = if diag.run_bonus > B_CONSEC_MIN {
        diag.run_bonus
    } else {
        B_CONSEC_MIN
    };
    let best_consec_bonus = if b_bonus > carry { b_bonus } else { carry };
    let via_match = if diag.m_score > NEG_INF / 2 {
        diag.m_score
            .saturating_add(S_MATCH)
            .saturating_add(best_consec_bonus)
            .saturating_add(exact)
    } else {
        NEG_INF
    };
    let via_gap = if diag.g_score > NEG_INF / 2 {
        diag.g_score
            .saturating_add(S_MATCH)
            .saturating_add(b_bonus)
            .saturating_add(exact)
    } else {
        NEG_INF
    };
    if via_match <= NEG_INF / 2 && via_gap <= NEG_INF / 2 {
        return (NEG_INF, 0, false);
    }
    if via_match >= via_gap {
        (via_match, best_consec_bonus, true)
    } else {
        (via_gap, b_bonus, false)
    }
}

fn reconstruct_best(
    table: &[CellState],
    m: usize,
    win_lo: usize,
    win_len: usize,
) -> Option<FuzzyMatch> {
    let last_row = m.saturating_sub(1).saturating_mul(win_len);
    let mut best_score = NEG_INF;
    let mut best_j: Option<usize> = None;
    for j in 0..win_len {
        let cell = table.get(last_row.saturating_add(j))?;
        if cell.m_score > best_score {
            best_score = cell.m_score;
            best_j = Some(j);
        }
    }
    let mut cur_j = best_j?;
    if best_score <= NEG_INF / 2 {
        return None;
    }
    let mut positions = Vec::with_capacity(m);
    let mut cur_i = m.saturating_sub(1);
    loop {
        positions.push(win_lo.saturating_add(cur_j));
        if cur_i == 0 {
            break;
        }
        let cell = table.get(cur_i.saturating_mul(win_len).saturating_add(cur_j))?;
        let prev_i = cur_i.saturating_sub(1);
        if cell.from_match {
            cur_j = cur_j.saturating_sub(1);
        } else {
            cur_j = find_best_prev_match(table, prev_i, win_len, cur_j)?;
        }
        cur_i = prev_i;
    }
    positions.reverse();
    let score = u32::try_from(best_score.max(0)).unwrap_or(0);
    Some(FuzzyMatch { score, positions })
}

fn find_best_prev_match(
    table: &[CellState],
    prev_i: usize,
    win_len: usize,
    cur_j: usize,
) -> Option<usize> {
    let prev_row = prev_i.saturating_mul(win_len);
    let mut best_k = None;
    let mut best_val = NEG_INF;
    let mut k = cur_j.saturating_sub(1);
    loop {
        let cell = table.get(prev_row.saturating_add(k))?;
        if cell.m_score > NEG_INF / 2 {
            let gap = cur_j.saturating_sub(k).saturating_sub(1);
            let pen = if gap == 0 {
                0
            } else {
                P_OPEN.saturating_add(
                    i32::try_from(gap.saturating_sub(1))
                        .unwrap_or(10_000)
                        .saturating_mul(P_EXT),
                )
            };
            let cand_val = cell.m_score.saturating_sub(pen);
            if cand_val > best_val {
                best_val = cand_val;
                best_k = Some(k);
            }
        }
        if k == 0 {
            break;
        }
        k = k.saturating_sub(1);
    }
    best_k
}

fn greedy_score(qb: &[u8], cb: &[u8], start: usize) -> FuzzyMatch {
    let mut positions = Vec::with_capacity(qb.len());
    let mut qi: usize = 0;
    let mut total: i32 = 0;
    let mut prev_match: Option<usize> = None;
    for (ci, &c) in cb.iter().enumerate().skip(start) {
        let Some(&q) = qb.get(qi) else {
            break;
        };
        if smart_case_byte_eq(q, c) {
            let prev_c = ci.checked_sub(1).and_then(|k| cb.get(k).copied());
            let b_bonus = boundary_bonus(prev_c, c);
            let exact = if q == c { B_EXACT_CASE } else { 0 };
            total = total
                .saturating_add(S_MATCH)
                .saturating_add(b_bonus)
                .saturating_add(exact);
            if let Some(pm) = prev_match {
                let gap = ci.saturating_sub(pm).saturating_sub(1);
                if gap > 0 {
                    let pen = P_OPEN.saturating_add(
                        i32::try_from(gap.saturating_sub(1))
                            .unwrap_or(10_000)
                            .saturating_mul(P_EXT),
                    );
                    total = total.saturating_sub(pen);
                } else {
                    total = total.saturating_add(B_CONSEC_MIN);
                }
            }
            prev_match = Some(ci);
            positions.push(ci);
            qi = qi.saturating_add(1);
        }
    }
    FuzzyMatch {
        score: u32::try_from(total.max(0)).unwrap_or(0),
        positions,
    }
}

/// Evaluate a conjunctive multi-token query (`AND` over whitespace-separated atoms):
/// - `!term`: excluded if smart-case substring matches
/// - `^term`: anchored smart-case prefix match
/// - `term$`: anchored smart-case suffix match
/// - `term`: Smith-Waterman-Gotoh fuzzy match
#[must_use]
pub fn eval_query(query: &str, cand: &str) -> Option<FuzzyMatch> {
    let mut total_score: u32 = 0;
    let mut all_positions: Vec<usize> = Vec::new();
    for atom in query.split_ascii_whitespace() {
        if let Some(neg) = atom.strip_prefix('!') {
            if !neg.is_empty() && contains_smart_case(cand, neg) {
                return None;
            }
            continue;
        }
        if let Some(pref) = atom.strip_prefix('^') {
            let m = match_anchored_prefix(pref, cand)?;
            total_score = total_score.saturating_add(m.score);
            all_positions.extend_from_slice(&m.positions);
            continue;
        }
        if let Some(suff) = atom.strip_suffix('$') {
            let m = match_anchored_suffix(suff, cand)?;
            total_score = total_score.saturating_add(m.score);
            all_positions.extend_from_slice(&m.positions);
            continue;
        }
        let m = score_single(atom, cand)?;
        total_score = total_score.saturating_add(m.score);
        all_positions.extend_from_slice(&m.positions);
    }
    all_positions.sort_unstable();
    all_positions.dedup();
    Some(FuzzyMatch {
        score: total_score,
        positions: all_positions,
    })
}

fn contains_smart_case(haystack: &str, needle: &str) -> bool {
    let nb = needle.as_bytes();
    let hb = haystack.as_bytes();
    if nb.is_empty() {
        return true;
    }
    if nb.len() > hb.len() {
        return false;
    }
    for start in 0..=hb.len().saturating_sub(nb.len()) {
        let mut ok = true;
        for (k, &q) in nb.iter().enumerate() {
            let Some(&c) = hb.get(start.saturating_add(k)) else {
                ok = false;
                break;
            };
            if !smart_case_byte_eq(q, c) {
                ok = false;
                break;
            }
        }
        if ok {
            return true;
        }
    }
    false
}

fn match_anchored_prefix(pref: &str, cand: &str) -> Option<FuzzyMatch> {
    let pb = pref.as_bytes();
    let cb = cand.as_bytes();
    if pb.len() > cb.len() {
        return None;
    }
    let mut positions = Vec::with_capacity(pb.len());
    for (i, &q) in pb.iter().enumerate() {
        let c = cb.get(i).copied()?;
        if !smart_case_byte_eq(q, c) {
            return None;
        }
        positions.push(i);
    }
    let score = u32::try_from(pb.len()).unwrap_or(0).saturating_mul(30);
    Some(FuzzyMatch { score, positions })
}

fn match_anchored_suffix(suff: &str, cand: &str) -> Option<FuzzyMatch> {
    let sb = suff.as_bytes();
    let cb = cand.as_bytes();
    if sb.len() > cb.len() {
        return None;
    }
    let offset = cb.len().saturating_sub(sb.len());
    let mut positions = Vec::with_capacity(sb.len());
    for (i, &q) in sb.iter().enumerate() {
        let pos = offset.saturating_add(i);
        let c = cb.get(pos).copied()?;
        if !smart_case_byte_eq(q, c) {
            return None;
        }
        positions.push(pos);
    }
    let score = u32::try_from(sb.len()).unwrap_or(0).saturating_mul(24);
    Some(FuzzyMatch { score, positions })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contiguous_prefix_strictly_dominates_gapped_alignment() {
        let prefix = score_single("cargo", "cargo test --workspace").expect("prefix match");
        let gapped = score_single("cargo", "c_a_r_g_o test").expect("gapped match");
        let later = score_single("cargo", "echo cargo test").expect("later match");
        assert!(prefix.score > gapped.score);
        assert!(prefix.score > later.score);
        assert_eq!(prefix.positions, vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn multi_token_query_algebra_supports_and_neg_prefix_suffix() {
        assert!(eval_query("^cargo tauten !--release test$", "cargo tauten test").is_some());
        assert!(eval_query("^cargo tauten !--release", "cargo tauten --release").is_none());
        assert!(eval_query("^cargo", "echo cargo").is_none());
        assert!(eval_query("test$", "cargo test --all").is_none());
    }
}
