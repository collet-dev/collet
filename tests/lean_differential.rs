#![cfg(test)]
//! Differential tests comparing Rust pure crates directly against the compiled
//! Lean 4 native executable `lean/.lake/build/bin/collet-calc`.

use std::path::PathBuf;
use std::process::Command;

fn lean_oracle_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../lean/.lake/build/bin/collet-calc")
}

fn run_oracle(args: &[&str]) -> String {
    let bin = lean_oracle_path();
    assert!(
        bin.exists(),
        "Lean oracle {} not built; run ./scripts/verify-lean.sh first",
        bin.display()
    );
    let out = Command::new(&bin)
        .args(args)
        .output()
        .expect("spawn collet-calc");
    assert!(
        out.status.success(),
        "collet-calc failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .expect("utf8 stdout")
        .trim()
        .to_string()
}

#[test]
fn collet_calc_ping() {
    assert_eq!(run_oracle(&["ping"]), "ok");
}
