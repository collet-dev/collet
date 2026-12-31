//! Structured CLI usage errors and bounded Levenshtein typo suggestions (RFC-0011 §2.2, §2.5).

use crate::model::{CommandSpec, FlagSpec};

/// Structured CLI usage error formatted uniformly as `<bin>: <message>\n  hint: ...` (exit 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageError {
    pub bin: &'static str,
    pub message: String,
    pub hint: Option<String>,
}

impl UsageError {
    /// Construct a usage error without a hint.
    #[must_use]
    pub fn new(bin: &'static str, message: impl Into<String>) -> Self {
        Self {
            bin,
            message: message.into(),
            hint: None,
        }
    }

    /// Construct a usage error with an actionable hint line.
    #[must_use]
    pub fn with_hint(
        bin: &'static str,
        message: impl Into<String>,
        hint: impl Into<String>,
    ) -> Self {
        Self {
            bin,
            message: message.into(),
            hint: Some(hint.into()),
        }
    }

    /// Render the canonical multi-line stderr diagnostic (`<bin>: <msg>\n  hint: ...`).
    #[must_use]
    pub fn format_cli(&self) -> String {
        match &self.hint {
            Some(h) if !h.is_empty() => format!("{}: {}\n  hint: {h}", self.bin, self.message),
            _ => format!("{}: {}", self.bin, self.message),
        }
    }
}

/// Pure, bounded Levenshtein edit distance (zero slice indexing, zero panics).
#[must_use]
pub fn levenshtein(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let m = a_chars.len();
    let n = b_chars.len();
    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr: Vec<usize> = vec![0; n.saturating_add(1)];

    for (i, &ac) in a_chars.iter().enumerate() {
        if let Some(slot) = curr.first_mut() {
            *slot = i.saturating_add(1);
        }
        for (j, &bc) in b_chars.iter().enumerate() {
            let cost = usize::from(ac != bc);
            let del = prev.get(j.saturating_add(1)).copied().unwrap_or(usize::MAX);
            let ins = curr.get(j).copied().unwrap_or(usize::MAX);
            let sub = prev.get(j).copied().unwrap_or(usize::MAX);
            let best = del
                .saturating_add(1)
                .min(ins.saturating_add(1))
                .min(sub.saturating_add(cost));
            if let Some(slot) = curr.get_mut(j.saturating_add(1)) {
                *slot = best;
            }
        }
        core::mem::swap(&mut prev, &mut curr);
    }
    prev.get(n).copied().unwrap_or(m.max(n))
}

pub(crate) fn suggest_flag(needle: &str, flags: &[FlagSpec]) -> Option<String> {
    let clean = needle.trim_start_matches('-');
    if clean.is_empty() {
        return None;
    }
    let mut best: Option<(usize, &'static str)> = None;
    for f in flags {
        let d = levenshtein(clean, f.long);
        if d <= 2 && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, f.long));
        }
    }
    best.map(|(_, name)| format!("--{name}"))
}

pub(crate) fn suggest_subcommand(needle: &str, subs: &[CommandSpec]) -> Option<&'static str> {
    if needle.is_empty() {
        return None;
    }
    let mut best: Option<(usize, &'static str)> = None;
    for sub in subs {
        let d = levenshtein(needle, sub.name);
        if d <= 2 && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, sub.name));
        }
    }
    best.map(|(_, name)| name)
}

pub(crate) fn cmd_path_label(bin: &'static str, path: &[&'static str]) -> String {
    if path.is_empty() {
        bin.to_string()
    } else {
        format!("{bin} {}", path.join(" "))
    }
}

pub(crate) fn unknown_option_err(
    bin: &'static str,
    path: &[&'static str],
    raw: &str,
    flags: &[FlagSpec],
) -> UsageError {
    let cmd = cmd_path_label(bin, path);
    let hint = match suggest_flag(raw, flags) {
        Some(cand) => format!("did you mean '{cand}'? See '{cmd} --help'."),
        None => format!("see '{cmd} --help'."),
    };
    UsageError::with_hint(bin, format!("unknown option '{raw}'"), hint)
}

pub(crate) fn unknown_command_err(
    bin: &'static str,
    path: &[&'static str],
    tok: &str,
    subs: &[CommandSpec],
) -> UsageError {
    let cmd = cmd_path_label(bin, path);
    let hint = match suggest_subcommand(tok, subs) {
        Some(cand) => format!("did you mean '{cand}'? See '{cmd} --help'."),
        None => format!("see '{cmd} --help'."),
    };
    UsageError::with_hint(bin, format!("unknown command '{tok}'"), hint)
}
