//! Pure completion ranking: prefix matches first, fuzzy matches as the fallback
//! (RFC-0004 §2.3.2, ADR-0004, ADR-0009).
//!
//! Locked at `effects = []`, `#![forbid(unsafe_code)]`, zero panics or slice indexing.

use collet_term::sanitize;

use crate::complete::{CompletionItem, CompletionKind};
use crate::fuzzy::score_single;

/// Filter, deduplicate, and rank completion candidates against `prefix`.
///
/// Candidates that start with `prefix` are the result when there are any; subsequence
/// (fuzzy) matches are offered only when nothing starts with it.
#[must_use]
pub fn rank_completions(
    prefix: &str,
    candidates: Vec<CompletionItem>,
    limit: usize,
) -> Vec<CompletionItem> {
    let mut ranked = Vec::new();
    let needle = prefix.trim_start_matches(['"', '\'']);
    let mut any_prefix = false;

    for mut item in candidates {
        item.display = sanitize(&item.display);
        item.desc = sanitize(&item.desc);
        let score = if needle.is_empty() {
            100
        } else if item.display.starts_with(needle) {
            any_prefix = true;
            1_000u32.saturating_sub(u32::try_from(item.display.len().min(500)).unwrap_or(500))
        } else if let Some(m) = score_single(needle, &item.display) {
            m.score
        } else {
            continue;
        };
        let demotion = if item.kind == CompletionKind::Command && is_windows_exe(&item.display) {
            WINDOWS_EXE_DEMOTION
        } else {
            0
        };
        item.score = score
            .saturating_add(kind_bonus(item.kind))
            .saturating_sub(demotion);
        ranked.push(item);
    }

    // Fuzzy matches are a fallback: what the user typed is first read as a prefix, so
    // `gau` lists `gauge` and not also `gnusha1sum` (ADR-0009).
    if any_prefix {
        ranked.retain(|item| item.display.starts_with(needle));
    }
    ranked.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.display.len().cmp(&b.display.len()))
            .then_with(|| a.display.cmp(&b.display))
    });
    ranked.dedup_by(|a, b| a.insert == b.insert);
    ranked.truncate(limit.max(1));
    ranked
}

/// Score taken from a Windows `.exe` command, so it ranks below every native prefix match
/// but stays above fuzzy-only matches (WSL interop runs it, yet it is rarely the intent).
const WINDOWS_EXE_DEMOTION: u32 = 400;

/// `true` when `name` carries a Windows `.exe` extension (ASCII case-insensitive).
#[must_use]
pub fn is_windows_exe(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("exe"))
}

const fn kind_bonus(kind: CompletionKind) -> u32 {
    match kind {
        CompletionKind::Subcommand => 64,
        CompletionKind::Flag => 48,
        CompletionKind::GitRef => 40,
        CompletionKind::Dir => 32,
        CompletionKind::Command => 24,
        CompletionKind::Builtin => 16,
        CompletionKind::EnvVar => 16,
        CompletionKind::Path => 12,
        CompletionKind::Custom => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_exe_ranks_below_native_prefix_matches_and_fuzzy_is_a_fallback() {
        let cmd = |name: &str| CompletionItem {
            insert: name.to_string(),
            display: name.to_string(),
            desc: "command".to_string(),
            kind: CompletionKind::Command,
            score: 0,
        };
        let cands = [
            "wsl.exe",
            "wslview-with-a-rather-long-name",
            "wslpath",
            "wget-ssl",
        ];
        let ranked = rank_completions("wsl", cands.into_iter().map(cmd).collect(), 10);
        let order: Vec<&str> = ranked.iter().map(|c| c.display.as_str()).collect();
        // `wget-ssl` only matches `wsl` as a subsequence, so it is left out.
        assert_eq!(
            order,
            ["wslpath", "wslview-with-a-rather-long-name", "wsl.exe"]
        );

        // Nothing starts with `wgs`: the fuzzy matches are offered instead.
        let fuzzy = rank_completions("wgs", cands.into_iter().map(cmd).collect(), 10);
        let order: Vec<&str> = fuzzy.iter().map(|c| c.display.as_str()).collect();
        assert_eq!(order, ["wget-ssl"]);

        // A single prefix match is the whole result, so `Tab` can insert it at once.
        let unique = rank_completions("wslp", cands.into_iter().map(cmd).collect(), 10);
        assert_eq!(unique.len(), 1);
        assert_eq!(unique.first().map(|c| c.display.as_str()), Some("wslpath"));
        assert!(
            is_windows_exe("NOTEPAD.EXE") && !is_windows_exe("exe") && !is_windows_exe("a.dll")
        );
    }
}
