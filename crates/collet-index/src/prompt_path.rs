//! Path splitting, abbreviation, duration formatting, and git-mark helpers for `prompt`.

use crate::schema::GitPromptWire;

/// Git status bit flags matching `GitPromptWire::status_bits`.
pub const GIT_STATUS_MODIFIED: u8 = 1 << 0;
pub const GIT_STATUS_STAGED: u8 = 1 << 1;
pub const GIT_STATUS_UNTRACKED: u8 = 1 << 2;
pub const GIT_STATUS_DELETED: u8 = 1 << 3;
pub const GIT_STATUS_CONFLICTED: u8 = 1 << 4;

pub(crate) struct PathParts {
    pub before_root: String,
    pub repo_name: String,
    pub subpath: String,
    pub read_only: bool,
}

/// Format elapsed milliseconds into compact human duration (`2.4s`, `1m12s`, `1h05m`).
#[must_use]
pub fn format_duration_ms(ms: u64) -> String {
    if ms < 1_000 {
        return format!("{ms}ms");
    }
    let total_secs = ms / 1_000;
    if total_secs < 60 {
        let tenths = (ms % 1_000) / 100;
        return format!("{total_secs}.{tenths}s");
    }
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    if mins < 60 {
        return format!("{mins}m{secs:02}s");
    }
    let hours = mins / 60;
    let rem_mins = mins % 60;
    format!("{hours}h{rem_mins:02}m")
}

pub(crate) fn format_git_marks(git: &GitPromptWire) -> String {
    let mut s = String::new();
    if (git.status_bits & GIT_STATUS_MODIFIED) != 0 {
        s.push('*');
    }
    if (git.status_bits & GIT_STATUS_STAGED) != 0 {
        s.push('+');
    }
    if (git.status_bits & GIT_STATUS_UNTRACKED) != 0 {
        s.push('?');
    }
    if (git.status_bits & GIT_STATUS_DELETED) != 0 {
        s.push('-');
    }
    if git.ahead_count > 0 {
        s.push('⇡');
        s.push_str(&git.ahead_count.to_string());
    }
    if git.behind_count > 0 {
        s.push('⇣');
        s.push_str(&git.behind_count.to_string());
    }
    s
}

pub(crate) fn tilde_collapse(path: &str, home: &str) -> String {
    if !home.is_empty()
        && home != "/"
        && let Some(rest) = path.strip_prefix(home)
    {
        if rest.is_empty() {
            return "~".to_string();
        }
        if rest.starts_with('/') {
            return format!("~{rest}");
        }
    }
    path.to_string()
}

pub(crate) fn split_repo_path(
    cwd: &str,
    home: &str,
    repo_root: Option<&str>,
    read_only: bool,
) -> PathParts {
    if let Some(root) = repo_root
        && !root.is_empty()
        && let Some(sub) = cwd.strip_prefix(root)
        && (sub.is_empty() || sub.starts_with('/'))
    {
        let root_tilde = tilde_collapse(root, home);
        let (before, name) = split_last_component(&root_tilde);
        return PathParts {
            before_root: before,
            repo_name: name,
            subpath: sub.to_string(),
            read_only,
        };
    }
    let full = tilde_collapse(cwd, home);
    let (before, leaf) = split_last_component(&full);
    PathParts {
        before_root: before,
        repo_name: leaf,
        subpath: String::new(),
        read_only,
    }
}

fn split_last_component(path: &str) -> (String, String) {
    if let Some(slash) = path.rfind('/') {
        let leaf = path.get(slash + 1..).unwrap_or("");
        if !leaf.is_empty() {
            return (
                path.get(..=slash).unwrap_or("").to_string(),
                leaf.to_string(),
            );
        }
    }
    (String::new(), path.to_string())
}

pub(crate) fn abbreviate_segments(path: &str, keep_leaf: bool) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    let last_idx = parts.len().saturating_sub(1);
    let mut out = String::with_capacity(path.len());
    for (idx, seg) in parts.iter().enumerate() {
        if idx > 0 {
            out.push('/');
        }
        if seg.is_empty() || *seg == "~" || (keep_leaf && idx == last_idx) {
            out.push_str(seg);
        } else if let Some(first) = seg.chars().next() {
            out.push(first);
            if first == '.'
                && let Some(second) = seg.chars().nth(1)
            {
                out.push(second);
            }
        }
    }
    out
}
