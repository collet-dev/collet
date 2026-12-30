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
