//! `gauge` binary entrypoint (RFC-0002, Milestone M1).

#![forbid(unsafe_code)]

#[allow(dead_code)]
mod pidfd;
#[allow(dead_code)]
mod procfs;
#[allow(dead_code)]
mod procfs_sys;

use std::io::Write;
use std::process::ExitCode;

#[tauten::startup]
fn main() -> ExitCode {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(
        out,
        "gauge {} ({})",
        env!("CARGO_PKG_VERSION"),
        collet_proc::domain_name()
    );
    ExitCode::SUCCESS
}
