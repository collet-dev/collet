#![cfg(test)]
//! Differential tests comparing Rust pure crates directly against the compiled
//! Lean 4 native executable `lean/.lake/build/bin/collet-calc`.

use std::path::PathBuf;
use std::process::Command;

use collet_diff::cursor::clamp_col;
use collet_diff::line_source::{LineSource, char_class};
use collet_diff::motions::{Motion, WordStep, apply_motion, char_find, normalize};
use collet_diff::textobj::{TextObject, resolve_text_object, word_span};
use collet_diff::{
    BlockKind, BlockSummary, ContextRadius, DiffLine, EditOp, JsonStreamDoc, LineId, LineInterner,
    LineOrigin, StreamKind, ViewMode, VirtualDocIndex, WhitespaceMode, apply_edit_script,
    clamp_viewport_scroll, coalesce_hunks, compute_split_geom, diff_ids, hex_offset_to_row_col,
    hex_row_col_to_offset, next_hunk_index, prev_hunk_index, slide_ambiguous_clusters,
    sniff_stream_kind, split_lines, split_pair_hunk, trim_prefix_suffix_bytes,
};
use collet_diff::{CharFindKind, Pos};
use collet_index::{
    Completeness, F_MAX_Q16, GIT_STATUS_MODIFIED, GitPromptWire, HALF_LIFE_MS, IncompleteReason,
    KeymapMode, LineEditor, PersistDecision, PromptBudgetCols, PromptContextWire, PromptInputs,
    PromptLayout, PromptStyle, PromptStyleOpts, UndoCapacity, check_completeness, decay_frecency,
    decay_q16, decide_persist, fit_prompt, score_single, select_projected, select_records,
    step_frecency,
};
use collet_proc::{
    AttrProc, CgroupPath, ContainerRuntime, CoreCount, CoreTicks, GroupKey, GroveHint,
    PositiveMicros, ProcTickEntry, ProcessRef, SignalDecision, StartTicks, TreeNode, ValidPid,
    attribute_attr_procs, build_forest, cpu_unit_bps, flatten_forest, process_tick_rates_sorted,
    tri_segment_bps, validate_cgroup_kill, verify_signal_target,
};
use collet_reel::{Osc133Segmenter, ReelRing, ReelRingLimits, SealedSpan};
use collet_term::{
    PaletteId, PromptBuilder, Rgb, SemanticTokens, SgrStyle, StyleRun, TabWidth, TermColor,
    ansi16_palette_contrast_ok, is_forbidden_control, next_tab_stop, parse_man_overstrike,
    parse_safe_sgr, relative_luminance_millionths, sanitize, strip_readline_ignored,
    wada_palette_audit, wcag_contrast_x100,
};
use collet_tests::vt_sim::VtLineSim;
use collet_tui::{
    BackOutcome, BindingEntry, CellGrid, CellWidth, ColSpan, ColumnAlign, ColumnSpec, CursorShape,
    CutMode, DockLayout, DockSide, FooterHint, InlineOverlayState, Intent, KeyChordSpec, KeyCode,
    KeyPress, LineField, MODE_ALL, OverlayRequest, Resolution, ScrollState, ViewportHeight,
    apportion_table, back_step, check_keymap, clamp_scroll, cut, derive_footer_chords,
    fit_keycap_rail, fit_keycap_specs, fractional_bar_cells, layout_aligned_columns, mode_bit,
    place_aligned_cell, rendered_rail_width, resolve_split_dock, resolve_step, spark_level,
    stacked_bar_segments, total_eighths,
};
use collet_tui::{CountPrefix, ScreenAnchor, align_scroll, screen_anchor_row};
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

#[test]
fn diff_term_wcag_contrast_and_ansi16_match_lean() {
    for id in PaletteId::ALL {
        let tokens = SemanticTokens::for_palette(id);
        let a16 = tokens.ansi16_palette();
        let mut args = vec![
            "term".to_string(),
            "ansi16".to_string(),
            format!(
                "{},{},{}",
                a16.background.r, a16.background.g, a16.background.b
            ),
        ];
        for s in a16.slots {
            args.push(format!("{},{},{}", s.r, s.g, s.b));
        }
        let lean_ok = run_oracle(&args);
        let rust_ok = if ansi16_palette_contrast_ok(a16.background, &a16.slots) {
            "1"
        } else {
            "0"
        };
        assert_eq!(rust_ok, "1", "palette {id:?} must pass ANSI-16 contrast");
        assert_eq!(rust_ok, lean_ok, "Rust vs Lean ANSI-16 mismatch for {id:?}");

        let c_rust = wcag_contrast_x100(a16.background, a16.foreground);
        let la_rust = relative_luminance_millionths(a16.background);
        let lb_rust = relative_luminance_millionths(a16.foreground);
        let lean_c = run_oracle(&[
            "term".into(),
            "contrast".into(),
            format!(
                "{},{},{}",
                a16.background.r, a16.background.g, a16.background.b
            ),
            format!(
                "{},{},{}",
                a16.foreground.r, a16.foreground.g, a16.foreground.b
            ),
        ]);
        assert_eq!(format!("{la_rust}|{lb_rust}|{c_rust}"), lean_c);
    }

    // Channel boundary sweep (0, 10, 11, 128, 255)
    for (a, b) in [
        (Rgb::new(0, 0, 0), Rgb::new(255, 255, 255)),
        (Rgb::new(10, 10, 10), Rgb::new(11, 11, 11)),
        (Rgb::new(0x20, 0x1E, 0x1C), Rgb::new(0xEB, 0x9F, 0x65)),
    ] {
        let rust_s = format!(
            "{}|{}|{}",
            relative_luminance_millionths(a),
            relative_luminance_millionths(b),
            wcag_contrast_x100(a, b)
        );
        let lean_s = run_oracle(&[
            "term".into(),
            "contrast".into(),
            format!("{},{},{}", a.r, a.g, a.b),
            format!("{},{},{}", b.r, b.g, b.b),
        ]);
        assert_eq!(rust_s, lean_s);
    }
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

fn format_group_key_oracle(k: &GroupKey) -> String {
    match k {
        GroupKey::Grove(n) => format!("grove:{n}"),
        GroupKey::Container {
            runtime: ContainerRuntime::Podman,
            id,
        } => format!("podman:{id}"),
        GroupKey::Container {
            runtime: ContainerRuntime::Docker,
            id,
        } => format!("docker:{id}"),
        GroupKey::Container {
            runtime: ContainerRuntime::Lxc,
            id,
        } => format!("lxc:{id}"),
        GroupKey::App(n) => format!("app:{n}"),
        GroupKey::Unit(n) => format!("unit:{n}"),
        GroupKey::Host => "host".to_string(),
    }
}

fn format_tick_entries(xs: &[ProcTickEntry]) -> String {
    if xs.is_empty() {
        "-".to_string()
    } else {
        xs.iter()
            .map(|e| {
                format!(
                    "{}:{}:{}",
                    e.id.pid.as_u32(),
                    e.id.start_ticks.as_u64(),
                    e.cpu_ticks
                )
            })
            .collect::<Vec<_>>()
            .join(",")
    }
}

fn format_rust_rates(rates: &[(ProcessRef, Option<u64>)]) -> String {
    if rates.is_empty() {
        "-".to_string()
    } else {
        rates
            .iter()
            .map(|(r, v)| match v {
                None => format!("{}:{}:-", r.pid.as_u32(), r.start_ticks.as_u64()),
                Some(n) => format!("{}:{}:{n}", r.pid.as_u32(), r.start_ticks.as_u64()),
            })
            .collect::<Vec<_>>()
            .join(";")
    }
}

#[test]
fn diff_proc_adversarial_corpus_matches_lean() {
    // 1. Adversarial rate wrap, zero dt, and recycled PIDs
    let prev_core = CoreTicks {
        user: 500,
        sys: 300,
        iowait: 100,
        idle: 100,
    };
    let next_core = CoreTicks {
        user: 400,
        sys: 300,
        iowait: 50,
        idle: 100,
    };
    let prev_p = vec![ProcTickEntry {
        id: ProcessRef::new(ValidPid::clamped(42), StartTicks(700)),
        cpu_ticks: 1000,
    }];
    let next_p = vec![ProcTickEntry {
        id: ProcessRef::new(ValidPid::clamped(42), StartTicks(815)),
        cpu_ticks: 1200,
    }];
    let dt = PositiveMicros::clamped(1);
    let cores = CoreCount::clamped(16);
    let rust_u = cpu_unit_bps(prev_core, next_core).as_u64();
    let rust_tri = tri_segment_bps(prev_core, next_core);
    let rust_rates = process_tick_rates_sorted(&prev_p, &next_p, 100, dt, cores);
    let rust_out = format!(
        "{rust_u}|{},{},{}|{}",
        rust_tri.user.as_u64(),
        rust_tri.sys.as_u64(),
        rust_tri.iowait.as_u64(),
        format_rust_rates(&rust_rates)
    );
    let lean_out = run_oracle(&[
        "proc".into(),
        "rates".into(),
        format!(
            "{}:{}:{}:{}",
            prev_core.user, prev_core.sys, prev_core.iowait, prev_core.idle
        ),
        format!(
            "{}:{}:{}:{}",
            next_core.user, next_core.sys, next_core.iowait, next_core.idle
        ),
        format_tick_entries(&prev_p),
        format_tick_entries(&next_p),
        "100".into(),
        "1".into(),
        "16".into(),
    ]);
    assert_eq!(rust_out, lean_out);

    // 2. Adversarial cyclic + self-loop + younger-imposter tree
    let nodes = vec![
        TreeNode {
            id: ProcessRef::new(ValidPid::clamped(10), StartTicks(100)),
            ppid: Some(ValidPid::clamped(20)),
        },
        TreeNode {
            id: ProcessRef::new(ValidPid::clamped(20), StartTicks(100)),
            ppid: Some(ValidPid::clamped(30)),
        },
        TreeNode {
            id: ProcessRef::new(ValidPid::clamped(30), StartTicks(100)),
            ppid: Some(ValidPid::clamped(10)),
        },
        TreeNode {
            id: ProcessRef::new(ValidPid::clamped(40), StartTicks(999)),
            ppid: Some(ValidPid::clamped(40)),
        },
        TreeNode {
            id: ProcessRef::new(ValidPid::clamped(50), StartTicks(50)),
            ppid: Some(ValidPid::clamped(40)),
        },
    ];
    let rust_tree = flatten_forest(&build_forest(&nodes));
    let rust_tree_str = rust_tree
        .iter()
        .map(|r| {
            let par = match r.parent {
                None => "-".to_string(),
                Some(p) => format!("{}:{}", p.pid.as_u32(), p.start_ticks.as_u64()),
            };
            format!(
                "{}:{}:{}:{}",
                r.id.pid.as_u32(),
                r.id.start_ticks.as_u64(),
                par,
                r.depth
            )
        })
        .collect::<Vec<_>>()
        .join(";");
    let mut tree_args = vec!["proc".to_string(), "tree".to_string()];
    for n in &nodes {
        let pp = n.ppid.map_or("-".into(), |p| p.as_u32().to_string());
        tree_args.push(format!(
            "{}:{}:{pp}",
            n.id.pid.as_u32(),
            n.id.start_ticks.as_u64()
        ));
    }
    assert_eq!(rust_tree_str, run_oracle(&tree_args));
}

fn arb_cg_segment() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec![
        "user.slice",
        "system.slice",
        "init.scope",
        "user-1000.slice",
        "user@1000.service",
        "libpod-8f3c1a9e12345678.scope",
        "docker-abcdef0123456789.scope",
        "grove-alder-dev.scope",
        "app-org.gnome.Terminal.scope",
        "systemd-journald.service",
        "container",
    ])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn proptest_proc_rates_matches_lean(
        pu in 0u64..10_000, ps in 0u64..10_000, pio in 0u64..10_000, pidle in 0u64..10_000,
        nu in 0u64..10_000, ns in 0u64..10_000, nio in 0u64..10_000, nidle in 0u64..10_000,
        raw_prev in prop::collection::vec((1u32..32, 0u64..4, 0u64..5000), 0..6),
        raw_next in prop::collection::vec((1u32..32, 0u64..4, 0u64..5000), 0..6),
        dt_us in 1u64..2_000_000,
        cores in 1u32..64,
    ) {
        let prev_core = CoreTicks { user: pu, sys: ps, iowait: pio, idle: pidle };
        let next_core = CoreTicks { user: nu, sys: ns, iowait: nio, idle: nidle };

        let mut prev_entries: Vec<ProcTickEntry> = raw_prev
            .into_iter()
            .map(|(p, st, tk)| ProcTickEntry {
                id: ProcessRef::new(ValidPid::clamped(p), StartTicks(st)),
                cpu_ticks: tk,
            })
            .collect();
        prev_entries.sort_by_key(|e| e.id);
        prev_entries.dedup_by_key(|e| e.id);

        let mut next_entries: Vec<ProcTickEntry> = raw_next
            .into_iter()
            .map(|(p, st, tk)| ProcTickEntry {
                id: ProcessRef::new(ValidPid::clamped(p), StartTicks(st)),
                cpu_ticks: tk,
            })
            .collect();
        next_entries.sort_by_key(|e| e.id);
        next_entries.dedup_by_key(|e| e.id);

        let unit = cpu_unit_bps(prev_core, next_core).as_u64();
        let tri = tri_segment_bps(prev_core, next_core);
        let rates = process_tick_rates_sorted(
            &prev_entries,
            &next_entries,
            100,
            PositiveMicros::clamped(dt_us),
            CoreCount::clamped(cores),
        );
        prop_assert!(unit <= 10_000);
        prop_assert!(tri.user.as_u64() + tri.sys.as_u64() + tri.iowait.as_u64() <= 10_000);

        let rust_out = format!(
            "{unit}|{},{},{}|{}",
            tri.user.as_u64(),
            tri.sys.as_u64(),
            tri.iowait.as_u64(),
            format_rust_rates(&rates)
        );
        let lean_out = run_oracle(&[
            "proc".into(),
            "rates".into(),
            format!("{pu}:{ps}:{pio}:{pidle}"),
            format!("{nu}:{ns}:{nio}:{nidle}"),
            format_tick_entries(&prev_entries),
            format_tick_entries(&next_entries),
            "100".into(),
            dt_us.to_string(),
            cores.to_string(),
        ]);
        prop_assert_eq!(rust_out, lean_out);
    }

    #[test]
    fn proptest_proc_attribute_matches_lean(
        raw_hints in prop::collection::vec((prop::collection::vec(arb_cg_segment(), 1..4), 0u8..3), 0..4),
        raw_procs in prop::collection::vec((1u32..50, 0u64..10, prop::collection::vec(arb_cg_segment(), 0..5), 0u64..50_000), 0..8),
    ) {
        let hints: Vec<GroveHint> = raw_hints
            .into_iter()
            .map(|(segs, idx)| {
                let path = CgroupPath::from_segments(segs.into_iter().map(String::from).collect());
                let key = match idx {
                    0 => GroupKey::Grove("alder-dev".into()),
                    1 => GroupKey::Grove("work-wsl".into()),
                    _ => GroupKey::App("custom".into()),
                };
                GroveHint { path, key }
            })
            .collect();

        let mut procs: Vec<AttrProc> = raw_procs
            .into_iter()
            .map(|(pid, st, segs, rss)| AttrProc {
                id: ProcessRef::new(ValidPid::clamped(pid), StartTicks(st)),
                cgroup: CgroupPath::from_segments(segs.into_iter().map(String::from).collect()),
                rss_bytes: rss,
            })
            .collect();
        procs.sort_by_key(|p| p.id);
        procs.dedup_by_key(|p| p.id);

        let groups = attribute_attr_procs(&procs, &hints);
        let rust_out = if groups.is_empty() {
            "-".to_string()
        } else {
            groups
                .iter()
                .map(|g| {
                    let refs = g
                        .members
                        .iter()
                        .map(|r| format!("{}:{}", r.pid.as_u32(), r.start_ticks.as_u64()))
                        .collect::<Vec<_>>()
                        .join(",");
                    format!(
                        "{}|{}|{}|{refs}",
                        format_group_key_oracle(&g.key),
                        g.members.len(),
                        g.rss_sum
                    )
                })
                .collect::<Vec<_>>()
                .join(";")
        };

        let hints_csv = if hints.is_empty() {
            "-".to_string()
        } else {
            hints
                .iter()
                .map(|h| format!("{}={}", h.path.as_str(), format_group_key_oracle(&h.key)))
                .collect::<Vec<_>>()
                .join(";")
        };
        let mut args = vec!["proc".to_string(), "attribute".to_string(), hints_csv];
        for p in &procs {
            args.push(format!(
                "{}|{}|{}|{}",
                p.id.pid.as_u32(),
                p.id.start_ticks.as_u64(),
                p.cgroup.as_str(),
                p.rss_bytes
            ));
        }
        let lean_out = run_oracle(&args);
        prop_assert_eq!(rust_out, lean_out);
    }

    #[test]
    fn proptest_proc_tree_matches_lean(
        raw_nodes in prop::collection::vec((1u32..16, 0u64..4, prop::option::of(1u32..16)), 0..10),
    ) {
        let mut nodes: Vec<TreeNode> = raw_nodes
            .into_iter()
            .map(|(pid, st, ppid)| TreeNode {
                id: ProcessRef::new(ValidPid::clamped(pid), StartTicks(st)),
                ppid: ppid.map(ValidPid::clamped),
            })
            .collect();
        nodes.sort_by_key(|n| n.id.pid);
        nodes.dedup_by_key(|n| n.id.pid);

        let rows = flatten_forest(&build_forest(&nodes));
        prop_assert_eq!(rows.len(), nodes.len());
        let rust_out = if rows.is_empty() {
            "-".to_string()
        } else {
            rows.iter()
                .map(|r| {
                    let par = match r.parent {
                        None => "-".to_string(),
                        Some(p) => format!("{}:{}", p.pid.as_u32(), p.start_ticks.as_u64()),
                    };
                    format!(
                        "{}:{}:{}:{}",
                        r.id.pid.as_u32(),
                        r.id.start_ticks.as_u64(),
                        par,
                        r.depth
                    )
                })
                .collect::<Vec<_>>()
                .join(";")
        };

        let mut args = vec!["proc".to_string(), "tree".to_string()];
        for n in &nodes {
            let pp = n.ppid.map_or("-".into(), |p| p.as_u32().to_string());
            args.push(format!(
                "{}:{}:{pp}",
                n.id.pid.as_u32(),
                n.id.start_ticks.as_u64()
            ));
        }
        let lean_out = run_oracle(&args);
        prop_assert_eq!(rust_out, lean_out);
    }

    #[test]
    fn proptest_proc_signal_check_matches_lean(
        t_pid in 1u32..100,
        t_st in 0u64..10,
        live_opt in prop::option::of((1u32..100, 0u64..10)),
        fd_ok in any::<bool>(),
        cg_segs in prop::collection::vec(arb_cg_segment(), 0..5),
    ) {
        let target = ProcessRef::new(ValidPid::clamped(t_pid), StartTicks(t_st));
        let live = live_opt.map(|(p, st)| ProcessRef::new(ValidPid::clamped(p), StartTicks(st)));
        let cg = CgroupPath::from_segments(cg_segs.into_iter().map(String::from).collect());

        let dec = match verify_signal_target(target, live, fd_ok) {
            SignalDecision::Deliver => "deliver",
            SignalDecision::Gone => "gone",
        };
        let cg_ok = if validate_cgroup_kill(&cg) { "true" } else { "false" };
        let rust_out = format!("{dec}|{cg_ok}");

        let live_s = match live {
            None => "-".to_string(),
            Some(l) => format!("{}:{}", l.pid.as_u32(), l.start_ticks.as_u64()),
        };
        let lean_out = run_oracle(&[
            "proc".into(),
            "signal-check".into(),
            format!("{t_pid}:{t_st}"),
            live_s,
            if fd_ok { "true" } else { "false" }.into(),
            cg.as_str().to_string(),
        ]);
        prop_assert_eq!(rust_out, lean_out);
    }
}

fn encode_u32_csv(xs: &[LineId]) -> String {
    if xs.is_empty() {
        return "-".to_string();
    }
    xs.iter()
        .map(|id| id.0.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

fn encode_atomic_ops(ops: &[EditOp], old: &[LineId], new: &[LineId]) -> String {
    let mut parts = Vec::new();
    for &op in ops {
        match op {
            EditOp::Keep { old_start, len, .. } => {
                for k in 0..len {
                    let v = old[(old_start + k) as usize].0;
                    parts.push(format!("K:{v}"));
                }
            }
            EditOp::Delete { old_start, len } => {
                for k in 0..len {
                    let v = old[(old_start + k) as usize].0;
                    parts.push(format!("D:{v}"));
                }
            }
            EditOp::Insert { new_start, len } => {
                for k in 0..len {
                    let v = new[(new_start + k) as usize].0;
                    parts.push(format!("I:{v}"));
                }
            }
        }
    }
    if parts.is_empty() {
        "-".to_string()
    } else {
        parts.join(",")
    }
}

fn format_rust_hunks(hunks: &[collet_diff::Hunk]) -> String {
    if hunks.is_empty() {
        return "-".to_string();
    }
    hunks
        .iter()
        .map(|h| {
            format!(
                "{}:{}:{}:{}:{}:{}",
                h.old_start, h.old_count, h.new_start, h.new_count, h.lines_added, h.lines_deleted
            )
        })
        .collect::<Vec<_>>()
        .join(";")
}

fn count_rust_script(ops: &[EditOp]) -> (usize, usize, usize) {
    let (mut k, mut d, mut a) = (0usize, 0usize, 0usize);
    for &op in ops {
        match op {
            EditOp::Keep { len, .. } => k += len as usize,
            EditOp::Delete { len, .. } => d += len as usize,
            EditOp::Insert { len, .. } => a += len as usize,
        }
    }
    (k, d, a)
}

#[test]
fn diff_script_corner_cases_match_lean() {
    let cases: &[(&[u8], &[u8], u16)] = &[
        (b"", b"", 3),
        (b"", b"a\nb\n", 3),
        (b"a\nb", b"", 3),
        (b"a\nb\n", b"a\nb", 3),
        (b"a\nb", b"a\nb\n", 0),
        (b"{\n}\n{\n}\n{\n}\n", b"{\n  x\n}\n{\n}\n{\n  y\n}\n", 1),
        (
            b"a\nb\nc\nd\ne\nf\ng\nh\ni\nj\n",
            b"a\nX\nc\nd\ne\nf\ng\nh\nY\nj\n",
            2,
        ),
    ];

    for &(old_bytes, new_bytes, raw_ctx) in cases {
        let old_fl = split_lines(old_bytes);
        let new_fl = split_lines(new_bytes);
        let mut interner = LineInterner::new();
        let old_ids = interner.intern_lines(&old_fl.lines, WhitespaceMode::Exact);
        let new_ids = interner.intern_lines(&new_fl.lines, WhitespaceMode::Exact);
        let ctx = ContextRadius::clamped(raw_ctx);

        let script = diff_ids(&old_ids, &new_ids, interner.len());
        let rebuilt = apply_edit_script(&script.ops, &old_ids, &new_ids).expect("sound script");
        assert_eq!(rebuilt, new_ids);

        let slid = slide_ambiguous_clusters(
            &old_ids,
            &new_ids,
            &old_fl.lines,
            &new_fl.lines,
            &script.ops,
        );
        let rebuilt_slid = apply_edit_script(&slid, &old_ids, &new_ids).expect("sound slid");
        assert_eq!(rebuilt_slid, new_ids);

        let (k, d, a) = count_rust_script(&script.ops);
        assert_eq!(k + d, old_ids.len());
        assert_eq!(k + a, new_ids.len());

        let lean_script = run_oracle(&[
            "diff".into(),
            "script".into(),
            raw_ctx.to_string(),
            if old_fl.eof_newline { "1" } else { "0" }.into(),
            if new_fl.eof_newline { "1" } else { "0" }.into(),
            encode_u32_csv(&old_ids),
            encode_u32_csv(&new_ids),
        ]);
        assert!(
            lean_script.starts_with("1:1|"),
            "Lean apply/invert failed: {lean_script}"
        );

        let rust_hunks = coalesce_hunks(
            &old_fl.lines,
            &new_fl.lines,
            old_fl.eof_newline,
            new_fl.eof_newline,
            &script.ops,
            ctx,
        );
        let lean_coal = run_oracle(&[
            "diff".into(),
            "coalesce".into(),
            raw_ctx.to_string(),
            encode_atomic_ops(&script.ops, &old_ids, &new_ids),
        ]);
        assert_eq!(lean_coal, format!("1|{}", format_rust_hunks(&rust_hunks)));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn proptest_diff_script_and_coalesce_matches_lean(
        raw_old in prop::collection::vec(0u32..10, 0..24),
        raw_new in prop::collection::vec(0u32..10, 0..24),
        old_eof in any::<bool>(),
        new_eof in any::<bool>(),
        ctx_raw in 0u16..5,
    ) {
        let old_ids: Vec<LineId> = raw_old.iter().copied().map(LineId).collect();
        let new_ids: Vec<LineId> = raw_new.iter().copied().map(LineId).collect();
        let ctx = ContextRadius::clamped(ctx_raw);

        let script = diff_ids(&old_ids, &new_ids, 12);
        let rebuilt = apply_edit_script(&script.ops, &old_ids, &new_ids);
        prop_assert_eq!(rebuilt.as_deref(), Some(new_ids.as_slice()));

        let (k, d, a) = count_rust_script(&script.ops);
        prop_assert_eq!(k + d, old_ids.len());
        prop_assert_eq!(k + a, new_ids.len());
        if old_ids == new_ids {
            prop_assert_eq!(d, 0);
            prop_assert_eq!(a, 0);
        }

        let old_strs: Vec<String> = raw_old.iter().map(|v| format!("L{v}")).collect();
        let new_strs: Vec<String> = raw_new.iter().map(|v| format!("L{v}")).collect();
        let old_slices: Vec<&[u8]> = old_strs.iter().map(String::as_bytes).collect();
        let new_slices: Vec<&[u8]> = new_strs.iter().map(String::as_bytes).collect();
        let rust_hunks = coalesce_hunks(&old_slices, &new_slices, old_eof, new_eof, &script.ops, ctx);

        let lean_script = run_oracle(&[
            "diff".into(),
            "script".into(),
            ctx_raw.to_string(),
            if old_eof { "1" } else { "0" }.into(),
            if new_eof { "1" } else { "0" }.into(),
            encode_u32_csv(&old_ids),
            encode_u32_csv(&new_ids),
        ]);
        prop_assert!(lean_script.starts_with("1:1|"));

        let lean_coal = run_oracle(&[
            "diff".into(),
            "coalesce".into(),
            ctx_raw.to_string(),
            encode_atomic_ops(&script.ops, &old_ids, &new_ids),
        ]);
        prop_assert_eq!(lean_coal, format!("1|{}", format_rust_hunks(&rust_hunks)));
    }

    #[test]
    fn proptest_diff_intraline_trim_matches_lean(
        a in prop::collection::vec(0u8..5, 0..24),
        b in prop::collection::vec(0u8..5, 0..24),
    ) {
        let (ds, as_) = trim_prefix_suffix_bytes(&a, &b);
        let a_csv = if a.is_empty() {
            "-".to_string()
        } else {
            a.iter().map(ToString::to_string).collect::<Vec<_>>().join(",")
        };
        let b_csv = if b.is_empty() {
            "-".to_string()
        } else {
            b.iter().map(ToString::to_string).collect::<Vec<_>>().join(",")
        };
        let lean_out = run_oracle(&["diff".into(), "intraline".into(), a_csv, b_csv]);
        let rust_out = format!("{}:{}|{}:{}", ds.start, ds.end, as_.start, as_.end);
        prop_assert_eq!(rust_out, lean_out);

        // Verify exact reconstruction
        let mut rebuilt = Vec::new();
        rebuilt.extend_from_slice(&a[..ds.start as usize]);
        rebuilt.extend_from_slice(&b[as_.start as usize..as_.end as usize]);
        rebuilt.extend_from_slice(&a[ds.end as usize..]);
        prop_assert_eq!(rebuilt, b);
    }
}

#[test]
fn diff_intraline_overlap_corpus_matches_lean() {
    let pairs: &[(&[u8], &[u8])] = &[
        (b"", b""),
        (b"aa", b"aaa"),
        (b"aaa", b"aa"),
        (b"aaaa", b"a"),
        (b"abab", b"ababab"),
        (b"prefix_old_suffix", b"prefix_new_suffix"),
    ];
    for &(a, b) in pairs {
        let (ds, as_) = trim_prefix_suffix_bytes(a, b);
        let a_csv = if a.is_empty() {
            "-".to_string()
        } else {
            a.iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",")
        };
        let b_csv = if b.is_empty() {
            "-".to_string()
        } else {
            b.iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",")
        };
        let lean_out = run_oracle(&["diff".into(), "intraline".into(), a_csv, b_csv]);
        assert_eq!(
            format!("{}:{}|{}:{}", ds.start, ds.end, as_.start, as_.end),
            lean_out
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn proptest_diff_split_matches_lean(
        cols in 40u16..240,
        max_ln in 0u32..2_000_000,
        raw_lines in prop::collection::vec(0u8..3, 0..24),
    ) {
        let lines: Vec<DiffLine> = raw_lines
            .iter()
            .enumerate()
            .map(|(i, &k)| DiffLine {
                origin: match k {
                    0 => LineOrigin::Context,
                    1 => LineOrigin::Deletion,
                    _ => LineOrigin::Addition,
                },
                old_lineno: Some((i + 1) as u32),
                new_lineno: Some((i + 1) as u32),
                content: Vec::new(),
                eof_newline: true,
                emphasis: Vec::new(),
            })
            .collect();
        let geom_str = match compute_split_geom(cols, max_ln) {
            None => "-".to_string(),
            Some(g) => {
                prop_assert_eq!(
                    g.left_gutter + 1 + g.left_code + 1 + g.right_gutter + 1 + g.right_code,
                    cols
                );
                format!("{}:{}:{}:{}", g.left_gutter, g.left_code, g.right_gutter, g.right_code)
            }
        };
        let rows = split_pair_hunk(&lines);
        let rows_str = if rows.is_empty() {
            "-".to_string()
        } else {
            rows.iter()
                .map(|r| {
                    let l = r.left.map_or("-".to_string(), |v| v.to_string());
                    let ri = r.right.map_or("-".to_string(), |v| v.to_string());
                    format!("{l}:{ri}")
                })
                .collect::<Vec<_>>()
                .join(";")
        };
        let lines_csv = if raw_lines.is_empty() {
            "-".to_string()
        } else {
            raw_lines
                .iter()
                .enumerate()
                .map(|(i, &k)| {
                    let tag = match k {
                        0 => "C",
                        1 => "D",
                        _ => "A",
                    };
                    format!("{tag}:{i}")
                })
                .collect::<Vec<_>>()
                .join(",")
        };
        let lean_out = run_oracle(&[
            "diff".into(),
            "split".into(),
            cols.to_string(),
            max_ln.to_string(),
            lines_csv,
        ]);
        prop_assert_eq!(format!("{geom_str}|{rows_str}"), lean_out);
    }

    #[test]
    fn proptest_diff_virtual_nav_matches_lean(
        is_split in any::<bool>(),
        raw_blocks in prop::collection::vec((1u32..8, 1u32..8, any::<bool>(), any::<bool>()), 0..10),
        v_row in 0u32..50,
        total_h in 0usize..12,
        cur_h in 0usize..16,
        height in 0u32..20,
        focus in 0u32..50,
        scroll in 0u32..50,
    ) {
        let mode = if is_split { ViewMode::Split } else { ViewMode::Unified };
        let mut blocks = Vec::new();
        let mut u_sum = 0u32;
        let mut s_sum = 0u32;
        let mut blocks_spec = Vec::new();
        for &(u, sp, is_gap, expanded) in &raw_blocks {
            let (ur, sr, kind) = if is_gap {
                let rows = if expanded { u.max(1) } else { 1 };
                (
                    rows,
                    rows,
                    BlockKind::CollapsedGap {
                        old_start: 0,
                        new_start: 0,
                        line_count: u,
                        expanded,
                    },
                )
            } else {
                (
                    u,
                    sp,
                    BlockKind::HunkContextRun {
                        hunk_idx: 0,
                        line_start: 0,
                        line_count: u,
                    },
                )
            };
            blocks.push(BlockSummary {
                file_idx: 0,
                kind,
                unified_rows: ur,
                split_rows: sr,
                cum_unified_top: u_sum,
                cum_split_top: s_sum,
            });
            u_sum += ur;
            s_sum += sr;
            blocks_spec.push(format!(
                "{u}:{sp}:{u}:{}:{}",
                if is_gap { 1 } else { 0 },
                if expanded { 1 } else { 0 }
            ));
        }
        let vidx = VirtualDocIndex {
            blocks,
            total_unified_rows: u_sum,
            total_split_rows: s_sum,
            ..VirtualDocIndex::default()
        };
        let tot = vidx.total_rows(mode);
        let look_str = match vidx.lookup_row(mode, v_row) {
            None => "-".to_string(),
            Some((idx, inner)) => format!("{idx}:{inner}"),
        };
        let nxt_str = next_hunk_index(total_h, cur_h).map_or("-".to_string(), |v| v.to_string());
        let prv_str = prev_hunk_index(total_h, cur_h).map_or("-".to_string(), |v| v.to_string());
        let cl = clamp_viewport_scroll(tot, height, focus, scroll);

        let blocks_csv = if blocks_spec.is_empty() {
            "-".to_string()
        } else {
            blocks_spec.join(";")
        };
        let lean_out = run_oracle(&[
            "diff".into(),
            "virtual-nav".into(),
            if is_split { "split" } else { "unified" }.into(),
            blocks_csv,
            v_row.to_string(),
            total_h.to_string(),
            cur_h.to_string(),
            height.to_string(),
            focus.to_string(),
            scroll.to_string(),
        ]);
        prop_assert_eq!(format!("{tot}|{look_str}|{nxt_str}:{prv_str}|{cl}"), lean_out);
    }
}

#[test]
fn diff_index_redact_adversarial_corpus() {
    let corpus = [
        "",
        "   ",
        " export SECRET=abc",
        "\techo hi",
        "export OPENAI_API_KEY=sk-1234567890abcdefghijklmno",
        "env GH_TOKEN=\"ghp_1234567890abcdef\" cargo test",
        "curl -H Authorization: Bearer supersecret123 https://api.example.com",
        "curl -u admin:pass1234 https://example.com",
        "git clone https://alice:tok12345@github.com/org/repo.git",
        "cli --api-key mysecret --token=tok999 --password 'p4ss'",
        "echo AKIAIOSFODNN7EXAMPLE",
        "echo eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV",
        "export API_KEY=$MY_KEY && cargo test --workspace",
        "printf '-----BEGIN RSA PRIVATE KEY-----\\nabc\\n-----END RSA PRIVATE KEY-----'",
    ];
    for sample in corpus {
        for env_skip in [false, true] {
            let rust = decide_persist(sample, env_skip);
            let lean = run_oracle(&[
                "index".into(),
                "redact".into(),
                if env_skip { "1" } else { "0" }.into(),
                encode_codepoints(sample),
            ]);
            let rust_fmt = match rust {
                PersistDecision::Drop => "drop".to_string(),
                PersistDecision::Store {
                    cmd_text,
                    redaction_count,
                } => format!("store|{redaction_count}|{}", encode_codepoints(&cmd_text)),
            };
            assert_eq!(rust_fmt, lean, "sample={sample:?} env_skip={env_skip}");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(700))]

    #[test]
    fn diff_index_redact_proptest(
        lead_space in any::<bool>(),
        env_skip in any::<bool>(),
        kind in 0u8..6,
        payload in "[a-zA-Z0-9_]{12,24}",
    ) {
        let mut cmd = String::new();
        if lead_space {
            cmd.push(' ');
        }
        match kind {
            0 => cmd.push_str(&format!("export API_TOKEN={payload}")),
            1 => cmd.push_str(&format!("echo ghp_{payload}")),
            2 => cmd.push_str(&format!("curl -H Authorization: Bearer {payload}")),
            3 => cmd.push_str(&format!("git clone https://u:{payload}@example.com/r.git")),
            4 => cmd.push_str(&format!("tool --password={payload} run")),
            _ => cmd.push_str(&format!("cargo test -- {payload}")),
        }
        let rust = decide_persist(&cmd, env_skip);
        let lean = run_oracle(&[
            "index".into(),
            "redact".into(),
            if env_skip { "1" } else { "0" }.into(),
            encode_codepoints(&cmd),
        ]);
        let rust_fmt = match rust {
            PersistDecision::Drop => "drop".to_string(),
            PersistDecision::Store {
                cmd_text,
                redaction_count,
            } => format!("store|{redaction_count}|{}", encode_codepoints(&cmd_text)),
        };
        prop_assert_eq!(rust_fmt, lean);
    }

    #[test]
    fn diff_index_frecency_proptest(
        f_old in 0u64..=(F_MAX_Q16 + 100_000),
        dt_ms in prop_oneof![
            0u64..=(HALF_LIFE_MS * 4),
            (HALF_LIFE_MS * 15)..=(HALF_LIFE_MS * 35),
        ],
    ) {
        let d = decay_q16(dt_ms);
        let df = decay_frecency(f_old, dt_ms);
        let sf = step_frecency(f_old, dt_ms);
        let lean = run_oracle(&[
            "index".into(),
            "frecency".into(),
            f_old.to_string(),
            dt_ms.to_string(),
        ]);
        prop_assert_eq!(format!("{d}|{df}|{sf}"), lean);
    }

    #[test]
    fn diff_index_fuzzy_proptest(
        q in "[a-zA-Z0-9/_-]{1,8}",
        cand in "[a-zA-Z0-9 /_.:=-]{0,24}",
    ) {
        let rust = score_single(&q, &cand).map(|m| m.score);
        let lean = run_oracle(&[
            "index".into(),
            "fuzzy".into(),
            encode_codepoints(&q),
            encode_codepoints(&cand),
        ]);
        let rust_fmt = match rust {
            None => "none".to_string(),
            Some(sc) => format!("some|{sc}"),
        };
        prop_assert_eq!(rust_fmt, lean);
    }

    #[test]
    fn diff_index_prompt_fit_proptest(
        raw_budget in 0u16..=300u16,
        exit_code in prop_oneof![Just(0i32), 1i32..=255],
        cwd in "/[a-z0-9_/-]{1,40}",
        branch in "[a-z0-9/_-]{1,24}",
    ) {
        let budget = PromptBudgetCols::clamped(raw_budget);
        let inp = PromptInputs {
            cwd: cwd.clone(),
            home_dir: "/home/u".to_string(),
            cwd_writable: true,
            exit_code,
            duration_ms: 3_500,
            background_jobs: 1,
            git: Some(GitPromptWire {
                repo_root: "/".to_string(),
                head_label: branch.clone(),
                operation: None,
                status_bits: GIT_STATUS_MODIFIED,
                ahead_count: 1,
                behind_count: 0,
                scan_capped: false,
            }),
            context: PromptContextWire {
                gripsack_env: Some("rust-1.98".to_string()),
                grove_id: Some("alder".to_string()),
                container_runtime: None,
                ssh_host: None,
                vi_normal_mode: false,
            },
            style: PromptStyleOpts {
                layout: PromptLayout::TwoLine,
                style: PromptStyle::KilnStamp,
                stamp_label: None,
                min_duration_ms: 2_000,
                clock_hhmm: Some("12:00".to_string()),
            },
        };
        let tokens = collet_term::SemanticTokens::for_palette(collet_term::PaletteId::AlderDark);
        let rendered = fit_prompt(budget, &inp, tokens, collet_term::ColorTier::TrueColor);
        let vis1 = strip_readline_ignored(&rendered.line1.raw);
        let vis2 = strip_readline_ignored(&rendered.line2.raw);
        prop_assert!(vis1.is_some());
        prop_assert!(vis2.is_some());
        prop_assert!(rendered.line1.visible_width <= usize::from(budget.as_u16()));
        if exit_code != 0 {
            prop_assert!(vis1.as_deref().unwrap_or("").contains(&exit_code.to_string()));
        }

        let lean = run_oracle(&[
            "index".into(),
            "prompt-fit".into(),
            raw_budget.to_string(),
            exit_code.to_string(),
            encode_codepoints(&cwd),
            encode_codepoints(&branch),
            encode_codepoints("rust-1.98 alder"),
            encode_codepoints("3.5s 12:00"),
        ]);
        let parts: Vec<&str> = lean.split('|').collect();
        prop_assert_eq!(parts.len(), 3);
        prop_assert_eq!(parts[0], "1");
        let lean_w: usize = parts[1].parse().expect("lean width");
        let lean_budget: usize = parts[2].parse().expect("lean budget");
        prop_assert_eq!(lean_budget, usize::from(budget.as_u16()));
        prop_assert!(lean_w <= lean_budget);
    }

    #[test]
    fn diff_index_bash_complete_proptest(
        kind in 0u8..8,
        word in "[a-z0-9]{1,8}",
    ) {
        let cmd = match kind {
            0 => format!("echo {word}"),
            1 => format!("echo '{word}\\"),
            2 => format!("echo \"{word}\\\""),
            3 => format!("{word} | "),
            4 => format!("for x in {word}; do\n  echo $x"),
            5 => format!("for x in {word}; do\n  echo $x\ndone"),
            6 => format!("({word}"),
            _ => "fi".to_string(),
        };
        let rust = match check_completeness(&cmd) {
            Completeness::Complete => "complete",
            Completeness::UnrecoverableClose => "unrecoverable",
            Completeness::Incomplete(IncompleteReason::BackslashContinuation) => "inc:backslash",
            Completeness::Incomplete(IncompleteReason::UnclosedSingleQuote) => "inc:squote",
            Completeness::Incomplete(IncompleteReason::UnclosedDoubleQuote) => "inc:dquote",
            Completeness::Incomplete(IncompleteReason::TrailingOperator) => "inc:trailing_op",
            Completeness::Incomplete(IncompleteReason::UnclosedGroup) => "inc:group",
            Completeness::Incomplete(IncompleteReason::UnclosedCompoundBlock) => "inc:compound",
            _ => "other",
        };
        let lean = run_oracle(&[
            "index".into(),
            "bash-complete".into(),
            encode_codepoints(&cmd),
        ]);
        prop_assert_eq!(rust, lean);
    }

    #[test]
    fn diff_index_editor_trace_proptest(
        ops in proptest::collection::vec(0u8..12, 1..20),
    ) {
        let mut ed = LineEditor::new(KeymapMode::Vi, UndoCapacity::DEFAULT);
        let mut oracle_args: Vec<String> = vec!["index".into(), "editor-trace".into()];
        let alphabet = ['a', 'b', 'c', 'x', 'y'];
        for op in ops {
            if ed.is_vi_normal_like() {
                match op % 7 {
                    0 => {
                        ed.handle_key(collet_tui::KeyCode::Char('h'), collet_tui::Modifiers::NONE);
                        oracle_args.push("L".into());
                    }
                    1 => {
                        ed.handle_key(collet_tui::KeyCode::Char('l'), collet_tui::Modifiers::NONE);
                        oracle_args.push("R".into());
                    }
                    2 => {
                        ed.handle_key(collet_tui::KeyCode::Char('k'), collet_tui::Modifiers::NONE);
                        oracle_args.push("U".into());
                    }
                    3 => {
                        ed.handle_key(collet_tui::KeyCode::Char('j'), collet_tui::Modifiers::NONE);
                        oracle_args.push("D".into());
                    }
                    4 => {
                        ed.handle_key(collet_tui::KeyCode::Char('u'), collet_tui::Modifiers::NONE);
                        oracle_args.push("UNDO".into());
                    }
                    _ => {
                        ed.handle_key(collet_tui::KeyCode::Char('i'), collet_tui::Modifiers::NONE);
                        oracle_args.push("INS".into());
                    }
                }
            } else {
                match op {
                    0..=4 => {
                        let ch = alphabet[usize::from(op)];
                        ed.handle_key(collet_tui::KeyCode::Char(ch), collet_tui::Modifiers::NONE);
                        oracle_args.push(format!("I:{}", ch as u32));
                    }
                    5 => {
                        ed.handle_key(collet_tui::KeyCode::Backspace, collet_tui::Modifiers::NONE);
                        oracle_args.push("BS".into());
                    }
                    6 => {
                        ed.handle_key(collet_tui::KeyCode::Enter, collet_tui::Modifiers::SHIFT);
                        oracle_args.push("NL".into());
                    }
                    7 => {
                        ed.handle_key(collet_tui::KeyCode::Left, collet_tui::Modifiers::NONE);
                        oracle_args.push("L".into());
                    }
                    8 => {
                        ed.handle_key(collet_tui::KeyCode::Right, collet_tui::Modifiers::NONE);
                        oracle_args.push("R".into());
                    }
                    9 => {
                        ed.handle_key(collet_tui::KeyCode::Up, collet_tui::Modifiers::NONE);
                        oracle_args.push("U".into());
                    }
                    10 => {
                        ed.handle_key(collet_tui::KeyCode::Down, collet_tui::Modifiers::NONE);
                        oracle_args.push("D".into());
                    }
                    _ => {
                        ed.handle_key(collet_tui::KeyCode::Escape, collet_tui::Modifiers::NONE);
                        oracle_args.push("ESC".into());
                    }
                }
            }
        }
        let mode = if ed.is_vi_normal_like() { "N" } else { "I" };
        let rust_fmt = format!(
            "{}|{}|{}|{}",
            encode_codepoints(ed.buffer()),
            ed.cursor().row,
            ed.cursor().visual_col,
            mode
        );
        let lean_out = run_oracle(&oracle_args);
        prop_assert_eq!(rust_fmt, lean_out);
    }
}

#[test]
fn diff_hex_bijection_and_json_fold_match_lean() {
    for off in [0usize, 1, 15, 16, 17, 31, 32, 255, 256, 4097, 65535] {
        let (r, c) = hex_offset_to_row_col(off);
        let back = hex_row_col_to_offset(r, c);
        let lean = run_oracle(&["diff".into(), "hex".into(), off.to_string()]);
        assert_eq!(format!("{r}:{c}:{back}"), lean);
    }

    // Verify JSON fold preorder matches Lean across all 4 fold combinations on a 5-node tree.
    let raw = br#"{"a":{"x":1,"y":2},"b":3}"#;
    for (c0, c1) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut doc = JsonStreamDoc::parse("test.json", raw).expect("parse json");
        doc.nodes[0].collapsed = c0;
        doc.nodes[1].collapsed = c1;
        doc.rebuild_visible_tree();
        let vis_csv = encode_nats(&doc.visible_tree_nodes);
        let all_csv = encode_nats(&(0..doc.nodes.len()).collect::<Vec<_>>());
        let lean = run_oracle(&[
            "diff".into(),
            "json-fold".into(),
            if c0 { "1" } else { "0" }.into(),
            if c1 { "1" } else { "0" }.into(),
        ]);
        assert_eq!(format!("1|{vis_csv}|{all_csv}"), lean);
    }
}

// --- RFC-0006 `Collet.Draw` Laws I–VII Differential Suite ---

fn format_rgb_arg(c: collet_term::TermColor) -> String {
    let collet_term::TermColor::Rgb(rgb) = c else {
        panic!("expected RGB token");
    };
    format!("{},{},{}", rgb.r, rgb.g, rgb.b)
}

#[test]
fn diff_draw_wada_palette_audit_matches_lean_for_all_rgb_palettes() {
    let rgb_palettes = [
        PaletteId::StropCopper,
        PaletteId::AlderOlive,
        PaletteId::AlderDark,
        PaletteId::ColletDark,
        PaletteId::AlderLight,
        PaletteId::ColletLight,
    ];
    for id in rgb_palettes {
        let t = SemanticTokens::for_palette(id);
        let rust_ok = wada_palette_audit(&t);
        assert!(rust_ok, "palette {id:?} failed Rust wada_palette_audit");
        let args = vec![
            "draw".into(),
            "palette-audit".into(),
            format_rgb_arg(t.planes.ground),
            format_rgb_arg(t.planes.surface),
            format_rgb_arg(t.planes.cursorline),
            format_rgb_arg(t.planes.raised),
            format_rgb_arg(t.planes.selection),
            format_rgb_arg(t.planes.pair),
            format_rgb_arg(t.planes.flash),
            format_rgb_arg(t.inks.ink),
            format_rgb_arg(t.inks.secondary),
            format_rgb_arg(t.inks.muted),
            format_rgb_arg(t.accents.focus),
            format_rgb_arg(t.accents.ok),
            format_rgb_arg(t.accents.info),
            format_rgb_arg(t.accents.warn),
            format_rgb_arg(t.accents.danger),
            format_rgb_arg(t.modes.on_focus),
            format_rgb_arg(t.modes.on_danger),
            format_rgb_arg(t.modes.insert),
            format_rgb_arg(t.modes.visual),
            format_rgb_arg(t.modes.pending),
            format_rgb_arg(t.syntax.keyword),
            format_rgb_arg(t.syntax.string),
            format_rgb_arg(t.syntax.type_name),
            format_rgb_arg(t.syntax.function),
            format_rgb_arg(t.syntax.constant),
            format_rgb_arg(t.syntax.comment),
            format_rgb_arg(t.syntax.operator),
        ];
        let lean_ok = run_oracle(&args);
        assert_eq!(lean_ok, "1", "palette {id:?} failed Lean wadaPaletteAudit");

        // Adversarial mutation: alias syntax.type_name == accents.focus must fail both.
        let mut mutated = t;
        mutated.syntax.type_name = mutated.accents.focus;
        assert!(!wada_palette_audit(&mutated));
        let mut bad_args = args;
        bad_args[24] = bad_args[12].clone(); // synType := focus
        assert_eq!(run_oracle(&bad_args), "0");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn diff_draw_fractional_bar_stacked_bar_and_spark_match_lean(
        width in 0u16..48,
        bps in 0u64..12_500,
        segs in prop::collection::vec(0u64..5_000, 0..6),
    ) {
        let tot = total_eighths(width, bps);
        let cells: Vec<usize> = fractional_bar_cells(width, bps)
            .into_iter()
            .map(usize::from)
            .collect();
        let lean_frac = run_oracle(&[
            "draw".into(),
            "frac-bar".into(),
            width.to_string(),
            bps.to_string(),
        ]);
        prop_assert_eq!(format!("{tot}|{}", encode_nats(&cells)), lean_frac);

        let (sw, tr) = stacked_bar_segments(width, &segs);
        let sw_us: Vec<usize> = sw.into_iter().map(usize::from).collect();
        let segs_us: Vec<usize> = segs.iter().map(|&v| v as usize).collect();
        let lean_stack = run_oracle(&[
            "draw".into(),
            "stacked-bar".into(),
            width.to_string(),
            encode_nats(&segs_us),
        ]);
        prop_assert_eq!(format!("{}|{tr}", encode_nats(&sw_us)), lean_stack);

        let sp = spark_level(bps);
        let lean_spark = run_oracle(&["draw".into(), "spark".into(), bps.to_string()]);
        prop_assert_eq!(sp.to_string(), lean_spark);
    }

    #[test]
    fn diff_draw_keycap_rail_matches_lean(
        cols in 0u16..140,
        stamp_w in 0u16..14,
        right_w in 0u16..20,
        chords in prop::collection::vec(
            (1u16..7, 2u16..12, prop::option::of(1u16..6), 0u8..4),
            0..7
        ),
    ) {
        let specs: Vec<KeyChordSpec> = chords
            .iter()
            .map(|&(kw, lw, sw, rk)| KeyChordSpec {
                key_width: kw,
                label_width: lw,
                short_label_width: sw,
                rank: rk,
            })
            .collect();
        let plan = fit_keycap_specs(cols, stamp_w, &specs, right_w);
        let rw = rendered_rail_width(stamp_w, right_w, &plan);
        let kept_s = if plan.kept.is_empty() {
            "-".to_string()
        } else {
            plan.kept
                .iter()
                .map(|kc| format!("{}:{}:{}", kc.index, usize::from(kc.use_short), kc.width))
                .collect::<Vec<_>>()
                .join(",")
        };
        let rust_out = format!(
            "{rw}|{}:{}|{kept_s}",
            usize::from(plan.show_stamp),
            usize::from(plan.show_right)
        );

        let mut args = vec![
            "draw".into(),
            "keycap".into(),
            cols.to_string(),
            stamp_w.to_string(),
            right_w.to_string(),
        ];
        for s in &specs {
            let sw = s
                .short_label_width
                .map_or_else(|| "-".to_string(), |v| v.to_string());
            args.push(format!("{}:{}:{sw}:{}", s.key_width, s.label_width, s.rank));
        }
        let lean_out = run_oracle(&args);
        prop_assert_eq!(rust_out, lean_out);
    }

    #[test]
    fn diff_draw_aligned_columns_and_split_dock_match_lean(
        cols in 0u16..160,
        left_pad in 0u16..8,
        gutter in 0u16..5,
        specs in prop::collection::vec((1u16..12, 0u16..24, 0u16..4), 0..6),
        min_total in 0u16..140,
        dock_cols in 0u16..60,
        left_side in any::<bool>(),
        content_w in 0u16..30,
    ) {
        let col_specs: Vec<ColumnSpec> = specs
            .iter()
            .map(|&(mn, mx, w)| ColumnSpec::flex(mn, mx, w))
            .collect();
        let spans = layout_aligned_columns(&col_specs, cols, left_pad, gutter);
        let rust_spans = if spans.is_empty() {
            "-".to_string()
        } else {
            spans
                .iter()
                .map(|sp| format!("{}:{}", sp.start, sp.len))
                .collect::<Vec<_>>()
                .join(",")
        };
        let mut args = vec![
            "draw".into(),
            "columns".into(),
            cols.to_string(),
            left_pad.to_string(),
            gutter.to_string(),
        ];
        for s in &col_specs {
            args.push(format!("{}:{}:{}", s.min_width, s.max_width, s.weight));
        }
        prop_assert_eq!(rust_spans, run_oracle(&args));

        let sample_span = spans.first().copied().unwrap_or(ColSpan::new(left_pad, 10));
        let place_r = place_aligned_cell(sample_span, ColumnAlign::Right, content_w);
        let lean_place = run_oracle(&[
            "draw".into(),
            "place-cell".into(),
            sample_span.start.to_string(),
            sample_span.len.to_string(),
            "right".into(),
            content_w.to_string(),
        ]);
        prop_assert_eq!(format!("{}:{}", place_r.start, place_r.len), lean_place);

        let side = if left_side { DockSide::Left } else { DockSide::Right };
        let dock_out = match resolve_split_dock(cols, min_total, dock_cols, side) {
            DockLayout::Collapsed { primary } => format!("collapsed|{}:{}", primary.start, primary.len),
            DockLayout::Split { primary, divider_col, dock } => {
                format!("split|{}:{}|{divider_col}|{}:{}", primary.start, primary.len, dock.start, dock.len)
            }
        };
        let lean_dock = run_oracle(&[
            "draw".into(),
            "split-dock".into(),
            cols.to_string(),
            min_total.to_string(),
            dock_cols.to_string(),
            if left_side { "left" } else { "right" }.into(),
        ]);
        prop_assert_eq!(dock_out, lean_dock);
    }

    #[test]
    fn diff_draw_inline_overlay_trace_matches_lean_via_vt_sim(
        steps in prop::collection::vec(
            ("[a-z0-9_-]{0,16}", "[a-z0-9_-]{0,12}", 0usize..16),
            1..8
        )
    ) {
        let mut vt = VtLineSim::new(80, 4);
        let mut overlay = InlineOverlayState::new();
        let mut out = Vec::new();
        let mut args = vec!["draw".into(), "overlay".into()];
        let mut prev_rl = String::new();
        for (rl, gh, raw_cur) in &steps {
            let cur = (*raw_cur).min(rl.len());
            vt.apply_readline_redraw(0, &prev_rl, rl, cur);
            let ghost_opt = if gh.is_empty() { None } else { Some(gh.as_str()) };
            overlay.render_delta(
                &OverlayRequest {
                    prompt_col: 0,
                    buf: rl,
                    spans: &[],
                    cursor_byte: cur,
                    ghost: ghost_opt,
                    ghost_style: SgrStyle::PLAIN.with_dim(),
                    default_style: SgrStyle::PLAIN,
                    term_cols: 80,
                    cursor_shape: CursorShape::SteadyBar,
                    tier: collet_term::ColorTier::TrueColor,
                },
                &mut out,
            );
            vt.feed(&out);
            args.push(format!("{}:{}:{cur}", encode_codepoints(rl), encode_codepoints(gh)));
            prev_rl.clone_from(rl);
        }
        let rust_summary = format!(
            "{}|{}|{}",
            encode_codepoints(&vt.row_text_trimmed(0)),
            vt.cursor_pos().0,
            overlay.prev_overlay_cols()
        );
        let lean_out = run_oracle(&args);
        prop_assert_eq!(rust_summary, lean_out);
    }
}

fn encode_canon_keypress(kp: KeyPress) -> String {
    let code_num: u32 = match kp.code {
        KeyCode::Char(c) => c as u32,
        KeyCode::Enter => 0x10001,
        KeyCode::Tab => 0x10002,
        KeyCode::BackTab => 0x10003,
        KeyCode::Backspace => 0x10004,
        KeyCode::Escape => 0x10005,
        KeyCode::Up => 0x10006,
        KeyCode::Down => 0x10007,
        KeyCode::Left => 0x10008,
        KeyCode::Right => 0x10009,
        KeyCode::Home => 0x1000A,
        KeyCode::End => 0x1000B,
        KeyCode::PageUp => 0x1000C,
        KeyCode::PageDown => 0x1000D,
        KeyCode::Delete => 0x1000E,
        KeyCode::F(n) => 0x10010 + u32::from(n),
    };
    let mods_num: u32 =
        u32::from(kp.mods.shift) | (u32::from(kp.mods.alt) << 1) | (u32::from(kp.mods.ctrl) << 2);
    format!("{code_num}:{mods_num}")
}

fn encode_canon_intent(intent: Intent) -> u32 {
    match intent {
        Intent::MoveDown => 0,
        Intent::MoveUp => 1,
        Intent::PageDown => 2,
        Intent::PageUp => 3,
        Intent::Top => 4,
        Intent::Bottom => 5,
        Intent::Search => 6,
        Intent::NextMatch => 7,
        Intent::PrevMatch => 8,
        Intent::Mark => 9,
        Intent::Confirm => 10,
        Intent::Back => 11,
        Intent::Help => 12,
        Intent::Quit => 13,
        Intent::Yank => 14,
        Intent::Local(id) => 100 + u32::from(id),
    }
}

fn encode_canon_entries_for_mode(entries: &[BindingEntry], mode: u8, want_canon: bool) -> String {
    let bit = mode_bit(mode);
    let mut parts = Vec::new();
    for e in entries {
        if e.is_canon != want_canon || (e.modes & bit) == 0 {
            continue;
        }
        let k1 = encode_canon_keypress(e.chord.first);
        let k2 = e
            .chord
            .second
            .map_or_else(|| "-".to_string(), encode_canon_keypress);
        let int_id = encode_canon_intent(e.intent);
        let is_c = if e.is_canon { "1" } else { "0" };
        let hint = match e.footer {
            Some(h) if (h.footer_modes & bit) != 0 => {
                let kw = collet_term::display_width_sanitized(h.key);
                let lw = collet_term::display_width_sanitized(h.label);
                let sw = h.short_label.map_or_else(
                    || "-".to_string(),
                    |s| collet_term::display_width_sanitized(s).to_string(),
                );
                format!("{kw}:{lw}:{sw}:{}", h.rank)
            }
            _ => "-".to_string(),
        };
        parts.push(format!("{mode}|{k1}|{k2}|{int_id}|{is_c}|{hint}"));
    }
    if parts.is_empty() {
        "-".to_string()
    } else {
        parts.join(";")
    }
}

#[test]
fn diff_canon_real_keymaps_and_conflicts_match_lean_oracle() {
    let maps: &[(&[BindingEntry], &[u8])] = &[
        (collet_proc::GAUGE_KEYMAP.entries, &[0, 1, 2, 3]),
        (collet_diff::SEAM_KEYMAP.entries, &[0, 1, 2, 3, 4, 5]),
        (collet_index::STRIDE_DRAWER_KEYMAP.entries, &[0, 1, 2, 3]),
    ];
    for &(entries, modes) in maps {
        assert_eq!(check_keymap(entries), Ok(()));
        for &mode in modes {
            let c_csv = encode_canon_entries_for_mode(entries, mode, true);
            let l_csv = encode_canon_entries_for_mode(entries, mode, false);
            assert_eq!(
                run_oracle(&["canon".into(), "check".into(), c_csv.clone(), l_csv.clone()]),
                "1"
            );

            // Check every entry's resolution against Lean
            let bit = mode_bit(mode);
            for e in entries {
                if (e.modes & bit) == 0 {
                    continue;
                }
                let r1 = resolve_step(entries, mode, None, e.chord.first);
                let r1_str = match r1 {
                    Resolution::Intent(i) => format!("intent:{}", encode_canon_intent(i)),
                    Resolution::Pending => "pending".to_string(),
                    Resolution::Unbound => "unbound".to_string(),
                };
                let l1 = run_oracle(&[
                    "canon".into(),
                    "resolve".into(),
                    mode.to_string(),
                    "-".into(),
                    encode_canon_keypress(e.chord.first),
                    c_csv.clone(),
                    l_csv.clone(),
                ]);
                assert_eq!(r1_str, l1);
                if let Some(k2) = e.chord.second {
                    let r2 = resolve_step(entries, mode, Some(e.chord.first), k2);
                    let r2_str = match r2 {
                        Resolution::Intent(i) => format!("intent:{}", encode_canon_intent(i)),
                        Resolution::Pending => "pending".to_string(),
                        Resolution::Unbound => "unbound".to_string(),
                    };
                    let l2 = run_oracle(&[
                        "canon".into(),
                        "resolve".into(),
                        mode.to_string(),
                        encode_canon_keypress(e.chord.first),
                        encode_canon_keypress(k2),
                        c_csv.clone(),
                        l_csv.clone(),
                    ]);
                    assert_eq!(r2_str, l2);
                }
            }

            // Check derived footer plan across narrow & wide budgets against Lean
            let chords = derive_footer_chords(entries, mode);
            for cols in [24u16, 48, 80, 120] {
                let plan = fit_keycap_rail(cols, 0, &chords, 18);
                let rw = rendered_rail_width(0, 18, &plan);
                let kept = if plan.kept.is_empty() {
                    "-".to_string()
                } else {
                    plan.kept
                        .iter()
                        .map(|kc| {
                            format!(
                                "{}:{}:{}",
                                kc.index,
                                if kc.use_short { "1" } else { "0" },
                                kc.width
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(",")
                };
                let rust_f = format!(
                    "{rw}|{}:{}|{kept}",
                    if plan.show_stamp { "1" } else { "0" },
                    if plan.show_right { "1" } else { "0" }
                );
                let lean_f = run_oracle(&[
                    "canon".into(),
                    "footer".into(),
                    mode.to_string(),
                    cols.to_string(),
                    "0".into(),
                    "18".into(),
                    c_csv.clone(),
                    l_csv.clone(),
                ]);
                assert_eq!(rust_f, lean_f);
            }
        }
    }

    // Conflict rejection: local shadowing canon (`k`) and prefix collision (`y` + `yf`)
    let conflict_shadow = [
        BindingEntry::canon(MODE_ALL, KeyPress::char('k'), Intent::MoveUp, "k", "up")
            .with_footer(FooterHint::new("k", "up", None, 0, MODE_ALL)),
        BindingEntry::local(MODE_ALL, KeyPress::char('k'), Intent::Local(1), "k", "kill"),
    ];
    assert!(check_keymap(&conflict_shadow).is_err());
    assert_eq!(
        run_oracle(&[
            "canon".into(),
            "check".into(),
            encode_canon_entries_for_mode(&conflict_shadow, 0, true),
            encode_canon_entries_for_mode(&conflict_shadow, 0, false),
        ]),
        "0"
    );

    let conflict_prefix = [
        BindingEntry::canon(MODE_ALL, KeyPress::char('y'), Intent::Yank, "y", "yank"),
        BindingEntry::canon_pair(
            MODE_ALL,
            KeyPress::char('y'),
            KeyPress::char('f'),
            Intent::Local(1),
            "yf",
            "yank file",
        ),
    ];
    assert!(check_keymap(&conflict_prefix).is_err());
    assert_eq!(
        run_oracle(&[
            "canon".into(),
            "check".into(),
            encode_canon_entries_for_mode(&conflict_prefix, 0, true),
            "-".into(),
        ]),
        "0"
    );
}

#[test]
fn diff_canon_unwind_and_line_field_match_lean_oracle() {
    for depth in 0usize..=6 {
        for steps in 0usize..=7 {
            let st_str = match back_step(depth) {
                BackOutcome::Unwound(nd) => format!("unwound:{nd}"),
                BackOutcome::AtBase => "base".to_string(),
            };
            let mut cur = depth;
            for _ in 0..steps {
                cur = match back_step(cur) {
                    BackOutcome::Unwound(nd) => nd,
                    BackOutcome::AtBase => 0,
                };
            }
            let lean_out = run_oracle(&[
                "canon".into(),
                "unwind".into(),
                depth.to_string(),
                steps.to_string(),
            ]);
            assert_eq!(format!("{st_str}|{cur}"), lean_out);
        }
    }

    let ops = [
        "I:99", "I:97", "I:114", "L", "I:103", "BS", "R", "I:111", "H", "I:33", "BS", "E", "I:32",
        "I:116", "BS", "L", "L", "CLR", "I:120",
    ];
    let mut f = LineField::new();
    let mut args = vec!["canon".into(), "field".into()];
    for op in ops {
        args.push(op.to_string());
        if let Some(cp_s) = op.strip_prefix("I:") {
            let ch = char::from_u32(cp_s.parse::<u32>().expect("cp")).expect("char");
            let _ = f.insert_char(ch);
        } else {
            match op {
                "BS" => {
                    let _ = f.backspace();
                }
                "L" => {
                    let _ = f.move_left();
                }
                "R" => {
                    let _ = f.move_right();
                }
                "H" => f.home(),
                "E" => f.end(),
                "CLR" => f.clear(),
                _ => {}
            }
        }
    }
    let rust_chars: Vec<usize> = f.text().chars().map(|c| c as usize).collect();
    let rust_cursor_chars = f
        .text()
        .get(..f.cursor_byte())
        .unwrap_or("")
        .chars()
        .count();
    let lean_field = run_oracle(&args);
    assert_eq!(
        format!("{}|{rust_cursor_chars}", encode_nats(&rust_chars)),
        lean_field
    );
}

#[test]
fn diff_lens_select_records_and_projected_match_lean_oracle() {
    let inputs: Vec<String> = vec![
        r#"{"local_port":8080,"comm":"node","pid":101,"start_ticks":1001}"#.to_string(),
        r#"{"local_port":5432,"comm":"postgres","pid":202,"start_ticks":2002}"#.to_string(),
        "a1b2c3\t2 days ago\tAlice\tFix parser".to_string(),
        "d4e5f6\t1 hour ago\tBob\tAdd lenses".to_string(),
    ];
    let chosen_cases: &[&[usize]] = &[&[], &[0], &[3, 1], &[2, 2, 99, 0], &[0, 1, 2, 3]];

    for &chosen in chosen_cases {
        let rust_recs = select_records(&inputs, chosen);
        let mut args = vec!["lens".into(), "select-records".into(), encode_nats(chosen)];
        for rec in &inputs {
            args.push(encode_codepoints(rec));
        }
        let lean_raw = run_oracle(&args);
        let lean_recs: Vec<String> = if lean_raw == "-" {
            Vec::new()
        } else {
            lean_raw.split(';').map(decode_codepoints).collect()
        };
        assert_eq!(rust_recs, lean_recs, "L-IVa mismatch for chosen={chosen:?}");
        assert!(rust_recs.len() <= inputs.len());
        for r in &rust_recs {
            assert!(inputs.contains(r));
        }
    }

    let delim_cases: &[(&str, &[usize], &[usize])] = &[
        ("\t", &[1], &[3, 2]),
        ("\t", &[1, 4], &[2, 3, 99]),
        ("\t", &[0, 99, 1, 3], &[2]),
        (",", &[2, 1], &[0, 1]),
        ("", &[1], &[2]),
    ];
    for &(delim, cols, chosen) in delim_cases {
        let rust_proj = select_projected(&inputs, delim, cols, chosen);
        let mut args = vec![
            "lens".into(),
            "select-projected".into(),
            encode_codepoints(delim),
            encode_nats(cols),
            encode_nats(chosen),
        ];
        for rec in &inputs {
            args.push(encode_codepoints(rec));
        }
        let lean_raw = run_oracle(&args);
        let lean_proj: Vec<String> = if lean_raw == "-" {
            Vec::new()
        } else {
            lean_raw.split(';').map(decode_codepoints).collect()
        };
        assert_eq!(
            rust_proj, lean_proj,
            "L-IVb mismatch for delim={delim:?}, cols={cols:?}, chosen={chosen:?}"
        );
    }
}

fn encode_rust_sgr_color(c: TermColor) -> String {
    match c {
        TermColor::Default => "d".to_string(),
        TermColor::Ansi16(idx) => format!("a{idx}"),
        TermColor::Ansi256(idx) => format!("x{idx}"),
        TermColor::Rgb(Rgb { r, g, b }) => format!("r{r}.{g}.{b}"),
    }
}

fn encode_rust_style_runs(plain: &str, runs: &[StyleRun]) -> String {
    if runs.is_empty() {
        return "-".to_string();
    }
    let byte_to_char = |b: u32| {
        plain
            .get(..(b as usize).min(plain.len()))
            .unwrap_or("")
            .chars()
            .count()
    };
    runs.iter()
        .map(|r| {
            let s = byte_to_char(r.start);
            let e = byte_to_char(r.end);
            let b = u8::from(r.style.bold);
            let d = u8::from(r.style.dim);
            let i = u8::from(r.style.italic);
            let u = u8::from(r.style.underline);
            let rv = u8::from(r.style.reverse);
            format!(
                "{s}:{e}:{}:{}:{b}{d}{i}{u}{rv}",
                encode_rust_sgr_color(r.style.fg),
                encode_rust_sgr_color(r.style.bg)
            )
        })
        .collect::<Vec<_>>()
        .join(";")
}

#[test]
fn diff_lens_safe_sgr_man_overstrike_and_sniff_match_lean_oracle() {
    // 1. L-I: parse_safe_sgr vs Collet.Lens.parseSafeSgr
    let sgr_corpus = [
        "",
        "plain ascii 123",
        "\x1b[1;31merror\x1b[0m: normal",
        "\x1b[38;5;208morange\x1b[48;2;10;20;30mbg\x1b[39;49mplain",
        "\x1b[2;3;4;7mall\x1b[22;23;24;27mnone",
        "\x1b]0;evil-title\x07\x1b[2J\x1bP1$r\x1b\\\x1b[92mok\x1b[0m\u{202E}\x00\x07",
        "col1\t\x1b[33mcol2\x1b[m",
    ];
    for sample in sgr_corpus {
        let (plain, runs) = parse_safe_sgr(sample.as_bytes());
        assert!(plain.chars().all(|c| !is_forbidden_control(c)));
        for r in &runs {
            assert!(r.start <= r.end && (r.end as usize) <= plain.len());
        }
        let rust_enc = format!(
            "{}|{}",
            encode_codepoints(&plain),
            encode_rust_style_runs(&plain, &runs)
        );
        let lean_enc = run_oracle(&["lens".into(), "safe-sgr".into(), encode_codepoints(sample)]);
        assert_eq!(rust_enc, lean_enc, "L-I mismatch for {sample:?}");
    }

    // 2. L-II: parse_man_overstrike vs Collet.Lens.parseManOverstrike
    let man_corpus = [
        "",
        "N\x08NA\x08AM\x08ME\x08E",
        "_\x08-_\x08v_\x08e_\x08r_\x08b_\x08o_\x08s_\x08e",
        "+\x08o bullet o\x08+ item",
        "A\x08A\x08A triple _\x08X\x08X mix",
        "\x08leading and trailing\x08",
        "\x1b[1;34mSEC\x1b[0m _\x08f_\x08l_\x08a_\x08g",
    ];
    for sample in man_corpus {
        let (plain, runs) = parse_man_overstrike(sample.as_bytes());
        assert!(plain.len() <= sample.len());
        assert!(!plain.contains('\x08'));
        assert!(plain.chars().all(|c| !is_forbidden_control(c)));
        let rust_enc = format!(
            "{}|{}",
            encode_codepoints(&plain),
            encode_rust_style_runs(&plain, &runs)
        );
        let lean_enc = run_oracle(&[
            "lens".into(),
            "man-overstrike".into(),
            encode_codepoints(sample),
        ]);
        assert_eq!(rust_enc, lean_enc, "L-II mismatch for {sample:?}");
    }

    // 3. L-III: sniff_stream_kind vs Collet.Lens.sniffLens
    let sniff_cases: &[(&[u8], [u8; 7], StreamKind, &str)] = &[
        (
            b"\x00\x01ELF\x1b[31m",
            [1, 0, 0, 0, 0, 0, 1],
            StreamKind::BinaryHex,
            "binary",
        ),
        (
            br#"{"type":"begin","data":{"path":{"text":"src/lib.rs"}}}"#,
            [0, 1, 0, 0, 1, 0, 0],
            StreamKind::RgJson,
            "rg-json",
        ),
        (
            br#"{"reason":"compiler-artifact","package_id":"collet"}"#,
            [0, 0, 1, 0, 1, 0, 0],
            StreamKind::CargoJson,
            "cargo-json",
        ),
        (
            br#"{"schema":"collet.loc.v1","path":"src/lib.rs","line":10,"col":1,"text":"hi"}"#,
            [0, 0, 0, 1, 1, 0, 0],
            StreamKind::ColletLoc,
            "collet-loc",
        ),
        (b"{\"a\":1}\n", [0, 0, 0, 0, 1, 0, 0], StreamKind::JsonStream, "json"),
        (
            b"\x1b[1mdiff --git a/x.rs b/x.rs\x1b[0m\n\x1b[36m@@ -1 +1 @@\x1b[0m\n\x1b[31m-a\x1b[0m\n\x1b[32m+b\x1b[0m\n",
            [0, 0, 0, 0, 0, 1, 1],
            StreamKind::UnifiedDiff,
            "unified-diff",
        ),
        (
            b"\x1b[33mcommit deadbeef\x1b[0m\nAuthor: Dev\n\n    Subject\n",
            [0, 0, 0, 0, 0, 0, 1],
            StreamKind::Styled,
            "styled",
        ),
        (
            b"N\x08NA\x08AM\x08ME\x08E\n  collet - tools\n",
            [0, 0, 0, 0, 0, 0, 1],
            StreamKind::Styled,
            "styled",
        ),
        (b"just plain text\n", [0, 0, 0, 0, 0, 0, 0], StreamKind::PlainText, "plain"),
    ];
    for &(sample, bits, expected_rust, expected_lean) in sniff_cases {
        assert_eq!(sniff_stream_kind(sample), expected_rust);
        let lean_out = run_oracle(&[
            "lens".into(),
            "sniff".into(),
            bits[0].to_string(),
            bits[1].to_string(),
            bits[2].to_string(),
            bits[3].to_string(),
            bits[4].to_string(),
            bits[5].to_string(),
            bits[6].to_string(),
        ]);
        assert_eq!(lean_out, expected_lean);
    }
    // Verify RgJson/CargoJson/ColletLoc beat plain Json in Lean L-III oracle
    assert_eq!(
        run_oracle(&[
            "lens".into(),
            "sniff".into(),
            "0".into(),
            "1".into(),
            "0".into(),
            "0".into(),
            "1".into(),
            "0".into(),
            "0".into()
        ]),
        "rg-json"
    );
    assert_eq!(
        run_oracle(&[
            "lens".into(),
            "sniff".into(),
            "0".into(),
            "0".into(),
            "1".into(),
            "0".into(),
            "1".into(),
            "0".into(),
            "0".into()
        ]),
        "cargo-json"
    );
    assert_eq!(
        run_oracle(&[
            "lens".into(),
            "sniff".into(),
            "0".into(),
            "0".into(),
            "0".into(),
            "1".into(),
            "1".into(),
            "0".into(),
            "0".into()
        ]),
        "collet-loc"
    );
}

fn encode_bytes_csv(bs: &[u8]) -> String {
    if bs.is_empty() {
        "-".to_string()
    } else {
        bs.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",")
    }
}

fn format_rust_reel_span(sp: &SealedSpan) -> String {
    let tr = if sp.truncated { "1" } else { "0" };
    let al = if sp.alt_screen_skipped { "1" } else { "0" };
    format!(
        "{}:{}:{}:{tr}:{al}:{}",
        encode_codepoints(&sp.cmd),
        encode_codepoints(&sp.cwd),
        sp.exit.max(0),
        encode_bytes_csv(&sp.bytes)
    )
}

fn encode_u64_csv(xs: &[u64]) -> String {
    if xs.is_empty() {
        "-".to_string()
    } else {
        xs.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",")
    }
}

#[test]
fn diff_reel_segmenter_and_ring_corpus_match_lean_oracle() {
    let cases: &[(&str, usize, usize, &[u8])] = &[
        (
            "n1",
            256,
            16,
            b"\x1b]133;C;nonce=bad;cmd=ZWNobw==\x07forged\x1b]133;D;9;nonce=bad\x07\
              \x1b]133;C;nonce=n1;cmd=Y2FyZ28gdGVzdA==;cwd=L3RtcA==\x07\
              \x1b[32mok\x1b[0m\n\
              \x1b]133;D;0;nonce=n1\x07",
        ),
        (
            "sec",
            256,
            8,
            b"\x1b]133;C;nonce=sec;cmd=aHg=\x07pre\
              \x1b[?1;1049hFULLSCREEN\x1b[?1049l\
              post0123456789\x1b]133;D;42;nonce=sec\x1b\\",
        ),
        (
            "k9",
            20,
            64,
            b"\x1b]133;C;nonce=k9;cmd=Y21kMTIzNDU2Nzg5MDEyMzQ1Njc4OTA=\x07dropped_on_overflow\x1b]133;D;1;nonce=k9\x07",
        ),
    ];

    for &(nonce, max_esc, max_block, stream) in cases {
        let mut seg = Osc133Segmenter::with_limits(nonce, max_esc, max_block);
        let spans = seg.feed_bytes(stream, 100);
        let rust_spans = if spans.is_empty() {
            "-".to_string()
        } else {
            spans
                .iter()
                .map(format_rust_reel_span)
                .collect::<Vec<_>>()
                .join(";")
        };
        let rust_out = format!(
            "{}|{}|{rust_spans}",
            u8::from(seg.in_alt_screen()),
            seg.esc_buf_len()
        );
        let lean_out = run_oracle(&[
            "reel".into(),
            "segment".into(),
            encode_bytes_csv(nonce.as_bytes()),
            max_esc.to_string(),
            max_block.to_string(),
            encode_bytes_csv(stream),
        ]);
        assert_eq!(
            rust_out, lean_out,
            "reel segment mismatch for nonce={nonce}"
        );
    }

    // Ring dual-cap, ignorespace, redaction, degraded, and flood isolation corpus.
    type ReelRingFixture<'a> = (&'a str, &'a str, i32, bool, bool, &'a [u8]);
    let ring_spans: &[ReelRingFixture<'_>] = &[
        (" secret", "/tmp", 0, false, false, b"must_not_store"),
        (
            "export TOKEN=ghp_1234567890abcdef",
            "/w",
            0,
            false,
            false,
            b"123456",
        ),
        ("cargo check", "/w", 0, false, false, b"abcdef"),
        ("flood", "/w", 1, false, true, b"0123456789abcdef0123456789"),
    ];
    for degraded in [false, true] {
        let mut ring = ReelRing::with_limits(ReelRingLimits {
            max_block_bytes: 8,
            max_total_bytes: 16,
            max_blocks: 3,
        });
        if degraded {
            ring.mark_degraded();
        }
        let mut all_evicted = Vec::new();
        let mut next_seq = 0u64;
        let mut args = vec![
            "reel".into(),
            "ring".into(),
            "8".into(),
            "16".into(),
            "3".into(),
            if degraded { "1" } else { "0" }.into(),
        ];
        for &(cmd, cwd, exit, trunc, alt, body) in ring_spans {
            args.push(format!(
                "{}|{}|{exit}|{}|{}|{}",
                encode_codepoints(cmd),
                encode_codepoints(cwd),
                u8::from(trunc),
                u8::from(alt),
                encode_bytes_csv(body)
            ));
            let sp = SealedSpan {
                cmd: cmd.to_string(),
                cwd: cwd.to_string(),
                exit,
                t0_ms: 1,
                t1_ms: 2,
                bytes: body.to_vec(),
                truncated: trunc,
                alt_screen_skipped: alt,
            };
            if let Some((entry, ev)) = ring.push_sealed_evicting(sp, 34819) {
                next_seq = entry.meta.seq;
                all_evicted.extend(ev);
            }
        }
        let rust_blks = if ring.is_empty() {
            "-".to_string()
        } else {
            ring.iter()
                .map(|b| {
                    format!(
                        "{}:{}:{}:{}:{}:{}",
                        b.meta.seq,
                        encode_codepoints(&b.meta.cmd),
                        b.meta.exit.max(0),
                        u8::from(b.meta.truncated),
                        u8::from(b.meta.alt_screen_skipped),
                        encode_bytes_csv(&b.raw_bytes)
                    )
                })
                .collect::<Vec<_>>()
                .join(";")
        };
        let rust_out = format!(
            "{}|{next_seq}|{}|{rust_blks}",
            ring.total_bytes(),
            encode_u64_csv(&all_evicted)
        );
        let lean_out = run_oracle(&args);
        assert_eq!(rust_out, lean_out, "reel ring mismatch degraded={degraded}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn proptest_reel_segmenter_chunk_split_and_alt_screen_match_lean(
        p1 in prop::collection::vec(b'a'..=b'z', 0..16),
        tui in prop::collection::vec(b'A'..=b'Z', 0..16),
        p2 in prop::collection::vec(b'0'..=b'9', 0..16),
        split_at in 0usize..120,
        max_block in 1usize..24,
        exit_code in 0u8..128,
        use_alt in any::<bool>(),
    ) {
        let mut stream = Vec::new();
        stream.extend_from_slice(b"\x1b]133;C;nonce=ab12;cmd=ZWNobw==;cwd=Lw==\x07");
        stream.extend_from_slice(&p1);
        if use_alt {
            stream.extend_from_slice(b"\x1b[?1049h");
            stream.extend_from_slice(&tui);
            stream.extend_from_slice(b"\x1b[?1049l");
        }
        stream.extend_from_slice(&p2);
        stream.extend_from_slice(format!("\x1b]133;D;{exit_code};nonce=ab12\x07").as_bytes());

        let mut seg_full = Osc133Segmenter::with_limits("ab12", 256, max_block);
        let full_spans = seg_full.feed_bytes(&stream, 50);

        let cut = split_at.min(stream.len());
        let mut seg_split = Osc133Segmenter::with_limits("ab12", 256, max_block);
        let mut split_spans = seg_split.feed_bytes(&stream[..cut], 50);
        split_spans.extend(seg_split.feed_bytes(&stream[cut..], 50));
        prop_assert_eq!(&full_spans, &split_spans);

        let rust_spans = if full_spans.is_empty() {
            "-".to_string()
        } else {
            full_spans
                .iter()
                .map(format_rust_reel_span)
                .collect::<Vec<_>>()
                .join(";")
        };
        let rust_out = format!(
            "{}|{}|{rust_spans}",
            u8::from(seg_full.in_alt_screen()),
            seg_full.esc_buf_len()
        );
        let lean_out = run_oracle(&[
            "reel".into(),
            "segment".into(),
            encode_bytes_csv(b"ab12"),
            "256".into(),
            max_block.to_string(),
            encode_bytes_csv(&stream),
        ]);
        prop_assert_eq!(rust_out, lean_out);
    }

    #[test]
    fn proptest_reel_ring_dual_cap_matches_lean(
        max_block in 2usize..12,
        extra_total in 0usize..24,
        max_blocks in 1usize..6,
        degraded in any::<bool>(),
        raw_spans in prop::collection::vec(
            (any::<bool>(), prop::collection::vec(b'a'..=b'z', 0..20)),
            1..8
        ),
    ) {
        let max_total = max_block + extra_total;
        let mut ring = ReelRing::with_limits(ReelRingLimits {
            max_block_bytes: max_block,
            max_total_bytes: max_total,
            max_blocks,
        });
        if degraded {
            ring.mark_degraded();
        }
        let mut all_evicted = Vec::new();
        let mut next_seq = 0u64;
        let mut args = vec![
            "reel".into(),
            "ring".into(),
            max_block.to_string(),
            max_total.to_string(),
            max_blocks.to_string(),
            if degraded { "1" } else { "0" }.into(),
        ];
        for (i, (ign, body)) in raw_spans.into_iter().enumerate() {
            let cmd = if ign { format!(" ign{i}") } else { format!("cmd{i}") };
            args.push(format!(
                "{}|{}|0|0|0|{}",
                encode_codepoints(&cmd),
                encode_codepoints("/w"),
                encode_bytes_csv(&body)
            ));
            let sp = SealedSpan {
                cmd,
                cwd: "/w".to_string(),
                exit: 0,
                t0_ms: 1,
                t1_ms: 2,
                bytes: body,
                truncated: false,
                alt_screen_skipped: false,
            };
            if let Some((entry, ev)) = ring.push_sealed_evicting(sp, 1) {
                next_seq = entry.meta.seq;
                all_evicted.extend(ev);
            }
            prop_assert!(ring.total_bytes() <= max_total);
            prop_assert!(ring.len() <= max_blocks);
            for b in ring.iter() {
                prop_assert!(b.raw_bytes.len() <= max_block);
            }
        }
        let rust_blks = if ring.is_empty() {
            "-".to_string()
        } else {
            ring.iter()
                .map(|b| {
                    format!(
                        "{}:{}:{}:{}:{}:{}",
                        b.meta.seq,
                        encode_codepoints(&b.meta.cmd),
                        b.meta.exit.max(0),
                        u8::from(b.meta.truncated),
                        u8::from(b.meta.alt_screen_skipped),
                        encode_bytes_csv(&b.raw_bytes)
                    )
                })
                .collect::<Vec<_>>()
                .join(";")
        };
        let rust_out = format!(
            "{}|{next_seq}|{}|{rust_blks}",
            ring.total_bytes(),
            encode_u64_csv(&all_evicted)
        );
        let lean_out = run_oracle(&args);
        prop_assert_eq!(rust_out, lean_out);
    }
}

// --- Collet.Motion (RFC-0014 Laws M-I..M-V) ---

/// Rows of raw characters for the motion engine.
struct MotionRows(Vec<Vec<char>>);

impl LineSource for MotionRows {
    fn rows(&self) -> u32 {
        u32::try_from(self.0.len()).unwrap_or(u32::MAX)
    }
    fn line(&self, row: u32) -> Vec<char> {
        self.0.get(row as usize).cloned().unwrap_or_default()
    }
}

fn motion_csv(items: impl Iterator<Item = u32>) -> String {
    let parts: Vec<String> = items.map(|n| n.to_string()).collect();
    if parts.is_empty() {
        "-".to_string()
    } else {
        parts.join(",")
    }
}

fn oracle_motion(args: Vec<String>) -> String {
    let mut full = vec!["motion".to_string()];
    full.extend(args);
    run_oracle(&full)
}

fn span_text(span: Option<(u32, u32)>) -> String {
    span.map_or_else(|| "-".to_string(), |(s, e)| format!("{s}:{e}"))
}

fn arb_motion_row() -> impl Strategy<Value = Vec<char>> {
    let ch = prop::sample::select(vec![' ', ' ', 'a', 'b', '_', '.', '(', '"', '\\', 'é']);
    prop::collection::vec(ch, 0..12)
}

const ANCHORS: [ScreenAnchor; 3] = [
    ScreenAnchor::Top,
    ScreenAnchor::Middle,
    ScreenAnchor::Bottom,
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn diff_motion_counts_and_viewport_anchors_match_lean_oracle(
        digits in prop::collection::vec(0u32..10, 0..8),
        anchor in 0usize..3,
        top in 0usize..40,
        height in 0usize..20,
        total in 0usize..40,
        count in 0u32..25,
    ) {
        let rust = digits
            .iter()
            .fold(CountPrefix::NONE, |c, &d| c.push_digit(d))
            .get()
            .unwrap_or(0);
        let mut args = vec!["digits".to_string()];
        args.extend(digits.iter().map(u32::to_string));
        prop_assert_eq!(rust.to_string(), oracle_motion(args));

        let row = screen_anchor_row(ANCHORS[anchor], top, height, total, count);
        let args = ["anchor".to_string(), anchor.to_string(), top.to_string(),
            height.to_string(), total.to_string(), count.to_string()];
        prop_assert_eq!(row.to_string(), oracle_motion(args.to_vec()));

        let scroll = align_scroll(ANCHORS[anchor], total, height, top);
        let args = ["align".to_string(), anchor.to_string(), total.to_string(),
            height.to_string(), top.to_string()];
        prop_assert_eq!(scroll.to_string(), oracle_motion(args.to_vec()));
    }

    #[test]
    fn diff_motion_words_and_vertical_match_lean_oracle(
        rows in prop::collection::vec(arb_motion_row(), 1..6),
        big in any::<bool>(),
        count in 1u32..6,
        row_seed in 0u32..100,
        col_seed in 0u32..100,
        path in prop::collection::vec(0u32..7, 1..5),
    ) {
        let src = MotionRows(rows);
        let row = row_seed % src.rows();
        let len = u32::try_from(src.line(row).len()).unwrap_or(0);
        let from = Pos::new(row, clamp_col(col_seed % 12, len));
        let doc: Vec<String> = src
            .0
            .iter()
            .map(|r| motion_csv(r.iter().map(|&c| u32::from(char_class(c, big)))))
            .collect();
        let steps = [
            WordStep::NextStart,
            WordStep::PrevStart,
            WordStep::NextEnd,
            WordStep::PrevEnd,
        ];
        for (kind, step) in steps.into_iter().enumerate() {
            let landing = apply_motion(&src, from, 0, Motion::Word { step, big }, count)
                .expect("word motions never fail");
            let mut args = vec!["word".to_string(), kind.to_string(), count.to_string(),
                from.row.to_string(), from.col.to_string()];
            args.extend(doc.iter().cloned());
            let rust = format!("{}:{}", landing.pos.row, landing.pos.col);
            prop_assert_eq!(rust, oracle_motion(args), "kind {} from {:?}", kind, from);
        }

        let mut at = Pos::new(0, 0);
        for &r in &path {
            at = apply_motion(&src, at, col_seed, Motion::GotoRow(r), 1).expect("goto").pos;
        }
        let mut args = vec!["vertical".to_string(), col_seed.to_string(),
            motion_csv(path.iter().copied())];
        args.extend(doc.iter().cloned());
        prop_assert_eq!(format!("{}:{}", at.row, at.col), oracle_motion(args));
    }

    #[test]
    fn diff_motion_find_objects_and_spans_match_lean_oracle(
        line in prop::collection::vec(
            prop::sample::select(vec!['a', 'b', ' ', '.', '"', '"', '\\']), 1..14),
        col_seed in 0usize..100,
        kind in 0usize..4,
        repeat in any::<bool>(),
        count in 1u32..4,
        big in any::<bool>(),
        around in any::<bool>(),
        other in (0u32..5, 0u32..5, 0u32..5, 0u32..5),
    ) {
        let col = col_seed % line.len();
        let col32 = u32::try_from(col).unwrap_or(0);
        let flag = |b: bool| u8::from(b).to_string();
        let codes = motion_csv(line.iter().map(|&c| u32::from(c)));

        let (find, fwd, till) = [
            (CharFindKind::ForwardTo, true, false),
            (CharFindKind::BackwardTo, false, false),
            (CharFindKind::ForwardTill, true, true),
            (CharFindKind::BackwardTill, false, true),
        ][kind];
        let rust = char_find(&line, col32, find, 'a', count, repeat)
            .map_or_else(|| "-".to_string(), |c| c.to_string());
        let args = vec!["find".to_string(), flag(fwd), flag(till), flag(repeat),
            u32::from('a').to_string(), count.to_string(), col.to_string(), codes.clone()];
        prop_assert_eq!(rust, oracle_motion(args));

        let classes = motion_csv(line.iter().map(|&c| u32::from(char_class(c, big))));
        let word = word_span(&line, col, big, around)
            .map(|(s, e)| (u32::try_from(s).unwrap_or(0), u32::try_from(e).unwrap_or(0)));
        let args = vec!["word-object".to_string(), flag(around), col.to_string(), classes];
        prop_assert_eq!(span_text(word), oracle_motion(args));

        let src = MotionRows(vec![line]);
        let quote = resolve_text_object(&src, Pos::new(0, col32), TextObject::Quote('"'), around)
            .map(|s| (s.start.col, s.end.col));
        let args = vec!["quote-object".to_string(), flag(around), col.to_string(),
            u32::from('"').to_string(), codes];
        prop_assert_eq!(span_text(quote), oracle_motion(args));

        let (ar, ac, br, bc) = other;
        let (s, e) = normalize(Pos::new(ar, ac), Pos::new(br, bc));
        let args = vec!["normalize".to_string(), ar.to_string(), ac.to_string(),
            br.to_string(), bc.to_string()];
        prop_assert_eq!(
            format!("{}:{}|{}:{}", s.row, s.col, e.row, e.col),
            oracle_motion(args)
        );
    }
}
