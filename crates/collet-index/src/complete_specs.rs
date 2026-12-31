//! Compiled declarative `.stride-spec` tables for Borrowed Giants + generated Collet
//! completion specs derived directly from `collet_cli::specs` (RFC-0004 §2.3.2, RFC-0011 §2.8).
//!
//! Zero `man`/`groff` scraping, zero regex, zero panics or slice indexing.

use collet_cli::{GeneratedCompletionSpec, specs::completion_for_command, to_completion_specs};

/// One static subcommand or flag entry with short description.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaticSpecEntry {
    pub label: &'static str,
    pub desc: &'static str,
}

/// Static declarative completion specification for a known command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaticCommandSpec {
    pub name: &'static str,
    pub subcommands: &'static [StaticSpecEntry],
    pub flags: &'static [StaticSpecEntry],
    pub completes_git_refs: bool,
}

/// Owned completion specification loaded from user `$XDG_CONFIG_HOME/collet/specs/*.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserCommandSpec {
    pub name: String,
    pub subcommands: Vec<(String, String)>,
    pub flags: Vec<(String, String)>,
    pub completes_git_refs: bool,
}

const fn s(label: &'static str, desc: &'static str) -> StaticSpecEntry {
    StaticSpecEntry { label, desc }
}

/// Compiled static specifications for Borrowed Giants (Collet instruments are generated
/// directly from `collet_cli::specs` via [`collet_completion_specs`]).
pub const BUILTIN_SPECS: &[StaticCommandSpec] = &[
    StaticCommandSpec {
        name: "git",
        subcommands: &[
            s("status", "Show working tree status"),
            s("diff", "Show changes between commits/worktree"),
            s("switch", "Switch branches"),
            s("checkout", "Switch branches or restore paths"),
            s("commit", "Record changes to the repository"),
            s("add", "Add file contents to the index"),
            s("log", "Show commit logs"),
            s("branch", "List, create, or delete branches"),
            s("rebase", "Reapply commits on top of another base"),
            s("merge", "Join two development histories"),
            s("push", "Update remote refs"),
            s("pull", "Fetch and integrate remote changes"),
            s("fetch", "Download objects and refs"),
            s("stash", "Stash dirty working directory"),
            s("worktree", "Manage multiple working trees"),
            s("reset", "Reset current HEAD"),
        ],
        flags: &[
            s("--staged", "Show staged changes"),
            s("--stat", "Generate diffstat"),
            s("--oneline", "Compact one-line commit log"),
            s("--graph", "Draw text-based commit graph"),
            s("--amend", "Amend previous commit"),
            s("--force-with-lease", "Safe force push"),
            s("-m", "Commit message"),
            s("-p", "Interactive patch mode"),
            s("-b", "Create and switch to new branch"),
        ],
        completes_git_refs: true,
    },
    StaticCommandSpec {
        name: "cargo",
        subcommands: &[
            s("build", "Compile the current package"),
            s("check", "Analyze without producing binaries"),
            s("test", "Execute unit and integration tests"),
            s("clippy", "Run Clippy lints"),
            s("fmt", "Format Rust code"),
            s("run", "Run a binary of the local package"),
            s("doc", "Build package documentation"),
            s("clean", "Remove target artifacts"),
            s("update", "Update Cargo.lock dependencies"),
            s("bench", "Run benchmarks"),
            s("tree", "Display dependency graph"),
        ],
        flags: &[
            s("--workspace", "Operate on all workspace members"),
            s("--release", "Build optimized release artifacts"),
            s("--locked", "Assert Cargo.lock is up to date"),
            s("--all-targets", "Check all targets including tests"),
            s("--offline", "Run without accessing the network"),
            s("-p", "Package to operate on"),
            s("--features", "Space/comma-separated feature list"),
        ],
        completes_git_refs: false,
    },
    StaticCommandSpec {
        name: "grip",
        subcommands: &[
            s("status", "Show gripsack environment status"),
            s("sync", "Synchronize declared dotfiles & tools"),
            s("doctor", "Run workstation diagnostics"),
            s("shell", "Enter gripsack-managed shell"),
        ],
        flags: &[
            s("--dry-run", "Preview actions without mutating"),
            s("--json", "Emit JSON status report"),
            s("--verbose", "Verbose output"),
        ],
        completes_git_refs: false,
    },
    StaticCommandSpec {
        name: "rg",
        subcommands: &[],
        flags: &[
            s("--files", "Print files that would be searched"),
            s("--hidden", "Search hidden files and directories"),
            s("--glob", "Include/exclude files matching glob"),
            s("--ignore-case", "Case-insensitive search"),
            s("--smart-case", "Smart-case search"),
            s("--fixed-strings", "Treat pattern as literal string"),
            s("--type", "Filter by file type"),
            s("-n", "Show line numbers"),
            s("-l", "Print only matching file paths"),
        ],
        completes_git_refs: false,
    },
    StaticCommandSpec {
        name: "fd",
        subcommands: &[],
        flags: &[
            s("--type", "Filter by type (f|d|l|x)"),
            s("--extension", "Filter by file extension"),
            s("--hidden", "Include hidden files"),
            s("--no-ignore", "Do not respect ignore files"),
            s("--max-depth", "Maximum search depth"),
            s("--exec", "Execute command per result"),
        ],
        completes_git_refs: false,
    },
    StaticCommandSpec {
        name: "sd",
        subcommands: &[],
        flags: &[
            s("--preview", "Preview replacements without writing"),
            s("--fixed-strings", "Treat find/replace as literal strings"),
            s("--flags", "Regex flags"),
        ],
        completes_git_refs: false,
    },
    StaticCommandSpec {
        name: "jq",
        subcommands: &[],
        flags: &[
            s("-r", "Raw unquoted string output"),
            s("-c", "Compact single-line JSON output"),
            s("-S", "Sort object keys"),
            s("-e", "Set exit status from output"),
            s("--arg", "Bind string variable"),
            s("--slurp", "Read entire input stream into array"),
        ],
        completes_git_refs: false,
    },
    StaticCommandSpec {
        name: "eza",
        subcommands: &[],
        flags: &[
            s("-l", "Long detailed listing"),
            s("-a", "Show hidden dotfiles"),
            s("--tree", "Recurse into directories as a tree"),
            s("--git", "Show git status per entry"),
            s("--icons", "Display file icons"),
            s("--sort", "Sort field"),
        ],
        completes_git_refs: false,
    },
    StaticCommandSpec {
        name: "bat",
        subcommands: &[],
        flags: &[
            s("--plain", "Plain style without decorations"),
            s("--language", "Explicit syntax language"),
            s("--theme", "Color theme name"),
            s("--paging", "Pager policy (auto|never|always)"),
            s("--line-range", "Show inclusive line range"),
        ],
        completes_git_refs: false,
    },
    StaticCommandSpec {
        name: "xh",
        subcommands: &[],
        flags: &[
            s("--json", "Serialize body as JSON"),
            s("--form", "Serialize body as form fields"),
            s("--headers", "Print response headers only"),
            s("--body", "Print response body only"),
            s("--bearer", "Bearer authorization token"),
            s("--follow", "Follow HTTP redirects"),
        ],
        completes_git_refs: false,
    },
    StaticCommandSpec {
        name: "tmux",
        subcommands: &[
            s("new-session", "Create a new tmux session"),
            s("attach-session", "Attach to existing session"),
            s("list-sessions", "List active sessions"),
            s("kill-session", "Destroy a tmux session"),
            s("split-window", "Split active pane"),
            s("new-window", "Create a new window"),
        ],
        flags: &[
            s("-s", "Session name"),
            s("-t", "Target session/window/pane"),
            s("-d", "Detach other clients / start detached"),
            s("-h", "Horizontal split"),
            s("-v", "Vertical split"),
        ],
        completes_git_refs: false,
    },
    StaticCommandSpec {
        name: "wt",
        subcommands: &[
            s("list", "List git worktrees"),
            s("switch", "Switch to worktree"),
            s("new", "Create a new worktree"),
            s("remove", "Remove a worktree"),
        ],
        flags: &[
            s("--json", "JSON output"),
            s("--branch", "Branch name"),
            s("--force", "Force operation"),
        ],
        completes_git_refs: true,
    },
];

/// Lookup a compiled static Borrowed Giant command spec by binary name.
#[must_use]
pub fn lookup_static_spec(cmd: &str) -> Option<&'static StaticCommandSpec> {
    BUILTIN_SPECS.iter().find(|spec| spec.name == cmd)
}

/// Generate Collet instrument completion specs directly from `collet_cli::specs`.
#[must_use]
pub fn collet_completion_specs() -> Vec<GeneratedCompletionSpec> {
    to_completion_specs()
}

/// Look up a generated Collet completion spec by binary name (`gauge`, `seam`, `stride`).
#[must_use]
pub fn lookup_collet_completion_spec(cmd: &str) -> Option<GeneratedCompletionSpec> {
    completion_for_command(cmd)
}

/// Return `true` when `cmd` has either a generated Collet spec or a static Borrowed Giant spec.
#[must_use]
pub fn has_builtin_spec(cmd: &str) -> bool {
    matches!(cmd, "gauge" | "seam" | "stride" | "reel") || lookup_static_spec(cmd).is_some()
}

/// Parse a simple user `.stride-spec` TOML file (`name = "..."`, `[subcommands]`, `[flags]`).
#[must_use]
pub fn parse_user_spec_toml(text: &str) -> Option<UserCommandSpec> {
    let mut name = String::new();
    let mut subcommands = Vec::new();
    let mut flags = Vec::new();
    let mut completes_git_refs = false;
    let mut section: u8 = 0;

    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let hdr = line
                .get(1..line.len().saturating_sub(1))
                .unwrap_or("")
                .trim();
            section = match hdr {
                "subcommands" => 1,
                "flags" => 2,
                _ => 0,
            };
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = unquote_toml(k.trim());
        let val = unquote_toml(v.trim());
        match section {
            0 if key == "name" => name = val,
            0 if key == "git_refs" => completes_git_refs = val == "true",
            1 if !key.is_empty() => subcommands.push((key, val)),
            2 if !key.is_empty() => flags.push((key, val)),
            _ => {}
        }
    }
    if name.is_empty() {
        return None;
    }
    Some(UserCommandSpec {
        name,
        subcommands,
        flags,
        completes_git_refs,
    })
}

fn unquote_toml(s: &str) -> String {
    let bytes = s.as_bytes();
    if bytes.len() >= 2
        && ((bytes.first() == Some(&b'"') && bytes.last() == Some(&b'"'))
            || (bytes.first() == Some(&b'\'') && bytes.last() == Some(&b'\'')))
    {
        return s
            .get(1..s.len().saturating_sub(1))
            .unwrap_or("")
            .to_string();
    }
    s.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_collet_completions_match_cli_specs_and_eliminate_drift() {
        let gauge = lookup_collet_completion_spec("gauge").expect("gauge spec");
        let gauge_subs: Vec<&str> = gauge.subcommands.iter().map(|e| e.label.as_str()).collect();
        assert_eq!(gauge_subs, vec!["signal"]);
        assert!(
            !gauge_subs.contains(&"ps")
                && !gauge_subs.contains(&"kill")
                && !gauge_subs.contains(&"cgroup")
        );
        let gauge_flags: Vec<&str> = gauge.flags.iter().map(|e| e.label.as_str()).collect();
        for f in [
            "--ports",
            "--summary",
            "--json",
            "--jsonl",
            "--theme",
            "--color",
            "--no-color",
        ] {
            assert!(gauge_flags.contains(&f), "missing gauge flag {f}");
        }

        let seam = lookup_collet_completion_spec("seam").expect("seam spec");
        assert!(seam.subcommands.is_empty(), "seam has no subcommands");
        assert!(seam.completes_git_refs);
        let seam_flags: Vec<&str> = seam.flags.iter().map(|e| e.label.as_str()).collect();
        for f in [
            "--staged",
            "--split",
            "--unified",
            "--pick-hunk",
            "--locate",
            "--hex",
            "--json",
            "--jsonl",
            "--theme",
            "--color",
        ] {
            assert!(seam_flags.contains(&f), "missing seam flag {f}");
        }

        let stride = lookup_collet_completion_spec("stride").expect("stride spec");
        let stride_subs: Vec<&str> = stride
            .subcommands
            .iter()
            .map(|e| e.label.as_str())
            .collect();
        for sub in [
            "prompt", "hook", "record", "history", "search", "jump", "pick", "complete", "theme",
            "import", "init",
        ] {
            assert!(
                stride_subs.contains(&sub),
                "missing stride subcommand {sub}"
            );
        }
        assert!(has_builtin_spec("gauge"));
        assert!(has_builtin_spec("seam"));
        assert!(has_builtin_spec("stride"));
        assert!(has_builtin_spec("reel"));
        assert!(has_builtin_spec("git"));
        assert!(!has_builtin_spec("nonexistent_tool_xyz"));
    }
}
