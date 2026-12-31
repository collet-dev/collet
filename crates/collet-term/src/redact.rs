//! Linear-time $O(n)$ pre-persistence secret redaction pipeline (RFC-0004 §2.2.2, RFC-0013 §2.3).
//!
//! Pure, zero-regex, single-pass lexical scrubber:
//! - Drops empty, whitespace-only, `ignorespace` (leading space/tab), or `env_skip` commands.
//! - Redacts provider tokens (`ghp_`, `github_pat_`, `AKIA`, `ASIA`, `AIza`, `ya29.`, `sk-`,
//!   `sk-ant-`, `xox[baprs]-`, `sk_live_`, `rk_live_`, `npm_`, `pypi-`, 3-part JWTs),
//!   sensitive `[export|env] KEY=VALUE` assignments, `Authorization:` headers,
//!   auth CLI flags (`--token`, `--api-key`, `--password`, `--secret`, `--passwd`, `--bearer`,
//!   `-u user:pass`), URL userinfo (`scheme://user:pass@host`), and PEM private key blocks.
//! - Strictly idempotent: `redact_command(&redact_command(s).sanitized).sanitized == redact_command(s).sanitized`.

pub use crate::redact_ansi::redact_ansi_bytes;

/// Canonical replacement marker emitted for every scrubbed secret value.
pub const REDACTED_MARKER: &str = "<REDACTED>";

/// Pre-persistence decision for a candidate shell command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PersistDecision {
    /// Do not persist to SQLite WAL or binary index snapshot.
    Drop,
    /// Persist `cmd_text`; if `redaction_count > 0`, mark `has_redaction = true`
    /// and exclude from Tier 1 ghost-text autosuggestions.
    Store {
        cmd_text: String,
        redaction_count: u32,
    },
}

/// Output of the pure linear-time secret scrubber.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedactOutcome {
    pub sanitized: String,
    pub redaction_count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PrevTokenCtx {
    None,
    AuthHeader,
    AuthScheme,
    AuthFlag,
    CurlUserFlag,
}

/// Decide whether `raw_cmd` should be dropped or redacted and persisted.
#[must_use]
pub fn decide_persist(raw_cmd: &str, env_skip: bool) -> PersistDecision {
    if env_skip || is_ignorespace_or_empty(raw_cmd) {
        return PersistDecision::Drop;
    }
    let out = redact_command(raw_cmd);
    PersistDecision::Store {
        cmd_text: out.sanitized,
        redaction_count: out.redaction_count,
    }
}

/// Returns `true` if `cmd` is empty, starts with ASCII space/tab (`ignorespace`),
/// or contains only ASCII whitespace.
#[must_use]
pub fn is_ignorespace_or_empty(cmd: &str) -> bool {
    let first = cmd.as_bytes().first().copied();
    if matches!(first, None | Some(b' ' | b'\t')) {
        return true;
    }
    cmd.bytes().all(|b| b.is_ascii_whitespace())
}

/// Run the deterministic $O(n)$ secret redactor over `raw_cmd`.
#[must_use]
pub fn redact_command(raw_cmd: &str) -> RedactOutcome {
    let mut redaction_count: u32 = 0;
    let pem_scrubbed = scrub_pem_blocks(raw_cmd, &mut redaction_count);
    let mut out = String::with_capacity(pem_scrubbed.len());
    let mut prev = PrevTokenCtx::None;
    let bytes = pem_scrubbed.as_bytes();
    let mut pos: usize = 0;

    while pos < bytes.len() {
        let ws_start = pos;
        while bytes.get(pos).is_some_and(u8::is_ascii_whitespace) {
            pos = pos.saturating_add(1);
        }
        if ws_start < pos
            && let Some(ws) = pem_scrubbed.get(ws_start..pos)
        {
            out.push_str(ws);
        }
        let tok_start = pos;
        while bytes.get(pos).is_some_and(|b| !b.is_ascii_whitespace()) {
            pos = pos.saturating_add(1);
        }
        if tok_start < pos
            && let Some(tok) = pem_scrubbed.get(tok_start..pos)
        {
            let next_prev = redact_token(tok, prev, &mut out, &mut redaction_count);
            prev = next_prev;
        }
    }

    RedactOutcome {
        sanitized: out,
        redaction_count,
    }
}

pub(crate) fn scrub_pem_blocks(input: &str, count: &mut u32) -> String {
    let Some(first_begin) = input.find("-----BEGIN ") else {
        return input.to_string();
    };
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    let mut offset = first_begin;
    loop {
        if let Some(before) = rest.get(..offset) {
            out.push_str(before);
        }
        let after_begin = rest.get(offset..).unwrap_or("");
        let line_end = after_begin.find("-----").and_then(|_| {
            let tail = after_begin.get(11..)?;
            tail.find("-----").map(|k| 11 + k + 5)
        });
        let is_priv_key = line_end
            .and_then(|end| after_begin.get(..end))
            .is_some_and(|hdr| hdr.contains("PRIVATE KEY"));
        if !is_priv_key {
            out.push_str("-----BEGIN ");
            rest = after_begin.get(11..).unwrap_or("");
        } else {
            out.push_str(REDACTED_MARKER);
            *count = count.saturating_add(1);
            rest = skip_past_pem_end(after_begin);
        }
        match rest.find("-----BEGIN ") {
            Some(next) => offset = next,
            None => {
                out.push_str(rest);
                break;
            }
        }
    }
    out
}

fn skip_past_pem_end(after_begin: &str) -> &str {
    let Some(end_pos) = after_begin.find("-----END ") else {
        return "";
    };
    let tail = after_begin.get(end_pos + 9..).unwrap_or("");
    match tail.find("-----") {
        Some(close) => tail.get(close + 5..).unwrap_or(""),
        None => "",
    }
}

pub(crate) fn redact_token(
    tok: &str,
    prev: PrevTokenCtx,
    out: &mut String,
    count: &mut u32,
) -> PrevTokenCtx {
    if prev == PrevTokenCtx::AuthScheme || prev == PrevTokenCtx::AuthFlag {
        if is_redactable_value(tok) {
            emit_redacted_preserving_quotes(tok, out);
            *count = count.saturating_add(1);
        } else {
            out.push_str(tok);
        }
        return PrevTokenCtx::None;
    }
    if prev == PrevTokenCtx::CurlUserFlag {
        redact_user_colon_pass(tok, out, count);
        return PrevTokenCtx::None;
    }
    if prev == PrevTokenCtx::AuthHeader && is_auth_scheme_word(tok) {
        out.push_str(tok);
        return PrevTokenCtx::AuthScheme;
    }
    if try_redact_url_userinfo(tok, out, count)
        || try_redact_flag_eq_value(tok, out, count)
        || try_redact_sensitive_kv(tok, out, count)
    {
        return PrevTokenCtx::None;
    }
    let inner = strip_outer_quotes(tok);
    if is_provider_secret_token(inner) {
        emit_redacted_preserving_quotes(tok, out);
        *count = count.saturating_add(1);
        return PrevTokenCtx::None;
    }
    out.push_str(tok);
    classify_next_ctx(tok)
}

fn classify_next_ctx(tok: &str) -> PrevTokenCtx {
    let inner = tok.trim_matches(['"', '\'']);
    if inner.eq_ignore_ascii_case("authorization:") {
        return PrevTokenCtx::AuthHeader;
    }
    if inner == "-u" || inner == "--user" {
        return PrevTokenCtx::CurlUserFlag;
    }
    if is_auth_flag_name(inner) {
        return PrevTokenCtx::AuthFlag;
    }
    PrevTokenCtx::None
}

fn is_auth_scheme_word(tok: &str) -> bool {
    let inner = tok.trim_matches(['"', '\'']);
    inner.eq_ignore_ascii_case("bearer")
        || inner.eq_ignore_ascii_case("basic")
        || inner.eq_ignore_ascii_case("token")
}

fn is_auth_flag_name(flag: &str) -> bool {
    matches!(
        flag,
        "--token" | "--api-key" | "--password" | "--secret" | "--passwd" | "--bearer"
    )
}

fn strip_outer_quotes(tok: &str) -> &str {
    let bytes = tok.as_bytes();
    if bytes.len() >= 2 {
        let first = bytes.first().copied();
        let last = bytes.last().copied();
        if (first == Some(b'"') && last == Some(b'"'))
            || (first == Some(b'\'') && last == Some(b'\''))
        {
            return tok.get(1..bytes.len().saturating_sub(1)).unwrap_or(tok);
        }
    }
    tok
}

fn emit_redacted_preserving_quotes(tok: &str, out: &mut String) {
    let bytes = tok.as_bytes();
    let lead = bytes.first().copied().filter(|&b| b == b'"' || b == b'\'');
    let trail = if bytes.len() >= 2 {
        bytes.last().copied().filter(|&b| b == b'"' || b == b'\'')
    } else {
        None
    };
    if let Some(q) = lead {
        out.push(char::from(q));
    }
    out.push_str(REDACTED_MARKER);
    if let Some(q) = trail {
        out.push(char::from(q));
    }
}

fn is_redactable_value(raw: &str) -> bool {
    let inner = raw.trim_matches(['"', '\'']);
    if inner.is_empty() || inner == REDACTED_MARKER || inner.starts_with('$') {
        return false;
    }
    true
}

fn redact_user_colon_pass(tok: &str, out: &mut String, count: &mut u32) {
    let inner = strip_outer_quotes(tok);
    let Some(colon) = inner.find(':') else {
        out.push_str(tok);
        return;
    };
    let user = inner.get(..colon).unwrap_or("");
    let pass = inner.get(colon + 1..).unwrap_or("");
    if !is_redactable_value(pass) {
        out.push_str(tok);
        return;
    }
    let quoted = tok.len() >= 2 && inner.len() + 2 == tok.len();
    let q = tok.as_bytes().first().copied().unwrap_or(b'"');
    if quoted {
        out.push(char::from(q));
    }
    out.push_str(user);
    out.push(':');
    out.push_str(REDACTED_MARKER);
    if quoted {
        out.push(char::from(q));
    }
    *count = count.saturating_add(1);
}

fn try_redact_url_userinfo(tok: &str, out: &mut String, count: &mut u32) -> bool {
    let Some(scheme_end) = tok.find("://") else {
        return false;
    };
    let auth_start = scheme_end.saturating_add(3);
    let after_scheme = tok.get(auth_start..).unwrap_or("");
    let slash_or_end = after_scheme.find('/').unwrap_or(after_scheme.len());
    let authority = after_scheme.get(..slash_or_end).unwrap_or("");
    let Some(at_pos) = authority.rfind('@') else {
        return false;
    };
    let userinfo = authority.get(..at_pos).unwrap_or("");
    let Some(colon_pos) = userinfo.find(':') else {
        return false;
    };
    let pass = userinfo.get(colon_pos + 1..).unwrap_or("");
    if !is_redactable_value(pass) {
        return false;
    }
    let prefix_end = auth_start.saturating_add(colon_pos).saturating_add(1);
    let suffix_start = auth_start.saturating_add(at_pos);
    out.push_str(tok.get(..prefix_end).unwrap_or(""));
    out.push_str(REDACTED_MARKER);
    out.push_str(tok.get(suffix_start..).unwrap_or(""));
    *count = count.saturating_add(1);
    true
}

fn try_redact_flag_eq_value(tok: &str, out: &mut String, count: &mut u32) -> bool {
    let Some(eq) = tok.find('=') else {
        return false;
    };
    let flag = tok.get(..eq).unwrap_or("");
    let val = tok.get(eq + 1..).unwrap_or("");
    if flag == "--user" {
        if let Some(colon) = val.find(':') {
            let pass = val.get(colon + 1..).unwrap_or("");
            if is_redactable_value(pass) {
                out.push_str(flag);
                out.push('=');
                out.push_str(val.get(..colon + 1).unwrap_or(""));
                out.push_str(REDACTED_MARKER);
                *count = count.saturating_add(1);
                return true;
            }
        }
        return false;
    }
    if !is_auth_flag_name(flag) || !is_redactable_value(val) {
        return false;
    }
    out.push_str(flag);
    out.push('=');
    emit_redacted_preserving_quotes(val, out);
    *count = count.saturating_add(1);
    true
}

fn try_redact_sensitive_kv(tok: &str, out: &mut String, count: &mut u32) -> bool {
    let Some(eq) = tok.find('=') else {
        return false;
    };
    let key = tok.get(..eq).unwrap_or("");
    let val = tok.get(eq + 1..).unwrap_or("");
    if !is_shell_ident(key) || !is_sensitive_key_name(key) || !is_redactable_value(val) {
        return false;
    }
    out.push_str(key);
    out.push('=');
    emit_redacted_preserving_quotes(val, out);
    *count = count.saturating_add(1);
    true
}

fn is_shell_ident(key: &str) -> bool {
    let Some(&first) = key.as_bytes().first() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return false;
    }
    key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Returns `true` when `key` matches a sensitive credential variable naming pattern.
#[must_use]
pub fn is_sensitive_key_name(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    const PATTERNS: [&str; 11] = [
        "SECRET",
        "TOKEN",
        "PASSWORD",
        "PASSWD",
        "API_KEY",
        "APIKEY",
        "PRIVATE_KEY",
        "ACCESS_KEY",
        "AUTH_KEY",
        "CLIENT_SECRET",
        "CREDENTIALS",
    ];
    PATTERNS.iter().any(|p| upper.contains(p))
}

/// Returns `true` iff `tok` matches one of the modeled provider secret token formats.
#[must_use]
pub fn is_provider_secret_token(tok: &str) -> bool {
    if tok == REDACTED_MARKER || tok.len() < 8 {
        return false;
    }
    is_prefixed_token(tok) || is_aws_access_key(tok) || is_jwt_token(tok)
}

fn is_prefixed_token(tok: &str) -> bool {
    const SHORT_PREFIXES: [(&str, usize); 14] = [
        ("ghp_", 12),
        ("gho_", 12),
        ("ghu_", 12),
        ("ghs_", 12),
        ("ghr_", 12),
        ("github_pat_", 15),
        ("AIza", 20),
        ("ya29.", 12),
        ("sk-ant-", 16),
        ("sk-", 20),
        ("sk_live_", 12),
        ("rk_live_", 12),
        ("npm_", 20),
        ("pypi-", 20),
    ];
    for (prefix, min_len) in SHORT_PREFIXES {
        if tok.starts_with(prefix) && tok.len() >= min_len {
            return true;
        }
    }
    is_slack_token(tok)
}

fn is_slack_token(tok: &str) -> bool {
    const SLACK: [&str; 5] = ["xoxb-", "xoxa-", "xoxp-", "xoxr-", "xoxs-"];
    SLACK.iter().any(|p| tok.starts_with(p)) && tok.len() >= 10
}

fn is_aws_access_key(tok: &str) -> bool {
    if !(tok.starts_with("AKIA") || tok.starts_with("ASIA")) || tok.len() < 20 {
        return false;
    }
    tok.bytes()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

fn is_jwt_token(tok: &str) -> bool {
    if !tok.starts_with("eyJ") {
        return false;
    }
    let mut parts = tok.split('.');
    let (Some(h), Some(p), Some(s), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    h.len() >= 10
        && p.len() >= 10
        && p.starts_with("eyJ")
        && s.len() >= 10
        && [h, p, s].iter().all(|seg| {
            seg.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignorespace_and_env_skip_drop_immediately() {
        assert_eq!(decide_persist("", false), PersistDecision::Drop);
        assert_eq!(decide_persist("   \t\n", false), PersistDecision::Drop);
        assert_eq!(
            decide_persist(" export SECRET=abc", false),
            PersistDecision::Drop
        );
        assert_eq!(decide_persist("\tcurl foo", false), PersistDecision::Drop);
        assert_eq!(decide_persist("cargo test", true), PersistDecision::Drop);
    }

    #[test]
    fn scrubs_all_secret_classes_idempotently() {
        let cases = [
            (
                "export OPENAI_API_KEY=sk-1234567890abcdefghijklmno",
                "export OPENAI_API_KEY=<REDACTED>",
            ),
            (
                "env GH_TOKEN=\"ghp_1234567890abcdef\" cargo test",
                "env GH_TOKEN=\"<REDACTED>\" cargo test",
            ),
            (
                "curl -H \"Authorization:\" Bearer secret_val_99 https://api.example.com",
                "curl -H \"Authorization:\" Bearer <REDACTED> https://api.example.com",
            ),
            (
                "curl -u admin:supersecret https://example.com",
                "curl -u admin:<REDACTED> https://example.com",
            ),
            (
                "git clone https://alice:tok12345@github.com/org/repo.git",
                "git clone https://alice:<REDACTED>@github.com/org/repo.git",
            ),
            (
                "cli --api-key mysecret --token=tok999",
                "cli --api-key <REDACTED> --token=<REDACTED>",
            ),
            ("echo AKIAIOSFODNN7EXAMPLE", "echo <REDACTED>"),
            (
                "echo eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV",
                "echo <REDACTED>",
            ),
            (
                "printf '-----BEGIN RSA PRIVATE KEY-----\\nabc\\n-----END RSA PRIVATE KEY-----'",
                "printf '<REDACTED>'",
            ),
        ];

        for (raw, expected) in cases {
            let first = redact_command(raw);
            assert_eq!(first.sanitized, expected, "raw={raw}");
            assert!(first.redaction_count >= 1, "raw={raw}");
            let second = redact_command(&first.sanitized);
            assert_eq!(second.sanitized, first.sanitized, "not idempotent: {raw}");
            assert_eq!(second.redaction_count, 0, "re-redacted: {raw}");
        }
    }

    #[test]
    fn preserves_variable_expansions_and_normal_commands() {
        let safe = "export API_KEY=$MY_KEY && cargo test --workspace";
        let out = redact_command(safe);
        assert_eq!(out.sanitized, safe);
        assert_eq!(out.redaction_count, 0);
    }
}
