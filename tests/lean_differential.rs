#![cfg(test)]
//! Differential tests comparing Rust pure crates directly against the compiled
//! Lean 4 native executable `lean/.lake/build/bin/collet-calc`.

use std::path::PathBuf;
use std::process::Command;

use collet_term::{
    PromptBuilder, TabWidth, is_forbidden_control, next_tab_stop, sanitize, strip_readline_ignored,
};
use proptest::prelude::*;

fn lean_oracle_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../lean/.lake/build/bin/collet-calc")
}

fn run_oracle(args: &[String]) -> String {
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

fn encode_codepoints(s: &str) -> String {
    if s.is_empty() {
        return "-".to_string();
    }
    s.chars()
        .map(|c| (c as u32).to_string())
        .collect::<Vec<_>>()
        .join(",")
}

fn decode_codepoints(csv: &str) -> String {
    if csv.is_empty() || csv == "-" {
        return String::new();
    }
    csv.split(',')
        .map(|tok| {
            let cp: u32 = tok.parse().expect("valid u32 codepoint");
            char::from_u32(cp).expect("valid unicode scalar")
        })
        .collect()
}

#[test]
fn collet_calc_ping() {
    assert_eq!(run_oracle(&["ping".into()]), "ok");
}

#[test]
fn diff_term_sanitize_adversarial_corpus() {
    let corpus = [
        "",
        "plain ascii 123",
        "漢字テスト e\u{0301}",
        "\x1b[38;2;227;165;75mhello\x1b[0m",
        "\x1b]0;window title\x07after-bel",
        "\x1b]8;;https://collet.dev\x1b\\hyperlink\x1b]8;;\x1b\\",
        "\x1bP+q544e\x1b\\after-dcs",
        "bidi \u{202E}evil\u{202C} \u{2066}iso\u{2069} \u{200E}\u{200F}\u{061C}done",
        "\x00\x01\x02\x07\x08\x0b\x1f\x7f\u{0080}\u{009B}31mok",
        "trailing\x1b",
        "trailing-csi\x1b[1;2",
        "trailing-osc\x1b]0;unterminated",
    ];
    for sample in corpus {
        let got_csv = run_oracle(&["term".into(), "sanitize".into(), encode_codepoints(sample)]);
        let lean_clean = decode_codepoints(&got_csv);
        let rust_clean = sanitize(sample);
        assert_eq!(rust_clean, lean_clean, "mismatch for input {sample:?}");
        assert!(rust_clean.chars().all(|c| !is_forbidden_control(c)));
        assert_eq!(sanitize(&rust_clean), rust_clean);
    }
}

#[test]
fn diff_term_prompt_framing_matches_lean() {
    let ops = [
        ("E", "\x1b[1;38;2;227;165;75m"),
        ("T", "collet\x1b[31m "),
        ("E", "\x1b[0m"),
        ("T", "漢字 e\u{0301}"),
        ("E", "\x01\x1b[32m\x02"),
        ("T", " > "),
        ("E", "\x1b[0m"),
    ];
    let mut pb = PromptBuilder::new();
    let mut args = vec!["term".to_string(), "prompt".to_string()];
    for (kind, payload) in ops {
        if kind == "T" {
            pb.push_text(payload);
        } else {
            pb.push_raw_escape(payload);
        }
        args.push(format!("{kind}:{}", encode_codepoints(payload)));
    }
    let rust_out = pb.finish();
    let oracle_out = run_oracle(&args);
    let (lean_csv, lean_w_str) = oracle_out.split_once('|').expect("raw|width");
    let lean_raw = decode_codepoints(lean_csv);
    let lean_w: usize = lean_w_str.parse().expect("width nat");
    assert_eq!(rust_out.raw, lean_raw);
    assert_eq!(rust_out.visible_width, lean_w);
    let stripped = strip_readline_ignored(&rust_out.raw).expect("valid framing");
    assert_eq!(stripped, "collet 漢字 e\u{0301} > ");
}

fn adversarial_char() -> impl Strategy<Value = char> {
    prop_oneof![
        4 => prop::sample::select(vec![
            'a', 'Z', '0', ' ', '/', '-', '[', ']', '\\', 'P', 'm', ';',
        ]),
        2 => prop::sample::select(vec![
            '\x1b', '\x00', '\x01', '\x02', '\x07', '\x0a', '\x0d', '\x7f', '\u{009B}',
        ]),
        2 => prop::sample::select(vec![
            '\u{202A}', '\u{202E}', '\u{2066}', '\u{2069}', '\u{200E}', '\u{061C}',
        ]),
        2 => prop::sample::select(vec![
            '漢', '字', '\u{0301}', 'é', '❯',
        ]),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn proptest_term_sanitize_matches_lean(chars in prop::collection::vec(adversarial_char(), 0..24)) {
        let s: String = chars.into_iter().collect();
        let got_csv = run_oracle(&["term".into(), "sanitize".into(), encode_codepoints(&s)]);
        let lean_clean = decode_codepoints(&got_csv);
        let rust_clean = sanitize(&s);
        prop_assert_eq!(&rust_clean, &lean_clean);
        prop_assert!(rust_clean.chars().all(|c| !is_forbidden_control(c)));
    }

    #[test]
    fn proptest_term_tab_stop_matches_lean(col in 0usize..500, raw_tw in 0u8..32) {
        let tw = TabWidth::clamped(raw_tw);
        let lean_tw: u8 = run_oracle(&["term".into(), "clamp-tab".into(), raw_tw.to_string()])
            .parse()
            .expect("tab width");
        prop_assert_eq!(tw.as_u8(), lean_tw);

        let lean_next: usize = run_oracle(&[
            "term".into(),
            "next-tab".into(),
            col.to_string(),
            raw_tw.to_string(),
        ])
        .parse()
        .expect("next tab");
        prop_assert_eq!(next_tab_stop(col, tw), lean_next);
    }
}
