//! Pure wording of how long ago something happened (`4 min ago`, `yesterday`,
//! `3 weeks ago`), shared by the `Tab` completion list and the `Ctrl-R` history drawer.
//!
//! Locked at `effects = []`: the caller supplies both timestamps.

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

/// Describe the time from `then_ms` to `now_ms` (both Unix milliseconds).
///
/// Returns an empty string when `then_ms` is unknown (`0`). Day boundaries are elapsed
/// time, not calendar days, so no time zone is needed: `yesterday` means 24 to 48 hours.
#[must_use]
pub fn relative_age(now_ms: u64, then_ms: u64) -> String {
    if then_ms == 0 {
        return String::new();
    }
    let secs = now_ms.saturating_sub(then_ms) / 1_000;
    let (count, unit) = if secs < MINUTE {
        return "just now".to_string();
    } else if secs < HOUR {
        (secs / MINUTE, "min")
    } else if secs < DAY {
        (secs / HOUR, "h")
    } else if secs < 2 * DAY {
        return "yesterday".to_string();
    } else if secs < 14 * DAY {
        (secs / DAY, "days")
    } else if secs < 63 * DAY {
        (secs / (7 * DAY), "weeks")
    } else if secs < 730 * DAY {
        (secs / (30 * DAY), "months")
    } else {
        (secs / (365 * DAY), "years")
    };
    format!("{count} {unit} ago")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_read_as_plain_words_at_every_scale() {
        let now = 4_000 * DAY * 1_000;
        let ago = |secs: u64| relative_age(now, now.saturating_sub(secs * 1_000));
        assert_eq!(ago(0), "just now");
        assert_eq!(ago(59), "just now");
        assert_eq!(ago(4 * MINUTE), "4 min ago");
        assert_eq!(ago(HOUR), "1 h ago");
        assert_eq!(ago(23 * HOUR + 59 * MINUTE), "23 h ago");
        assert_eq!(ago(DAY), "yesterday");
        assert_eq!(ago(2 * DAY), "2 days ago");
        assert_eq!(ago(13 * DAY), "13 days ago");
        assert_eq!(ago(21 * DAY), "3 weeks ago");
        assert_eq!(ago(62 * DAY), "8 weeks ago");
        assert_eq!(ago(63 * DAY), "2 months ago");
        assert_eq!(ago(729 * DAY), "24 months ago");
        assert_eq!(ago(730 * DAY), "2 years ago");
        // Unknown or future timestamps never read as a long time ago.
        assert_eq!(relative_age(now, 0), "");
        assert_eq!(relative_age(now, now + 5_000), "just now");
    }
}
