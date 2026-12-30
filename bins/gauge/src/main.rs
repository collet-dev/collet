//! `gauge` binary entrypoint skeleton (RFC-0002, Milestone M1).

#![forbid(unsafe_code)]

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
