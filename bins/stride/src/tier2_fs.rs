//! Tier 2 native Rust `Tab` completers & DrvFS-safe `$PATH` executable cache
//! (RFC-0004 §2.3, Issue #21).
//!
//! Zero `"process"` forks, zero ambient `std::fs`/`std::env`, hard `25 ms` monotonic
//! deadline on `9p`/DrvFS mounts, direct `.git` refs/packed-refs/index completion, and
//! optional `$XDG_CONFIG_HOME/collet/specs/*.toml` user spec loader.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use collet_index::{
    BASH_BUILTINS, CompletionContext, CompletionItem, CompletionKind, UserCommandSpec,
    blake3_128_pair, collect_spec_candidates, is_slow_fs_magic, parse_completion_context,
    parse_user_spec_toml, quote_shell_candidate, rank_completions, slow_mount_admits,
};
use rustix::fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags, accessat, fstatfs, open, statat};

use crate::git_probe::{discover_git, monotonic_us, read_file_bounded, read_string_bounded};

const DRVFS_CACHE_TTL_US: u64 = 60_000_000;
const PATH_SCAN_BUDGET_US: u64 = 25_000;
const MAX_DIR_ENTRIES: usize = 4_096;

/// Mount-safe hash-keyed `$PATH` executable cache (zero `stat()` per keystroke).
#[derive(Debug, Default)]
pub struct PathExecCache {
    path_hash: (u64, u64),
    last_refresh_us: u64,
    has_drvfs: bool,
    executables: BTreeSet<String>,
}

impl PathExecCache {
    /// Refresh the `$PATH` executable table only when `$PATH` changes (or after 60s TTL).
    pub fn refresh_if_needed(&mut self, path_env: &str) {
        let now = monotonic_us();
        let h = blake3_128_pair(path_env.as_bytes());
        if h == self.path_hash
            && !self.executables.is_empty()
            && (!self.has_drvfs || now.saturating_sub(self.last_refresh_us) < DRVFS_CACHE_TTL_US)
        {
            return;
        }
        self.executables.clear();
        self.path_hash = h;
        self.last_refresh_us = now;
        self.has_drvfs = false;

        for raw_dir in path_env.split(':') {
            if raw_dir.is_empty() {
                continue;
            }
            if scan_exec_dir(Path::new(raw_dir), &mut self.executables) {
                self.has_drvfs = true;
            }
        }
    }

    /// Borrow cached `$PATH` executable names.
    #[must_use]
    pub fn executables(&self) -> &BTreeSet<String> {
        &self.executables
    }
}

/// Runtime inputs captured at startup for Tier 2 completion.
#[derive(Debug, Clone)]
pub struct Tier2Env<'a> {
    pub cwd: &'a Path,
    pub home_dir: &'a str,
    pub path_env: &'a str,
    pub env_var_names: &'a [String],
    pub specs_dir: &'a Path,
    pub cross_fs: bool,
    pub path_budget_us: u64,
}

/// Compute ranked Tier 2 completions for `line` at `cursor_byte` with zero subprocess forks.
#[must_use]
pub fn complete_line_tier2(
    line: &str,
    cursor_byte: usize,
    env: &Tier2Env<'_>,
    limit: usize,
) -> (CompletionContext, Vec<CompletionItem>) {
    let ctx = parse_completion_context(line, cursor_byte);
    let mut raw: Vec<CompletionItem> = Vec::new();

    if ctx.is_var {
        complete_env_vars(&ctx.prefix, env.env_var_names, &mut raw);
        let ranked = rank_completions(&ctx.prefix, raw, limit);
        return (ctx, ranked);
    }

    if ctx.word_index == 0 && !ctx.is_path_like {
        let mut cache = PathExecCache::default();
        cache.refresh_if_needed(env.path_env);
        for cmd in cache.executables() {
            raw.push(CompletionItem {
                insert: cmd.clone(),
                display: cmd.clone(),
                desc: "command".to_string(),
                kind: CompletionKind::Command,
                score: 0,
            });
        }
        for &b in BASH_BUILTINS {
            raw.push(CompletionItem {
                insert: b.to_string(),
                display: b.to_string(),
                desc: "builtin".to_string(),
                kind: CompletionKind::Builtin,
                score: 0,
            });
        }
        let ranked = rank_completions(&ctx.prefix, raw, limit);
        return (ctx, ranked);
    }

    let user_specs = load_user_specs(env.specs_dir);
    let (spec_cands, wants_git) = collect_spec_candidates(&ctx, &user_specs);
    raw.extend(spec_cands);

    if wants_git && !ctx.prefix.starts_with('-') {
        complete_git_refs_direct(env.cwd, env.cross_fs, &mut raw);
    }

    if !ctx.prefix.starts_with('-') || ctx.is_path_like {
        let budget = if env.path_budget_us == 0 {
            PATH_SCAN_BUDGET_US
        } else {
            env.path_budget_us
        };
        complete_fs_paths(&ctx.prefix, env.cwd, env.home_dir, budget, &mut raw);
    }

    let ranked = rank_completions(&ctx.prefix, raw, limit);
    (ctx, ranked)
}

fn complete_env_vars(prefix: &str, names: &[String], out: &mut Vec<CompletionItem>) {
    let braced = prefix.starts_with("${");
    let stem = prefix
        .strip_prefix("${")
        .or_else(|| prefix.strip_prefix('$'))
        .unwrap_or("");
    for name in names {
        if !stem.is_empty()
            && !name
                .to_ascii_lowercase()
                .contains(&stem.to_ascii_lowercase())
        {
            continue;
        }
        let rendered = if braced {
            format!("${{{name}}}")
        } else {
            format!("${name}")
        };
        out.push(CompletionItem {
            insert: rendered.clone(),
            display: rendered,
            desc: "env".to_string(),
            kind: CompletionKind::EnvVar,
            score: 0,
        });
    }
}

fn complete_fs_paths(
    prefix: &str,
    cwd: &Path,
    home_dir: &str,
    budget_us: u64,
    out: &mut Vec<CompletionItem>,
) {
    let deadline = monotonic_us().saturating_add(budget_us);
    let (dir_prefix, file_prefix, search_dir) = split_path_prefix(prefix, cwd, home_dir);
    let Ok(fd) = open(
        &search_dir,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return;
    };
    let Ok(mut dir) = Dir::new(fd) else {
        return;
    };
    let show_hidden = file_prefix.starts_with('.');
    let mut seen: usize = 0;

    while let Some(entry_res) = dir.read() {
        if seen >= MAX_DIR_ENTRIES || monotonic_us() > deadline {
            break;
        }
        seen = seen.saturating_add(1);
        if let Ok(entry) = entry_res {
            push_dir_entry(&entry, &search_dir, &dir_prefix, show_hidden, out);
        }
    }
}

fn push_dir_entry(
    entry: &rustix::fs::DirEntry,
    search_dir: &Path,
    dir_prefix: &str,
    show_hidden: bool,
    out: &mut Vec<CompletionItem>,
) {
    let Ok(name) = entry.file_name().to_str() else {
        return;
    };
    if name == "." || name == ".." || (!show_hidden && name.starts_with('.')) {
        return;
    }
    let is_dir = is_entry_dir(entry.file_type(), search_dir, name);
    let full_raw = format!("{dir_prefix}{name}");
    let insert = quote_shell_candidate(&full_raw, is_dir);
    let display = if is_dir {
        format!("{full_raw}/")
    } else {
        full_raw
    };
    out.push(CompletionItem {
        insert,
        display,
        desc: if is_dir { "dir" } else { "file" }.to_string(),
        kind: if is_dir {
            CompletionKind::Dir
        } else {
            CompletionKind::Path
        },
        score: 0,
    });
}

fn is_entry_dir(ft: FileType, search_dir: &Path, name: &str) -> bool {
    match ft {
        FileType::Directory => true,
        FileType::Unknown | FileType::Symlink => {
            statat(CWD, search_dir.join(name), AtFlags::empty())
                .is_ok_and(|st| FileType::from_raw_mode(st.st_mode) == FileType::Directory)
        }
        _ => false,
    }
}

fn split_path_prefix(prefix: &str, cwd: &Path, home_dir: &str) -> (String, String, PathBuf) {
    let cleaned = prefix.trim_start_matches(['"', '\'']);
    if let Some(rest) = cleaned.strip_prefix("~/") {
        let (sub_dir, leaf) = split_dir_leaf(rest);
        let search = PathBuf::from(home_dir).join(sub_dir);
        return (format!("~/{sub_dir}"), leaf.to_string(), search);
    }
    let (sub_dir, leaf) = split_dir_leaf(cleaned);
    let search = if sub_dir.is_empty() {
        cwd.to_path_buf()
    } else if Path::new(sub_dir).is_absolute() {
        PathBuf::from(sub_dir)
    } else {
        cwd.join(sub_dir)
    };
    (sub_dir.to_string(), leaf.to_string(), search)
}

fn split_dir_leaf(s: &str) -> (&str, &str) {
    if let Some(pos) = s.rfind('/') {
        let cut = pos.saturating_add(1);
        (s.get(..cut).unwrap_or(""), s.get(cut..).unwrap_or(""))
    } else {
        ("", s)
    }
}

fn complete_git_refs_direct(cwd: &Path, cross_fs: bool, out: &mut Vec<CompletionItem>) {
    let Some(repo) = discover_git(cwd, cross_fs) else {
        return;
    };
    // Branches and tags live in the common directory: the main repository's `.git`, also
    // when `cwd` is inside a linked worktree.
    let git_dir = repo.common_dir;
    let mut refs = BTreeSet::new();
    collect_loose_refs(&git_dir.join("refs/heads"), "", "branch", &mut refs, out);
    collect_loose_refs(&git_dir.join("refs/tags"), "", "tag", &mut refs, out);
    collect_loose_refs(&git_dir.join("refs/remotes"), "", "remote", &mut refs, out);
    collect_packed_refs(&git_dir.join("packed-refs"), &mut refs, out);
}

fn collect_loose_refs(
    dir: &Path,
    prefix: &str,
    desc: &str,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<CompletionItem>,
) {
    let Ok(fd) = open(
        dir,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return;
    };
    let Ok(mut it) = Dir::new(fd) else {
        return;
    };
    let mut count: usize = 0;
    while let Some(Ok(entry)) = it.read() {
        if count >= 512 {
            break;
        }
        count = count.saturating_add(1);
        let Ok(name) = entry.file_name().to_str() else {
            continue;
        };
        if name == "." || name == ".." || name == "HEAD" {
            continue;
        }
        let full = if prefix.is_empty() {
            name.to_string()
        } else {
            format!("{prefix}/{name}")
        };
        if entry.file_type() == rustix::fs::FileType::Directory {
            collect_loose_refs(&dir.join(name), &full, desc, seen, out);
        } else if seen.insert(full.clone()) {
            out.push(CompletionItem {
                insert: quote_shell_candidate(&full, false),
                display: full,
                desc: desc.to_string(),
                kind: CompletionKind::GitRef,
                score: 0,
            });
        }
    }
}

fn collect_packed_refs(packed: &Path, seen: &mut BTreeSet<String>, out: &mut Vec<CompletionItem>) {
    let Some(bytes) = read_file_bounded(packed, 512 * 1024) else {
        return;
    };
    let text = String::from_utf8_lossy(&bytes);
    for line in text.lines() {
        if line.starts_with('#') || line.starts_with('^') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let _oid = parts.next();
        let Some(refname) = parts.next() else {
            continue;
        };
        let (short, desc) = if let Some(b) = refname.strip_prefix("refs/heads/") {
            (b, "branch")
        } else if let Some(t) = refname.strip_prefix("refs/tags/") {
            (t, "tag")
        } else if let Some(r) = refname.strip_prefix("refs/remotes/") {
            (r, "remote")
        } else {
            continue;
        };
        if seen.insert(short.to_string()) {
            out.push(CompletionItem {
                insert: quote_shell_candidate(short, false),
                display: short.to_string(),
                desc: desc.to_string(),
                kind: CompletionKind::GitRef,
                score: 0,
            });
        }
    }
}

fn load_user_specs(specs_dir: &Path) -> Vec<UserCommandSpec> {
    let mut out = Vec::new();
    let Ok(fd) = open(
        specs_dir,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return out;
    };
    let Ok(mut dir) = Dir::new(fd) else {
        return out;
    };
    let mut count: usize = 0;
    while let Some(Ok(entry)) = dir.read() {
        if count >= 128 {
            break;
        }
        count = count.saturating_add(1);
        let Ok(name) = entry.file_name().to_str() else {
            continue;
        };
        if !name.ends_with(".toml") {
            continue;
        }
        if let Some(raw) = read_string_bounded(&specs_dir.join(name), 64 * 1024)
            && let Some(spec) = parse_user_spec_toml(&raw)
        {
            out.push(spec);
        }
    }
    out
}

/// Add the commands in one `$PATH` directory to `out`; returns whether it is on a slow
/// mount (9p/DrvFS, CIFS, SMB, NFS).
///
/// The directory is opened once: the same descriptor says which filesystem it is on and
/// lists it. Which entries count is `collet_index::slow_mount_admits`, the rule
/// `libstride.so` applies too: on DrvFS only `.exe` and extension-less names (ADR-0004).
fn scan_exec_dir(dir_path: &Path, out: &mut BTreeSet<String>) -> bool {
    let Ok(fd) = open(
        dir_path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return false;
    };
    let magic = fstatfs(&fd).map_or(0, |st| st.f_type);
    let is_slow = is_slow_fs_magic(magic);
    let Ok(dir) = Dir::new(fd) else {
        return is_slow;
    };
    for entry in dir.take(MAX_DIR_ENTRIES).flatten() {
        let Ok(name) = entry.file_name().to_str() else {
            continue;
        };
        if name == "."
            || name == ".."
            || !matches!(
                entry.file_type(),
                FileType::RegularFile | FileType::Symlink | FileType::Unknown
            )
        {
            continue;
        }
        let runnable = match slow_mount_admits(magic, name) {
            Some(known) => known,
            None => {
                let path = dir_path.join(name);
                accessat(CWD, path, rustix::fs::Access::EXEC_OK, AtFlags::empty()).is_ok()
            }
        };
        if runnable {
            out.insert(name.to_string());
        }
    }
    is_slow
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn completes_paths_git_refs_specs_and_sanitizes_untrusted_names() {
        let td = TempDir::new().expect("tempdir");
        let dir_fd = open(
            td.path().join("hello world.txt"),
            OFlags::CREATE | OFlags::WRONLY | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .expect("create file");
        drop(dir_fd);

        let env = Tier2Env {
            cwd: td.path(),
            home_dir: "/tmp",
            path_env: "/usr/bin:/bin",
            env_var_names: &["STRIDE_DB".to_string(), "HOME".to_string()],
            specs_dir: td.path(),
            cross_fs: false,
            path_budget_us: 25_000,
        };

        let (_, path_items) = complete_line_tier2("cat hel", 7, &env, 20);
        assert!(path_items.iter().any(|c| c.insert == "hello\\ world.txt"));

        let (_, var_items) = complete_line_tier2("echo $STR", 9, &env, 20);
        assert!(var_items.iter().any(|c| c.insert == "$STRIDE_DB"));

        let (_, spec_items) = complete_line_tier2("cargo ch", 8, &env, 20);
        assert_eq!(spec_items.first().map(|c| c.insert.as_str()), Some("check"));

        // The repository is built here, never the one the test runs in: a CI checkout of a
        // pull request has a detached HEAD and no local branch. The loose and packed refs
        // give the time limit below a repository of ordinary size to hold against.
        let git = td.path().join("repo/.git");
        let sub = td.path().join("repo/bins/tool");
        for dir in [&git.join("refs/heads/topic"), &sub] {
            fs::create_dir_all(dir).expect("mkdir");
        }
        let oid = "0123456789abcdef0123456789abcdef01234567";
        fs::write(git.join("HEAD"), "ref: refs/heads/main\n").expect("HEAD");
        fs::write(git.join("refs/heads/main"), oid).expect("main");
        let mut packed = String::new();
        for n in 0..64 {
            fs::write(git.join(format!("refs/heads/topic/{n}")), oid).expect("topic");
            packed.push_str(&format!("{oid} refs/tags/v0.{n}.0\n"));
        }
        fs::write(git.join("packed-refs"), packed).expect("packed");

        let repo_env = Tier2Env { cwd: &sub, ..env };
        let t0 = monotonic_us();
        let (_, git_items) = complete_line_tier2("git switch ma", 13, &repo_env, 20);
        let dt_us = monotonic_us().saturating_sub(t0);
        assert!(git_items.iter().any(|c| c.display == "main"));
        assert!(dt_us < 10_000, "git ref completion took {dt_us} us");
    }

    #[test]
    fn linked_worktree_completes_the_branches_of_its_main_repository() {
        let td = TempDir::new().expect("tempdir");
        let git = td.path().join("main/.git");
        let own = git.join("worktrees/topic");
        let sub = td.path().join("wt/src");
        for dir in [
            &git.join("refs/heads/feat"),
            &git.join("refs/tags"),
            &own,
            &sub,
        ] {
            fs::create_dir_all(dir).expect("mkdir");
        }
        let oid = "0123456789abcdef0123456789abcdef01234567";
        fs::write(git.join("refs/heads/main"), oid).expect("main");
        fs::write(git.join("refs/heads/feat/list"), oid).expect("feat/list");
        fs::write(git.join("packed-refs"), format!("{oid} refs/tags/v1.0\n")).expect("packed");
        fs::write(own.join("commondir"), "../..\n").expect("commondir");
        fs::write(
            td.path().join("wt/.git"),
            format!("gitdir: {}\n", own.display()),
        )
        .expect("gitfile");

        let mut out = Vec::new();
        complete_git_refs_direct(&sub, false, &mut out);
        let mut names: Vec<&str> = out.iter().map(|c| c.display.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["feat/list", "main", "v1.0"]);
    }
}
