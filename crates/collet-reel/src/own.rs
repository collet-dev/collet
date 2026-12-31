//! Recognises `reel`'s own query commands, which are not recorded (ADR-0007): otherwise looking at
//! the recording would change what `-n 1` means.
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

const QUERIES: &[&str] = &["last", "list", "locs", "out", "status"];

/// Whether `line` is one `reel` query, alone or heading a pipeline (`reel last | seam`).
///
/// A line that also sequences another command (`reel list; cargo test`) is not one: its output
/// has to be kept. `reel exec` runs a real command and is never one. When in doubt the answer is
/// `false`, so the line is recorded.
#[must_use]
pub fn is_reel_query_command(line: &str) -> bool {
    !sequences_commands(line) && heads_with_query(line)
}

fn heads_with_query(line: &str) -> bool {
    let mut words = line
        .split(|c: char| c.is_whitespace() || "|;&<>".contains(c))
        .filter(|w| !w.is_empty())
        .skip_while(|w| is_assignment(w));
    let program = words.next().unwrap_or("");
    if program.rsplit('/').next() != Some("reel") {
        return false;
    }
    while let Some(word) = words.next() {
        match word {
            // Global flags that take a value.
            "--theme" | "--palette" | "--color" => {
                words.next();
            }
            flag if flag.starts_with('-') => {}
            sub => return QUERIES.contains(&sub),
        }
    }
    false
}

/// `NAME=value` ahead of a command.
fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// Whether an unquoted `;`, `&&`, `||`, `&` or newline is followed by anything.
fn sequences_commands(line: &str) -> bool {
    let mut chars = line.trim_end().chars().peekable();
    let mut quote = None;
    let mut prev = ' ';
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            if c == '\\' && q == '"' {
                chars.next();
            } else if c == q {
                quote = None;
            }
            continue;
        }
        let separates = match c {
            '\\' => {
                chars.next();
                false
            }
            '\'' | '"' => {
                quote = Some(c);
                false
            }
            ';' | '\n' => true,
            '|' => chars.next_if_eq(&'|').is_some(),
            // `2>&1`, `<&0` and `&>file` are redirections.
            '&' => !matches!(prev, '>' | '<' | '|') && chars.peek() != Some(&'>'),
            _ => false,
        };
        if separates && chars.peek().is_some() {
            return true;
        }
        prev = c;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_alone_or_heading_a_pipeline_are_reels_own() {
        for line in [
            "reel list",
            "reel list -n 5",
            "reel last -n 2 | seam",
            "reel last|grep -i 'a;b'",
            "reel locs --jsonl | stride pick --jsonl --show path,line",
            "reel out -2 2>&1 |& less",
            "reel out 4 &> saved.txt",
            "reel status --json > s.json",
            "/usr/local/bin/reel --color never --theme=alder-dark list",
            "NO_COLOR=1 reel --theme alder-dark list",
            "reel last;",
        ] {
            assert!(is_reel_query_command(line), "{line}");
        }
    }

    #[test]
    fn real_commands_are_recorded() {
        for line in [
            "",
            "reel",
            "reel exec",
            "reel exec -- cargo test",
            "reel exec list",
            "reel --help",
            "reel help list",
            "cargo test",
            "echo reel list",
            "reeler list",
            "reel list; cargo test",
            "reel list && cargo test",
            "reel list || true",
            "reel list & cargo test",
            "reel list\ncargo test",
            "cargo test | reel out --stdin-jsonl",
            "seam <(reel out -2) <(reel out -1)",
        ] {
            assert!(!is_reel_query_command(line), "{line}");
        }
    }
}
