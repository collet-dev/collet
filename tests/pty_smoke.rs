#![cfg(test)]
//! Real PTY end-to-end smoke tests for `io/collet-tty` (expanded in Issue #4).

#[test]
fn pty_smoke_harness_present() {
    assert_eq!(collet_tty::adapter_name(), "collet-tty");
}
