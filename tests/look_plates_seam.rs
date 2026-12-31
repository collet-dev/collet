//! Deterministic `seam` v0.2 Sanzo Wada look-plate fixtures (`S1`, `S2`, `S3a`, `S3b`, `S3c`)
//! verified against checked-in `.plate` goldens and swept across all 7 palettes + `NoColor` × 7
//! widths by `FrameAuditor`.

use collet_diff::{
    ContextRadius, DiffDocument, DocumentKind, FileDiff, FileMeta, FilePayload, FileStatus,
    FocusPane, HexDocument, JsonStreamDoc, SeamEvent, SeamFrameMeta, SeamReducer, SeamState,
    SeamUiConfig, ViewMode, WhitespaceMode, apply_intraline_to_hunk, diff_buffers,
    paint_seam_frame_with_meta, render_inline, render_inline_tables_grid,
};
use collet_term::{ColorTier, PaletteId, SemanticTokens};
use collet_tests::auditor::{
    AlignedTableRegion, HankoSpan, PlateMeta, audit_plate_matrix, grids_text_differ,
};
use collet_tui::{CellGrid, InputEvent, KeyCode, Modifiers, Reducer, ViewportGeom};

use crate::assert_plate_golden;

fn to_plate_meta(sm: SeamFrameMeta) -> PlateMeta {
    PlateMeta {
        cursor: Some(sm.cursor),
        keycap_rows: sm.keycap_rows,
        hanko_spans: sm
            .hanko_spans
            .into_iter()
            .map(|h| HankoSpan {
                row: h.row,
                start_col: h.start_col,
                len: h.len,
            })
            .collect(),
        table_regions: sm
            .table_regions
            .into_iter()
            .map(|t| AlignedTableRegion {
                header_row: t.header_row,
                data_rows: t.data_rows,
                spans: t.spans,
                aligns: t.aligns,
                gutter: t.gutter,
            })
            .collect(),
    }
}

fn make_file_diff(path: &str, old_src: &str, new_src: &str) -> FileDiff {
    let (mut payload, algorithm, adds, dels) = diff_buffers(
        old_src.as_bytes(),
        new_src.as_bytes(),
        WhitespaceMode::Exact,
        ContextRadius::DEFAULT,
    );
    if let FilePayload::Text(ref mut txt) = payload {
        for h in &mut txt.hunks {
            apply_intraline_to_hunk(h);
        }
    }
    FileDiff {
        status: FileStatus::Modified,
        old_path: Some(path.to_string()),
        new_path: Some(path.to_string()),
        meta: FileMeta::default(),
        algorithm,
        lines_added: adds,
        lines_deleted: dels,
        payload,
    }
}

fn build_view_rs_sources() -> (String, String) {
    let mut old_s = String::new();
    let mut new_s = String::new();

    // Hunk 1: fractional bar overhaul
    let h1_old = concat!(
        "const BLOCKS: [&str; 9] = [\"\", \"▏\", \"▎\", \"▍\", \"▌\", \"▋\", \"▊\", \"▉\", \"█\"];\n",
        "\n",
        "fn paint_meter_bar(\n",
        "    grid: &mut CellGrid,\n",
        "    col: u16, row: u16, width: u16,\n",
        "    bps: u64, fill: SgrStyle,\n",
        "    track: SgrStyle,\n",
        ") {\n",
        "    if width < 3 { return; }\n",
        "    let inner = width.saturating_sub(2);\n",
        "    let filled = (bps * usize::from(inner)) / 10_000;\n",
        "    grid.put_str(col, row, 1, \"[\", track);\n",
        "    for i in 0..inner {\n",
        "        let ch = if i < filled { \"█\" } else { \"░\" };\n",
        "        grid.put_str(col + 1 + i, row, 1, ch, fill);\n",
        "    }\n",
        "    grid.put_str(col + 1 + inner, row, 1, \"]\", track);\n",
        "}\n",
    );
    let h1_new = concat!(
        "const BLOCKS: [&str; 9] = [\"\", \"▏\", \"▎\", \"▍\", \"▌\", \"▋\", \"▊\", \"▉\", \"█\"];\n",
        "\n",
        "fn paint_frac_bar(\n",
        "    grid: &mut CellGrid,\n",
        "    col: u16, row: u16, width: u16,\n",
        "    bps: u64, fill: SgrStyle,\n",
        "    track: SgrStyle,\n",
        ") {\n",
        "    if width == 0 { return; }\n",
        "    let eighths = ((bps.min(10_000) as usize) * usize::from(width) * 8) / 10_000;\n",
        "    let full = (eighths / 8) as u16;\n",
        "    let rem = eighths % 8; // fractional sub-cell precision\n",
        "    for i in 0..width {\n",
        "        let (ch, st) = if i < full {\n",
        "            (\"█\", fill)\n",
        "        } else if i == full && rem > 0 {\n",
        "            (BLOCKS[rem], fill)\n",
        "        } else { (\"─\", track) };\n",
        "        grid.put_str(col + i, row, 1, ch, st);\n",
        "    }\n",
        "}\n",
    );
    old_s.push_str(h1_old);
    new_s.push_str(h1_new);

    // 28 unchanged lines so a CollapsedGap band appears between Hunk 1 and Hunk 2
    for i in 1..=28u32 {
        let line = format!("fn helper_unchanged_{i}(v: u64) -> u64 {{ v.saturating_add({i}) }}\n");
        old_s.push_str(&line);
        new_s.push_str(&line);
    }

    // Hunk 2: selection rail
    let h2_old = concat!(
        "fn paint_process_row(selected: bool, y: u16, tokens: &SemanticTokens) {\n",
        "    let base_bg = if selected { tokens.planes.selection } else { tokens.planes.ground };\n",
        "    let marker = if selected { \"▶\" } else { \" \" };\n",
        "    let _ = (base_bg, marker, y);\n",
        "}\n",
    );
    let h2_new = concat!(
        "fn paint_process_row(selected: bool, y: u16, tokens: &SemanticTokens) {\n",
        "    let base_bg = if selected { tokens.planes.selection } else { tokens.planes.ground };\n",
        "    let marker = if selected { \"▌\" } else { \" \" }; // Wada selection rail frac\n",
        "    let _ = (base_bg, marker, y);\n",
        "}\n",
    );
    old_s.push_str(h2_old);
    new_s.push_str(h2_new);

    // 24 unchanged lines between Hunk 2 and Hunk 3
    for i in 1..=24u32 {
        let line = format!("fn footer_unchanged_{i}(cols: u16) -> u16 {{ cols.min({i}) }}\n");
        old_s.push_str(&line);
        new_s.push_str(&line);
    }

    // Hunk 3: bottom KeycapRail
    let h3_old = concat!(
        "fn paint_bottom_bars(footer_y: u16) {\n",
        "    let text = \" / filter  F5 tree  F6 ports  G groves  q quit\";\n",
        "    let _ = (footer_y, text);\n",
        "}\n",
    );
    let h3_new = concat!(
        "fn paint_bottom_bars(footer_y: u16) {\n",
        "    paint_keycap_rail(footer_y); // whole-chord frac rail\n",
        "}\n",
    );
    old_s.push_str(h3_old);
    new_s.push_str(h3_new);

    (old_s, new_s)
}

fn build_s1_state(mode: ViewMode) -> SeamState {
    let (v_old, v_new) = build_view_rs_sources();
    let files = vec![
        make_file_diff("crates/collet-proc/src/view.rs", &v_old, &v_new),
        make_file_diff(
            "crates/collet-proc/src/view_table.rs",
            "fn align_col() -> u16 { 1 }\n",
            "fn align_col() -> u16 { 2 }\n",
        ),
        make_file_diff(
            "crates/collet-proc/src/view_summary.rs",
            "const BAR_W: u16 = 10;\n",
            "const BAR_W: u16 = 14;\n",
        ),
        make_file_diff(
            "crates/collet-proc/src/lib.rs",
            "pub use view::render_alt_screen;\n",
            "pub use view::{GaugeFrameMeta, render_alt_screen, render_alt_screen_with_meta};\n",
        ),
    ];
    let doc = DocumentKind::Diff(DiffDocument::new("git diff HEAD~1..HEAD", files));
    let mut state = SeamState::new(
        doc,
        SeamUiConfig {
            initial_mode: mode,
            hide_sidebar: false,
            pick_hunk: false,
            locate: None,
        },
        false,
    );
    state.nav.viewport_cols = 120;
    state.nav.viewport_rows = 31;
    state
}

fn build_s2_sources() -> (String, String) {
    let mut old_s = String::new();
    let mut new_s = String::new();

    // Hunk 1 (compact 8 lines so Hunk 1, collapsed gap, Hunk 2, and Hunk 3 all fit on 120x31!)
    old_s.push_str(concat!(
        "const BLOCKS: [&str; 9] = [\"\", \"▏\", \"▎\", \"▍\", \"▌\", \"▋\", \"▊\", \"▉\", \"█\"];\n",
        "fn paint_meter_bar(grid: &mut CellGrid, width: u16, bps: u64) {\n",
        "    let inner = width.saturating_sub(2);\n",
        "    let filled = (bps * usize::from(inner)) / 10_000;\n",
        "    grid.put_str(0, 0, 1, \"[\", track); // legacy ASCII bracket\n",
        "}\n",
    ));
    new_s.push_str(concat!(
        "const BLOCKS: [&str; 9] = [\"\", \"▏\", \"▎\", \"▍\", \"▌\", \"▋\", \"▊\", \"▉\", \"█\"];\n",
        "fn paint_frac_bar(grid: &mut CellGrid, width: u16, bps: u64) {\n",
        "    let eighths = ((bps.min(10_000) as usize) * usize::from(width) * 8) / 10_000;\n",
        "    let (full, rem) = ((eighths / 8) as u16, eighths % 8); // fractional sub-cell\n",
        "    for i in 0..width { paint_frac_cell(grid, i, full, rem); }\n",
        "}\n",
    ));

    for i in 1..=36u32 {
        let line = format!("fn helper_unchanged_{i}(v: u64) -> u64 {{ v.saturating_add({i}) }}\n");
        old_s.push_str(&line);
        new_s.push_str(&line);
    }

    // Hunk 2 (marked ●)
    old_s.push_str(concat!(
        "fn paint_process_row(selected: bool, y: u16, tokens: &SemanticTokens) {\n",
        "    let marker = if selected { \"▶\" } else { \" \" };\n",
        "    paint_aligned_columns(y, marker, tokens);\n",
        "}\n",
    ));
    new_s.push_str(concat!(
        "fn paint_process_row(selected: bool, y: u16, tokens: &SemanticTokens) {\n",
        "    let marker = if selected { \"▌\" } else { \" \" }; // Wada frac selection rail\n",
        "    paint_aligned_columns(y, marker, tokens);\n",
        "}\n",
    ));

    for i in 1..=28u32 {
        let line = format!("fn footer_unchanged_{i}(cols: u16) -> u16 {{ cols.min({i}) }}\n");
        old_s.push_str(&line);
        new_s.push_str(&line);
    }

    // Hunk 3 (unmarked ○)
    old_s.push_str(concat!(
        "fn paint_bottom_bars(footer_y: u16) {\n",
        "    let text = \" / filter  F5 tree  F6 ports  G groves  q quit\";\n",
        "}\n",
    ));
    new_s.push_str(concat!(
        "fn paint_bottom_bars(footer_y: u16) {\n",
        "    paint_keycap_rail(footer_y); // whole-chord frac rail\n",
        "}\n",
    ));

    (old_s, new_s)
}

fn build_s2_pick_hunk_state() -> SeamState {
    let (v_old, v_new) = build_s2_sources();
    let files = vec![make_file_diff(
        "crates/collet-proc/src/view.rs",
        &v_old,
        &v_new,
    )];
    let doc = DocumentKind::Diff(DiffDocument::new("pick-hunk", files));
    let mut state = SeamState::new(
        doc,
        SeamUiConfig {
            initial_mode: ViewMode::Unified,
            hide_sidebar: true,
            pick_hunk: true,
            locate: None,
        },
        false,
    );
    state.nav.viewport_cols = 120;
    state.nav.viewport_rows = 31;
    // Mark hunks 0 and 1, leave hunk 2 unmarked
    state.marked_hunks.insert(0);
    state.marked_hunks.insert(1);
    state.nav.active_hunk = 0;
    state.nav.scroll_top = 1; // Start directly at Hunk 1 header for clean S2 folio framing
    state.cursor.row = 1;
    state
}

fn build_s3a_hex_state() -> SeamState {
    let mut bytes = Vec::with_capacity(0x1b0);
    // 0x0000: ELF64 LE magic
    bytes.extend_from_slice(&[
        0x7f, 0x45, 0x4c, 0x46, 0x02, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00,
    ]);
    // 0x0010: ET_DYN · EM_X86_64
    bytes.extend_from_slice(&[
        0x03, 0x00, 0x3e, 0x00, 0x01, 0x00, 0x00, 0x00, 0x40, 0x8a, 0x01, 0x00, 0x00, 0x00, 0x00,
        0x00,
    ]);
    // 0x0020: phoff / shoff
    bytes.extend_from_slice(&[
        0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x88, 0x42, 0x11, 0x00, 0x00, 0x00, 0x00,
        0x00,
    ]);
    // 0x0030: headers
    bytes.extend_from_slice(&[
        0x00, 0x00, 0x00, 0x00, 0x40, 0x00, 0x38, 0x00, 0x0b, 0x00, 0x40, 0x00, 0x1e, 0x00, 0x1d,
        0x00,
    ]);
    // 0x0040..0x0130: 240 contiguous zero bytes (automatically folds into 1 ZeroRun band!)
    bytes.extend_from_slice(&[0x00; 240]);
    // 0x0130: PT_INTERP string
    bytes.extend_from_slice(b"/lib64/ld-linux-");
    bytes.extend_from_slice(b"x86-64.so.2\0\0\0\0\0");
    // 0x0150: GNU build id
    bytes.extend_from_slice(&[
        0x04, 0x00, 0x00, 0x00, 0x14, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x47, 0x4e, 0x55,
        0x00,
    ]);
    // 0x0160: digest + banner
    bytes.extend_from_slice(&[
        0xde, 0xad, 0xbe, 0xef, 0x9a, 0x4c, 0x12, 0xff, 0x00, 0x00, 0x00, 0x00, 0x63, 0x6f, 0x6c,
        0x6c,
    ]);
    bytes.extend_from_slice(b"et-gauge v0.2.0\0");
    bytes.extend_from_slice(b"STROP_COPPER\0\0\0\0");
    bytes.extend_from_slice(b"ALDER_OLIVE\0\0\0\0\0");
    // 0x01a0: 0xff sentinel + Wada ground RGB
    bytes.extend_from_slice(&[
        0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0x20, 0x1e, 0x1c,
        0x00,
    ]);

    let doc = DocumentKind::Hex(HexDocument::new("target/release/gauge", bytes));
    let mut state = SeamState::new(
        doc,
        SeamUiConfig {
            initial_mode: ViewMode::Unified,
            hide_sidebar: true,
            pick_hunk: false,
            locate: None,
        },
        false,
    );
    state.nav.viewport_cols = 120;
    state.nav.viewport_rows = 29;
    state
}

fn build_s3b_json_state() -> SeamState {
    let payload = br#"{
  "kind": "gauge.snapshot.v1",
  "scan_duration_us": 340,
  "host": {
    "hostname": "alder-workstation",
    "kernel": "6.12.9",
    "logical_cpus": 16
  },
  "mem": {
    "used_bytes": 15891378995,
    "total_bytes": 34359738368,
    "cache_bytes": 6871947673
  },
  "tasks": {
    "processes": [
      {
        "pid": 1842,
        "comm": "rustc",
        "grove": "alder-dev",
        "is_kernel_thread": false,
        "mem": {
          "rss_bytes": 1610612736,
          "pss_bytes": 1524713390,
          "swap_bytes": 0
        }
      },
      {
        "pid": 1891,
        "comm": "rustc",
        "grove": "alder-dev",
        "cpu_pct": 96.2
      },
      {
        "pid": 1840,
        "comm": "cargo",
        "grove": "alder-dev",
        "cpu_pct": 28.6
      }
    ]
  }
}"#;
    let mut jdoc = JsonStreamDoc::parse("gauge --jsonl (stdin)", payload).expect("parse json");
    // Expand mem, tasks, processes, [0], and [0].mem while keeping host, [1], [2] folded
    for node in &mut jdoc.nodes {
        match node.key.as_deref() {
            Some("mem") | Some("tasks") | Some("processes") | Some("[0]") => {
                node.collapsed = false;
            }
            Some("host") | Some("[1]") | Some("[2]") => {
                node.collapsed = true;
            }
            _ => {}
        }
    }
    jdoc.rebuild_visible_tree();
    let target_row = (0..jdoc.visible_row_count())
        .find(|&r| jdoc.jsonpath_for_visible_row(r) == "$.tasks.processes[0].mem")
        .unwrap_or(0);

    let doc = DocumentKind::JsonStream(jdoc);
    let mut state = SeamState::new(
        doc,
        SeamUiConfig {
            initial_mode: ViewMode::Unified,
            hide_sidebar: true,
            pick_hunk: false,
            locate: None,
        },
        true,
    );
    state.nav.viewport_cols = 120;
    state.nav.viewport_rows = 29;
    state.cursor.row = u32::try_from(target_row).unwrap_or(0);
    state.nav.scroll_top = state.cursor.row.saturating_sub(13);
    state
}

fn type_keys(mut state: SeamState, keys: &str) -> SeamState {
    for c in keys.chars() {
        let (next, _) = SeamReducer::reduce(
            state,
            SeamEvent::Input(InputEvent::Key {
                code: KeyCode::Char(c),
                mods: Modifiers::NONE,
            }),
        );
        state = next;
    }
    state
}

fn render_seam_state(
    state: &SeamState,
    geom: ViewportGeom,
    tokens: &SemanticTokens,
    tier: ColorTier,
) -> (CellGrid, PlateMeta) {
    let mut grid = CellGrid::new(geom.cols, geom.rows);
    let sm = paint_seam_frame_with_meta(state, geom, tokens, tier, &mut grid);
    (grid, to_plate_meta(sm))
}

fn assert_matrix_clean(label: &str, state: &SeamState, rows: u16) {
    let violations = audit_plate_matrix(rows, |geom, tokens, tier| {
        render_seam_state(state, geom, tokens, tier)
    });
    assert!(
        violations.is_empty(),
        "FrameAuditor found {} violation(s) on {label}:\n{:#?}",
        violations.len(),
        violations.iter().take(8).collect::<Vec<_>>()
    );
}

#[test]
fn seam_s1_split_sidebar_focus_and_narrow_match_plates_and_pass_full_audit() {
    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
    let state = build_s1_state(ViewMode::Split);

    // S1 Split 120x31
    let (grid_s1, meta_s1) = render_seam_state(
        &state,
        ViewportGeom::new(120, 31),
        &tokens,
        ColorTier::TrueColor,
    );
    assert!(meta_s1.docked_sidebar_present_check_via_hanko(&meta_s1));
    assert_plate_golden("seam/s1_split.plate", "seam/s1_split", &grid_s1, &tokens);
    assert_matrix_clean("seam/s1_split", &state, 31);

    // S1 Sidebar-focused 120x31 (via Tab)
    let (sb_state, _) = SeamReducer::reduce(
        state.clone(),
        SeamEvent::Input(InputEvent::Key {
            code: KeyCode::Tab,
            mods: Modifiers::NONE,
        }),
    );
    assert_eq!(sb_state.ui.focus_pane, FocusPane::Sidebar);
    let (grid_sb, _) = render_seam_state(
        &sb_state,
        ViewportGeom::new(120, 31),
        &tokens,
        ColorTier::TrueColor,
    );
    assert_plate_golden(
        "seam/s1_sidebar_focus.plate",
        "seam/s1_sidebar_focus",
        &grid_sb,
        &tokens,
    );
    assert_matrix_clean("seam/s1_sidebar_focus", &sb_state, 31);
    assert!(grids_text_differ(&grid_s1, &grid_sb));

    // S1 Narrow 80x24 Unified fallback (sidebar collapsed < 88c)
    let mut narrow_state = build_s1_state(ViewMode::Unified);
    narrow_state.nav.viewport_cols = 80;
    narrow_state.nav.viewport_rows = 24;
    let (grid_narrow, _) = render_seam_state(
        &narrow_state,
        ViewportGeom::new(80, 24),
        &tokens,
        ColorTier::TrueColor,
    );
    assert_plate_golden(
        "seam/s1_narrow_80x24.plate",
        "seam/s1_narrow_80x24",
        &grid_narrow,
        &tokens,
    );
    assert_matrix_clean("seam/s1_narrow_80x24", &narrow_state, 24);
}

trait PlateMetaExt {
    fn docked_sidebar_present_check_via_hanko(&self, meta: &PlateMeta) -> bool;
}

impl PlateMetaExt for PlateMeta {
    fn docked_sidebar_present_check_via_hanko(&self, meta: &PlateMeta) -> bool {
        !meta.hanko_spans.is_empty() && !meta.keycap_rows.is_empty()
    }
}

#[test]
fn seam_s2_pick_hunk_and_search_hits_match_plates_and_pass_full_audit() {
    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
    let state = build_s2_pick_hunk_state();

    // S2 Unified --pick-hunk 120x31
    let (grid_pick, _) = render_seam_state(
        &state,
        ViewportGeom::new(120, 31),
        &tokens,
        ColorTier::TrueColor,
    );
    assert_plate_golden(
        "seam/s2_pick_hunk.plate",
        "seam/s2_pick_hunk",
        &grid_pick,
        &tokens,
    );
    assert_matrix_clean("seam/s2_pick_hunk", &state, 31);

    // INV-NO-COLOR paired state: unmarking hunk 0 must change character grid (● -> ○)
    let (unmarked, _) = SeamReducer::reduce(
        state.clone(),
        SeamEvent::Input(InputEvent::Key {
            code: KeyCode::Char(' '),
            mods: Modifiers::NONE,
        }),
    );
    let (grid_unmarked, _) = render_seam_state(
        &unmarked,
        ViewportGeom::new(120, 31),
        &tokens,
        ColorTier::NoColor,
    );
    assert!(grids_text_differ(&grid_pick, &grid_unmarked));

    // S2 Live `/` search highlights (`planes.flash` active hit + `planes.pair` secondary hits)
    let mut s_state = state;
    for key in [
        KeyCode::Char('/'),
        KeyCode::Char('f'),
        KeyCode::Char('r'),
        KeyCode::Char('a'),
        KeyCode::Char('c'),
        KeyCode::Enter,
    ] {
        let (next, _) = SeamReducer::reduce(
            s_state,
            SeamEvent::Input(InputEvent::Key {
                code: key,
                mods: Modifiers::NONE,
            }),
        );
        s_state = next;
    }
    assert!(s_state.search.active);
    assert!(s_state.search.hits.len() >= 2);
    s_state.nav.scroll_top = 1; // Keep Hunk 1 & search hits framed cleanly
    let (grid_search, _) = render_seam_state(
        &s_state,
        ViewportGeom::new(120, 31),
        &tokens,
        ColorTier::TrueColor,
    );
    assert_plate_golden(
        "seam/s2_search_hits.plate",
        "seam/s2_search_hits",
        &grid_search,
        &tokens,
    );
    assert_matrix_clean("seam/s2_search_hits", &s_state, 31);
    assert!(grids_text_differ(&grid_pick, &grid_search));
}

#[test]
fn seam_s3_hex_json_tree_and_inline_tables_match_plates_and_pass_full_audit() {
    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);

    // S3a Hex 120x29 (zero-run folding + byte-decode dock)
    let hex_state = build_s3a_hex_state();
    let (grid_hex, _) = render_seam_state(
        &hex_state,
        ViewportGeom::new(120, 29),
        &tokens,
        ColorTier::TrueColor,
    );
    assert_plate_golden("seam/s3a_hex.plate", "seam/s3a_hex", &grid_hex, &tokens);
    assert_matrix_clean("seam/s3a_hex", &hex_state, 29);

    // INV-NO-COLOR paired state: `za` unfolds zero-run band
    let hex_unfolded = type_keys(hex_state, "za");
    let (grid_hex_unfolded, _) = render_seam_state(
        &hex_unfolded,
        ViewportGeom::new(120, 29),
        &tokens,
        ColorTier::NoColor,
    );
    assert!(grids_text_differ(&grid_hex, &grid_hex_unfolded));

    // S3b JsonStream Tree 120x29 (JSONPath breadcrumb + IEC byte hints + fold previews)
    let json_state = build_s3b_json_state();
    let (grid_json, _) = render_seam_state(
        &json_state,
        ViewportGeom::new(120, 29),
        &tokens,
        ColorTier::TrueColor,
    );
    assert_plate_golden(
        "seam/s3b_json_tree.plate",
        "seam/s3b_json_tree",
        &grid_json,
        &tokens,
    );
    assert_matrix_clean("seam/s3b_json_tree", &json_state, 29);

    // `gt` toggles to interactive Auto-Table cleanly and passes FrameAuditor (including INV-ALIGN!)
    let json_tbl_state = type_keys(json_state, "gt");
    let (grid_json_tbl, _) = render_seam_state(
        &json_tbl_state,
        ViewportGeom::new(120, 29),
        &tokens,
        ColorTier::NoColor,
    );
    assert!(grids_text_differ(&grid_json, &grid_json_tbl));
    assert_matrix_clean("seam/s3b_json_table", &json_tbl_state, 29);

    // S3c --inline Auto-Table (hyperfine + duckdb) 116x20
    let hf_raw = br#"{"results":[
        {"command":"gauge --summary","mean":0.00184,"stddev":0.00012,"min":0.00168,"max":0.00219},
        {"command":"ps aux","mean":0.00842,"stddev":0.00061,"min":0.00780,"max":0.00994},
        {"command":"top -bn1","mean":0.02471,"stddev":0.00140,"min":0.02290,"max":0.02785}
    ]}"#;
    let duck_raw = br#"[
        {"grove":"alder-dev","procs":5,"rss_mb":4710},
        {"grove":"user-1000.slice","procs":48,"rss_mb":1454},
        {"grove":"system.slice","procs":94,"rss_mb":627},
        {"grove":"cadence","procs":2,"rss_mb":420}
    ]"#;
    let hf_doc = JsonStreamDoc::parse("hyperfine.json", hf_raw).expect("parse hyperfine");
    let duck_doc = JsonStreamDoc::parse("duckdb.json", duck_raw).expect("parse duckdb");
    let hf_tbl = hf_doc.table.as_ref().expect("hyperfine table");
    let duck_tbl = duck_doc.table.as_ref().expect("duckdb table");

    let pairs = [
        ("hyperfine --export-json - | seam --inline", hf_tbl),
        ("duckdb -json | seam --inline", duck_tbl),
    ];
    let (grid_s3c, meta_s3c) =
        render_inline_tables_grid(&pairs, ViewportGeom::new(116, 20), &tokens);
    assert_eq!(meta_s3c.table_regions.len(), 2);
    assert_plate_golden(
        "seam/s3c_inline_table.plate",
        "seam/s3c_inline_table",
        &grid_s3c,
        &tokens,
    );
    let violations = audit_plate_matrix(20, |geom, tok, _tier| {
        let (g, sm) = render_inline_tables_grid(&pairs, geom, tok);
        (g, to_plate_meta(sm))
    });
    assert!(
        violations.is_empty(),
        "FrameAuditor found {} violation(s) on seam/s3c_inline_table:\n{:#?}",
        violations.len(),
        violations.iter().take(8).collect::<Vec<_>>()
    );

    // Verify SGR 39/49 inline ground inheritance (zero 48; bg escapes) and zero ANSI under NoColor
    let hf_colored = render_inline(
        &DocumentKind::JsonStream(hf_doc.clone()),
        116,
        &tokens,
        ColorTier::TrueColor,
    );
    assert!(hf_colored.contains("1.00×"));
    assert!(hf_colored.contains("fastest"));
    assert!(
        !hf_colored.contains("\x1b[48;"),
        "inline table must inherit terminal ground (no SGR 48; bg): {hf_colored:?}"
    );
    let hf_plain = render_inline(
        &DocumentKind::JsonStream(hf_doc),
        116,
        &tokens,
        ColorTier::NoColor,
    );
    assert!(
        !hf_plain.contains('\x1b'),
        "ColorTier::NoColor inline output must contain zero ANSI escapes: {hf_plain:?}"
    );
}

/// RFC-0014: character cursor, active-row tint, `v` / `V` selections, and pending-key readout,
/// audited on every palette and width.
#[test]
fn seam_s4_cursor_and_visual_modes_match_plates_and_pass_full_audit() {
    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
    let split = build_s1_state(ViewMode::Split);
    // (plate, starting state, keys)
    let cases = [
        ("s4_split_cursor", split.clone(), "3jw"),
        ("s4_split_pending", split.clone(), "3jw2y3"),
        ("s4_split_next_keys", split.clone(), "g"),
        ("s4_split_visual_char", split.clone(), "3jwvjj"),
        ("s4_split_visual_line", split, "3jVjj"),
        ("s4_hex_visual_char", build_s3a_hex_state(), "wvw"),
        ("s4_json_visual_line", build_s3b_json_state(), "Vj"),
    ];
    for (name, start, keys) in cases {
        let state = type_keys(start, keys);
        let rows = state.nav.viewport_rows;
        let id = format!("seam/{name}");
        let geom = ViewportGeom::new(120, rows);
        let (grid, _) = render_seam_state(&state, geom, &tokens, ColorTier::TrueColor);
        assert_plate_golden(&format!("{id}.plate"), &id, &grid, &tokens);
        assert_matrix_clean(&id, &state, rows);
    }
}

fn build_folded_lock_state(cols: u16, rows: u16) -> SeamState {
    let mut old_lock = String::new();
    let mut new_lock = String::new();
    for i in 0..40 {
        old_lock.push_str(&format!("name = \"dep{i}\"\nversion = \"0.5.0\"\n"));
        new_lock.push_str(&format!("name = \"dep{i}\"\nversion = \"0.6.0\"\n"));
    }
    let files = vec![
        make_file_diff("Cargo.lock", &old_lock, &new_lock),
        make_file_diff(
            "Cargo.toml",
            "[workspace.package]\nversion = \"0.5.0\"\n",
            "[workspace.package]\nversion = \"0.6.0\"\n",
        ),
        make_file_diff(
            "crates/collet-diff/src/render.rs",
            "fn paint() {\n    paint_help_card(cols, rows, tokens, grid);\n}\n",
            "fn paint() {\n    paint_help_card(tokens, grid);\n}\n",
        ),
        make_file_diff(
            "web/package-lock.json",
            "{ \"version\": \"1\" }\n",
            "{ \"version\": \"2\" }\n",
        ),
    ];
    let doc = DocumentKind::Diff(DiffDocument::new("git diff HEAD~2", files));
    let mut state = SeamState::new(doc, SeamUiConfig::default(), false);
    state.nav.viewport_cols = cols;
    state.nav.viewport_rows = rows;
    state.start_review();
    state
}

#[test]
fn seam_s5_folded_lock_files_match_plates_and_pass_full_audit() {
    let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
    for (name, cols, rows) in [
        ("s5_folded_lock", 120, 30),
        ("s5_folded_lock_80x24", 80, 24),
    ] {
        let state = build_folded_lock_state(cols, rows);
        let (grid, _) = render_seam_state(
            &state,
            ViewportGeom::new(cols, rows),
            &tokens,
            ColorTier::TrueColor,
        );
        let id = format!("seam/{name}");
        assert_plate_golden(&format!("{id}.plate"), &id, &grid, &tokens);
        assert_matrix_clean(&id, &state, rows);
    }
}
