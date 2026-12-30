#![cfg(test)]
//! Differential tests comparing Rust pure crates directly against the compiled
//! Lean 4 native executable `lean/.lake/build/bin/collet-calc`.

use std::path::PathBuf;
use std::process::Command;

use collet_term::{
    PromptBuilder, SgrStyle, TabWidth, is_forbidden_control, next_tab_stop, sanitize,
    strip_readline_ignored,
};
use collet_tui::{
    CellGrid, CellWidth, ColumnSpec, CutMode, ScrollState, ViewportHeight, apportion_table,
    clamp_scroll, cut,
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

fn encode_nats(xs: &[usize]) -> String {
    if xs.is_empty() {
        return "-".to_string();
    }
    xs.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn decode_nats(csv: &str) -> Vec<usize> {
    if csv.is_empty() || csv == "-" {
        return Vec::new();
    }
    csv.split(',')
        .map(|tok| tok.parse::<usize>().expect("valid usize"))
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

fn materialize_cut_widths(widths: &[usize], plan: &collet_tui::CutPlan) -> Vec<usize> {
    let mut out = Vec::new();
    out.extend_from_slice(&widths[..plan.left_count]);
    if plan.ellipsis {
        out.push(1);
    }
    let start = widths.len() - plan.right_count;
    out.extend_from_slice(&widths[start..]);
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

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

    #[test]
    fn proptest_tui_cut_matches_lean(
        mode_idx in 0u8..3,
        max_cols in 0usize..24,
        widths in prop::collection::vec(1usize..=2, 0..18),
    ) {
        let (mode, mode_str) = match mode_idx {
            0 => (CutMode::Front, "front"),
            1 => (CutMode::Middle, "middle"),
            _ => (CutMode::Back, "back"),
        };
        let plan = cut::cut_widths(mode, max_cols, &widths);
        let rust_kept = materialize_cut_widths(&widths, &plan);
        let lean_csv = run_oracle(&[
            "tui".into(),
            "cut".into(),
            mode_str.into(),
            max_cols.to_string(),
            encode_nats(&widths),
        ]);
        let lean_kept = decode_nats(&lean_csv);
        prop_assert_eq!(&rust_kept, &lean_kept);
        prop_assert!(rust_kept.iter().sum::<usize>() <= max_cols);
    }

    #[test]
    fn proptest_tui_apportion_matches_lean(
        viewport in 0u16..160,
        gutter in 0u16..4,
        raw_specs in prop::collection::vec((0u16..20, 0u16..40, 0u16..5), 0..7),
    ) {
        let specs: Vec<ColumnSpec> = raw_specs
            .into_iter()
            .map(|(min_width, max_width, weight)| ColumnSpec {
                min_width,
                max_width,
                weight,
            })
            .collect();
        let rust_allocs: Vec<usize> = apportion_table(&specs, viewport, gutter)
            .into_iter()
            .map(usize::from)
            .collect();
        let mut args = vec![
            "tui".to_string(),
            "apportion".to_string(),
            viewport.to_string(),
            gutter.to_string(),
        ];
        for s in &specs {
            args.push(format!("{}:{}:{}", s.min_width, s.max_width, s.weight));
        }
        let lean_allocs = decode_nats(&run_oracle(&args));
        prop_assert_eq!(&rust_allocs, &lean_allocs);
    }

    #[test]
    fn proptest_tui_scroll_matches_lean(
        offset in 0usize..80,
        cursor in 0usize..80,
        total in 0usize..60,
        raw_h in 0u16..25,
    ) {
        let h = ViewportHeight::clamped(raw_h);
        let next = clamp_scroll(ScrollState { offset, cursor }, total, h);
        let out = run_oracle(&[
            "tui".into(),
            "scroll".into(),
            offset.to_string(),
            cursor.to_string(),
            total.to_string(),
            raw_h.to_string(),
        ]);
        prop_assert_eq!(out, format!("{} {}", next.offset, next.cursor));
    }

    #[test]
    fn proptest_tui_grid_wide_char_matches_lean(
        cols in 1u16..16,
        ops in prop::collection::vec((0u16..18, any::<bool>()), 1..20),
    ) {
        let mut grid = CellGrid::new(cols, 1);
        let mut args = vec!["tui".to_string(), "grid".to_string(), cols.to_string()];
        for (col, is_wide) in ops {
            let glyph = if is_wide { "漢" } else { "a" };
            grid.set(col, 0, glyph, SgrStyle::PLAIN);
            args.push(format!("{col}:{}", if is_wide { "W" } else { "N" }));
            prop_assert!(grid.is_well_formed());
        }
        let rust_sig: String = grid
            .row_widths(0)
            .into_iter()
            .map(|w| match w {
                CellWidth::Narrow => "N",
                CellWidth::WideLead => "L",
                CellWidth::WideContinuation => "C",
            })
            .collect::<Vec<_>>()
            .join(",");
        let lean_sig = run_oracle(&args);
        prop_assert_eq!(rust_sig, lean_sig);
    }
}
