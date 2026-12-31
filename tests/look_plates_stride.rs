//! Deterministic `stride` v0.2 Sanzo Wada look-plate fixtures (`R1` Kiln Stamp,
//! `R1` narrow 48-col Error `127`, `R2` Minimal Hairline) verified against checked-in
//! `.plate` goldens and swept across all 7 palettes + `NoColor` × 7 widths by `FrameAuditor`.

use collet_index::{
    GIT_STATUS_MODIFIED, GIT_STATUS_STAGED, GitPromptWire, KeymapMode, LineEditor,
    PromptContextWire, PromptInputs, PromptLayout, PromptStyle, PromptStyleOpts, UndoCapacity,
    render_editor_plate_grid, render_prompt_grid,
};
use collet_term::{ColorTier, PaletteId, SemanticTokens};
use collet_tests::auditor::{HankoSpan, PlateMeta, audit_plate_matrix, grids_text_differ};
use collet_tui::{CellGrid, CursorPlacement, KeyCode, Modifiers, ViewportGeom};

use crate::assert_plate_golden;

fn sample_prompt_inputs(exit_code: i32, style: PromptStyle) -> PromptInputs {
    PromptInputs {
        cwd: "/home/tarek/workspace/collet/crates/collet-proc".to_string(),
        home_dir: "/home/tarek".to_string(),
        cwd_writable: true,
        exit_code,
        duration_ms: if exit_code != 0 { 20 } else { 1_400 },
        background_jobs: 0,
        git: Some(GitPromptWire {
            repo_root: "/home/tarek/workspace/collet".to_string(),
            head_label: "main".to_string(),
            operation: None,
            status_bits: GIT_STATUS_STAGED | GIT_STATUS_MODIFIED,
            ahead_count: 1,
            behind_count: 0,
            scan_capped: false,
        }),
        context: PromptContextWire {
            gripsack_env: Some("rust-1.98".to_string()),
            grove_id: Some("alder-dev".to_string()),
            container_runtime: None,
            ssh_host: None,
            vi_normal_mode: false,
        },
        style: PromptStyleOpts {
            layout: PromptLayout::TwoLine,
            style,
            stamp_label: Some("TAREK".to_string()),
            min_duration_ms: if exit_code != 0 { 1 } else { 1_000 },
            clock_hhmm: Some("18:42".to_string()),
        },
    }
}

fn render_prompt_plate(
    inp: &PromptInputs,
    cmd_preview: Option<&str>,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    _tier: ColorTier,
) -> (CellGrid, PlateMeta) {
    let (grid, pmeta) = render_prompt_grid(geom.cols, geom.rows, inp, tokens, cmd_preview);
    let meta = PlateMeta {
        cursor: Some(CursorPlacement::HIDDEN),
        hanko_spans: pmeta
            .hanko_spans
            .into_iter()
            .map(|(row, start_col, len)| HankoSpan {
                row,
                start_col,
                len,
            })
            .collect(),
        ..PlateMeta::default()
    };
    (grid, meta)
}

fn assert_prompt_matrix_clean(label: &str, inp: &PromptInputs, cmd: Option<&str>, rows: u16) {
    let violations = audit_plate_matrix(rows, |geom, tokens, tier| {
        render_prompt_plate(inp, cmd, geom, tokens, tier)
    });
    assert!(
        violations.is_empty(),
        "FrameAuditor found {} violation(s) on {label}:\n{:#?}",
        violations.len(),
        violations.iter().take(6).collect::<Vec<_>>()
    );
}

#[test]
fn stride_r1_kiln_stamp_narrow_error_127_and_r2_hairline_match_plates_and_pass_full_audit() {
    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);

    // 1. R1 Wada Kiln Stamp (114x3)
    let r1_ok = sample_prompt_inputs(0, PromptStyle::KilnStamp);
    let (grid_r1, _) = render_prompt_plate(
        &r1_ok,
        Some("cargo test -p collet-proc -- --nocapture"),
        ViewportGeom::new(114, 3),
        &tokens,
        ColorTier::TrueColor,
    );
    assert_plate_golden(
        "stride/r1_kiln_stamp.plate",
        "stride/r1_kiln_stamp",
        &grid_r1,
        &tokens,
    );
    assert_prompt_matrix_clean(
        "stride/r1_kiln_stamp",
        &r1_ok,
        Some("cargo test -p collet-proc"),
        3,
    );

    // 2. R1 Error 127 at narrow 48-col split (Law I preservation!)
    let r1_err = sample_prompt_inputs(127, PromptStyle::KilnStamp);
    let (grid_err48, _) = render_prompt_plate(
        &r1_err,
        Some("cargo clippy --all-targets"),
        ViewportGeom::new(48, 3),
        &tokens,
        ColorTier::TrueColor,
    );
    assert_plate_golden(
        "stride/r1_error_127_narrow_48.plate",
        "stride/r1_error_127_narrow_48",
        &grid_err48,
        &tokens,
    );
    assert_prompt_matrix_clean(
        "stride/r1_error_127_narrow_48",
        &r1_err,
        Some("cargo clippy"),
        3,
    );

    // 3. R2 Minimal Hairline (114x4)
    let r2_ok = sample_prompt_inputs(0, PromptStyle::Hairline);
    let (grid_r2, _) = render_prompt_plate(
        &r2_ok,
        Some("cargo test --workspace"),
        ViewportGeom::new(114, 4),
        &tokens,
        ColorTier::TrueColor,
    );
    assert_plate_golden(
        "stride/r2_hairline.plate",
        "stride/r2_hairline",
        &grid_r2,
        &tokens,
    );
    assert_prompt_matrix_clean("stride/r2_hairline", &r2_ok, Some("cargo test"), 4);

    // INV-NO-COLOR paired semantic state differentiation: R1 ok vs R1 error 127, and R1 vs R2.
    let (nc_ok, _) = render_prompt_plate(
        &r1_ok,
        None,
        ViewportGeom::new(80, 3),
        &tokens,
        ColorTier::NoColor,
    );
    let (nc_err, _) = render_prompt_plate(
        &r1_err,
        None,
        ViewportGeom::new(80, 3),
        &tokens,
        ColorTier::NoColor,
    );
    let (nc_r2, _) = render_prompt_plate(
        &r2_ok,
        None,
        ViewportGeom::new(80, 4),
        &tokens,
        ColorTier::NoColor,
    );
    assert!(grids_text_differ(&nc_ok, &nc_err));
    assert!(grids_text_differ(&nc_ok, &nc_r2));
}

fn is_sample_known_cmd(cmd: &str) -> bool {
    matches!(cmd, "gauge" | "jq" | "seam" | "cargo" | "git" | "echo")
}

fn build_vi_normal_multiline_editor() -> LineEditor {
    let mut ed = LineEditor::new(KeymapMode::Vi, UndoCapacity::DEFAULT);
    let text = "gauge --jsonl --interval 500ms \\\n  | jq -r '.tasks.processes[] | select(.mem.rss_bytes > 500000000)' \\\n  | seam --inline --table";
    ed.set_buffer(text);
    ed.handle_key(KeyCode::Escape, Modifiers::NONE);
    // Move up to row 2 (index 1) and position cursor on '(' to show matching pair highlight.
    ed.handle_key(KeyCode::Char('k'), Modifiers::NONE);
    ed.handle_key(KeyCode::Char('0'), Modifiers::NONE);
    ed.handle_key(KeyCode::Char('f'), Modifiers::NONE);
    ed.handle_key(KeyCode::Char('('), Modifiers::NONE);
    ed
}

fn build_vi_visual_editor() -> LineEditor {
    let mut ed = LineEditor::new(KeymapMode::Vi, UndoCapacity::DEFAULT);
    ed.set_buffer("cargo clipy --all-targets -- -D warnings");
    ed.handle_key(KeyCode::Escape, Modifiers::NONE);
    ed.handle_key(KeyCode::Char('0'), Modifiers::NONE);
    ed.handle_key(KeyCode::Char('w'), Modifiers::NONE);
    ed.handle_key(KeyCode::Char('v'), Modifiers::NONE);
    ed.handle_key(KeyCode::Char('e'), Modifiers::NONE);
    ed
}

fn render_editor_plate(
    inp: &PromptInputs,
    editor: &LineEditor,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    _tier: ColorTier,
) -> (CellGrid, PlateMeta) {
    let (grid, emeta) = render_editor_plate_grid(
        geom.cols,
        geom.rows,
        inp,
        editor,
        tokens,
        &is_sample_known_cmd,
    );
    let meta = PlateMeta {
        cursor: Some(emeta.cursor),
        hanko_spans: emeta
            .prompt
            .hanko_spans
            .into_iter()
            .map(|(row, start_col, len)| HankoSpan {
                row,
                start_col,
                len,
            })
            .collect(),
        ..PlateMeta::default()
    };
    (grid, meta)
}

#[test]
fn stride_r1b_vi_normal_multiline_and_r1c_vi_visual_match_plates_and_pass_full_audit() {
    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);

    // 1. R1b Vi NORMAL 2D Multiline (114x7)
    let inp_ok = sample_prompt_inputs(0, PromptStyle::KilnStamp);
    let ed_norm = build_vi_normal_multiline_editor();
    let (grid_norm, _) = render_editor_plate(
        &inp_ok,
        &ed_norm,
        ViewportGeom::new(114, 7),
        &tokens,
        ColorTier::TrueColor,
    );
    assert_plate_golden(
        "stride/r1b_vi_normal_multiline.plate",
        "stride/r1b_vi_normal_multiline",
        &grid_norm,
        &tokens,
    );
    let norm_violations = audit_plate_matrix(7, |geom, toks, tier| {
        render_editor_plate(&inp_ok, &ed_norm, geom, toks, tier)
    });
    assert!(
        norm_violations.is_empty(),
        "FrameAuditor found {} violation(s) on r1b_vi_normal_multiline:\n{:#?}",
        norm_violations.len(),
        norm_violations.iter().take(6).collect::<Vec<_>>()
    );

    // 2. R1c Vi VISUAL + Error 127 Stamp (114x5)
    let inp_err = sample_prompt_inputs(127, PromptStyle::KilnStamp);
    let ed_vis = build_vi_visual_editor();
    let (grid_vis, _) = render_editor_plate(
        &inp_err,
        &ed_vis,
        ViewportGeom::new(114, 5),
        &tokens,
        ColorTier::TrueColor,
    );
    assert_plate_golden(
        "stride/r1c_vi_visual.plate",
        "stride/r1c_vi_visual",
        &grid_vis,
        &tokens,
    );
    let vis_violations = audit_plate_matrix(5, |geom, toks, tier| {
        render_editor_plate(&inp_err, &ed_vis, geom, toks, tier)
    });
    assert!(
        vis_violations.is_empty(),
        "FrameAuditor found {} violation(s) on r1c_vi_visual:\n{:#?}",
        vis_violations.len(),
        vis_violations.iter().take(6).collect::<Vec<_>>()
    );

    // INV-NO-COLOR paired semantic state differentiation: INS vs NOR vs VIS vs OP-PEND
    let mut ed_ins = LineEditor::new(KeymapMode::Vi, UndoCapacity::DEFAULT);
    ed_ins.set_buffer("cargo clipy --all-targets");
    let mut ed_op = ed_ins.clone();
    ed_op.handle_key(KeyCode::Escape, Modifiers::NONE);
    ed_op.handle_key(KeyCode::Char('d'), Modifiers::NONE);
    ed_op.handle_key(KeyCode::Char('i'), Modifiers::NONE);
    let (g_ins, _) = render_editor_plate(
        &inp_ok,
        &ed_ins,
        ViewportGeom::new(80, 5),
        &tokens,
        ColorTier::NoColor,
    );
    let (g_nor, _) = render_editor_plate(
        &inp_ok,
        &ed_norm,
        ViewportGeom::new(80, 5),
        &tokens,
        ColorTier::NoColor,
    );
    let (g_vis, _) = render_editor_plate(
        &inp_err,
        &ed_vis,
        ViewportGeom::new(80, 5),
        &tokens,
        ColorTier::NoColor,
    );
    let (g_op, _) = render_editor_plate(
        &inp_ok,
        &ed_op,
        ViewportGeom::new(80, 5),
        &tokens,
        ColorTier::NoColor,
    );
    assert!(grids_text_differ(&g_ins, &g_nor));
    assert!(grids_text_differ(&g_ins, &g_vis));
    assert!(grids_text_differ(&g_nor, &g_vis));
    assert!(grids_text_differ(&g_nor, &g_op));
}

#[test]
fn vt_sim_vi_modal_esc_h_l_dw_i_and_decscusr_transitions() {
    use collet_index::mode_caret_spec;
    use collet_tests::vt_sim::VtLineSim;
    use collet_tui::{InlineOverlayState, OverlayRequest};

    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
    let mut ed = LineEditor::new(KeymapMode::Vi, UndoCapacity::DEFAULT);
    let mut vt = VtLineSim::new(80, 4);
    let mut overlay = InlineOverlayState::new();
    let mut out = Vec::new();
    vt.feed(b"> ");
    let mut prev_rl = String::new();

    let step = |ed: &mut LineEditor,
                vt: &mut VtLineSim,
                overlay: &mut InlineOverlayState,
                prev_rl: &mut String,
                out: &mut Vec<u8>,
                code: KeyCode,
                mods: Modifiers| {
        let _ = ed.handle_key(code, mods);
        let spec = mode_caret_spec(ed, 0, &tokens);
        let buf = ed.buffer().to_string();
        let cur = ed.cursor().byte_pos;
        vt.apply_readline_redraw(2, prev_rl, &buf, cur);
        overlay.render_delta(
            &OverlayRequest {
                prompt_col: 2,
                buf: &buf,
                spans: &[],
                cursor_byte: cur,
                ghost: None,
                ghost_style: collet_term::SgrStyle::PLAIN.with_dim(),
                default_style: collet_term::SgrStyle::PLAIN,
                term_cols: 80,
                cursor_shape: spec.cursor_shape,
                tier: ColorTier::TrueColor,
            },
            out,
        );
        vt.feed(out);
        *prev_rl = buf;
    };

    for ch in "echo alpha beta".chars() {
        step(
            &mut ed,
            &mut vt,
            &mut overlay,
            &mut prev_rl,
            &mut out,
            KeyCode::Char(ch),
            Modifiers::NONE,
        );
    }
    assert_eq!(vt.cursor_shape(), Some(6));
    assert_eq!(vt.row_text_trimmed(0), "> echo alpha beta");

    // Esc -> Normal (DECSCUSR 2) -> h -> l -> b -> dw -> i (DECSCUSR 6)
    step(
        &mut ed,
        &mut vt,
        &mut overlay,
        &mut prev_rl,
        &mut out,
        KeyCode::Escape,
        Modifiers::NONE,
    );
    assert_eq!(vt.cursor_shape(), Some(2));
    for ch in ['h', 'l', 'b', 'd', 'w'] {
        step(
            &mut ed,
            &mut vt,
            &mut overlay,
            &mut prev_rl,
            &mut out,
            KeyCode::Char(ch),
            Modifiers::NONE,
        );
    }
    assert_eq!(ed.buffer(), "echo alpha ");
    assert_eq!(vt.row_text_trimmed(0), "> echo alpha");
    assert_eq!(vt.cursor_shape(), Some(2));

    step(
        &mut ed,
        &mut vt,
        &mut overlay,
        &mut prev_rl,
        &mut out,
        KeyCode::Char('i'),
        Modifiers::NONE,
    );
    assert_eq!(vt.cursor_shape(), Some(6));
    assert!(vt.sync_balanced());
}

fn sample_tab_candidates() -> Vec<collet_index::CompletionItem> {
    use collet_index::{CompletionItem, CompletionKind};
    let rows = [
        (
            "--nocapture",
            CompletionKind::Flag,
            "Do not capture stdout/stderr of passing tests",
        ),
        (
            "--all-targets",
            CompletionKind::Flag,
            "Test all targets (lib, bins, examples, tests, benches)",
        ),
        (
            "--release",
            CompletionKind::Flag,
            "Build test artifacts in release mode with optimizations",
        ),
        (
            "--lib",
            CompletionKind::Flag,
            "Test only this package's library unit tests",
        ),
        (
            "--test",
            CompletionKind::Subcommand,
            "Test only the specified integration test target",
        ),
        (
            "--doc",
            CompletionKind::Flag,
            "Test only this library's documentation examples",
        ),
        (
            "--no-fail-fast",
            CompletionKind::Flag,
            "Run all tests regardless of individual failures",
        ),
        (
            "--locked",
            CompletionKind::Flag,
            "Assert that Cargo.lock will remain unchanged",
        ),
    ];
    rows.into_iter()
        .enumerate()
        .map(|(i, (lbl, kind, desc))| CompletionItem {
            insert: lbl.to_string(),
            display: lbl.to_string(),
            desc: desc.to_string(),
            kind,
            score: 1_000u32.saturating_sub(u32::try_from(i).unwrap_or(0)),
        })
        .collect()
}

fn sample_ctrl_r_drawer_state() -> collet_index::DrawerState {
    use collet_index::{DrawerCandidate, DrawerKind, DrawerState, HistoryScopeWire};
    let mut st = DrawerState::new(DrawerKind::History, "cargo test");
    st.scope = HistoryScopeWire::Global;
    let hit: Vec<u16> = vec![0, 1, 2, 3, 4, 6, 7, 8, 9];
    // (command, failure mark, duration and age, folder, facts for the detail row)
    let rows: [(&str, &str, &str, &str, &str); 7] = [
        (
            "cargo test --workspace --all-targets",
            "",
            " 1m12s  4 min ago",
            "",
            "ran 31 times",
        ),
        (
            "cargo test -p collet-proc keymap",
            "✗ 101",
            "  6.1s  9 min ago",
            "",
            "ran 14 times · 2 failed · last exit 101",
        ),
        (
            "cargo test -p collet-diff renders_100k_line_diff",
            "",
            "  0.4s  28 min ago",
            "",
            "ran 3 times",
        ),
        (
            "cargo test -p collet-index --test lean_differential",
            "✗ 1",
            "  0.9s  1 h ago",
            "~/workspace/tympan",
            "ran once · last exit 1",
        ),
        (
            "cargo test --doc -p collet-term",
            "",
            "  0.3s  3 h ago",
            "",
            "ran 2 times",
        ),
        (
            "cargo test -p collet-tui -- --nocapture",
            "",
            " 12.8s  yesterday",
            "~/workspace/tympan",
            "ran 6 times · 1 failed",
        ),
        (
            "cargo test --release --locked",
            "",
            " 3m40s  2 days ago",
            "",
            "ran 2 times",
        ),
    ];
    let items = rows
        .into_iter()
        .zip(1u64..)
        .map(|((label, flag, meta, place, detail), id)| DrawerCandidate {
            id,
            label: label.to_string(),
            meta: meta.to_string(),
            score: 1_000u32.saturating_sub(u32::try_from(id).unwrap_or(0)),
            positions: hit.clone(),
            flag: flag.to_string(),
            place: place.to_string(),
            detail: detail.to_string(),
        })
        .collect();
    st.set_items(items, 37, 400);
    st.cursor = 1;
    st
}

#[test]
fn stride_r1a_tab_popup_and_r1d_ctrl_r_drawer_match_plates_and_pass_full_audit() {
    use collet_index::{CompletionCardOpts, render_drawer_grid, render_tab_popup_plate};
    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);

    // 1. R1a Tab Completion Popup Card (114x16)
    let inp_ok = sample_prompt_inputs(0, PromptStyle::KilnStamp);
    let items = sample_tab_candidates();
    let render_r1a = |geom: ViewportGeom, toks: &SemanticTokens, _tier: ColorTier| {
        let opts = CompletionCardOpts {
            title: "completions",
            subtitle: "· cargo test",
            matched_prefix: "--",
            items: &items,
            selected: 0,
            max_cols: geom.cols,
            max_visible: 8,
        };
        let (grid, pmeta, keycap_row) = render_tab_popup_plate(
            geom.cols,
            geom.rows,
            &inp_ok,
            "cargo test -p collet-proc --",
            &opts,
            toks,
        );
        let meta = PlateMeta {
            cursor: Some(CursorPlacement::HIDDEN),
            keycap_rows: vec![keycap_row],
            hanko_spans: pmeta
                .hanko_spans
                .into_iter()
                .map(|(row, start_col, len)| HankoSpan {
                    row,
                    start_col,
                    len,
                })
                .collect(),
            ..PlateMeta::default()
        };
        (grid, meta)
    };

    let (grid_r1a, _) = render_r1a(ViewportGeom::new(114, 16), &tokens, ColorTier::TrueColor);
    assert_plate_golden(
        "stride/r1a_tab_popup.plate",
        "stride/r1a_tab_popup",
        &grid_r1a,
        &tokens,
    );
    let r1a_violations = audit_plate_matrix(16, render_r1a);
    assert!(
        r1a_violations.is_empty(),
        "FrameAuditor found {} violation(s) on r1a_tab_popup:\n{:#?}",
        r1a_violations.len(),
        r1a_violations.iter().take(6).collect::<Vec<_>>()
    );

    // 2. R1d Ctrl-R History Inline Drawer (114x13)
    let drawer_st = sample_ctrl_r_drawer_state();
    let render_r1d = |geom: ViewportGeom, toks: &SemanticTokens, _tier: ColorTier| {
        let (grid, cursor) = render_drawer_grid(&drawer_st, geom.cols, geom.rows, toks);
        let meta = PlateMeta {
            cursor: Some(cursor),
            keycap_rows: vec![geom.rows.saturating_sub(1)],
            ..PlateMeta::default()
        };
        (grid, meta)
    };

    let (grid_r1d, _) = render_r1d(ViewportGeom::new(114, 13), &tokens, ColorTier::TrueColor);
    assert_plate_golden(
        "stride/r1d_ctrl_r_drawer.plate",
        "stride/r1d_ctrl_r_drawer",
        &grid_r1d,
        &tokens,
    );
    let r1d_violations = audit_plate_matrix(13, render_r1d);
    assert!(
        r1d_violations.is_empty(),
        "FrameAuditor found {} violation(s) on r1d_ctrl_r_drawer:\n{:#?}",
        r1d_violations.len(),
        r1d_violations.iter().take(6).collect::<Vec<_>>()
    );

    // INV-NO-COLOR paired state differentiation: selection index 0 vs index 1 in R1a card
    let opts0 = CompletionCardOpts {
        title: "completions",
        subtitle: "· cargo test",
        matched_prefix: "--",
        items: &items,
        selected: 0,
        max_cols: 80,
        max_visible: 6,
    };
    let mut opts1 = opts0;
    opts1.selected = 1;
    let (c0, _, _) = render_tab_popup_plate(80, 14, &inp_ok, "cargo test --", &opts0, &tokens);
    let (c1, _, _) = render_tab_popup_plate(80, 14, &inp_ok, "cargo test --", &opts1, &tokens);
    assert!(grids_text_differ(&c0, &c1));
}

#[test]
fn vt_sim_inline_tab_popup_teardown_leaves_zero_residual_rows() {
    use collet_index::{CompletionCardOpts, render_completion_card};
    use collet_tests::vt_sim::VtLineSim;
    use collet_tui::{SurfaceMode, ViewportHeight, diff_frames};

    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
    let items = sample_tab_candidates();
    let opts = CompletionCardOpts {
        title: "completions",
        subtitle: "· cargo test",
        matched_prefix: "--",
        items: &items,
        selected: 0,
        max_cols: 80,
        max_visible: 5,
    };
    let (card, _) = render_completion_card(&opts, &tokens);
    let mut vt = VtLineSim::new(80, 14);
    vt.feed(b"> cargo test --");
    // Open popup 1 row below via InlineDrawer
    vt.feed(b"\r\n\r\n");
    let mut drawer_bytes = Vec::new();
    diff_frames(
        None,
        &card,
        SurfaceMode::InlineDrawer {
            height: ViewportHeight::clamped(card.rows()),
        },
        ColorTier::TrueColor,
        CursorPlacement::HIDDEN,
        &mut drawer_bytes,
    );
    vt.feed(&drawer_bytes);
    assert!(vt.row_text_trimmed(2).contains("completions"));
    assert!(!vt.alt_screen_seen());
    assert!(!vt.clear_screen_seen());

    // Simulate Enter accept / Esc dismiss: return to row 0, redraw command, emit CSI 0J!
    vt.feed(b"\x1b[2A\r> cargo test --nocapture\x1b[K\x1b[J");
    assert_eq!(vt.row_text_trimmed(0), "> cargo test --nocapture");
    for r in 1..14 {
        assert_eq!(
            vt.row_text_trimmed(r),
            "",
            "residual popup text on row {r}: {:?}",
            vt.row_text_trimmed(r)
        );
    }
    assert!(vt.sync_balanced());
}
