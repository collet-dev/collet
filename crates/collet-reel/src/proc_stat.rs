//! Pure adversary-safe `/proc/<pid>/stat` parser for `reel` PTY keying (RFC-0013 §2.2).
//!
//! Uses first `'('` and last `')'` framing so arbitrary `comm` names (spaces, nested
//! parentheses, control characters) never shift field positions.
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

/// Controlling-terminal & process start identity parsed from `/proc/<pid>/stat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProcStatIdentity {
    pub pid: u32,
    pub tty_nr: i32,
    pub start_ticks: u64,
}

/// Parse `(pid, tty_nr, start_ticks)` from raw `/proc/<pid>/stat` text.
///
/// Field layout after closing `')'` (0-indexed in `tail`):
/// - `tail[0]`: field 3 (`state`)
/// - `tail[4]`: field 7 (`tty_nr`: controlling terminal device number, `0` if none)
/// - `tail[19]`: field 22 (`starttime`: clock ticks since boot)
#[must_use]
pub fn parse_proc_stat_identity(text: &str) -> Option<ProcStatIdentity> {
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    if open >= close {
        return None;
    }
    let pid = text.get(..open)?.trim().parse::<u32>().ok()?;
    let after = text.get(close.saturating_add(1)..)?;
    let tail: Vec<&str> = after.split_whitespace().collect();
    let tty_nr = tail.get(4)?.parse::<i32>().ok()?;
    let start_ticks = tail.get(19)?.parse::<u64>().ok()?;
    Some(ProcStatIdentity {
        pid,
        tty_nr,
        start_ticks,
    })
}

/// Format the canonical `$XDG_RUNTIME_DIR/collet/reel/<tty_nr>-<start_ticks>` key.
#[must_use]
pub fn format_reel_key(tty_nr: i32, start_ticks: u64) -> String {
    let dev = u32::try_from(tty_nr).unwrap_or(0);
    format!("{dev}-{start_ticks}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_and_adversarial_comm_names() {
        let sample = "4321 (my (weird) proc) S 100 4321 100 34819 4321 4194304 1 0 0 0 5 2 0 0 20 0 1 0 9876543 1024 50";
        let id = parse_proc_stat_identity(sample).expect("parse stat");
        assert_eq!(
            id,
            ProcStatIdentity {
                pid: 4321,
                tty_nr: 34819,
                start_ticks: 9_876_543,
            }
        );
        assert_eq!(format_reel_key(id.tty_nr, id.start_ticks), "34819-9876543");
    }

    #[test]
    fn rejects_malformed_or_truncated_stat() {
        assert!(parse_proc_stat_identity("").is_none());
        assert!(parse_proc_stat_identity("123 )bad(").is_none());
        assert!(parse_proc_stat_identity("123 (short) S 1 2 3 4").is_none());
        assert!(
            parse_proc_stat_identity(
                "abc (bash) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20"
            )
            .is_none()
        );
    }
}
