//! Pure-safe (`#![forbid(unsafe_code)]`) Tier 2 filesystem, direct `.git`, `$VAR`,
//! and user `.stride-spec` candidate collectors for `libstride.so` (Issue #30).

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use collet_index::{
    BASH_BUILTINS, CompletionContext, CompletionItem, CompletionKind, IndexSnapshotView,
    UserCommandSpec, collect_spec_candidates, commondir_target, gitfile_target, has_builtin_spec,
    parse_completion_context, parse_user_spec_toml, quote_shell_candidate, rank_completions,
    relative_age,
};
use rustix::fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags, open, statat};
use rustix::io::{Errno, read};

use crate::bash_abi::{monotonic_us, realtime_ms};
use crate::path_cache::PathCache;

const PATH_SCAN_BUDGET_US: u64 = 25_000;
const MAX_DIR_ENTRIES: usize = 2_048;
const MAX_POPUP_ITEMS: usize = 48;

const COMMON_ENV_VARS: &[&str] = &[
    "HOME",
    "PATH",
    "PWD",
    "OLDPWD",
    "USER",
    "SHELL",
    "TERM",
    "COLORTERM",
    "EDITOR",
    "VISUAL",
    "PAGER",
    "LANG",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_RUNTIME_DIR",
    "NO_COLOR",
    "COLLET_PALETTE",
    "COLLET_THEME",
    "STRIDE_STAMP",
    "STRIDE_CLOCK",
    "STRIDE_STYLE",
    "STRIDE_KEYMAP",
    "STRIDE_DB",
    "STRIDE_INDEX",
    "CONTAINER_ID",
    "GRIPSACK_ENV",
];

/// Inputs for Tier 2 completion resolution inside `libstride.so` (`6` fields <= 12).
pub struct Tier2Query<'a> {
    pub line: &'a str,
    pub cursor_byte: usize,
    pub cwd: &'a Path,
    pub home_dir: &'a str,
    pub specs_dir: &'a Path,
    pub(crate) path: &'a PathCache,
    /// The loaded `stride-index.bin` bytes (empty when there is none).
    pub index: &'a [u8],
}

/// Check whether `ctx` has no Tier 2 static/user spec and should lazily query Bash `COMPREPLY`.
#[must_use]
pub fn should_query_compreply(ctx: &CompletionContext, specs_dir: &Path) -> bool {
    if ctx.word_index == 0 || ctx.is_var || ctx.cmd_name.is_empty() {
        return false;
    }
    if has_builtin_spec(&ctx.cmd_name) {
        return false;
    }
    let user_specs = load_user_specs(specs_dir);
    !user_specs.iter().any(|s| s.name == ctx.cmd_name)
}

/// Resolve ranked Tier 2 native completions + optional lazy `COMPREPLY` candidates.
pub fn resolve_completions(
    query: &Tier2Query<'_>,
    compreply: &[String],
) -> (CompletionContext, Vec<CompletionItem>) {
    let ctx = parse_completion_context(query.line, query.cursor_byte);
    let mut raw = Vec::new();
    if ctx.is_var {
        complete_env_vars(&ctx.prefix, &mut raw);
    } else if ctx.word_index == 0 && !ctx.is_path_like {
        complete_commands(&query.path.cmds, &mut raw);
    } else {
        collect_arg_candidates(&ctx, query, compreply, &mut raw);
    }
    let mut ranked = rank_completions(&ctx.prefix, raw, MAX_POPUP_ITEMS);
    describe_commands(&mut ranked, query);
    (ctx, ranked)
}

/// Say where each listed command lives and whether it has been run, from what is already
/// in memory: the `$PATH` cache and the history snapshot. Nothing is read or `stat()`-ed.
///
/// The description becomes `<place>\t<history>`, which the card lays out in two columns.
/// "not run yet" is claimed only when the snapshot holds the whole history.
fn describe_commands(items: &mut [CompletionItem], query: &Tier2Query<'_>) {
    let view = IndexSnapshotView::parse(query.index);
    let now_ms = realtime_ms();
    for item in items {
        let place = match item.kind {
            CompletionKind::Builtin => "builtin",
            CompletionKind::Command => query.path.home_of(&item.insert).unwrap_or(""),
            _ => continue,
        };
        let place = match place.strip_prefix(query.home_dir) {
            Some(rest) if !query.home_dir.is_empty() && rest.starts_with('/') => {
                format!("~{rest}")
            }
            _ => place.to_string(),
        };
        let history = match view.map(|v| (v.command_runs(&item.insert), v.is_complete())) {
            Some(((1, last), _)) => format!("ran once, {}", relative_age(now_ms, last)),
            Some(((runs @ 2.., last), _)) => {
                format!("ran {runs} times, {}", relative_age(now_ms, last))
            }
            Some((_, true)) => "not run yet".to_string(),
            _ => String::new(),
        };
        item.desc = format!("{place}\t{history}");
    }
}

fn collect_arg_candidates(
    ctx: &CompletionContext,
    query: &Tier2Query<'_>,
    compreply: &[String],
    raw: &mut Vec<CompletionItem>,
) {
    let user_specs = load_user_specs(query.specs_dir);
    let (spec_cands, wants_git) = collect_spec_candidates(ctx, &user_specs);
    raw.extend(spec_cands);
    if wants_git && !ctx.prefix.starts_with('-') {
        complete_git_refs(query.cwd, raw);
    }
    push_compreply(compreply, raw);
    if !ctx.prefix.starts_with('-') || ctx.is_path_like {
        complete_fs_paths(&ctx.prefix, query.cwd, query.home_dir, raw);
    }
}

fn push_compreply(compreply: &[String], raw: &mut Vec<CompletionItem>) {
    for item in compreply {
        let trimmed = item.trim();
        if !trimmed.is_empty() {
            raw.push(CompletionItem {
                insert: trimmed.to_string(),
                display: trimmed.to_string(),
                desc: "bash completion".to_string(),
                kind: CompletionKind::Custom,
                score: 0,
            });
        }
    }
}

fn complete_commands(path_cmds: &[String], out: &mut Vec<CompletionItem>) {
    for cmd in path_cmds {
        out.push(CompletionItem {
            insert: cmd.clone(),
            display: cmd.clone(),
            desc: "command".to_string(),
            kind: CompletionKind::Command,
            score: 0,
        });
    }
    for &b in BASH_BUILTINS {
        out.push(CompletionItem {
            insert: b.to_string(),
            display: b.to_string(),
            desc: "builtin".to_string(),
            kind: CompletionKind::Builtin,
            score: 0,
        });
    }
}

fn complete_env_vars(prefix: &str, out: &mut Vec<CompletionItem>) {
    let braced = prefix.starts_with("${");
    let stem = prefix
        .strip_prefix("${")
        .or_else(|| prefix.strip_prefix('$'))
        .unwrap_or("");
    for &name in COMMON_ENV_VARS {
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

fn complete_fs_paths(prefix: &str, cwd: &Path, home: &str, out: &mut Vec<CompletionItem>) {
    let deadline = monotonic_us().saturating_add(PATH_SCAN_BUDGET_US);
    let (dir_prefix, file_prefix, search_dir) = split_path_prefix(prefix, cwd, home);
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

    while let Some(Ok(entry)) = dir.read() {
        if seen >= MAX_DIR_ENTRIES || monotonic_us() > deadline {
            break;
        }
        seen = seen.saturating_add(1);
        push_fs_entry(&entry, &search_dir, &dir_prefix, show_hidden, out);
    }
}

fn push_fs_entry(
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
    let is_dir = entry_is_dir(entry.file_type(), search_dir, name);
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

fn entry_is_dir(ft: FileType, search_dir: &Path, name: &str) -> bool {
    match ft {
        FileType::Directory => true,
        FileType::Unknown | FileType::Symlink => {
            statat(CWD, search_dir.join(name), AtFlags::empty())
                .is_ok_and(|st| FileType::from_raw_mode(st.st_mode) == FileType::Directory)
        }
        _ => false,
    }
}

fn split_path_prefix(prefix: &str, cwd: &Path, home: &str) -> (String, String, PathBuf) {
    let cleaned = prefix.trim_start_matches(['"', '\'']);
    if let Some(rest) = cleaned.strip_prefix("~/") {
        let (sub, leaf) = split_dir_leaf(rest);
        return (
            format!("~/{sub}"),
            leaf.to_string(),
            PathBuf::from(home).join(sub),
        );
    }
    let (sub, leaf) = split_dir_leaf(cleaned);
    let search = if sub.is_empty() {
        cwd.to_path_buf()
    } else if Path::new(sub).is_absolute() {
        PathBuf::from(sub)
    } else {
        cwd.join(sub)
    };
    (sub.to_string(), leaf.to_string(), search)
}

fn split_dir_leaf(s: &str) -> (&str, &str) {
    if let Some(pos) = s.rfind('/') {
        let cut_at = pos.saturating_add(1);
        (s.get(..cut_at).unwrap_or(""), s.get(cut_at..).unwrap_or(""))
    } else {
        ("", s)
    }
}

fn complete_git_refs(cwd: &Path, out: &mut Vec<CompletionItem>) {
    let Some(git_dir) = find_git_common_dir(cwd) else {
        return;
    };
    let mut seen = BTreeSet::new();
    collect_loose_refs(&git_dir.join("refs/heads"), "", "branch", &mut seen, out);
    collect_loose_refs(&git_dir.join("refs/tags"), "", "tag", &mut seen, out);
    collect_packed_refs(&git_dir.join("packed-refs"), &mut seen, out);
}

/// The directory holding the repository's branches and tags. In a linked worktree `.git`
/// is a file naming the worktree's own git directory, whose `commondir` file leads on to
/// the main repository, where the refs are.
fn find_git_common_dir(start: &Path) -> Option<PathBuf> {
    let mut cur = start;
    for _ in 0..16 {
        let dot_git = cur.join(".git");
        if let Ok(st) = statat(CWD, &dot_git, AtFlags::empty()) {
            if FileType::from_raw_mode(st.st_mode) == FileType::Directory {
                return Some(dot_git);
            }
            if let Some(raw) = read_text_bounded(&dot_git, 2048)
                && let Some(target) = gitfile_target(&raw)
            {
                // `join` keeps an absolute target as it is.
                let git_dir = cur.join(target);
                let common = read_text_bounded(&git_dir.join("commondir"), 2048);
                return Some(match common.as_deref().and_then(commondir_target) {
                    Some(target) => git_dir.join(target),
                    None => git_dir,
                });
            }
        }
        cur = cur.parent()?;
    }
    None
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
        if count >= 256 {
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
        if entry.file_type() == FileType::Directory {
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
    let Some(text) = read_text_bounded(packed, 256 * 1024) else {
        return;
    };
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
        if count >= 64 {
            break;
        }
        count = count.saturating_add(1);
        let Ok(name) = entry.file_name().to_str() else {
            continue;
        };
        if name.ends_with(".toml")
            && let Some(raw) = read_text_bounded(&specs_dir.join(name), 32 * 1024)
            && let Some(spec) = parse_user_spec_toml(&raw)
        {
            out.push(spec);
        }
    }
    out
}

pub(crate) fn read_text_bounded(path: &Path, max_bytes: usize) -> Option<String> {
    let fd = open(path, OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty()).ok()?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match read(&fd, &mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if buf.len().saturating_add(n) > max_bytes {
                    break;
                }
                buf.extend_from_slice(chunk.get(..n).unwrap_or(b""));
            }
            Err(Errno::INTR) => continue,
            Err(_) => return None,
        }
    }
    Some(String::from_utf8_lossy(&buf).into_owned())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn linked_worktree_completes_the_branches_of_its_main_repository() {
        let td = tempfile::tempdir().expect("tempdir");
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
        complete_git_refs(&sub, &mut out);
        let mut names: Vec<&str> = out.iter().map(|c| c.display.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["feat/list", "main", "v1.0"]);
    }
}
