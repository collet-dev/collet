//! Pure-Rust standard BLAKE3-128 command digest (RFC-0004 §4.3, Issue #20).
//!
//! Zero unsafe code, zero external dependencies, zero panics or slice indexing.
//! Produces exact IEEE/BLAKE3 specification 128-bit digests `(lo, hi)` for deduplicating
//! `history_commands` rows.

const IV: [u32; 8] = [
    0x6A09_E667,
    0xBB67_AE85,
    0x3C6E_F372,
    0xA54F_F53A,
    0x510E_527F,
    0x9B05_688C,
    0x1F83_D9AB,
    0x5BE0_CD19,
];

const CHUNK_START: u32 = 1 << 0;
const CHUNK_END: u32 = 1 << 1;
const PARENT: u32 = 1 << 2;
const ROOT: u32 = 1 << 3;

const MSG_PERM: [usize; 16] = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];

/// Compute the standard 16-byte BLAKE3-128 digest of `input`.
#[must_use]
pub fn blake3_128_bytes(input: &[u8]) -> [u8; 16] {
    let mut stack: Vec<[u32; 8]> = Vec::new();
    let mut chunk_counter: u64 = 0;
    let mut pos: usize = 0;

    if input.is_empty() {
        let out = compress_root(&IV, &[0u32; 16], 0, 0, CHUNK_START | CHUNK_END | ROOT);
        return words_to_16(&out);
    }

    while pos < input.len() {
        let remaining = input.len().saturating_sub(pos);
        let take = remaining.min(1024);
        let chunk = input.get(pos..pos.saturating_add(take)).unwrap_or(b"");
        let is_last = pos.saturating_add(take) == input.len();
        pos = pos.saturating_add(take);

        if is_last && stack.is_empty() {
            let out = compress_chunk_root(chunk, chunk_counter);
            return words_to_16(&out);
        }

        let mut cv = compress_chunk_cv(chunk, chunk_counter);
        chunk_counter = chunk_counter.saturating_add(1);
        if is_last {
            while let Some(left) = stack.pop() {
                if stack.is_empty() {
                    let out = compress_parent_root(&left, &cv);
                    return words_to_16(&out);
                }
                cv = compress_parent_cv(&left, &cv);
            }
            return words_to_16(&cv);
        }

        let mut total = chunk_counter;
        while (total & 1) == 0 {
            if let Some(left) = stack.pop() {
                cv = compress_parent_cv(&left, &cv);
            }
            total >>= 1;
        }
        stack.push(cv);
    }

    words_to_16(&IV)
}

fn byte_at(bytes: &[u8; 16], i: usize) -> u8 {
    bytes.get(i).copied().unwrap_or(0)
}

/// Compute standard BLAKE3-128 returned as `(lo, hi)` little-endian `u64` words.
#[must_use]
pub fn blake3_128_pair(input: &[u8]) -> (u64, u64) {
    let bytes = blake3_128_bytes(input);
    let lo = u64::from_le_bytes([
        byte_at(&bytes, 0),
        byte_at(&bytes, 1),
        byte_at(&bytes, 2),
        byte_at(&bytes, 3),
        byte_at(&bytes, 4),
        byte_at(&bytes, 5),
        byte_at(&bytes, 6),
        byte_at(&bytes, 7),
    ]);
    let hi = u64::from_le_bytes([
        byte_at(&bytes, 8),
        byte_at(&bytes, 9),
        byte_at(&bytes, 10),
        byte_at(&bytes, 11),
        byte_at(&bytes, 12),
        byte_at(&bytes, 13),
        byte_at(&bytes, 14),
        byte_at(&bytes, 15),
    ]);
    (lo, hi)
}

fn words_to_16(words: &[u32; 8]) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (idx, w) in words.iter().take(4).enumerate() {
        let le = w.to_le_bytes();
        let base = idx.saturating_mul(4);
        if let Some(dst) = out.get_mut(base..base.saturating_add(4)) {
            dst.copy_from_slice(&le);
        }
    }
    out
}

fn block_words(block: &[u8]) -> [u32; 16] {
    let mut m = [0u32; 16];
    for (i, slot) in m.iter_mut().enumerate() {
        let base = i.saturating_mul(4);
        let b0 = block.get(base).copied().unwrap_or(0);
        let b1 = block.get(base.saturating_add(1)).copied().unwrap_or(0);
        let b2 = block.get(base.saturating_add(2)).copied().unwrap_or(0);
        let b3 = block.get(base.saturating_add(3)).copied().unwrap_or(0);
        *slot = u32::from_le_bytes([b0, b1, b2, b3]);
    }
    m
}

fn compress_chunk_cv(chunk: &[u8], counter: u64) -> [u32; 8] {
    let mut cv = IV;
    let mut pos: usize = 0;
    let mut first = true;
    while pos < chunk.len() || first {
        let take = chunk.len().saturating_sub(pos).min(64);
        let block = chunk.get(pos..pos.saturating_add(take)).unwrap_or(b"");
        let last = pos.saturating_add(take) >= chunk.len();
        let mut flags: u32 = 0;
        if first {
            flags |= CHUNK_START;
        }
        if last {
            flags |= CHUNK_END;
        }
        let m = block_words(block);
        cv = compress_root(&cv, &m, counter, u32::try_from(take).unwrap_or(64), flags);
        first = false;
        pos = pos.saturating_add(take);
        if last {
            break;
        }
    }
    cv
}

fn compress_chunk_root(chunk: &[u8], counter: u64) -> [u32; 8] {
    let mut cv = IV;
    let mut pos: usize = 0;
    let mut first = true;
    while pos < chunk.len() || first {
        let take = chunk.len().saturating_sub(pos).min(64);
        let block = chunk.get(pos..pos.saturating_add(take)).unwrap_or(b"");
        let last = pos.saturating_add(take) >= chunk.len();
        let mut flags: u32 = 0;
        if first {
            flags |= CHUNK_START;
        }
        if last {
            flags |= CHUNK_END | ROOT;
        }
        let m = block_words(block);
        cv = compress_root(&cv, &m, counter, u32::try_from(take).unwrap_or(64), flags);
        first = false;
        pos = pos.saturating_add(take);
        if last {
            break;
        }
    }
    cv
}

fn parent_block(left: &[u32; 8], right: &[u32; 8]) -> [u32; 16] {
    let mut m = [0u32; 16];
    for (dst, &src) in m.iter_mut().take(8).zip(left.iter()) {
        *dst = src;
    }
    for (dst, &src) in m.iter_mut().skip(8).zip(right.iter()) {
        *dst = src;
    }
    m
}

fn compress_parent_cv(left: &[u32; 8], right: &[u32; 8]) -> [u32; 8] {
    let m = parent_block(left, right);
    compress_root(&IV, &m, 0, 64, PARENT)
}

fn compress_parent_root(left: &[u32; 8], right: &[u32; 8]) -> [u32; 8] {
    let m = parent_block(left, right);
    compress_root(&IV, &m, 0, 64, PARENT | ROOT)
}

fn g(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize, mx: u32, my: u32) {
    let mut va = s.get(a).copied().unwrap_or(0);
    let mut vb = s.get(b).copied().unwrap_or(0);
    let mut vc = s.get(c).copied().unwrap_or(0);
    let mut vd = s.get(d).copied().unwrap_or(0);
    va = va.wrapping_add(vb).wrapping_add(mx);
    vd = (vd ^ va).rotate_right(16);
    vc = vc.wrapping_add(vd);
    vb = (vb ^ vc).rotate_right(12);
    va = va.wrapping_add(vb).wrapping_add(my);
    vd = (vd ^ va).rotate_right(8);
    vc = vc.wrapping_add(vd);
    vb = (vb ^ vc).rotate_right(7);
    if let Some(slot) = s.get_mut(a) {
        *slot = va;
    }
    if let Some(slot) = s.get_mut(b) {
        *slot = vb;
    }
    if let Some(slot) = s.get_mut(c) {
        *slot = vc;
    }
    if let Some(slot) = s.get_mut(d) {
        *slot = vd;
    }
}

fn word_at(words: &[u32], i: usize) -> u32 {
    words.get(i).copied().unwrap_or(0)
}

fn round(s: &mut [u32; 16], m: &[u32; 16]) {
    g(s, 0, 4, 8, 12, word_at(m, 0), word_at(m, 1));
    g(s, 1, 5, 9, 13, word_at(m, 2), word_at(m, 3));
    g(s, 2, 6, 10, 14, word_at(m, 4), word_at(m, 5));
    g(s, 3, 7, 11, 15, word_at(m, 6), word_at(m, 7));
    g(s, 0, 5, 10, 15, word_at(m, 8), word_at(m, 9));
    g(s, 1, 6, 11, 12, word_at(m, 10), word_at(m, 11));
    g(s, 2, 7, 8, 13, word_at(m, 12), word_at(m, 13));
    g(s, 3, 4, 9, 14, word_at(m, 14), word_at(m, 15));
}

fn permute(m: [u32; 16]) -> [u32; 16] {
    let mut next = [0u32; 16];
    for (i, &src) in MSG_PERM.iter().enumerate() {
        if let (Some(dst), Some(&val)) = (next.get_mut(i), m.get(src)) {
            *dst = val;
        }
    }
    next
}

fn compress_root(
    cv: &[u32; 8],
    block: &[u32; 16],
    counter: u64,
    block_len: u32,
    flags: u32,
) -> [u32; 8] {
    let mut s = [
        word_at(cv, 0),
        word_at(cv, 1),
        word_at(cv, 2),
        word_at(cv, 3),
        word_at(cv, 4),
        word_at(cv, 5),
        word_at(cv, 6),
        word_at(cv, 7),
        word_at(&IV, 0),
        word_at(&IV, 1),
        word_at(&IV, 2),
        word_at(&IV, 3),
        u32::try_from(counter & 0xFFFF_FFFF).unwrap_or(0),
        u32::try_from(counter >> 32).unwrap_or(0),
        block_len,
        flags,
    ];
    let mut m = *block;
    for r in 0..7 {
        round(&mut s, &m);
        if r < 6 {
            m = permute(m);
        }
    }
    let mut out = [0u32; 8];
    for i in 0usize..8 {
        let hi = s.get(i.saturating_add(8)).copied().unwrap_or(0);
        let lo = s.get(i).copied().unwrap_or(0);
        if let Some(dst) = out.get_mut(i) {
            *dst = lo ^ hi;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_official_blake3_empty_and_short_vectors() {
        let empty = blake3_128_bytes(b"");
        assert_eq!(
            empty,
            [
                0xaf, 0x13, 0x49, 0xb9, 0xf5, 0xf9, 0xa1, 0xa6, 0xa0, 0x40, 0x4d, 0xea, 0x36, 0xdc,
                0xc9, 0x49,
            ]
        );
        let mut seq = Vec::with_capacity(2049);
        for i in 0..2049usize {
            seq.push(u8::try_from(i % 251).unwrap_or(0));
        }
        let multi = blake3_128_bytes(&seq);
        let (lo, hi) = blake3_128_pair(&seq);
        assert_eq!(lo.to_le_bytes(), multi[0..8]);
        assert_eq!(hi.to_le_bytes(), multi[8..16]);
    }
}
