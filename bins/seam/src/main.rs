//! `seam` binary entrypoint skeleton (RFC-0003, Milestone M2).

#![forbid(unsafe_code)]

use std::io::Write;
use std::process::ExitCode;

#[tauten::startup]
fn main() -> ExitCode {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(
        out,
        "seam {} ({})",
        env!("CARGO_PKG_VERSION"),
        collet_diff::domain_name()
    );
    ExitCode::SUCCESS
}
