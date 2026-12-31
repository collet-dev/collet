//! `stride doctor [--json]` implementation (RFC-0012, Issue #43).
//!
//! Strictly zero `"process"` forks, zero ambient `std::env` or `std::fs` calls:
//! all environment variables are read once from `StartupEnv::term` (`#[tauten::startup]`)
//! and all files are read via `rustix::fs` bounded helpers.

use std::io::{self, Write};
use std::os::fd::BorrowedFd;
use std::path::{Path, PathBuf};

use collet_cli::ColorChoice;
use collet_index::{
    AdoptionClass, DoctorCheckV1, DoctorReportV1, DoctorStatus, build_doctor_envelope,
    render_doctor_report, score_doctor_checks,
};
use collet_schema::{EXIT_NEGATIVE, EXIT_OK, to_canonical_json};
use collet_term::ColorTier;

use crate::cli_args::DoctorArgs;
use crate::cmd_doctor_reel::check_reel;
use crate::cmd_run::resolve_theme;
use crate::fs_atomic::{is_readable_file, path_exists_lstat};
use crate::git_probe::read_string_bounded;
use crate::{StartupEnv, StrideClock};

const MAX_CONFIG_BYTES: usize = 512 * 1024;
const LEGACY_COPPER_HEX: &str = "#e08a52";
const CANONICAL_COPPER_HEX: &str = "#e8985f";

/// Execute `stride doctor [--json]` and return `EXIT_OK` when `fail == 0`,
/// or `EXIT_NEGATIVE` (`1`) when `fail > 0`.
pub fn run_doctor(
    env_snap: &StartupEnv,
    args: &DoctorArgs,
    clock: StrideClock,
    reel_dir_fd: Option<BorrowedFd<'_>>,
) -> Result<i32, String> {
    let (tokens, tier) = resolve_theme(env_snap, args.palette, args.color, args.no_color);
    let report = collect_doctor_report(env_snap, tokens.id.canonical_name(), reel_dir_fd);
    let exit_code = if report.summary.fail == 0 {
        EXIT_OK
    } else {
        EXIT_NEGATIVE
    };
    let mut out = io::stdout().lock();
    if args.json {
        let envelope = build_doctor_envelope(report, clock.now_unix_ms());
        let json = to_canonical_json(&envelope).map_err(|e| e.to_string())?;
        writeln!(out, "{json}").map_err(|e| e.to_string())?;
    } else {
        let effective_tier =
            if matches!(args.color, ColorChoice::Auto) && !env_snap.term.stdout_is_tty {
                ColorTier::NoColor
            } else {
                tier
            };
        let rendered = render_doctor_report(&report, &tokens, effective_tier);
        out.write_all(rendered.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    Ok(exit_code)
}

/// Collect all workstation checks without forking any subprocess.
#[must_use]
pub fn collect_doctor_report(
    env_snap: &StartupEnv,
    palette_name: &str,
    reel_dir_fd: Option<BorrowedFd<'_>>,
) -> DoctorReportV1 {
    let cfg = &env_snap.term.config_dir;
    let tmux_xdg = cfg.join("tmux").join("tmux.conf");
    let tmux_path = if path_exists_lstat(&tmux_xdg) {
        tmux_xdg
    } else {
        PathBuf::from(&env_snap.home_dir).join(".tmux.conf")
    };
    let checks = vec![
        check_stride_init(env_snap),
        check_libstride(env_snap),
        check_reel(env_snap, reel_dir_fd),
        check_theme_env(env_snap),
        check_theme_dir(env_snap),
        check_git_config(env_snap),
        check_optional_palette_cfg(
            "yazi_theme",
            "palette",
            AdoptionClass::Slot,
            &cfg.join("yazi").join("theme.toml"),
            &[CANONICAL_COPPER_HEX, "collet"],
            "migrate #e08a52 -> #e8985f (Wada Plate 263) in dotfiles yazi/theme.toml",
            "run 'stride theme adopt' for yazi adoption details",
        ),
        check_optional_palette_cfg(
            "tmux_conf",
            "palette",
            AdoptionClass::Include,
            &tmux_path,
            &["tmux-theme.conf", CANONICAL_COPPER_HEX],
            "migrate #e08a52 -> #e8985f or source ~/.config/collet/theme/tmux-theme.conf",
            "add 'source-file -q ~/.config/collet/theme/tmux-theme.conf' to tmux.conf",
        ),
        check_herdr_cursor(env_snap),
        check_optional_palette_cfg(
            "windows_terminal",
            "terminal",
            AdoptionClass::Slot,
            &cfg.join("windows-terminal").join("settings.json"),
            &["collet", "strop copper", CANONICAL_COPPER_HEX],
            "migrate #e08a52 -> #e8985f (Wada Plate 263)",
            "import ~/.config/collet/theme/windows-terminal.json in Windows Terminal",
        ),
        check_optional_palette_cfg(
            "ghostty",
            "terminal",
            AdoptionClass::Slot,
            &cfg.join("ghostty").join("config"),
            &["collet", "ghostty.conf", CANONICAL_COPPER_HEX],
            "migrate #e08a52 -> #e8985f (Wada Plate 263)",
            "add 'config-file = ?~/.config/collet/theme/ghostty.conf' to ghostty config",
        ),
        check_optional_palette_cfg(
            "alacritty",
            "terminal",
            AdoptionClass::Include,
            &cfg.join("alacritty").join("alacritty.toml"),
            &["alacritty.toml", "collet", CANONICAL_COPPER_HEX],
            "migrate #e08a52 -> #e8985f (Wada Plate 263)",
            "add 'import = [\"~/.config/collet/theme/alacritty.toml\"]' to alacritty.toml",
        ),
    ];
    let summary = score_doctor_checks(&checks);
    DoctorReportV1 {
        palette: palette_name.to_string(),
        summary,
        checks,
    }
}

fn mk(
    id: &str,
    group: &str,
    adoption: AdoptionClass,
    status: DoctorStatus,
    detail: String,
    hint: Option<&str>,
) -> DoctorCheckV1 {
    DoctorCheckV1 {
        id: id.to_string(),
        group: group.to_string(),
        adoption,
        status,
        detail,
        hint: hint.map(str::to_string),
    }
}

fn contains_ci(haystack: &str, needle_lower: &str) -> bool {
    haystack.to_ascii_lowercase().contains(needle_lower)
}

fn check_stride_init(env_snap: &StartupEnv) -> DoctorCheckV1 {
    let (status, detail, hint) = match env_snap.term.stride_init.as_deref() {
        Some(v) if v.starts_with("v3:osc133") => {
            (DoctorStatus::Ok, format!("COLLET_STRIDE_INIT={v}"), None)
        }
        Some(v) => (
            DoctorStatus::Warn,
            format!("COLLET_STRIDE_INIT={v} (expected v3:osc133*)"),
            Some("re-eval 'eval \"$(stride init bash --with-z)\"' in ~/.bashrc"),
        ),
        None => (
            DoctorStatus::Fail,
            "COLLET_STRIDE_INIT unset".to_string(),
            Some("add 'eval \"$(stride init bash --with-z)\"' to ~/.bashrc"),
        ),
    };
    mk(
        "stride_init",
        "shell",
        AdoptionClass::Env,
        status,
        detail,
        hint,
    )
}

fn check_libstride(env_snap: &StartupEnv) -> DoctorCheckV1 {
    let mut candidates: Vec<PathBuf> = Vec::with_capacity(4);
    if let Some(ref explicit) = env_snap.term.stride_lib
        && !explicit.is_empty()
    {
        candidates.push(PathBuf::from(explicit));
    }
    if !env_snap.home_dir.is_empty() {
        candidates.push(PathBuf::from(&env_snap.home_dir).join(".local/lib/bash/libstride.so"));
    }
    candidates.push(PathBuf::from("/usr/lib64/bash/libstride.so"));
    candidates.push(PathBuf::from("/run/host/usr/lib64/bash/libstride.so"));

    for cand in &candidates {
        if is_readable_file(cand) {
            return mk(
                "libstride",
                "shell",
                AdoptionClass::Native,
                DoctorStatus::Ok,
                format!("readable at {}", cand.display()),
                None,
            );
        }
    }
    mk(
        "libstride",
        "shell",
        AdoptionClass::Native,
        DoctorStatus::Warn,
        "libstride.so not found (Stage A fallback active)".to_string(),
        Some("install libstride.so to ~/.local/lib/bash/libstride.so or set STRIDE_LIB"),
    )
}

fn check_theme_env(env_snap: &StartupEnv) -> DoctorCheckV1 {
    if env_snap.term.no_color {
        return mk(
            "theme_env",
            "theme",
            AdoptionClass::Env,
            DoctorStatus::Ok,
            "NO_COLOR active (structural monochrome)".to_string(),
            None,
        );
    }
    let truecolor = env_snap
        .term
        .colorterm
        .as_deref()
        .is_some_and(|c| contains_ci(c, "truecolor") || contains_ci(c, "24bit"));
    let (status, detail, hint) = match (env_snap.term.collet_theme.as_deref(), truecolor) {
        (Some(t), true) => (
            DoctorStatus::Ok,
            format!("COLLET_THEME={t}, COLORTERM=truecolor"),
            None,
        ),
        (Some(t), false) => (
            DoctorStatus::Warn,
            format!("COLLET_THEME={t}, COLORTERM missing truecolor"),
            Some("export COLORTERM=truecolor in your terminal profile"),
        ),
        (None, _) => (
            DoctorStatus::Warn,
            "COLLET_THEME unset".to_string(),
            Some("add 'eval \"$(stride theme env)\"' to ~/.bashrc"),
        ),
    };
    mk(
        "theme_env",
        "theme",
        AdoptionClass::Env,
        status,
        detail,
        hint,
    )
}

fn check_theme_dir(env_snap: &StartupEnv) -> DoctorCheckV1 {
    let required = ["env.sh", "gitconfig-colors", "ripgreprc", "eza/theme.yml"];
    let missing: Vec<&str> = required
        .into_iter()
        .filter(|rel| !is_readable_file(&env_snap.term.theme_dir.join(rel)))
        .collect();
    let present = 4usize.saturating_sub(missing.len());
    let (status, detail, hint) = if missing.is_empty() {
        (
            DoctorStatus::Ok,
            format!(
                "4/4 core theme artifacts in {}",
                env_snap.term.theme_dir.display()
            ),
            None,
        )
    } else if present == 0 {
        (
            DoctorStatus::Fail,
            format!(
                "0/4 core theme artifacts in {}",
                env_snap.term.theme_dir.display()
            ),
            Some("run 'stride theme apply'"),
        )
    } else {
        (
            DoctorStatus::Warn,
            format!(
                "{present}/4 core theme artifacts (missing: {})",
                missing.join(", ")
            ),
            Some("run 'stride theme apply'"),
        )
    };
    mk(
        "theme_dir",
        "theme",
        AdoptionClass::Slot,
        status,
        detail,
        hint,
    )
}

fn check_git_config(env_snap: &StartupEnv) -> DoctorCheckV1 {
    let primary = PathBuf::from(&env_snap.home_dir).join(".gitconfig");
    let xdg = env_snap.term.config_dir.join("git").join("config");
    let Some(text) = read_string_bounded(&primary, MAX_CONFIG_BYTES)
        .or_else(|| read_string_bounded(&xdg, MAX_CONFIG_BYTES))
    else {
        return mk(
            "git_config",
            "adoption",
            AdoptionClass::Include,
            DoctorStatus::Warn,
            "~/.gitconfig not found".to_string(),
            Some("run 'stride theme adopt' for git include & seam pager lines"),
        );
    };
    let has_colors = text.contains("gitconfig-colors");
    let has_seam = text.lines().any(|l| {
        let t = l.trim();
        !t.starts_with('#') && !t.starts_with(';') && contains_ci(t, "pager") && t.contains("seam")
    });
    let (status, detail, hint) = match (has_seam, has_colors) {
        (true, true) => (
            DoctorStatus::Ok,
            "seam pager and gitconfig-colors include configured",
            None,
        ),
        (true, false) => (
            DoctorStatus::Warn,
            "seam pager set, gitconfig-colors include missing",
            Some("add '[include] path = ~/.config/collet/theme/gitconfig-colors' to ~/.gitconfig"),
        ),
        (false, true) => (
            DoctorStatus::Warn,
            "gitconfig-colors included, seam pager not configured",
            Some("set '[core] pager = seam -F' in ~/.gitconfig"),
        ),
        (false, false) => (
            DoctorStatus::Warn,
            "missing seam pager and gitconfig-colors include",
            Some("run 'stride theme adopt' to see ~/.gitconfig lines"),
        ),
    };
    mk(
        "git_config",
        "adoption",
        AdoptionClass::Include,
        status,
        detail.to_string(),
        hint,
    )
}

fn check_herdr_cursor(env_snap: &StartupEnv) -> DoctorCheckV1 {
    let path = env_snap.term.config_dir.join("herdr").join("config.toml");
    if !path_exists_lstat(&path) {
        return mk(
            "herdr_cursor",
            "terminal",
            AdoptionClass::Native,
            DoctorStatus::Skip,
            "herdr/config.toml absent".to_string(),
            None,
        );
    }
    let Some(text) = read_string_bounded(&path, MAX_CONFIG_BYTES) else {
        return mk(
            "herdr_cursor",
            "terminal",
            AdoptionClass::Native,
            DoctorStatus::Warn,
            format!("could not read {}", path.display()),
            Some("verify permissions on ~/.config/herdr/config.toml"),
        );
    };
    let has_native = text.lines().any(|line| {
        let t = line.trim();
        !t.starts_with('#')
            && t.split_once('=').is_some_and(|(k, v)| {
                k.trim() == "host_cursor" && v.trim().trim_matches(['"', '\'']) == "native"
            })
    });
    let (status, detail, hint) = if has_native {
        (
            DoctorStatus::Ok,
            "host_cursor = \"native\" configured",
            None,
        )
    } else {
        (
            DoctorStatus::Warn,
            "host_cursor = \"native\" not found in herdr/config.toml",
            Some("set host_cursor = \"native\" in ~/.config/herdr/config.toml"),
        )
    };
    mk(
        "herdr_cursor",
        "terminal",
        AdoptionClass::Native,
        status,
        detail.to_string(),
        hint,
    )
}

fn check_optional_palette_cfg(
    id: &str,
    group: &str,
    adoption: AdoptionClass,
    path: &Path,
    needles: &[&str],
    drift_hint: &str,
    warn_hint: &str,
) -> DoctorCheckV1 {
    if !path_exists_lstat(path) {
        return mk(
            id,
            group,
            adoption,
            DoctorStatus::Skip,
            format!("{id} config absent"),
            None,
        );
    }
    let Some(text) = read_string_bounded(path, MAX_CONFIG_BYTES) else {
        return mk(
            id,
            group,
            adoption,
            DoctorStatus::Warn,
            format!("could not read {}", path.display()),
            Some(warn_hint),
        );
    };
    if contains_ci(&text, LEGACY_COPPER_HEX) {
        mk(
            id,
            group,
            adoption,
            DoctorStatus::Fail,
            format!(
                "stale pre-#1035 copper #e08a52 detected in {}",
                path.display()
            ),
            Some(drift_hint),
        )
    } else if needles.iter().any(|n| contains_ci(&text, n)) {
        mk(
            id,
            group,
            adoption,
            DoctorStatus::Ok,
            format!("{id} aligned with collet / #e8985f"),
            None,
        )
    } else {
        mk(
            id,
            group,
            adoption,
            DoctorStatus::Warn,
            format!("{id} present without collet theme reference"),
            Some(warn_hint),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::fd::AsFd;

    use rustix::fs::{Mode, OFlags, open};
    use tempfile::TempDir;

    use super::*;
    use crate::{CompleteEnv, HostCtx, ReelDoctorEnv, TermSnapshot};

    fn synth_env(dir: &Path, init: Option<&str>) -> StartupEnv {
        let cfg = dir.join(".config");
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
                stdout_is_tty: false,
                theme_dir: cfg.join("collet").join("theme"),
                config_dir: cfg,
                stride_init: init.map(str::to_string),
                stride_lib: None,
                collet_theme: Some("strop-copper".to_string()),
                reel: ReelDoctorEnv {
                    opt_in: false,
                    disabled: false,
                    runtime_collet_dir: dir.join("runtime").join("collet"),
                },
            },
            host: HostCtx {
                cols: 100,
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
    fn doctor_skips_absent_optional_tools_and_detects_copper_drift() {
        let tmp = TempDir::new().expect("tempdir");
        let env_snap = synth_env(tmp.path(), Some("v3:osc133"));
        let theme_dir = &env_snap.term.theme_dir;
        fs::create_dir_all(theme_dir.join("eza")).expect("mkdir theme");
        for rel in ["env.sh", "gitconfig-colors", "ripgreprc", "eza/theme.yml"] {
            fs::write(theme_dir.join(rel), "# ok\n").expect("seed theme");
        }
        fs::write(
            tmp.path().join(".gitconfig"),
            "[include]\n\tpath = ~/.config/collet/theme/gitconfig-colors\n[core]\n\tpager = seam -F\n",
        )
        .expect("seed gitconfig");

        let report = collect_doctor_report(&env_snap, "strop-copper", None);
        assert_eq!(report.summary.fail, 0, "expected 0 failures: {report:?}");
        assert_eq!(report.summary.skip, 7, "7 optional checks must Skip");

        let yazi_dir = env_snap.term.config_dir.join("yazi");
        fs::create_dir_all(&yazi_dir).expect("mkdir yazi");
        fs::write(yazi_dir.join("theme.toml"), "fg = \"#e08a52\"\n").expect("seed yazi");
        let drifted = collect_doctor_report(&env_snap, "strop-copper", None);
        assert_eq!(drifted.summary.fail, 1);
        assert!(drifted.checks.iter().any(|c| {
            c.id == "yazi_theme" && c.status == DoctorStatus::Fail && c.detail.contains("#e08a52")
        }));
    }

    #[test]
    fn doctor_checks_reel_skip_active_ok_and_missing_init_fail() {
        let tmp = TempDir::new().expect("tempdir");

        // 1. Fail when COLLET_REEL=1 without COLLET_STRIDE_INIT=v3:osc133*
        let mut no_init = synth_env(tmp.path(), None);
        no_init.term.reel.opt_in = true;
        let fail_rep = collect_doctor_report(&no_init, "strop-copper", None);
        assert!(fail_rep.checks.iter().any(|c| {
            c.id == "reel" && c.status == DoctorStatus::Fail && c.detail.contains("v3:osc133")
        }));

        // 2. Ok with active ring(s) and summed queries_served
        let rt = tmp.path().join("rt");
        fs::create_dir_all(rt.join("reel-34819")).expect("mkdir ring 1");
        fs::create_dir_all(rt.join("reel-34820")).expect("mkdir ring 2");
        fs::write(
            rt.join("reel-34819/stats.json"),
            r#"{"schema":"reel.stats.v1","tty_nr":34819,"blocks_recorded":3,"queries_served":5,"total_bytes":100}"#,
        )
        .expect("stats 1");
        fs::write(
            rt.join("reel-34820/stats.json"),
            r#"{"schema":"reel.stats.v1","tty_nr":34820,"blocks_recorded":1,"queries_served":2,"total_bytes":40}"#,
        )
        .expect("stats 2");
        let dir_fd = open(
            &rt,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .expect("open rt");
        let ok_env = synth_env(tmp.path(), Some("v3:osc133"));
        let ok_rep = collect_doctor_report(&ok_env, "strop-copper", Some(dir_fd.as_fd()));
        assert!(ok_rep.checks.iter().any(|c| {
            c.id == "reel"
                && c.status == DoctorStatus::Ok
                && c.detail.contains("2 active ring(s)")
                && c.detail.contains("7 queries_served")
        }));
    }
}
