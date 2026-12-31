//! `stride theme <env|apply|adopt|osc|check|list>` implementation (RFC-0005 §3, RFC-0012).
//!
//! Zero `"process"` forks; atomic sentinel-guarded config writes under `~/.config/collet/theme/`.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use collet_cli::ColorChoice;
use collet_index::AdoptionClass;
use collet_schema::{EXIT_NEGATIVE, EXIT_OK};
use collet_term::bridges::{
    apply_sentinel_block, audit_palette_contrast, build_all_bridge_files, env_vars, terminal,
};
use collet_term::{PaletteId, SemanticTokens};

use crate::StartupEnv;
use crate::cmd_run::resolve_theme;
use crate::fs_atomic::{is_symlink, path_exists_lstat, write_atomic_0644};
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
    Adopt {
        palette: Option<PaletteId>,
        dir: Option<PathBuf>,
        write: bool,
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

fn resolve_tokens(env_snap: &StartupEnv, palette: Option<PaletteId>) -> SemanticTokens {
    let (tokens, _) = resolve_theme(env_snap, palette, ColorChoice::Auto, false);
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
        ThemeCmd::Adopt {
            palette,
            dir,
            write,
        } => run_adopt(env_snap, *palette, dir.as_deref(), *write),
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

struct AdoptTarget {
    name: &'static str,
    class: AdoptionClass,
    user_config: Option<PathBuf>,
    artifact_rel: &'static str,
    snippet: String,
}

fn build_adopt_targets(env_snap: &StartupEnv, theme_dir: &Path) -> Vec<AdoptTarget> {
    let tdir = theme_dir.display();
    let cfg = &env_snap.term.config_dir;
    let home = PathBuf::from(&env_snap.home_dir);
    let tmux_xdg = cfg.join("tmux").join("tmux.conf");
    let tmux_path = if path_exists_lstat(&tmux_xdg) || !path_exists_lstat(&home.join(".tmux.conf"))
    {
        tmux_xdg
    } else {
        home.join(".tmux.conf")
    };
    vec![
        AdoptTarget {
            name: "env",
            class: AdoptionClass::Env,
            user_config: None,
            artifact_rel: "env.sh",
            snippet: "eval \"$(stride theme env)\"".to_string(),
        },
        AdoptTarget {
            name: "ripgrep",
            class: AdoptionClass::Env,
            user_config: None,
            artifact_rel: "ripgreprc",
            snippet: format!("export RIPGREP_CONFIG_PATH='{tdir}/ripgreprc'"),
        },
        AdoptTarget {
            name: "eza",
            class: AdoptionClass::Env,
            user_config: None,
            artifact_rel: "eza/theme.yml",
            snippet: format!("export EZA_CONFIG_DIR='{tdir}/eza'"),
        },
        AdoptTarget {
            name: "bat",
            class: AdoptionClass::Env,
            user_config: None,
            artifact_rel: "env.sh",
            snippet: "export BAT_THEME='ansi'".to_string(),
        },
        AdoptTarget {
            name: "git",
            class: AdoptionClass::Include,
            user_config: Some(home.join(".gitconfig")),
            artifact_rel: "gitconfig-colors",
            snippet: format!("[include]\n\tpath = {tdir}/gitconfig-colors"),
        },
        AdoptTarget {
            name: "tmux",
            class: AdoptionClass::Include,
            user_config: Some(tmux_path),
            artifact_rel: "tmux-theme.conf",
            snippet: format!("source-file -q {tdir}/tmux-theme.conf"),
        },
        AdoptTarget {
            name: "alacritty",
            class: AdoptionClass::Include,
            user_config: Some(cfg.join("alacritty").join("alacritty.toml")),
            artifact_rel: "alacritty.toml",
            snippet: format!("[general]\nimport = [\"{tdir}/alacritty.toml\"]"),
        },
        AdoptTarget {
            name: "yazi",
            class: AdoptionClass::Slot,
            user_config: Some(cfg.join("yazi").join("theme.toml")),
            artifact_rel: "yazi-theme.toml",
            snippet: format!("copy or include {tdir}/yazi-theme.toml"),
        },
        AdoptTarget {
            name: "ghostty",
            class: AdoptionClass::Slot,
            user_config: Some(cfg.join("ghostty").join("config")),
            artifact_rel: "ghostty.conf",
            snippet: format!("config-file = ?{tdir}/ghostty.conf"),
        },
        AdoptTarget {
            name: "windows-terminal",
            class: AdoptionClass::Slot,
            user_config: Some(cfg.join("windows-terminal").join("settings.json")),
            artifact_rel: "windows-terminal.json",
            snippet: format!("import color scheme from {tdir}/windows-terminal.json"),
        },
    ]
}

fn write_theme_slots_no_symlink(
    tokens: &SemanticTokens,
    target_dir: &Path,
    pid: u32,
    out: &mut impl Write,
) -> Result<(), String> {
    let files = build_all_bridge_files(tokens, &target_dir.to_string_lossy());
    for bf in files {
        let dest = target_dir.join(bf.rel_path);
        if is_symlink(&dest) {
            writeln!(
                out,
                "refused (symlink): {} — update your dotfiles source repo instead",
                dest.display()
            )
            .map_err(|e| e.to_string())?;
            continue;
        }
        let final_content = if bf.sentinel_guarded {
            let existing = read_string_bounded(&dest, 1024 * 1024);
            apply_sentinel_block(existing.as_deref(), &bf.content)
        } else {
            bf.content
        };
        write_atomic_0644(&dest, final_content.as_bytes(), pid)?;
        writeln!(out, "wrote slot: {}", dest.display()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn describe_adopt_target(target: &AdoptTarget, theme_dir: &Path, write: bool) -> String {
    let artifact = theme_dir.join(target.artifact_rel);
    let Some(ref cfg_path) = target.user_config else {
        let verb = if write { "written" } else { "would write" };
        return format!(
            "{:<16}  {:<7}  env-only         {verb} {}; shell: {}",
            target.name,
            target.class.label(),
            artifact.display(),
            target.snippet
        );
    };
    let symlinked = is_symlink(cfg_path);
    let kind = if symlinked {
        "symlink(managed)"
    } else if path_exists_lstat(cfg_path) {
        "regular"
    } else {
        "absent"
    };
    let action = if symlinked {
        if write {
            format!(
                "refused (symlink): {} — update dotfiles source repo with: {}",
                cfg_path.display(),
                target.snippet.replace('\n', " / ")
            )
        } else {
            format!(
                "skip symlink {} — add to dotfiles source repo: {}",
                cfg_path.display(),
                target.snippet.replace('\n', " / ")
            )
        }
    } else {
        format!(
            "slot {} -> {}: {}",
            artifact.display(),
            cfg_path.display(),
            target.snippet.replace('\n', " / ")
        )
    };
    format!(
        "{:<16}  {:<7}  {:<16} {action}",
        target.name,
        target.class.label(),
        kind
    )
}

fn run_adopt(
    env_snap: &StartupEnv,
    palette: Option<PaletteId>,
    dir_override: Option<&Path>,
    write: bool,
) -> Result<i32, String> {
    let tokens = resolve_tokens(env_snap, palette);
    let target_dir = dir_override.unwrap_or(&env_snap.term.theme_dir);
    let targets = build_adopt_targets(env_snap, target_dir);
    let mut out = io::stdout().lock();
    let mode = if write { "write" } else { "dry-run" };
    writeln!(
        out,
        "stride theme adopt ({mode}, palette={})",
        tokens.id.canonical_name()
    )
    .map_err(|e| e.to_string())?;
    if write {
        write_theme_slots_no_symlink(&tokens, target_dir, env_snap.pid, &mut out)?;
    }
    writeln!(out, "TARGET            CLASS    DEST             ACTION")
        .map_err(|e| e.to_string())?;
    for target in &targets {
        let line = describe_adopt_target(target, target_dir, write);
        writeln!(out, "{line}").map_err(|e| e.to_string())?;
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
        EXIT_NEGATIVE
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
    use crate::cli_args::{StrideCmd, parse_stride_args};
    use crate::{CompleteEnv, HostCtx, ReelDoctorEnv, TermSnapshot};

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
                theme_hint: Some("strop-copper".to_string()),
                stdout_is_tty: true,
                theme_dir: dir.join("theme"),
                config_dir: dir.join(".config"),
                stride_init: Some("v3:osc133".to_string()),
                stride_lib: None,
                collet_theme: Some("strop-copper".to_string()),
                reel: ReelDoctorEnv::default(),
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

        let StrideCmd::Theme(cmd) = parse_stride_args(&[
            "theme".into(),
            "apply".into(),
            "--theme".into(),
            "strop-copper".into(),
            "--dir".into(),
            target_dir.to_string_lossy().into_owned(),
        ])
        .expect("parse apply") else {
            panic!("expected ThemeCmd");
        };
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

        let StrideCmd::Theme(check) = parse_stride_args(&[
            "theme".into(),
            "check".into(),
            "--theme".into(),
            "copper".into(),
        ])
        .expect("parse check") else {
            panic!("expected ThemeCmd");
        };
        assert_eq!(run_theme(&env_snap, &check).expect("check"), EXIT_OK);
    }

    #[test]
    fn theme_adopt_write_refuses_symlinks_and_writes_regular_slots() {
        let tmp = TempDir::new().expect("tempdir");
        let env_snap = test_env(tmp.path());
        let target_dir = tmp.path().join("theme");
        let store_dir = tmp.path().join("gripsack-store");
        fs::create_dir_all(&store_dir).expect("mkdir store");
        let store_tmux = store_dir.join("tmux.conf");
        fs::write(&store_tmux, "# gripsack immutable tmux\n").expect("write store tmux");
        let tmux_dir = tmp.path().join(".config").join("tmux");
        fs::create_dir_all(&tmux_dir).expect("mkdir tmux");
        let tmux_link = tmux_dir.join("tmux.conf");
        std::os::unix::fs::symlink(&store_tmux, &tmux_link).expect("symlink tmux");

        let StrideCmd::Theme(cmd) = parse_stride_args(&[
            "theme".into(),
            "adopt".into(),
            "--write".into(),
            "--theme".into(),
            "strop-copper".into(),
            "--dir".into(),
            target_dir.to_string_lossy().into_owned(),
        ])
        .expect("parse adopt") else {
            panic!("expected ThemeCmd");
        };
        assert_eq!(run_theme(&env_snap, &cmd).expect("adopt write"), EXIT_OK);
        assert!(target_dir.join("env.sh").exists());
        assert!(is_symlink(&tmux_link), "symlink must remain a symlink");
        assert_eq!(
            fs::read_to_string(&store_tmux).expect("read store"),
            "# gripsack immutable tmux\n",
            "symlink target must never be overwritten"
        );
    }
}
