//! `stride` binary entrypoint skeleton (RFC-0004, Milestone M3).

#![forbid(unsafe_code)]

use std::io::Write;
use std::process::ExitCode;

#[tauten::startup]
fn main() -> ExitCode {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(
        out,
        "stride {} ({})",
        env!("CARGO_PKG_VERSION"),
        collet_index::domain_name()
    );
    ExitCode::SUCCESS
}
