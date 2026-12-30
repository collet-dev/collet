//! Bounded word/token-level intraline alignment with minified-line quadratic blowup
//! guards (RFC-0003 §2.3).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

use unicode_segmentation::UnicodeSegmentation;

use crate::intern::hash_bytes;
use crate::model::{ByteSpan, DiffLine, Hunk, LineOrigin, SimilarityBps};

/// Maximum symmetric `D == A` run paired 1-to-1 without bigram DP.
pub const MAX_1TO1_RUN: usize = 16;
/// Maximum `D * A` matrix cells allowed for asymmetric monotonic bigram Needleman-Wunsch.
pub const MAX_ASYMMETRIC_DP_CELLS: usize = 64;
/// Minimum shared byte similarity (`3000 bps` = 30.00%) required to display intraline spans.
pub const MIN_SIMILARITY_BPS: u16 = 3_000;
/// Hard per-line byte ceiling above which Myers token diff is bypassed for `trim_prefix_suffix`.
pub const MAX_INTRALINE_BYTES: usize = 2048;
/// Hard per-line token ceiling above which Myers token diff is bypassed for `trim_prefix_suffix`.
pub const MAX_INTRALINE_TOKENS: usize = 256;
/// Maximum edit distance explored by bounded Myers word diff.
pub const MAX_WORD_EDIT_DIST: usize = 64;

/// Lexical token category for cohesive word-level intraline highlighting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LexTokenKind {
    Whitespace,
    Word,
    Punct,
}

/// Byte-range lexical token within a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexToken {
    pub start: u32,
    pub end: u32,
    pub kind: LexTokenKind,
}

/// Compute integer basis-point similarity `floor(shared * 10_000 / max_len)` clamped to `0..=10_000`.
#[must_use]
pub fn similarity_bps(shared_bytes: usize, max_bytes: usize) -> SimilarityBps {
    if max_bytes == 0 {
        return SimilarityBps::FULL;
    }
    let num = (shared_bytes as u128).saturating_mul(10_000);
    let ratio = num / (max_bytes as u128);
    let clamped = u16::try_from(ratio.min(10_000)).unwrap_or(10_000);
    SimilarityBps::clamped(clamped)
}

const fn classify_byte(b: u8) -> LexTokenKind {
    if matches!(b, b' ' | b'\t' | b'\r') {
        LexTokenKind::Whitespace
    } else if b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80 {
        LexTokenKind::Word
    } else {
        LexTokenKind::Punct
    }
}

/// Segment a line into lexical `Whitespace`, `Word`, and `Punct` tokens.
#[must_use]
pub fn tokenize_lexical(line: &[u8]) -> Vec<LexToken> {
    let mut tokens = Vec::new();
    let mut i = 0usize;
    while i < line.len() {
        let Some(&b) = line.get(i) else {
            break;
        };
        let kind = classify_byte(b);
        let start = i;
        i = i.saturating_add(1);
        if kind != LexTokenKind::Punct {
            while let Some(&nb) = line.get(i) {
                if classify_byte(nb) == kind {
                    i = i.saturating_add(1);
                } else {
                    break;
                }
            }
        }
        tokens.push(LexToken {
            start: u32::try_from(start).unwrap_or(u32::MAX),
            end: u32::try_from(i).unwrap_or(u32::MAX),
            kind,
        });
    }
    tokens
}

/// Exact byte-level prefix/suffix trimming matching `Collet.Diff.trimPrefixSuffix` (Law IV).
///
/// Guarantees `del.start <= del.end <= a.len()`, `add.start <= add.end <= b.len()`,
/// `del.start == add.start`, and zero overlap on self-overlapping inputs (`"aa"` vs `"aaa"`).
#[must_use]
pub fn trim_prefix_suffix_bytes(a: &[u8], b: &[u8]) -> (ByteSpan, ByteSpan) {
    let min_len = a.len().min(b.len());
    let mut p = 0usize;
    while p < min_len && a.get(p) == b.get(p) {
        p = p.saturating_add(1);
    }
    let a_rem = a.len().saturating_sub(p);
    let b_rem = b.len().saturating_sub(p);
    let max_suf = a_rem.min(b_rem);
    let mut s = 0usize;
    while s < max_suf {
        let ai = a.len().saturating_sub(1).saturating_sub(s);
        let bi = b.len().saturating_sub(1).saturating_sub(s);
        if a.get(ai) == b.get(bi) {
            s = s.saturating_add(1);
        } else {
            break;
        }
    }
    let p32 = u32::try_from(p).unwrap_or(u32::MAX);
    let a_hi = u32::try_from(a.len().saturating_sub(s)).unwrap_or(u32::MAX);
    let b_hi = u32::try_from(b.len().saturating_sub(s)).unwrap_or(u32::MAX);
    (ByteSpan::new(p32, a_hi), ByteSpan::new(p32, b_hi))
}

/// Grapheme-safe $O(\min(|a|, |b|))$ common-prefix / common-suffix trimming.
///
/// On valid UTF-8, snaps spans to extended grapheme cluster boundaries so multi-byte
/// UTF-8 sequences and ZWJ clusters are never split mid-codepoint; falls back to exact
/// byte trimming on non-UTF-8 lines.
#[must_use]
pub fn trim_prefix_suffix(a: &[u8], b: &[u8]) -> (ByteSpan, ByteSpan) {
    let (Ok(sa), Ok(sb)) = (core::str::from_utf8(a), core::str::from_utf8(b)) else {
        return trim_prefix_suffix_bytes(a, b);
    };
    let p: usize = sa
        .graphemes(true)
        .zip(sb.graphemes(true))
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.len())
        .sum();
    let s: usize = sa
        .get(p..)
        .unwrap_or("")
        .graphemes(true)
        .rev()
        .zip(sb.get(p..).unwrap_or("").graphemes(true).rev())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.len())
        .sum();
    let p32 = u32::try_from(p).unwrap_or(u32::MAX);
    let a_hi = u32::try_from(a.len().saturating_sub(s)).unwrap_or(u32::MAX);
    let b_hi = u32::try_from(b.len().saturating_sub(s)).unwrap_or(u32::MAX);
    (ByteSpan::new(p32, a_hi), ByteSpan::new(p32, b_hi))
}

fn line_bigram_hashes(line: &[u8]) -> Vec<u64> {
    let capped = line
        .get(..line.len().min(MAX_INTRALINE_BYTES))
        .unwrap_or(&[]);
    let toks = tokenize_lexical(capped);
    let mut hashes = Vec::new();
    for pair in toks.windows(2) {
        let (Some(t0), Some(t1)) = (pair.first(), pair.get(1)) else {
            continue;
        };
        let s0 = capped
            .get(t0.start as usize..t0.end as usize)
            .unwrap_or(&[]);
        let s1 = capped
            .get(t1.start as usize..t1.end as usize)
            .unwrap_or(&[]);
        let h = hash_bytes(s0).rotate_left(17) ^ hash_bytes(s1);
        hashes.push(h);
    }
    if hashes.is_empty() && !capped.is_empty() {
        hashes.push(hash_bytes(capped));
    }
    hashes.sort_unstable();
    hashes
}

fn bigram_similarity_bps(a_hashes: &[u64], b_hashes: &[u64]) -> u16 {
    let max_len = a_hashes.len().max(b_hashes.len());
    if max_len == 0 {
        return 10_000;
    }
    let mut i = 0usize;
    let mut j = 0usize;
    let mut shared = 0usize;
    while i < a_hashes.len() && j < b_hashes.len() {
        let ha = a_hashes.get(i).copied().unwrap_or(0);
        let hb = b_hashes.get(j).copied().unwrap_or(0);
        if ha == hb {
            shared = shared.saturating_add(1);
            i = i.saturating_add(1);
            j = j.saturating_add(1);
        } else if ha < hb {
            i = i.saturating_add(1);
        } else {
            j = j.saturating_add(1);
        }
    }
    similarity_bps(shared, max_len).as_u16()
}

/// Pair deleted and added lines in a contiguous change region (`1-to-1` for `D == A <= 16`,
/// monotonic bigram Needleman-Wunsch DP for `D * A <= 64`, empty otherwise).
#[must_use]
pub fn pair_modified_region(dels: &[&[u8]], adds: &[&[u8]]) -> Vec<(usize, usize)> {
    let d_len = dels.len();
    let a_len = adds.len();
    if d_len == 0 || a_len == 0 {
        return Vec::new();
    }
    if d_len == a_len && d_len <= MAX_1TO1_RUN {
        return (0..d_len).map(|i| (i, i)).collect();
    }
    if d_len.saturating_mul(a_len) > MAX_ASYMMETRIC_DP_CELLS {
        return Vec::new();
    }
    pair_asymmetric_bigram_dp(dels, adds)
}

fn dp_get(dp: &[u32], row: usize, col: usize, cols: usize) -> u32 {
    dp.get(row.saturating_mul(cols).saturating_add(col))
        .copied()
        .unwrap_or(0)
}

fn pair_asymmetric_bigram_dp(dels: &[&[u8]], adds: &[&[u8]]) -> Vec<(usize, usize)> {
    let (d_len, a_len) = (dels.len(), adds.len());
    let d_hashes: Vec<Vec<u64>> = dels.iter().map(|l| line_bigram_hashes(l)).collect();
    let a_hashes: Vec<Vec<u64>> = adds.iter().map(|l| line_bigram_hashes(l)).collect();

    let cols = a_len.saturating_add(1);
    let cells = d_len.saturating_add(1).saturating_mul(cols);
    let mut dp = vec![0u32; cells];
    let mut bt = vec![0u8; cells];

    for i in 1..=d_len {
        for j in 1..=a_len {
            let sim = bigram_similarity_bps(
                d_hashes.get(i.saturating_sub(1)).map_or(&[], Vec::as_slice),
                a_hashes.get(j.saturating_sub(1)).map_or(&[], Vec::as_slice),
            );
            let up = dp_get(&dp, i.saturating_sub(1), j, cols);
            let left = dp_get(&dp, i, j.saturating_sub(1), cols);
            let diag = if sim >= MIN_SIMILARITY_BPS {
                dp_get(&dp, i.saturating_sub(1), j.saturating_sub(1), cols)
                    .saturating_add(u32::from(sim))
            } else {
                0
            };
            let (best_val, dir) = if diag > up && diag >= left && sim >= MIN_SIMILARITY_BPS {
                (diag, 1u8)
            } else if up >= left {
                (up, 2u8)
            } else {
                (left, 3u8)
            };
            let idx = i.saturating_mul(cols).saturating_add(j);
            if let Some(slot) = dp.get_mut(idx) {
                *slot = best_val;
            }
            if let Some(slot) = bt.get_mut(idx) {
                *slot = dir;
            }
        }
    }
    backtrack_pairs(&bt, d_len, a_len, cols)
}

fn backtrack_pairs(bt: &[u8], mut i: usize, mut j: usize, cols: usize) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    while i > 0 && j > 0 {
        let dir = bt
            .get(i.saturating_mul(cols).saturating_add(j))
            .copied()
            .unwrap_or(2);
        if dir == 1 {
            i = i.saturating_sub(1);
            j = j.saturating_sub(1);
            pairs.push((i, j));
        } else if dir == 2 {
            i = i.saturating_sub(1);
        } else {
            j = j.saturating_sub(1);
        }
    }
    pairs.reverse();
    pairs
}

fn v_at(v: &[isize], k: isize, offset: usize) -> isize {
    v.get(offset_idx(k, offset)).copied().unwrap_or(0)
}

fn bounded_myers_token_diff(a: &[&[u8]], b: &[&[u8]]) -> Option<(Vec<bool>, Vec<bool>)> {
    let (n, m) = (a.len(), b.len());
    let max_d = n.saturating_add(m).min(MAX_WORD_EDIT_DIST);
    let offset = max_d.saturating_add(1);
    let mut v = vec![0isize; offset.saturating_mul(2).saturating_add(1)];
    let mut trace: Vec<Vec<isize>> = Vec::with_capacity(max_d.saturating_add(1));

    for d_u in 0..=max_d {
        trace.push(v.clone());
        let d = d_u as isize;
        let mut k = -d;
        while k <= d {
            let down = k == -d || (k != d && v_at(&v, k - 1, offset) < v_at(&v, k + 1, offset));
            let mut x = if down {
                v_at(&v, k + 1, offset)
            } else {
                v_at(&v, k - 1, offset).saturating_add(1)
            };
            let mut y = x.saturating_sub(k);
            while x >= 0
                && y >= 0
                && (x as usize) < n
                && (y as usize) < m
                && a.get(x as usize) == b.get(y as usize)
            {
                x = x.saturating_add(1);
                y = y.saturating_add(1);
            }
            if let Some(slot) = v.get_mut(offset_idx(k, offset)) {
                *slot = x;
            }
            if x >= n as isize && y >= m as isize {
                return Some(reconstruct_token_flags(&trace, n, m, offset));
            }
            k = k.saturating_add(2);
        }
    }
    None
}

fn offset_idx(k: isize, offset: usize) -> usize {
    usize::try_from((offset as isize).saturating_add(k)).unwrap_or(0)
}

fn reconstruct_token_flags(
    trace: &[Vec<isize>],
    n: usize,
    m: usize,
    offset: usize,
) -> (Vec<bool>, Vec<bool>) {
    let mut del_changed = vec![false; n];
    let mut add_changed = vec![false; m];
    let mut x = n as isize;
    let mut y = m as isize;
    let empty: &[isize] = &[];

    for d_u in (1..trace.len()).rev() {
        let prev_v = trace.get(d_u).map_or(empty, Vec::as_slice);
        let d = d_u as isize;
        let k = x.saturating_sub(y);
        let down = k == -d || (k != d && v_at(prev_v, k - 1, offset) < v_at(prev_v, k + 1, offset));
        let prev_k = if down {
            k.saturating_add(1)
        } else {
            k.saturating_sub(1)
        };
        let prev_x = v_at(prev_v, prev_k, offset);
        let prev_y = prev_x.saturating_sub(prev_k);
        while x > prev_x && y > prev_y {
            x = x.saturating_sub(1);
            y = y.saturating_sub(1);
        }
        if x == prev_x && y > prev_y {
            y = y.saturating_sub(1);
            if let Some(slot) = add_changed.get_mut(usize::try_from(y).unwrap_or(usize::MAX)) {
                *slot = true;
            }
        } else if y == prev_y && x > prev_x {
            x = x.saturating_sub(1);
            if let Some(slot) = del_changed.get_mut(usize::try_from(x).unwrap_or(usize::MAX)) {
                *slot = true;
            }
        }
    }
    (del_changed, add_changed)
}

fn spans_from_token_flags(line: &[u8], toks: &[LexToken], changed: &[bool]) -> Vec<ByteSpan> {
    let mut spans: Vec<ByteSpan> = Vec::new();
    for (tok, &is_chg) in toks.iter().zip(changed.iter()) {
        if !is_chg || tok.start >= tok.end {
            continue;
        }
        if let Some(last) = spans.last_mut() {
            let gap_start = last.end as usize;
            let gap_end = tok.start as usize;
            let gap_bytes = line.get(gap_start..gap_end).unwrap_or(&[]);
            let tiny_ws =
                gap_bytes.len() <= 2 && gap_bytes.iter().all(|&b| matches!(b, b' ' | b'\t'));
            if gap_start == gap_end || tiny_ws {
                last.end = tok.end;
                continue;
            }
        }
        spans.push(ByteSpan::new(tok.start, tok.end));
    }
    spans
}

fn fallback_prefix_suffix_spans(
    del_line: &[u8],
    add_line: &[u8],
) -> (Vec<ByteSpan>, Vec<ByteSpan>) {
    let (ds, as_) = trim_prefix_suffix(del_line, add_line);
    let prefix = ds.start as usize;
    let suffix = del_line.len().saturating_sub(ds.end as usize);
    let shared = prefix.saturating_add(suffix);
    let max_len = del_line.len().max(add_line.len());
    if similarity_bps(shared, max_len).as_u16() < MIN_SIMILARITY_BPS {
        return (Vec::new(), Vec::new());
    }
    let dv = if ds.is_empty() { Vec::new() } else { vec![ds] };
    let av = if as_.is_empty() {
        Vec::new()
    } else {
        vec![as_]
    };
    (dv, av)
}

/// Compute intraline emphasis byte spans for a paired `(del_line, add_line)`.
#[must_use]
pub fn compute_intraline_pair(del_line: &[u8], add_line: &[u8]) -> (Vec<ByteSpan>, Vec<ByteSpan>) {
    if del_line == add_line || (del_line.is_empty() && add_line.is_empty()) {
        return (Vec::new(), Vec::new());
    }
    if del_line.len() > MAX_INTRALINE_BYTES || add_line.len() > MAX_INTRALINE_BYTES {
        return fallback_prefix_suffix_spans(del_line, add_line);
    }
    let del_toks = tokenize_lexical(del_line);
    let add_toks = tokenize_lexical(add_line);
    if del_toks.len() > MAX_INTRALINE_TOKENS || add_toks.len() > MAX_INTRALINE_TOKENS {
        return fallback_prefix_suffix_spans(del_line, add_line);
    }
    let del_slices: Vec<&[u8]> = del_toks
        .iter()
        .map(|t| {
            del_line
                .get(t.start as usize..t.end as usize)
                .unwrap_or(&[])
        })
        .collect();
    let add_slices: Vec<&[u8]> = add_toks
        .iter()
        .map(|t| {
            add_line
                .get(t.start as usize..t.end as usize)
                .unwrap_or(&[])
        })
        .collect();

    let Some((del_chg, add_chg)) = bounded_myers_token_diff(&del_slices, &add_slices) else {
        return fallback_prefix_suffix_spans(del_line, add_line);
    };
    let shared_bytes = del_toks
        .iter()
        .zip(del_chg.iter())
        .filter(|(_, c)| !**c)
        .fold(0usize, |acc, (t, _)| {
            acc.saturating_add((t.end.saturating_sub(t.start)) as usize)
        });
    if similarity_bps(shared_bytes, del_line.len().max(add_line.len())).as_u16()
        < MIN_SIMILARITY_BPS
    {
        return (Vec::new(), Vec::new());
    }
    (
        spans_from_token_flags(del_line, &del_toks, &del_chg),
        spans_from_token_flags(add_line, &add_toks, &add_chg),
    )
}

/// Populate `emphasis` byte spans across every contiguous deletion+addition region in `hunk`.
pub fn apply_intraline_to_hunk(hunk: &mut Hunk) {
    let n = hunk.lines.len();
    let mut i = 0usize;
    while i < n {
        if hunk
            .lines
            .get(i)
            .is_some_and(|l| l.origin == LineOrigin::Context)
        {
            i = i.saturating_add(1);
            continue;
        }
        let d_start = i;
        while i < n
            && hunk
                .lines
                .get(i)
                .is_some_and(|l| l.origin == LineOrigin::Deletion)
        {
            i = i.saturating_add(1);
        }
        let d_end = i;
        let a_start = i;
        while i < n
            && hunk
                .lines
                .get(i)
                .is_some_and(|l| l.origin == LineOrigin::Addition)
        {
            i = i.saturating_add(1);
        }
        let a_end = i;
        if d_start < d_end && a_start < a_end {
            pair_and_emphasize_slice(&mut hunk.lines, d_start..d_end, a_start..a_end);
        }
    }
}

fn pair_and_emphasize_slice(
    lines: &mut [DiffLine],
    del_range: core::ops::Range<usize>,
    add_range: core::ops::Range<usize>,
) {
    let dels: Vec<&[u8]> = lines
        .get(del_range.clone())
        .unwrap_or(&[])
        .iter()
        .map(|l| l.content.as_slice())
        .collect();
    let adds: Vec<&[u8]> = lines
        .get(add_range.clone())
        .unwrap_or(&[])
        .iter()
        .map(|l| l.content.as_slice())
        .collect();
    let pairs = pair_modified_region(&dels, &adds);
    let computed: Vec<(usize, usize, Vec<ByteSpan>, Vec<ByteSpan>)> = pairs
        .into_iter()
        .map(|(di, ai)| {
            let (ds, as_) = compute_intraline_pair(
                dels.get(di).copied().unwrap_or(&[]),
                adds.get(ai).copied().unwrap_or(&[]),
            );
            (
                del_range.start.saturating_add(di),
                add_range.start.saturating_add(ai),
                ds,
                as_,
            )
        })
        .collect();
    for (d_idx, a_idx, d_spans, a_spans) in computed {
        if let Some(dl) = lines.get_mut(d_idx) {
            dl.emphasis = d_spans;
        }
        if let Some(al) = lines.get_mut(a_idx) {
            al.emphasis = a_spans;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_overlapping_prefix_suffix_never_overlaps() {
        let (ds, as_) = trim_prefix_suffix(b"aa", b"aaa");
        assert_eq!(ds, ByteSpan::new(2, 2));
        assert_eq!(as_, ByteSpan::new(2, 3));

        let (ds2, as2) = trim_prefix_suffix(b"aaa", b"aa");
        assert_eq!(ds2, ByteSpan::new(2, 3));
        assert_eq!(as2, ByteSpan::new(2, 2));
    }

    #[test]
    fn word_diff_highlights_cohesive_identifier_and_suppresses_low_similarity() {
        let (ds, as_) = compute_intraline_pair(
            b"let total = curr.total - prev.total;",
            b"let total = curr.total.saturating_sub(prev.total);",
        );
        assert!(!ds.is_empty());
        assert!(!as_.is_empty());

        let (low_d, low_a) = compute_intraline_pair(b"alpha beta gamma", b"12345 67890 !@#$%");
        assert!(low_d.is_empty());
        assert!(low_a.is_empty());
    }

    #[test]
    fn minified_100kib_line_completes_under_budget() {
        let mut old_min = vec![b'x'; 100 * 1024];
        let mut new_min = old_min.clone();
        old_min[50_000..50_006].copy_from_slice(b"oldVal");
        new_min[50_000..50_006].copy_from_slice(b"newVal");
        let t0 = std::time::Instant::now();
        let (ds, as_) = compute_intraline_pair(&old_min, &new_min);
        let dt = t0.elapsed();
        assert_eq!(ds, vec![ByteSpan::new(50_000, 50_003)]);
        assert_eq!(as_, vec![ByteSpan::new(50_000, 50_003)]);
        assert!(dt.as_millis() < 50, "minified fallback too slow: {dt:?}");
    }

    #[test]
    fn asymmetric_region_pairs_refactored_lines() {
        let dels: &[&[u8]] = &[b"let x = compute_alpha(a, b);", b"return x + 1;"];
        let adds: &[&[u8]] = &[
            b"// refactored helper",
            b"let x = compute_alpha(a, b, c);",
            b"return x + 2;",
        ];
        let pairs = pair_modified_region(dels, adds);
        assert_eq!(pairs, vec![(0, 1), (1, 2)]);
    }
}
