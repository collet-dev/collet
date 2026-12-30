//! Compiled declarative `.stride-spec` tables for Collet instruments and Borrowed Giants
//! + pure zero-dep user `.toml` spec parser (RFC-0004 §2.3.2, Issue #21).
//!
//! Zero `man`/`groff` scraping, zero regex, zero panics or slice indexing.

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

/// Compiled static specifications for Collet (`gauge`, `seam`, `stride`) and Borrowed Giants.
pub const BUILTIN_SPECS: &[StaticCommandSpec] = &[
    StaticCommandSpec {
        name: "stride",
        subcommands: &[
            s("prompt", "Render sub-2ms zero-fork PS1 prompt"),
            s("hook", "Record command + render PS1 in one call"),
            s("record", "Record a command into SQLite WAL"),
            s("history", "Query fuzzy history (--json/--jsonl)"),
            s("search", "Interactive Ctrl-R inline history drawer"),
            s("jump", "Frecency directory jump (z/zi)"),
            s("pick", "Generic stdin fuzzy choice drawer"),
            s("complete", "Tier 2 native shell completions"),
            s("import", "Import bash_history or Atuin SQLite"),
            s("init", "Emit Bash Stage A/B integration script"),
        ],
        flags: &[
            s("--json", "Emit canonical Collet v1 JSON envelope"),
            s("--jsonl", "Emit streaming v1 JSONL records"),
            s("--multi", "Allow multi-select in stride pick"),
            s("--query", "Initial fuzzy query string"),
            s("--scope", "History scope (global|cwd|repo|session)"),
            s("--exit-zero", "Filter to exit-0 commands only"),
            s("--compact", "Single-line compact prompt layout"),
            s("--with-z", "Enable z/zi directory jumper functions"),
            s("--help", "Show usage summary"),
            s("--version", "Print stride version"),
        ],
        completes_git_refs: false,
    },
    StaticCommandSpec {
        name: "gauge",
        subcommands: &[
            s("ps", "Snapshot process tree"),
            s("kill", "PID-reuse-safe process signal"),
            s("cgroup", "Cgroup attribution summary"),
        ],
        flags: &[
            s("--json", "Emit gauge.snapshot.v1 JSON"),
            s("--tree", "Show process forest hierarchy"),
            s("--sort", "Sort metric (cpu|rss|pid)"),
            s("--interval-ms", "Refresh interval in milliseconds"),
            s("--help", "Show usage summary"),
        ],
        completes_git_refs: false,
    },
    StaticCommandSpec {
        name: "seam",
        subcommands: &[
            s("diff", "View semantic diff hunks"),
            s("status", "Show worktree status"),
            s("log", "Inspect commit diffs"),
        ],
        flags: &[
            s("--staged", "Inspect staged index diff"),
            s("--split", "Side-by-side split view"),
            s("--unified", "Unified diff view"),
            s("--json", "Emit seam.diff.v1 JSON"),
            s("--help", "Show usage summary"),
        ],
        completes_git_refs: true,
    },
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

/// Lookup a compiled static command spec by binary name.
#[must_use]
pub fn lookup_static_spec(cmd: &str) -> Option<&'static StaticCommandSpec> {
    BUILTIN_SPECS.iter().find(|spec| spec.name == cmd)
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
