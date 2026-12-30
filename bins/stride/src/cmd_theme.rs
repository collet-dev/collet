//! `stride theme <env|apply|osc|check|list>` implementation (RFC-0005 §3).
//!
//! Zero `"process"` forks; atomic sentinel-guarded config writes under `~/.config/collet/theme/`.

use std::io::{self, Write};
use std::path::PathBuf;

use collet_schema::{EXIT_ERROR, EXIT_OK};
use collet_term::bridges::{
    apply_sentinel_block, audit_palette_contrast, build_all_bridge_files, env_vars, terminal,
};
use collet_term::{PaletteId, SemanticTokens};

use crate::StartupEnv;
use crate::cli_args::next_val;
use crate::cmd_run::resolve_theme;
use crate::fs_atomic::write_atomic_0644;
use crate::git_probe::read_string_bounded;

/// Subcommands under `stride theme`.
#[derive(Debug, Clone)]
pub enum ThemeCmd {
    Env {
        palette: Option<PaletteId>,
        config_dir: Option<PathBuf>,
    },
    Apply {
        palette: Option<PaletteId>,
        dir: Option<PathBuf>,
        dry_run: bool,
    },
    Osc {
        palette: Option<PaletteId>,
    },
    Check {
        palette: Option<PaletteId>,
        json: bool,
    },
    List {
        json: bool,
    },
}

fn parse_palette_flag(args: &[String], idx: usize, flag: &str) -> Result<PaletteId, String> {
    let name = next_val(args, idx, flag)?;
    PaletteId::from_name(name).ok_or_else(|| format!("unknown palette: {name}"))
}

/// Parse arguments following `stride theme`.
pub fn parse_theme_args(args: &[String]) -> Result<ThemeCmd, String> {
    let sub = args.first().map_or("list", String::as_str);
    let rest = args.get(1..).unwrap_or(&[]);
    match sub {
        "env" => parse_env(rest),
        "apply" => parse_apply(rest),
        "osc" => parse_osc(rest),
        "check" => parse_check(rest),
        "list" => parse_list(rest),
        other => Err(format!(
            "unknown theme subcommand '{other}' (expected env|apply|osc|check|list)"
        )),
    }
}

fn parse_env(args: &[String]) -> Result<ThemeCmd, String> {
    let mut palette = None;
    let mut config_dir = None;
    let mut i: usize = 0;
    while i < args.len() {
        let flag = args.get(i).map_or("", String::as_str);
        match flag {
            "--theme" | "--palette" | "-t" => {
                i = i.saturating_add(1);
                palette = Some(parse_palette_flag(args, i, flag)?);
            }
            "--dir" | "--config-dir" => {
                i = i.saturating_add(1);
                config_dir = Some(PathBuf::from(next_val(args, i, flag)?));
            }
            other if !other.starts_with('-') && palette.is_none() => {
                palette = Some(
                    PaletteId::from_name(other)
                        .ok_or_else(|| format!("unknown palette: {other}"))?,
                );
            }
            other => return Err(format!("unknown theme env option: {other}")),
        }
        i = i.saturating_add(1);
    }
    Ok(ThemeCmd::Env {
        palette,
        config_dir,
    })
}

fn parse_apply(args: &[String]) -> Result<ThemeCmd, String> {
    let mut palette = None;
    let mut dir = None;
    let mut dry_run = false;
    let mut i: usize = 0;
    while i < args.len() {
        let flag = args.get(i).map_or("", String::as_str);
        match flag {
            "--theme" | "--palette" | "-t" => {
                i = i.saturating_add(1);
                palette = Some(parse_palette_flag(args, i, flag)?);
            }
            "--dir" | "--config-dir" => {
                i = i.saturating_add(1);
                dir = Some(PathBuf::from(next_val(args, i, flag)?));
            }
            "--dry-run" => dry_run = true,
            other if !other.starts_with('-') && palette.is_none() => {
                palette = Some(
                    PaletteId::from_name(other)
                        .ok_or_else(|| format!("unknown palette: {other}"))?,
                );
            }
            other => return Err(format!("unknown theme apply option: {other}")),
        }
        i = i.saturating_add(1);
    }
    Ok(ThemeCmd::Apply {
        palette,
        dir,
        dry_run,
    })
}

fn parse_osc(args: &[String]) -> Result<ThemeCmd, String> {
    let mut palette = None;
    let mut i: usize = 0;
    while i < args.len() {
        let flag = args.get(i).map_or("", String::as_str);
        match flag {
            "--theme" | "--palette" | "-t" => {
                i = i.saturating_add(1);
                palette = Some(parse_palette_flag(args, i, flag)?);
            }
            other if !other.starts_with('-') && palette.is_none() => {
                palette = Some(
                    PaletteId::from_name(other)
                        .ok_or_else(|| format!("unknown palette: {other}"))?,
                );
            }
            other => return Err(format!("unknown theme osc option: {other}")),
        }
        i = i.saturating_add(1);
    }
    Ok(ThemeCmd::Osc { palette })
}

fn parse_check(args: &[String]) -> Result<ThemeCmd, String> {
    let mut palette = None;
    let mut json = false;
    let mut i: usize = 0;
    while i < args.len() {
        let flag = args.get(i).map_or("", String::as_str);
        match flag {
            "--json" => json = true,
            "--theme" | "--palette" | "-t" => {
                i = i.saturating_add(1);
                palette = Some(parse_palette_flag(args, i, flag)?);
            }
            other if !other.starts_with('-') && palette.is_none() => {
                palette = Some(
                    PaletteId::from_name(other)
                        .ok_or_else(|| format!("unknown palette: {other}"))?,
                );
            }
            other => return Err(format!("unknown theme check option: {other}")),
        }
        i = i.saturating_add(1);
    }
    Ok(ThemeCmd::Check { palette, json })
}

fn parse_list(args: &[String]) -> Result<ThemeCmd, String> {
    let mut json = false;
    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            other => return Err(format!("unknown theme list option: {other}")),
        }
    }
    Ok(ThemeCmd::List { json })
}

fn resolve_tokens(env_snap: &StartupEnv, palette: Option<PaletteId>) -> SemanticTokens {
    let (tokens, _) = resolve_theme(env_snap, palette);
    tokens
}

/// Execute a parsed [`ThemeCmd`] and return its process exit code.
pub fn run_theme(env_snap: &StartupEnv, cmd: &ThemeCmd) -> Result<i32, String> {
    match cmd {
        ThemeCmd::Env {
            palette,
            config_dir,
        } => {
            let tokens = resolve_tokens(env_snap, *palette);
            let dir = config_dir.as_deref().unwrap_or(&env_snap.term.theme_dir);
            let out = env_vars::render_env_exports(&tokens, &dir.to_string_lossy());
            io::stdout()
                .lock()
                .write_all(out.as_bytes())
                .map(|()| EXIT_OK)
                .map_err(|e| e.to_string())
        }
        ThemeCmd::Osc { palette } => {
            let tokens = resolve_tokens(env_snap, *palette);
            let seq = terminal::osc_palette_sequences(&tokens);
            let mut stdout = io::stdout().lock();
            stdout
                .write_all(seq.as_bytes())
                .and_then(|()| stdout.flush())
                .map(|()| EXIT_OK)
                .map_err(|e| e.to_string())
        }
        ThemeCmd::Apply {
            palette,
            dir,
            dry_run,
        } => run_apply(env_snap, *palette, dir.as_deref(), *dry_run),
        ThemeCmd::Check { palette, json } => run_check(env_snap, *palette, *json),
        ThemeCmd::List { json } => run_list(*json),
    }
}

fn run_apply(
    env_snap: &StartupEnv,
    palette: Option<PaletteId>,
    dir_override: Option<&std::path::Path>,
    dry_run: bool,
) -> Result<i32, String> {
    let tokens = resolve_tokens(env_snap, palette);
    let target_dir = dir_override.unwrap_or(&env_snap.term.theme_dir);
    let files = build_all_bridge_files(&tokens, &target_dir.to_string_lossy());
    let mut out = io::stdout().lock();
    for bf in files {
        let dest = target_dir.join(bf.rel_path);
        let final_content = if bf.sentinel_guarded {
            let existing = read_string_bounded(&dest, 1024 * 1024);
            apply_sentinel_block(existing.as_deref(), &bf.content)
        } else {
            bf.content
        };
        if !dry_run {
            write_atomic_0644(&dest, final_content.as_bytes(), env_snap.pid)?;
        }
        let verb = if dry_run { "would write" } else { "wrote" };
        writeln!(out, "{verb} {}", dest.display()).map_err(|e| e.to_string())?;
    }
    Ok(EXIT_OK)
}

fn run_check(env_snap: &StartupEnv, palette: Option<PaletteId>, json: bool) -> Result<i32, String> {
    let tokens = resolve_tokens(env_snap, palette);
    let report = audit_palette_contrast(&tokens);
    let mut out = io::stdout().lock();
    if json {
        let checks_json: Vec<String> = report
            .checks
            .iter()
            .map(|c| {
                format!(
                    "{{\"role\":\"{}\",\"surface\":\"{}\",\"contrast_x100\":{},\"min_required_x100\":{},\"passed\":{}}}",
                    c.role, c.surface, c.contrast_x100, c.min_required_x100, c.passed
                )
            })
            .collect();
        writeln!(
            out,
            "{{\"palette\":\"{}\",\"type_distinct_from_focus\":{},\"ansi16_passed\":{},\"all_passed\":{},\"checks\":[{}]}}",
            report.palette,
            report.type_distinct_from_focus,
            report.ansi16_passed,
            report.all_passed,
            checks_json.join(",")
        )
        .map_err(|e| e.to_string())?;
    } else {
        let status = if report.all_passed { "PASS" } else { "FAIL" };
        writeln!(
            out,
            "palette={} status={status} type_distinct_from_focus={} ansi16_passed={} checks={}",
            report.palette,
            report.type_distinct_from_focus,
            report.ansi16_passed,
            report.checks.len()
        )
        .map_err(|e| e.to_string())?;
        for c in &report.checks {
            let tag = if c.passed { "ok" } else { "FAIL" };
            writeln!(
                out,
                "  [{tag}] {:<18} over {:<8} {}.{:02}:1 (min {}.{:02}:1)",
                c.role,
                c.surface,
                c.contrast_x100 / 100,
                c.contrast_x100 % 100,
                c.min_required_x100 / 100,
                c.min_required_x100 % 100,
            )
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(if report.all_passed {
        EXIT_OK
    } else {
        EXIT_ERROR
    })
}

fn run_list(json: bool) -> Result<i32, String> {
    let mut out = io::stdout().lock();
    if json {
        let items: Vec<String> = PaletteId::ALL
            .iter()
            .map(|p| format!("\"{}\"", p.canonical_name()))
            .collect();
        writeln!(out, "{{\"palettes\":[{}]}}", items.join(",")).map_err(|e| e.to_string())?;
    } else {
        for p in PaletteId::ALL {
            let aliases = match p {
                PaletteId::StropCopper => " (aliases: copper, strop, wada-263)",
                PaletteId::AlderOlive => " (aliases: olive, wada-268)",
                PaletteId::ColletDark => " (alias: carbide)",
                PaletteId::AlderDark => " (alias: alder)",
                PaletteId::AlderLight => " (aliases: copper-light, light, wada-343)",
                PaletteId::AnsiInherited => " (aliases: ansi, inherited)",
                PaletteId::ColletLight => "",
            };
            writeln!(out, "{}{aliases}", p.canonical_name()).map_err(|e| e.to_string())?;
        }
    }
    Ok(EXIT_OK)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use collet_term::bridges::{SENTINEL_BEGIN, SENTINEL_END};
    use tempfile::TempDir;

    use super::*;
    use crate::{CompleteEnv, HostCtx, TermSnapshot};

    fn test_env(dir: &std::path::Path) -> StartupEnv {
        StartupEnv {
            home_dir: dir.to_string_lossy().into_owned(),
            cwd: dir.to_path_buf(),
            db_path: dir.join("stride.sqlite"),
            index_path: dir.join("stride.bin"),
            stride_bin: "stride".to_string(),
            pid: std::process::id(),
            stride_skip: false,
            term: TermSnapshot {
                no_color: false,
                term: Some("xterm-256color".to_string()),
                colorterm: Some("truecolor".to_string()),
                alder_theme: Some("strop-copper".to_string()),
                palette_hint: None,
                theme_dir: dir.join("theme"),
            },
            host: HostCtx {
                cols: 120,
                gripsack_env: None,
                grove_id: None,
                container_runtime: None,
                ssh_host: None,
                cross_fs: false,
                prompt_stamp: None,
                prompt_style: collet_index::PromptStyle::KilnStamp,
            },
            complete: CompleteEnv {
                path_env: String::new(),
                env_var_names: Vec::new(),
                specs_dir: dir.join("specs"),
                comp_line: None,
                comp_point: None,
            },
        }
    }

    #[test]
    fn theme_apply_writes_all_bridges_and_preserves_user_lines_idempotently() {
        let tmp = TempDir::new().expect("tempdir");
        let env_snap = test_env(tmp.path());
        let target_dir = tmp.path().join("theme");
        fs::create_dir_all(&target_dir).expect("mkdir");
        let tmux = target_dir.join("tmux-theme.conf");
        fs::write(&tmux, "# keep my custom tmux line\nset -g mouse on\n").expect("seed tmux");

        let cmd = parse_theme_args(&[
            "apply".into(),
            "--theme".into(),
            "strop-copper".into(),
            "--dir".into(),
            target_dir.to_string_lossy().into_owned(),
        ])
        .expect("parse apply");
        assert_eq!(run_theme(&env_snap, &cmd).expect("apply 1"), EXIT_OK);

        let first = fs::read_to_string(&tmux).expect("read tmux");
        assert!(first.contains("# keep my custom tmux line"));
        assert!(first.contains(SENTINEL_BEGIN));
        assert!(first.contains(SENTINEL_END));
        assert!(first.contains("#2a2826"));

        assert_eq!(run_theme(&env_snap, &cmd).expect("apply 2"), EXIT_OK);
        let second = fs::read_to_string(&tmux).expect("read tmux 2");
        assert_eq!(first, second);

        for rel in [
            "env.sh",
            "ripgreprc",
            "eza/theme.yml",
            "yazi-theme.toml",
            "gitconfig-colors",
            "glamour.json",
            "fastfetch.jsonc",
            "windows-terminal.json",
            "ghostty.conf",
            "alacritty.toml",
        ] {
            assert!(target_dir.join(rel).exists(), "missing bridge file {rel}");
        }

        let check = parse_theme_args(&["check".into(), "--theme".into(), "copper".into()])
            .expect("parse check");
        assert_eq!(run_theme(&env_snap, &check).expect("check"), EXIT_OK);
    }
}
