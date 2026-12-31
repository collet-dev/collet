//! `reel` transcript relay self-metering check for `stride doctor` (RFC-0013 §2.1, Issue #48).
//!
//! Descriptor-relative `openat` + `Dir::read_from` over `$XDG_RUNTIME_DIR/collet/reel-*/stats.json`
//! — zero forks, zero ambient path calls (`TAU-S050` clean).

use std::os::fd::BorrowedFd;

use collet_index::{AdoptionClass, DoctorCheckV1, DoctorStatus};
use rustix::fs::{Dir, Mode, OFlags, openat};
use rustix::io::{Errno, read};

use crate::StartupEnv;

/// Inspect active `reel` rings and `COLLET_REEL` / `COLLET_STRIDE_INIT` alignment.
#[must_use]
pub fn check_reel(env_snap: &StartupEnv, reel_dir_fd: Option<BorrowedFd<'_>>) -> DoctorCheckV1 {
    let opted_in = env_snap.term.reel.opt_in && !env_snap.term.reel.disabled;
    let has_osc133 = env_snap
        .term
        .stride_init
        .as_deref()
        .is_some_and(|v| v.starts_with("v3:osc133"));
    if opted_in && !has_osc133 {
        return DoctorCheckV1 {
            id: "reel".to_string(),
            group: "shell".to_string(),
            adoption: AdoptionClass::Native,
            status: DoctorStatus::Fail,
            detail: "COLLET_REEL=1 set without COLLET_STRIDE_INIT=v3:osc133*".to_string(),
            hint: Some("add 'eval \"$(stride init bash --with-z)\"' to ~/.bashrc".to_string()),
        };
    }
    let (active_rings, queries_served) = reel_dir_fd.map_or((0, 0), scan_reel_rings);
    if active_rings > 0 {
        return DoctorCheckV1 {
            id: "reel".to_string(),
            group: "shell".to_string(),
            adoption: AdoptionClass::Native,
            status: DoctorStatus::Ok,
            detail: format!("{active_rings} active ring(s), {queries_served} queries_served"),
            hint: None,
        };
    }
    if opted_in {
        return DoctorCheckV1 {
            id: "reel".to_string(),
            group: "shell".to_string(),
            adoption: AdoptionClass::Native,
            status: DoctorStatus::Warn,
            detail: "COLLET_REEL=1 set with no active reel ring".to_string(),
            hint: Some("launch interactive shells via 'reel exec'".to_string()),
        };
    }
    DoctorCheckV1 {
        id: "reel".to_string(),
        group: "shell".to_string(),
        adoption: AdoptionClass::Native,
        status: DoctorStatus::Skip,
        detail: "reel inactive (start one with `reel exec`)".to_string(),
        hint: None,
    }
}

fn scan_reel_rings(dir_fd: BorrowedFd<'_>) -> (u64, u64) {
    let Ok(mut dir) = Dir::read_from(dir_fd) else {
        return (0, 0);
    };
    let mut rings: u64 = 0;
    let mut queries: u64 = 0;
    while let Some(Ok(entry)) = dir.next() {
        let Ok(name) = std::str::from_utf8(entry.file_name().to_bytes()) else {
            continue;
        };
        if !name.starts_with("reel-") {
            continue;
        }
        let rel = format!("{name}/stats.json");
        if let Some(text) = read_small_at(dir_fd, &rel) {
            rings = rings.saturating_add(1);
            queries = queries.saturating_add(parse_queries_served(&text).unwrap_or(0));
        }
    }
    (rings, queries)
}

fn read_small_at(dir_fd: BorrowedFd<'_>, rel: &str) -> Option<String> {
    let fd = openat(
        dir_fd,
        rel,
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::empty(),
    )
    .ok()?;
    let mut out = Vec::new();
    let mut buf = [0u8; 1024];
    loop {
        match read(&fd, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if out.len().saturating_add(n) > 16_384 {
                    return None;
                }
                if let Some(chunk) = buf.get(..n) {
                    out.extend_from_slice(chunk);
                }
            }
            Err(Errno::INTR) => continue,
            Err(_) => return None,
        }
    }
    String::from_utf8(out).ok()
}

fn parse_queries_served(json: &str) -> Option<u64> {
    let (_, after_key) = json.split_once("\"queries_served\"")?;
    let after_colon = after_key.trim_start().strip_prefix(':')?.trim_start();
    let digits = after_colon.bytes().take_while(u8::is_ascii_digit).count();
    after_colon.get(..digits)?.parse::<u64>().ok()
}
