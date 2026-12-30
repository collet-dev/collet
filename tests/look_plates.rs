#![cfg(test)]
#![forbid(unsafe_code)]
//! Look-plate parity harness tests: semantic `.plate` golden verification (`COLLET_BLESS=1`),
//! universal `FrameAuditor` multi-palette × multi-width sweeps, `INV-NO-COLOR` paired state
//! differentiation, and `VtLineSim` virtual ANSI verification of `InlineOverlayState`
//! (including `#31` `'gaugeog'` regression and 1,000-case `proptest` fuzzing).

use std::path::PathBuf;

mod look_plates_gauge;
mod look_plates_seam;
mod look_plates_stride;

use collet_term::{ColorTier, PaletteId, SemanticTokens, SgrStyle};
use collet_tests::auditor::{
    AlignedTableRegion, HankoSpan, PlateMeta, audit_plate_matrix, grids_text_differ,
};
use collet_tests::plate::{diff_plates, serialize_plate};
use collet_tests::vt_sim::VtLineSim;
use collet_tui::{
    AlignedColumnSpec, AlignedColumns, CellGrid, ColumnAlign, CursorPlacement, CursorShape,
    DockLayout, DockSide, FractionalBar, HankoStamp, InlineOverlayState, KeyChord, KeycapRail,
    OverlayRequest, OverlaySpan, RuledHeading, SelectionRail, Sparkline, StackedBar,
    StackedSegment, SurfaceMode, ViewportGeom, ViewportHeight, diff_frames, paint_divider,
    resolve_split_dock,
};
use proptest::prelude::*;

fn render_primitives_specimen(
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    _tier: ColorTier,
) -> (CellGrid, PlateMeta) {
    let cols = geom.cols;
    let rows = geom.rows.max(12);
    let mut grid = CellGrid::new(cols, rows);
    let ground_bg = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.ground);
    let surface_bg = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.surface);
    grid.clear(ground_bg);

    let mut meta = PlateMeta {
        cursor: Some(CursorPlacement::HIDDEN),
        ..PlateMeta::default()
    };

    // Row 0: Masthead on planes.surface with HankoStamp
    grid.fill_row(0, surface_bg);
    let stamp = HankoStamp::focus("COLLET", tokens);
    let stamp_w = stamp.paint(&mut grid, 0, 0);
    meta.hanko_spans.push(HankoSpan {
        row: 0,
        start_col: 0,
        len: stamp_w,
    });
    let title_style = SgrStyle::fg(tokens.inks.ink)
        .with_bg(tokens.planes.surface)
        .with_bold();
    grid.put_str(
        stamp_w.saturating_add(2),
        0,
        cols.saturating_sub(stamp_w.saturating_add(3)),
        "wada-primitives · specimen",
        title_style,
    );

    // Rows 1..4: Telemetry horizon on planes.surface
    for r in 1..4 {
        grid.fill_row(r, surface_bg);
    }
    RuledHeading {
        label: "TELEMETRY",
        meta: Some("1.0s"),
        bg: tokens.planes.surface,
    }
    .paint(&mut grid, 0, 1, cols, tokens);

    let label_st = SgrStyle::fg(tokens.inks.muted).with_bg(tokens.planes.surface);
    let track_st = SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.surface);
    let bar_w = cols.saturating_sub(14).min(24);
    grid.put_str(1, 2, 5, "CPU ", label_st);
    let segs = [
        StackedSegment {
            bps: 3_500,
            style: SgrStyle::fg(tokens.accents.ok).with_bg(tokens.planes.surface),
        },
        StackedSegment {
            bps: 2_100,
            style: SgrStyle::fg(tokens.accents.info).with_bg(tokens.planes.surface),
        },
        StackedSegment {
            bps: 1_200,
            style: SgrStyle::fg(tokens.accents.warn).with_bg(tokens.planes.surface),
        },
    ];
    StackedBar::new(bar_w, &segs, track_st).paint(&mut grid, 6, 2);

    let spark_col = 6u16.saturating_add(bar_w).saturating_add(2);
    if spark_col.saturating_add(8) <= cols {
        let samples = [1_200, 2_800, 4_500, 6_600, 8_400, 9_200, 5_100, 3_000];
        Sparkline::new(
            &samples,
            SgrStyle::fg(tokens.accents.ok).with_bg(tokens.planes.surface),
            SgrStyle::fg(tokens.accents.warn).with_bg(tokens.planes.surface),
            SgrStyle::fg(tokens.accents.focus).with_bg(tokens.planes.surface),
        )
        .paint(&mut grid, spark_col, 2, 8);
    }

    grid.put_str(1, 3, 5, "DISK", label_st);
    FractionalBar::new(
        bar_w,
        6_875,
        SgrStyle::fg(tokens.accents.info).with_bg(tokens.planes.surface),
        track_st,
    )
    .paint(&mut grid, 6, 3);

    // Rows 4..rows-1: SplitDock with AlignedColumns table on primary pane
    let body_top: u16 = 4;
    let footer_row = rows.saturating_sub(1);
    let layout = resolve_split_dock(cols, 104, 34, DockSide::Right);
    let primary = match layout {
        DockLayout::Collapsed { primary } => primary,
        DockLayout::Split {
            primary,
            divider_col,
            dock,
        } => {
            paint_divider(
                &mut grid,
                divider_col,
                body_top,
                footer_row,
                SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.ground),
            );
            for r in body_top..footer_row {
                for c in dock.start..dock.end() {
                    grid.set(c, r, " ", surface_bg);
                }
            }
            RuledHeading {
                label: "DOSSIER",
                meta: Some("PID 14820"),
                bg: tokens.planes.surface,
            }
            .paint(&mut grid, dock.start, body_top, dock.len, tokens);
            grid.put_str(
                dock.start.saturating_add(1),
                body_top.saturating_add(1),
                dock.len.saturating_sub(2),
                "cgroup: grove:alder-dev",
                SgrStyle::fg(tokens.inks.secondary).with_bg(tokens.planes.surface),
            );
            primary
        }
    };

    let specs = [
        AlignedColumnSpec::fixed_right(6),
        AlignedColumnSpec::fixed_left(7),
        AlignedColumnSpec::fixed_right(6),
        AlignedColumnSpec::flex(8, 0, 1, ColumnAlign::Left),
    ];
    let table_cols = AlignedColumns::new(&specs, primary.len, primary.start.saturating_add(2), 2);
    let hdr_st = SgrStyle::fg(tokens.inks.muted)
        .with_bg(tokens.planes.ground)
        .with_bold();
    table_cols.paint_row(
        &mut grid,
        body_top,
        &[
            ("PID", hdr_st),
            ("USER", hdr_st),
            ("CPU%", hdr_st),
            ("COMMAND", hdr_st),
        ],
    );

    let data_r0 = body_top.saturating_add(1);
    SelectionRail::paint_row(&mut grid, data_r0, primary.start, tokens);
    if let DockLayout::Split {
        divider_col, dock, ..
    } = layout
    {
        grid.set(
            divider_col,
            data_r0,
            "│",
            SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.ground),
        );
        for c in dock.start..dock.end() {
            grid.set(c, data_r0, " ", surface_bg);
        }
        grid.put_str(
            dock.start.saturating_add(1),
            data_r0,
            dock.len.saturating_sub(2),
            "cgroup: grove:alder-dev",
            SgrStyle::fg(tokens.inks.secondary).with_bg(tokens.planes.surface),
        );
    }
    let sel_ink = SgrStyle::fg(tokens.inks.ink)
        .with_bg(tokens.planes.selection)
        .with_bold();
    let sel_sec = SgrStyle::fg(tokens.inks.secondary).with_bg(tokens.planes.selection);
    table_cols.paint_row(
        &mut grid,
        data_r0,
        &[
            ("14820", sel_ink),
            ("tarek", sel_sec),
            ("94.2", sel_ink),
            ("cargo test", sel_ink),
        ],
    );

    let data_r1 = body_top.saturating_add(2);
    let norm_ink = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.ground);
    let norm_sec = SgrStyle::fg(tokens.inks.secondary).with_bg(tokens.planes.ground);
    table_cols.paint_row(
        &mut grid,
        data_r1,
        &[
            ("9104", norm_sec),
            ("tarek", norm_sec),
            ("12.8", norm_ink),
            ("seam --hex", norm_ink),
        ],
    );

    meta.table_regions.push(AlignedTableRegion {
        header_row: body_top,
        data_rows: data_r0..body_top.saturating_add(3),
        spans: table_cols.spans().to_vec(),
        aligns: table_cols.aligns().to_vec(),
        gutter: table_cols.gutter(),
    });

    // Footer row: KeycapRail on planes.surface
    let chords = [
        KeyChord {
            key: "q",
            label: "quit",
            short_label: None,
            rank: 0,
        },
        KeyChord {
            key: "Enter",
            label: "dossier",
            short_label: Some("info"),
            rank: 0,
        },
        KeyChord {
            key: "G",
            label: "groves",
            short_label: Some("grv"),
            rank: 1,
        },
        KeyChord {
            key: "F6",
            label: "ports",
            short_label: Some("prt"),
            rank: 2,
        },
    ];
    KeycapRail {
        stamp: None,
        chords: &chords,
        right_text: Some("? help"),
    }
    .paint(&mut grid, footer_row, tokens, tokens.planes.surface);
    meta.keycap_rows.push(footer_row);

    (grid, meta)
}

fn plate_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("plates")
        .join(rel)
}

fn assert_plate_golden(rel: &str, plate_id: &str, grid: &CellGrid, tokens: &SemanticTokens) {
    let actual = serialize_plate(plate_id, grid, tokens).expect("all colors mapped to tokens");
    let path = plate_path(rel);
    if std::env::var("COLLET_BLESS").as_deref() == Ok("1") {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("mkdir plates");
        }
        std::fs::write(&path, &actual).expect("write blessed plate");
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "missing golden plate {} ({e}); run COLLET_BLESS=1 cargo test -p collet-tests --test look_plates",
            path.display()
        )
    });
    if let Some(diff) = diff_plates(&expected, &actual) {
        panic!(
            "plate mismatch for {}:\n{diff}\nRun COLLET_BLESS=1 cargo test -p collet-tests --test look_plates to update.",
            path.display()
        );
    }
}

#[test]
fn primitives_specimen_matches_golden_plate_and_passes_full_matrix_audit() {
    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
    let (grid, _meta) = render_primitives_specimen(
        ViewportGeom {
            cols: 120,
            rows: 12,
        },
        &tokens,
        ColorTier::TrueColor,
    );
    assert_plate_golden(
        "primitives/wada_primitives_specimen.plate",
        "primitives/wada_primitives_specimen",
        &grid,
        &tokens,
    );

    let violations = audit_plate_matrix(12, render_primitives_specimen);
    assert!(
        violations.is_empty(),
        "FrameAuditor found {} violations:\n{:#?}",
        violations.len(),
        violations.first()
    );
}

#[test]
fn plate_diff_reports_surgical_row_and_col_mismatch() {
    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
    let mut a = CellGrid::new(10, 2);
    a.clear(SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.ground));
    a.put_str(
        0,
        0,
        10,
        "hello",
        SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.ground),
    );
    let mut b = a.clone();
    b.put_str(
        0,
        0,
        10,
        "hezlo",
        SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.ground),
    );
    let pa = serialize_plate("test/a", &a, &tokens).expect("a");
    let pb = serialize_plate("test/a", &b, &tokens).expect("b");
    let diff = diff_plates(&pa, &pb).expect("must report diff");
    assert!(diff.contains("line 2 (col 3):"), "unexpected diff:\n{diff}");

    // Unmapped raw RGB color must fail serialization with !#rrggbb.
    let mut bad = a;
    bad.set(
        2,
        1,
        "X",
        SgrStyle::fg(collet_term::TermColor::rgb(0x12, 0x34, 0x56)).with_bg(tokens.planes.ground),
    );
    let errs = serialize_plate("test/bad", &bad, &tokens).expect_err("unmapped RGB must fail");
    assert!(errs.iter().any(|e| e.contains("!#123456")));
}

#[test]
fn no_color_paired_semantic_states_differ_by_character_grid_alone() {
    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);

    // Selected (▌) vs unselected row
    let mut sel = CellGrid::new(20, 1);
    SelectionRail::paint_row(&mut sel, 0, 0, &tokens);
    let mut unsel = CellGrid::new(20, 1);
    unsel.fill_row(0, SgrStyle::PLAIN);
    assert!(grids_text_differ(&sel, &unsel));

    // Staged (●) vs skipped (○) hunk
    let mut staged = CellGrid::new(16, 1);
    staged.put_str(0, 0, 16, "● STAGED", SgrStyle::PLAIN);
    let mut skipped = CellGrid::new(16, 1);
    skipped.put_str(0, 0, 16, "○ skipped", SgrStyle::PLAIN);
    assert!(grids_text_differ(&staged, &skipped));

    // Mode badges: NOR ◂ vs VIS ◂ vs ▸
    let mut nor = CellGrid::new(12, 1);
    nor.put_str(0, 0, 12, " NOR ◂ ", SgrStyle::PLAIN);
    let mut vis = CellGrid::new(12, 1);
    vis.put_str(0, 0, 12, " VIS ◂ ", SgrStyle::PLAIN);
    let mut ins = CellGrid::new(12, 1);
    ins.put_str(0, 0, 12, "▸ ", SgrStyle::PLAIN);
    assert!(grids_text_differ(&nor, &vis));
    assert!(grids_text_differ(&nor, &ins));
    assert!(grids_text_differ(&vis, &ins));

    // Error stamp 127 vs ok stamp
    let mut ok = CellGrid::new(12, 1);
    HankoStamp::focus("TAREK", &tokens).paint(&mut ok, 0, 0);
    let mut err = CellGrid::new(12, 1);
    HankoStamp::danger("127", &tokens).paint(&mut err, 0, 0);
    assert!(grids_text_differ(&ok, &err));
}

#[test]
fn vt_sim_proves_issue_31_gaugeog_bug_eliminated_and_inline_drawer_clean() {
    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
    let mut vt = VtLineSim::new(80, 6);
    let mut overlay = InlineOverlayState::new();
    let mut out = Vec::new();
    vt.feed(b"$ ");
    let prompt_col = 2;

    let steps: [(&str, Option<&str>, usize, CursorShape); 6] = [
        ("g", Some("it log"), 1, CursorShape::SteadyBar),
        ("ga", Some("uge"), 2, CursorShape::SteadyBar),
        ("gau", Some("ge"), 3, CursorShape::SteadyBar),
        ("gaug", Some("e"), 4, CursorShape::SteadyBar),
        ("gauge", None, 5, CursorShape::SteadyBar),
        ("gauge", None, 2, CursorShape::SteadyBlock),
    ];

    let mut prev_rl = "";
    for (buf, ghost, cursor_byte, shape) in steps {
        vt.apply_readline_redraw(prompt_col, prev_rl, buf, cursor_byte);
        let spans = [OverlaySpan {
            start_byte: 0,
            end_byte: buf.len(),
            style: SgrStyle::fg(tokens.accents.ok),
        }];
        overlay.render_delta(
            &OverlayRequest {
                prompt_col,
                buf,
                spans: &spans,
                cursor_byte,
                ghost,
                ghost_style: SgrStyle::fg(tokens.inks.faint).with_italic(),
                default_style: SgrStyle::fg(tokens.inks.ink),
                term_cols: 80,
                cursor_shape: shape,
                tier: ColorTier::TrueColor,
            },
            &mut out,
        );
        vt.feed(&out);
        let expected = format!("$ {buf}{}", ghost.unwrap_or(""));
        assert_eq!(vt.row_text_trimmed(0), expected);
        assert_eq!(vt.cursor_pos(), (prompt_col + cursor_byte, 0));
        let expected_shape = match shape {
            CursorShape::SteadyBar => Some(6),
            CursorShape::SteadyBlock => Some(2),
        };
        assert_eq!(vt.cursor_shape(), expected_shape);
        assert!(vt.sync_balanced());
        prev_rl = buf;
    }

    // InlineDrawer must never emit alt-screen or clear-screen.
    let mut drawer_vt = VtLineSim::new(40, 6);
    let mut drawer = CellGrid::new(40, 3);
    drawer.put_str(0, 0, 40, "▌ stride hist ❯ cargo", SgrStyle::PLAIN);
    let mut drawer_bytes = Vec::new();
    diff_frames(
        None,
        &drawer,
        SurfaceMode::InlineDrawer {
            height: ViewportHeight::clamped(3),
        },
        ColorTier::TrueColor,
        CursorPlacement::visible_at(21, 0),
        &mut drawer_bytes,
    );
    drawer_vt.feed(&drawer_bytes);
    assert!(!drawer_vt.alt_screen_seen());
    assert!(!drawer_vt.clear_screen_seen());
    assert!(drawer_vt.sync_balanced());
}

#[test]
fn vt_sim_rapid_backspace_midline_edits_and_wrapped_tail_clear() {
    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
    let mut vt = VtLineSim::new(24, 6);
    let mut overlay = InlineOverlayState::new();
    let mut out = Vec::new();
    vt.feed(b"> ");
    let prompt_col = 2;

    let trace: [(&str, Option<&str>, usize); 8] = [
        // Long ghost wraps onto row 1 (2 + 28 = 30 > 24 cols)
        ("g", Some("it log --oneline --graph --all"), 1),
        // Transition to shorter buffer without ghost: must erase row 0 tail AND wrapped row 1!
        ("gauge", None, 5),
        // Mid-line cursor move + edit while no ghost
        ("gauge", None, 2),
        ("gaXuge", None, 3),
        // Rapid backspacing back down to empty
        ("gaX", None, 3),
        ("g", Some("it status"), 1),
        ("", None, 0),
        ("echo ok", None, 7),
    ];

    let mut prev_rl = "";
    for (buf, ghost, cursor_byte) in trace {
        vt.apply_readline_redraw(prompt_col, prev_rl, buf, cursor_byte);
        overlay.render_delta(
            &OverlayRequest {
                prompt_col,
                buf,
                spans: &[],
                cursor_byte,
                ghost,
                ghost_style: SgrStyle::fg(tokens.inks.faint).with_italic(),
                default_style: SgrStyle::fg(tokens.inks.ink),
                term_cols: 24,
                cursor_shape: CursorShape::SteadyBar,
                tier: ColorTier::TrueColor,
            },
            &mut out,
        );
        vt.feed(&out);
        let expected = format!("{buf}{}", ghost.unwrap_or(""));
        assert_eq!(vt.line_text_from(prompt_col), expected);
        let abs = prompt_col + cursor_byte;
        assert_eq!(vt.cursor_pos(), (abs % 24, abs / 24));
        assert!(vt.sync_balanced());
        prev_rl = buf;
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1_000))]

    #[test]
    fn proptest_vt_sim_inline_overlay_never_leaves_stale_tail_across_random_edits(
        term_cols in 16u16..80,
        prompt_col in 0usize..6,
        steps in prop::collection::vec(
            (
                "[a-z0-9 _/-]{0,24}",
                prop::option::of("[a-z0-9 _/-]{0,18}"),
                0usize..24,
                any::<bool>(),
            ),
            1..12
        )
    ) {
        let cols = usize::from(term_cols);
        let mut vt = VtLineSim::new(cols, 8);
        let mut overlay = InlineOverlayState::new();
        let mut out = Vec::new();
        for _ in 0..prompt_col {
            vt.feed(b"$");
        }
        let mut prev_rl = String::new();
        for (buf, ghost, raw_cur, is_normal) in steps {
            let cur = raw_cur.min(buf.len());
            vt.apply_readline_redraw(prompt_col, &prev_rl, &buf, cur);
            let shape = if is_normal {
                CursorShape::SteadyBlock
            } else {
                CursorShape::SteadyBar
            };
            overlay.render_delta(
                &OverlayRequest {
                    prompt_col,
                    buf: &buf,
                    spans: &[],
                    cursor_byte: cur,
                    ghost: ghost.as_deref(),
                    ghost_style: SgrStyle::PLAIN.with_dim(),
                    default_style: SgrStyle::PLAIN,
                    term_cols,
                    cursor_shape: shape,
                    tier: ColorTier::TrueColor,
                },
                &mut out,
            );
            vt.feed(&out);

            let expected = format!("{buf}{}", ghost.as_deref().unwrap_or(""));
            let expected_trimmed = expected.trim_end_matches(' ');
            prop_assert_eq!(vt.line_text_from(prompt_col), expected_trimmed);
            let abs_cur = prompt_col + cur;
            prop_assert_eq!(vt.cursor_pos(), (abs_cur % cols, abs_cur / cols));
            prop_assert!(vt.sync_balanced());
            prev_rl = buf;
        }
    }
}
