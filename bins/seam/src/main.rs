//! `seam` binary entrypoint (`#[tauten::startup]` capability minting & mode dispatch,
//! RFC-0003 §1.2, §5.1, §7.3, Issue #11).
//!
//! Strictly `effects = ["fs.read", "fs.write", "clock", "env"]` — zero `"process"` forks,
//! `#![forbid(unsafe_code)]`, zero panics, zero unchecked indexing.

#![forbid(unsafe_code)]

mod cli;
mod git_loader;
mod git_rename;
mod git_tree;
mod loop_tty;
mod output;
mod stdin_stream;

use std::io::{self, Write};
use std::os::fd::AsFd;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use collet_diff::{
    DiffDocument, DiffSourceV1, DocumentKind, FileDiff, HexDocument, JsonStreamDoc, PlainDocument,
    SeamUiConfig, StreamKind, apply_intraline_to_hunk, is_binary_blob, parse_unified_patch,
    sniff_json_stream, sniff_stream_kind, split_lines,
};
use collet_schema::{EXIT_ERROR, EXIT_OK, EXIT_USAGE};
use collet_term::{ColorTier, SemanticTokens, TermCaps, TermEnv};
use rustix::fs::{AtFlags, Mode, OFlags, fstat, open, statat};

use crate::cli::{CliConfig, HELP_TEXT, OutputMode, parse_args};
use crate::git_loader::{load_git_diff, looks_like_git_revspec};
use crate::git_rename::build_file_diff_from_bytes;
use crate::git_tree::DiffOpts;
use crate::loop_tty::run_interactive;
use crate::output::{
    SeamClock, emit_diff_json, emit_diff_jsonl, emit_inline, read_target_at,
    write_stdout_epipe_safe,
};
use crate::stdin_stream::{init_stdin_stream, read_all_stdin};

const MAX_PAGER_FILE_BYTES: usize = 64 * 1024 * 1024;

struct StartupEnv {
    no_color: bool,
    term: Option<String>,
    colorterm: Option<String>,
    theme_hint: Option<String>,
    cwd: PathBuf,
    stdin_is_piped: bool,
    stdout_is_tty: bool,
    cols: u16,
}

fn stdin_has_piped_input() -> bool {
    let stdin = rustix::stdio::stdin();
    if rustix::termios::isatty(stdin) {
        return false;
    }
    let Ok(st) = fstat(stdin) else {
        return false;
    };
    let ftype = st.st_mode & 0o170_000;
    ftype == 0o010_000 || ftype == 0o140_000 || (ftype == 0o100_000 && st.st_size > 0)
}

fn exit_from_code(code: i32) -> ExitCode {
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

fn is_readable_target_at(cwd_fd: std::os::fd::BorrowedFd<'_>, path: &str) -> bool {
    statat(cwd_fd, path, AtFlags::empty()).is_ok_and(|st| {
        let ftype = st.st_mode & 0o170_000;
        ftype == 0o100_000 || ftype == 0o010_000 || ftype == 0o020_000
    })
}

fn build_doc_from_bytes(cfg: &CliConfig, title: &str, bytes: Vec<u8>) -> DocumentKind {
    if cfg.flags.hex || is_binary_blob(&bytes) {
        return DocumentKind::Hex(HexDocument::new(title, bytes));
    }
    if sniff_json_stream(&bytes)
        && let Some(jdoc) = JsonStreamDoc::parse(title, &bytes)
    {
        return DocumentKind::JsonStream(jdoc);
    }
    let fl = split_lines(&bytes);
    let owned: Vec<Vec<u8>> = fl.lines.into_iter().map(<[u8]>::to_vec).collect();
    DocumentKind::PlainText(PlainDocument::new(title, owned, fl.eof_newline))
}

#[derive(Clone, Copy)]
struct RenderEnv {
    clock: SeamClock,
    tokens: SemanticTokens,
    tier: ColorTier,
    cols: u16,
}

fn emit_or_run_diff(
    cfg: &CliConfig,
    label: String,
    source: DiffSourceV1,
    files: Vec<FileDiff>,
    renv: RenderEnv,
) -> io::Result<bool> {
    let has_changes = !files.is_empty();
    match cfg.output_mode {
        OutputMode::JsonCompact => emit_diff_json(source, &files, false, renv.clock)?,
        OutputMode::JsonFull => emit_diff_json(source, &files, true, renv.clock)?,
        OutputMode::Jsonl => emit_diff_jsonl(&files, false, renv.clock)?,
        OutputMode::Inline => {
            let doc = DocumentKind::Diff(DiffDocument::new(label, files));
            emit_inline(&doc, renv.cols, &renv.tokens, renv.tier)?;
        }
        OutputMode::Interactive => {
            let doc = DocumentKind::Diff(DiffDocument::new(label, files));
            let ui_cfg = SeamUiConfig {
                initial_mode: cfg.initial_mode,
                hide_sidebar: cfg.flags.no_sidebar,
                pick_hunk: cfg.flags.pick_hunk,
                locate: cfg.flags.locate,
            };
            run_interactive(
                doc,
                ui_cfg,
                renv.tokens,
                renv.tier,
                cfg.quit_if_one_screen,
                None,
            )?;
        }
    }
    Ok(has_changes)
}

fn parse_stdin_patch_with_intraline(raw: &[u8]) -> Vec<FileDiff> {
    let mut files = parse_unified_patch(raw);
    for f in &mut files {
        if let collet_diff::FilePayload::Text(ref mut txt) = f.payload {
            for h in &mut txt.hunks {
                apply_intraline_to_hunk(h);
            }
        }
    }
    files
}

fn dispatch_stdin_inline(cfg: &CliConfig, raw: Vec<u8>, renv: RenderEnv) -> io::Result<bool> {
    let doc = if cfg.flags.hex {
        DocumentKind::Hex(HexDocument::new("stdin (hex)", raw))
    } else if sniff_stream_kind(&raw) == StreamKind::UnifiedDiff {
        let files = parse_stdin_patch_with_intraline(&raw);
        DocumentKind::Diff(DiffDocument::new("stdin (patch)", files))
    } else {
        build_doc_from_bytes(cfg, "stdin", raw)
    };
    emit_inline(&doc, renv.cols, &renv.tokens, renv.tier)?;
    Ok(false)
}

fn dispatch_stdin_mode(cfg: &CliConfig, renv: RenderEnv) -> io::Result<bool> {
    let stdin_fd = rustix::stdio::stdin();
    if cfg.output_mode == OutputMode::Inline {
        let raw = read_all_stdin(stdin_fd)?;
        return dispatch_stdin_inline(cfg, raw, renv);
    }
    if cfg.output_mode != OutputMode::Interactive {
        let raw = read_all_stdin(stdin_fd)?;
        let files = parse_stdin_patch_with_intraline(&raw);
        return emit_or_run_diff(
            cfg,
            "stdin (patch)".to_string(),
            DiffSourceV1::StdinPatch,
            files,
            renv,
        );
    }
    let (doc, streamer) =
        init_stdin_stream(stdin_fd, renv.clock, cfg.flags.hex, cfg.quit_if_one_screen)?;
    let ui_cfg = SeamUiConfig {
        initial_mode: cfg.initial_mode,
        hide_sidebar: cfg.flags.no_sidebar,
        pick_hunk: cfg.flags.pick_hunk,
        locate: cfg.flags.locate,
    };
    run_interactive(
        doc,
        ui_cfg,
        renv.tokens,
        renv.tier,
        cfg.quit_if_one_screen,
        Some((stdin_fd, streamer)),
    )?;
    Ok(false)
}

fn dispatch_two_files(
    cfg: &CliConfig,
    cwd_fd: std::os::fd::BorrowedFd<'_>,
    old_p: &str,
    new_p: &str,
    renv: RenderEnv,
) -> io::Result<bool> {
    let old_b = read_target_at(cwd_fd, old_p, MAX_PAGER_FILE_BYTES)?;
    let new_b = read_target_at(cwd_fd, new_p, MAX_PAGER_FILE_BYTES)?;
    let opts = DiffOpts {
        whitespace: cfg.whitespace,
        context: cfg.context_radius,
    };
    let file = build_file_diff_from_bytes(
        Some(old_p.to_string()),
        Some(new_p.to_string()),
        Some(&old_b),
        Some(&new_b),
        opts,
    );
    let files = if file.hunks().is_empty() && !file.is_binary() {
        Vec::new()
    } else {
        vec![file]
    };
    emit_or_run_diff(
        cfg,
        format!("{old_p} ↔ {new_p}"),
        DiffSourceV1::FilePair {
            old_path: old_p.to_string(),
            new_path: new_p.to_string(),
        },
        files,
        renv,
    )
}

fn dispatch_single_file(
    cfg: &CliConfig,
    cwd_fd: std::os::fd::BorrowedFd<'_>,
    path: &str,
    renv: RenderEnv,
) -> io::Result<bool> {
    let bytes = read_target_at(cwd_fd, path, MAX_PAGER_FILE_BYTES)?;
    let doc = build_doc_from_bytes(cfg, path, bytes);
    if cfg.output_mode == OutputMode::Inline {
        emit_inline(&doc, renv.cols, &renv.tokens, renv.tier)?;
        return Ok(false);
    }
    let ui_cfg = SeamUiConfig {
        initial_mode: cfg.initial_mode,
        hide_sidebar: true,
        pick_hunk: false,
        locate: cfg.flags.locate,
    };
    run_interactive(
        doc,
        ui_cfg,
        renv.tokens,
        renv.tier,
        cfg.quit_if_one_screen,
        None,
    )?;
    Ok(false)
}

fn run_with_caps(
    cfg: &CliConfig,
    env: &StartupEnv,
    cwd_fd: std::os::fd::BorrowedFd<'_>,
    renv: RenderEnv,
) -> io::Result<bool> {
    let explicit_stdin = cfg.targets.first().is_some_and(|t| t == "-");
    if explicit_stdin || (env.stdin_is_piped && cfg.targets.is_empty() && !cfg.staged) {
        return dispatch_stdin_mode(cfg, renv);
    }

    if let (Some(a), Some(b)) = (cfg.targets.first(), cfg.targets.get(1))
        && !cfg.staged
        && is_readable_target_at(cwd_fd, a)
        && is_readable_target_at(cwd_fd, b)
    {
        return dispatch_two_files(cfg, cwd_fd, a, b, renv);
    }

    if let Some(first) = cfg.targets.first()
        && cfg.targets.len() == 1
        && !cfg.staged
        && is_readable_target_at(cwd_fd, first)
        && !looks_like_git_revspec(Path::new(&env.cwd), first)
    {
        return dispatch_single_file(cfg, cwd_fd, first, renv);
    }

    let revspec = cfg.targets.first().map(String::as_str);
    let opts = DiffOpts {
        whitespace: cfg.whitespace,
        context: cfg.context_radius,
    };
    let loaded = load_git_diff(&env.cwd, cfg.staged, revspec, &cfg.pathspecs, opts)?;
    emit_or_run_diff(cfg, loaded.source_label, loaded.source, loaded.files, renv)
}

#[tauten::startup]
fn main() -> ExitCode {
    let clock = SeamClock::mint();
    let env = StartupEnv {
        no_color: std::env::var("NO_COLOR").is_ok_and(|v| !v.is_empty()),
        term: std::env::var("TERM").ok(),
        colorterm: std::env::var("COLORTERM").ok(),
        theme_hint: std::env::var("COLLET_THEME")
            .ok()
            .or_else(|| std::env::var("ALDER_THEME").ok()),
        cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        stdin_is_piped: stdin_has_piped_input(),
        stdout_is_tty: rustix::termios::isatty(rustix::stdio::stdout()),
        cols: std::env::var("COLUMNS")
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(100),
    };

    let args: Vec<String> = std::env::args().skip(1).collect();
    let cfg = match parse_args(&args) {
        Ok(c) => c,
        Err(msg) => {
            let _ = writeln!(io::stderr().lock(), "seam: {msg}");
            return exit_from_code(EXIT_USAGE);
        }
    };

    if cfg.show_help {
        let _ = write_stdout_epipe_safe(HELP_TEXT.as_bytes());
        return exit_from_code(EXIT_OK);
    }
    if cfg.show_version {
        let line = format!("seam {}\n", env!("CARGO_PKG_VERSION"));
        let _ = write_stdout_epipe_safe(line.as_bytes());
        return exit_from_code(EXIT_OK);
    }

    let caps = TermCaps::detect(&TermEnv {
        no_color: cfg.flags.no_color || env.no_color,
        term: env.term.as_deref(),
        colorterm: env.colorterm.as_deref(),
        is_tty: env.stdout_is_tty || cfg.output_mode == OutputMode::Interactive,
        alder_theme: cfg.theme.as_deref().or(env.theme_hint.as_deref()),
    });
    let tokens = SemanticTokens::for_palette(caps.preferred_palette);

    let cwd_fd = match open(
        &env.cwd,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(e) => {
            let _ = writeln!(
                io::stderr().lock(),
                "seam: cannot open working directory: {e}"
            );
            return exit_from_code(EXIT_ERROR);
        }
    };

    let renv = RenderEnv {
        clock,
        tokens,
        tier: caps.color_tier,
        cols: env.cols,
    };
    match run_with_caps(&cfg, &env, cwd_fd.as_fd(), renv) {
        Ok(has_changes) => {
            if cfg.flags.exit_code && has_changes {
                exit_from_code(1)
            } else {
                exit_from_code(EXIT_OK)
            }
        }
        Err(e) => {
            let _ = writeln!(io::stderr().lock(), "seam: {e}");
            exit_from_code(EXIT_ERROR)
        }
    }
}
