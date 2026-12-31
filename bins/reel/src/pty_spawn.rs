//! `#[tauten::startup]` safe `#![forbid(unsafe_code)]` Linux PTY allocator, self-exec
//! trampoline (`__pty-child`), and plain-shell fallback (RFC-0013 §2.1, §2.2).
//!
//! All ambient syscalls (`openpt`, `grantpt`, `unlockpt`, `setsid`, `ioctl_tiocsctty`,
//! `getrandom`, `Command::new`, `CommandExt::exec`) stay strictly inside `#[tauten::startup]`
//! so `tauten-startup-ratchet.toml` gains ZERO new entries.

use std::env;
use std::io::{self, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitCode, Stdio};

use collet_reel::ReelSessionV1;
use rustix::fs::{Mode, OFlags, fstat, open};
use rustix::io::dup;
use rustix::process::{ioctl_tiocsctty, setsid};
use rustix::pty::{OpenptFlags, grantpt, ioctl_tiocgptpeer, openpt, ptsname, unlockpt};
use rustix::rand::{GetRandomFlags, getrandom};
use rustix::stdio::stdin;
use rustix::termios::{OptionalActions, tcgetattr, tcgetwinsize, tcsetattr, tcsetwinsize};

/// Internal hidden trampoline sentinel passed to `/proc/self/exe`.
pub const PTY_CHILD_MARKER: &str = "__pty-child";

/// Allocated Linux PTY pair before spawning the child shell.
pub struct AllocatedPty {
    pub master: OwnedFd,
    pub slave: OwnedFd,
    pub slave_tty_nr: u32,
    pub session_nonce: String,
}

/// Hidden self-exec trampoline (`reel __pty-child -- <prog> <args...>`).
///
/// Establishes a new session (`setsid`) and claims `stdin` (the slave PTY) as controlling
/// terminal (`TIOCSCTTY`), then replaces itself via safe `CommandExt::exec` — 100%
/// `#![forbid(unsafe_code)]` without `pre_exec`.
#[tauten::startup]
pub fn run_pty_child_trampoline(args: &[String]) -> ExitCode {
    let Some(prog) = args.get(2) else {
        let _ = writeln!(io::stderr(), "reel: missing trampoline command");
        return ExitCode::from(127);
    };
    let rest = args.get(3..).unwrap_or(&[]);
    let _ = setsid();
    let _ = ioctl_tiocsctty(stdin());
    let err = Command::new(prog).args(rest).exec();
    let _ = writeln!(io::stderr(), "reel: exec '{prog}' failed: {err}");
    ExitCode::from(127)
}

/// Unconditional plain-shell / target-command fallback (`exec`), never breaking login.
#[tauten::startup]
pub fn exec_plain_shell_fallback(target_cmd: &[String]) -> ExitCode {
    let (prog, rest): (String, &[String]) = match target_cmd.split_first() {
        Some((p, r)) => (p.clone(), r),
        None => {
            let sh = env::var("SHELL")
                .ok()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "/bin/sh".to_string());
            (sh, &[])
        }
    };
    let err = Command::new(&prog).args(rest).exec();
    let _ = writeln!(io::stderr(), "reel: fallback exec '{prog}' failed: {err}");
    ExitCode::from(127)
}

/// Allocate a PTY pair, mirror outer `termios` + `winsize` onto the slave, and mint a
/// 128-bit random hex `COLLET_REEL_NONCE`.
#[tauten::startup]
pub fn allocate_pty_pair() -> io::Result<AllocatedPty> {
    let open_flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC;
    let master = openpt(open_flags).map_err(io::Error::from)?;
    grantpt(&master).map_err(io::Error::from)?;
    unlockpt(&master).map_err(io::Error::from)?;

    let slave = match ioctl_tiocgptpeer(&master, open_flags) {
        Ok(fd) => fd,
        Err(_) => {
            let name = ptsname(&master, Vec::new()).map_err(io::Error::from)?;
            let path = name
                .to_str()
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "non-UTF-8 ptsname"))?;
            open(
                path,
                OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(io::Error::from)?
        }
    };

    if let Ok(outer_termios) = tcgetattr(stdin()) {
        let _ = tcsetattr(&slave, OptionalActions::Now, &outer_termios);
    }
    if let Ok(outer_ws) = tcgetwinsize(stdin()) {
        let _ = tcsetwinsize(&slave, outer_ws);
    }

    let st = fstat(&slave).map_err(io::Error::from)?;
    let slave_tty_nr = u32::try_from(st.st_rdev).map_err(|_| {
        io::Error::new(io::ErrorKind::InvalidData, "slave st_rdev out of u32 range")
    })?;
    let session_nonce = mint_hex_nonce()?;

    Ok(AllocatedPty {
        master,
        slave,
        slave_tty_nr,
        session_nonce,
    })
}

/// Spawn `/proc/self/exe __pty-child -- <prog> <args...>` attached to `slave`, passing
/// `COLLET_REEL_KEY` and `COLLET_REEL_NONCE`, then immediately dropping the parent slave fds.
#[tauten::startup]
pub fn spawn_pty_child(
    slave: OwnedFd,
    session: &ReelSessionV1,
    session_nonce: &str,
    target_cmd: &[String],
) -> io::Result<Child> {
    let self_exe = env::current_exe()?;
    let (prog, rest): (String, &[String]) = match target_cmd.split_first() {
        Some((p, r)) => (p.clone(), r),
        None => {
            let sh = env::var("SHELL")
                .ok()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "/bin/sh".to_string());
            (sh, &[])
        }
    };

    let s0 = dup(slave.as_fd()).map_err(io::Error::from)?;
    let s1 = dup(slave.as_fd()).map_err(io::Error::from)?;
    let s2 = dup(slave.as_fd()).map_err(io::Error::from)?;
    drop(slave);

    let child = Command::new(&self_exe)
        .arg(PTY_CHILD_MARKER)
        .arg("--")
        .arg(&prog)
        .args(rest)
        .env("COLLET_REEL_KEY", session.key())
        .env("COLLET_REEL_NONCE", session_nonce)
        .stdin(Stdio::from(s0))
        .stdout(Stdio::from(s1))
        .stderr(Stdio::from(s2))
        .spawn()?;
    Ok(child)
}

#[tauten::startup]
fn mint_hex_nonce() -> io::Result<String> {
    let mut raw = [0u8; 16];
    let mut filled = 0usize;
    while filled < raw.len() {
        let Some(slice) = raw.get_mut(filled..) else {
            break;
        };
        let n = getrandom(slice, GetRandomFlags::empty()).map_err(io::Error::from)?;
        if n == 0 {
            return Err(io::Error::other("getrandom returned 0 bytes"));
        }
        filled = filled.saturating_add(n);
    }
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(32);
    for &b in &raw {
        if let Some(&hi) = HEX.get(usize::from(b >> 4)) {
            out.push(char::from(hi));
        }
        if let Some(&lo) = HEX.get(usize::from(b & 0x0F)) {
            out.push(char::from(lo));
        }
    }
    Ok(out)
}
