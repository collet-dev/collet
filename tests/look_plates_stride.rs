//! Deterministic `stride` v0.2 Sanzo Wada look-plate fixtures (`R1` Kiln Stamp,
//! `R1` narrow 48-col Error `127`, `R2` Minimal Hairline) verified against checked-in
//! `.plate` goldens and swept across all 7 palettes + `NoColor` × 7 widths by `FrameAuditor`.

use collet_index::{
    GIT_STATUS_MODIFIED, GIT_STATUS_STAGED, GitPromptWire, PromptContextWire, PromptInputs,
    PromptLayout, PromptStyle, PromptStyleOpts, render_prompt_grid,
};
use collet_term::{ColorTier, PaletteId, SemanticTokens};
use collet_tests::auditor::{HankoSpan, PlateMeta, audit_plate_matrix, grids_text_differ};
use collet_tui::{CellGrid, CursorPlacement, ViewportGeom};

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
