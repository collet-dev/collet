//! End-to-end reducer tests for the RFC-0014 cursor, motions, yanks, and click-to-place
//! (Issues #49–#51): keys in, OSC 52 payloads and painted cells out.
#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use collet_diff::hex::HexDocument;
use collet_diff::json_doc::JsonStreamDoc;
use collet_diff::{
    DiffDocument, DiffPane, DocumentKind, FocusPane, LocateFormat, PlainDocument, SeamAction,
    SeamEvent, SeamFrameMeta, SeamReducer, SeamState, SeamUiConfig, ViewMode,
    paint_seam_frame_with_meta, parse_generic_loc_lines, parse_unified_patch,
};
use collet_term::{ColorTier, PaletteId, SemanticTokens, SgrStyle};
use collet_tui::{
    CellGrid, InputEvent, KeyCode, KeyPress, Modifiers, MouseKind, Reducer, ViewportGeom,
    osc52_sequence,
};

const PATCH: &str = "\
diff --git a/src/one.rs b/src/one.rs
--- a/src/one.rs
+++ b/src/one.rs
@@ -10,4 +10,5 @@ fn one()
 fn one() {
-    let alpha = old(1);
+    let alpha = new(1);
+    let beta = 2;
     done();
 }
diff --git a/src/two.rs b/src/two.rs
--- a/src/two.rs
+++ b/src/two.rs
@@ -5,3 +5,2 @@
 keep
-gone
 tail
";

struct Seam {
    state: SeamState,
    actions: Vec<SeamAction>,
}

impl Seam {
    fn new(doc: DocumentKind, mode: ViewMode) -> Self {
        Self::with(doc, mode, None)
    }

    fn with(doc: DocumentKind, mode: ViewMode, locate: Option<LocateFormat>) -> Self {
        let cfg = SeamUiConfig {
            initial_mode: mode,
            hide_sidebar: true,
            pick_hunk: false,
            locate,
        };
        let mut s = Self {
            state: SeamState::new(doc, cfg, false),
            actions: Vec::new(),
        };
        s.event(InputEvent::Resize {
            cols: 120,
            rows: 20,
        });
        s
    }

    fn event(&mut self, ev: InputEvent) {
        let (next, actions) = SeamReducer::reduce(self.state.clone(), SeamEvent::Input(ev));
        self.state = next;
        self.actions = actions;
    }

    fn press(&mut self, key: KeyPress) {
        self.event(InputEvent::Key {
            code: key.code,
            mods: key.mods,
        });
    }

    fn keys(&mut self, text: &str) -> &mut Self {
        for c in text.chars() {
            self.press(match c {
                '\n' => KeyPress::plain(KeyCode::Enter),
                '\u{1b}' => KeyPress::plain(KeyCode::Escape),
                c if c.is_ascii_control() => {
                    KeyPress::ctrl(char::from(u8::try_from(c).expect("ascii") + 0x60))
                }
                c => KeyPress::char(c),
            });
        }
        self
    }

    fn at(&self) -> (u32, u32) {
        (self.state.cursor.row, self.state.cursor.col)
    }

    #[track_caller]
    fn yanks(&mut self, keys: &str, want: &str) {
        self.keys(keys);
        assert_eq!(
            self.actions,
            vec![SeamAction::YankOsc52(osc52_sequence(want))],
            "keys {keys:?}"
        );
    }

    fn mouse(&mut self, kind: MouseKind, col: u16, row: u16) {
        self.event(InputEvent::Mouse {
            kind,
            col,
            row,
            mods: Modifiers::NONE,
        });
    }

    fn paint(&self, tier: ColorTier) -> (CellGrid, SeamFrameMeta, SemanticTokens) {
        let geom = ViewportGeom::new(self.state.nav.viewport_cols, self.state.nav.viewport_rows);
        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
        let mut grid = CellGrid::new(geom.cols, geom.rows);
        let meta = paint_seam_frame_with_meta(&self.state, geom, &tokens, tier, &mut grid);
        (grid, meta, tokens)
    }

    /// Painted cursor cell `(col, row, glyph, style)`, if any.
    fn cursor_cell(&self, tier: ColorTier) -> Option<(u16, u16, String, SgrStyle)> {
        let (grid, meta, _) = self.paint(tier);
        let last = self.state.nav.viewport_rows - 1;
        let span = meta
            .hanko_spans
            .iter()
            .find(|h| h.row >= 2 && h.row < last)?;
        let cell = grid.get(span.start_col, span.row)?;
        let glyph = grid.cell_str(cell).to_string();
        Some((span.start_col, span.row, glyph, cell.style))
    }
}

fn plain(text: &str) -> DocumentKind {
    let lines = text.lines().map(|l| l.as_bytes().to_vec()).collect();
    DocumentKind::PlainText(PlainDocument::new("notes.rs", lines, false))
}

fn diff() -> DocumentKind {
    DocumentKind::Diff(DiffDocument::new(
        "test",
        parse_unified_patch(PATCH.as_bytes()),
    ))
}

const CODE: &str =
    "fn main() {\n    let msg = \"hi there\";\n    call(msg, [1, 2]);\n}\n\nfn tail() {}";

#[test]
fn counts_motions_and_sticky_columns() {
    let mut s = Seam::new(plain(CODE), ViewMode::Unified);
    assert_eq!(s.keys("2j").at(), (2, 0));
    assert_eq!(s.keys("$").at(), (2, 21));
    assert_eq!(s.keys("j").at(), (3, 0));
    assert_eq!(s.keys("k").at(), (2, 21));
    assert_eq!(s.keys("0").at(), (2, 0));
    assert_eq!(s.keys("^").at(), (2, 4));
    assert_eq!(s.keys("w").at(), (2, 8));
    assert_eq!(s.keys("f,").at(), (2, 12));
    assert_eq!(s.keys(";").at(), (2, 16));
    assert_eq!(s.keys(",").at(), (2, 12));
    assert_eq!(s.keys("gg").at(), (0, 10));
    assert_eq!(s.keys("G").at(), (5, 11));
    assert_eq!(s.keys("3G").at(), (2, 12));
    assert_eq!(s.keys("0%").at(), (2, 20));
    assert_eq!(s.keys("{").at(), (0, 0));
    assert_eq!(s.keys("}").at(), (4, 0));
    // `10j` clamps; a pending count is discarded by Esc without moving.
    assert_eq!(s.keys("gg10j").at().0, 5);
    assert_eq!(s.keys("gg3\u{1b}j").at().0, 1);
}

#[test]
fn operator_yanks_text_objects_and_counts() {
    let mut s = Seam::new(plain(CODE), ViewMode::Unified);
    s.yanks("yy", "fn main() {");
    s.yanks(
        "j2yy",
        "    let msg = \"hi there\";\n    call(msg, [1, 2]);",
    );
    s.yanks("fmyw", "msg ");
    assert_eq!(s.at(), (1, 8));
    s.yanks("yiw", "msg");
    s.yanks("y2w", "msg = ");
    s.yanks("y$", "msg = \"hi there\";");
    s.yanks("fhyi\"", "hi there");
    s.yanks("ya\"", "\"hi there\"");
    s.yanks("jf1yi[", "1, 2");
    s.yanks("ya(", "(msg, [1, 2])");
    s.yanks("yi{", "    let msg = \"hi there\";\n    call(msg, [1, 2]);");
    s.yanks("Gyip", "fn tail() {}");
    s.yanks("ggyG", CODE);
    // Non-motions cancel the operator and never run their own action.
    s.keys("yq");
    assert!(s.actions.is_empty());
    assert!(s.state.nav.pending_yank.is_none());
    s.keys("yi\"");
    assert!(s.actions.is_empty(), "no quotes on line 1");
}

#[test]
fn visual_modes_switch_swap_yank_and_unwind() {
    let mut s = Seam::new(plain(CODE), ViewMode::Unified);
    s.yanks("jwvey", "let");
    assert_eq!(s.at(), (1, 4), "yank returns to the start of the selection");
    s.yanks("ve\n", "let");
    s.yanks("vjy", "let msg = \"hi there\";\n    c");
    s.yanks("ggVjy", "fn main() {\n    let msg = \"hi there\";");
    // `v` then `V` widens in place; `o` swaps ends without changing the text.
    s.yanks("jvVy", "    let msg = \"hi there\";");
    s.yanks("0wveoy", "let");
    s.yanks("viwy", "let");
    s.yanks("f\"lvi\"y", "hi there");
    s.keys("v2");
    // Esc order: pending count, selection, then nothing left to unwind.
    s.keys("\u{1b}");
    assert!(s.state.selection.visual.is_some());
    s.keys("\u{1b}");
    assert!(s.state.selection.visual.is_none());
    s.keys("\u{1b}");
    assert!(s.actions.is_empty());
}

#[test]
fn search_lands_on_the_match_and_steps_from_the_cursor() {
    let mut s = Seam::new(plain(CODE), ViewMode::Unified);
    assert_eq!(s.keys("/msg\n").at(), (1, 8));
    assert_eq!(s.keys("n").at(), (2, 9));
    assert_eq!(s.keys("N").at(), (1, 8));
    s.keys("\u{1b}");
    assert_eq!(s.keys("*").at(), (2, 9));
    assert_eq!(s.keys("n").at(), (1, 8));
    s.keys("\u{1b}j#");
    assert_eq!(s.at().0, 1, "backward word search from row 2");
    assert_eq!(s.state.search.query(), "msg");
}

#[test]
fn split_panes_yank_only_their_own_side_and_survive_layout_changes() {
    let mut s = Seam::new(diff(), ViewMode::Split);
    // Rows: 0 path, 1 hunk, 2 `fn one`, 3 old/new alpha, 4 filler/beta, 5 done, 6 `}`.
    s.keys("3j");
    s.yanks("yy", "    let alpha = new(1);");
    s.yanks("Vjy", "    let alpha = new(1);\n    let beta = 2;");
    s.keys("\u{17}h");
    assert_eq!(s.state.cursor.active_pane, DiffPane::Left);
    s.yanks("yy", "    let alpha = old(1);");
    s.yanks("V2jy", "    let alpha = old(1);\n    done();");
    // Split -> unified keeps the cursor on the same line of code.
    s.keys("s");
    s.yanks("yy", "    let alpha = old(1);");
    s.keys("jj");
    s.yanks("yy", "    let beta = 2;");
    s.keys("s");
    assert_eq!(s.state.cursor.active_pane, DiffPane::Right);
    s.yanks("yy", "    let beta = 2;");
    s.event(InputEvent::Resize { cols: 70, rows: 20 });
    s.yanks("yy", "    let beta = 2;");
}

#[test]
fn diff_locations_point_at_the_exact_new_file_position() {
    let locate = |keys: &str| {
        let mut s = Seam::with(diff(), ViewMode::Unified, Some(LocateFormat::Text));
        s.keys(keys).keys("\n");
        match s.actions.first() {
            Some(SeamAction::LocateStdout(loc)) => loc.clone(),
            other => panic!("expected a location, got {other:?}"),
        }
    };
    assert_eq!(locate(""), "src/one.rs:10:1\n");
    assert_eq!(locate("jjw"), "src/one.rs:10:4\n");
    // The deleted line maps to the line that replaced it.
    assert_eq!(locate("3jw"), "src/one.rs:11:1\n");
    assert_eq!(locate("4jw"), "src/one.rs:11:5\n");
    assert_eq!(locate("5jww"), "src/one.rs:12:9\n");
    assert_eq!(locate("J"), "src/two.rs:5:1\n");
    // `<N>G` is a line of the current file, not a row of the diff.
    assert_eq!(locate("13G"), "src/one.rs:13:1\n");

    let mut s = Seam::new(diff(), ViewMode::Unified);
    s.yanks("4jY", "src/one.rs:11");
    s.yanks("wgf", "src/one.rs:11:5");
}

#[test]
fn hunk_yank_and_marks_follow_the_cursor_file() {
    let mut s = Seam::new(diff(), ViewMode::Unified);
    s.keys("Jyh");
    let Some(SeamAction::YankOsc52(seq)) = s.actions.first() else {
        panic!("expected yank");
    };
    let one = "--- a/src/two.rs\n+++ b/src/two.rs\n@@ -5,3 +5,2 @@\n keep\n-gone\n tail\n";
    assert_eq!(seq, &osc52_sequence(one));
}

#[test]
fn click_places_the_cursor_and_the_painted_cell_matches() {
    for mode in [ViewMode::Split, ViewMode::Unified] {
        let mut s = Seam::new(diff(), mode);
        s.keys("4j5l");
        let (x, y, glyph, _) = s.cursor_cell(ColorTier::TrueColor).expect("cursor");
        assert_eq!(glyph, "e");
        let at = s.at();
        s.keys("gg0");
        s.mouse(MouseKind::LeftDown, x, y);
        s.mouse(MouseKind::LeftUp, x, y);
        assert_eq!(s.at(), at, "{mode:?}");
        assert!(s.actions.is_empty());
        // Clicking past the end of a line lands on its last character.
        s.mouse(MouseKind::LeftDown, 118, y);
        s.mouse(MouseKind::LeftUp, 118, y);
        assert_eq!(
            s.cursor_cell(ColorTier::TrueColor).map(|c| c.2).as_deref(),
            Some(";")
        );
    }
    let mut s = Seam::new(diff(), ViewMode::Split);
    s.mouse(MouseKind::LeftDown, 20, 5);
    s.mouse(MouseKind::LeftUp, 20, 5);
    assert_eq!(s.state.cursor.active_pane, DiffPane::Left);
}

#[test]
fn wide_and_combining_glyphs_pan_and_map_to_real_cells() {
    let long = format!("ab漢字e\u{301}z{}END", "x".repeat(200));
    let mut s = Seam::new(plain(&long), ViewMode::Unified);
    let glyph = |s: &Seam| s.cursor_cell(ColorTier::TrueColor).expect("cursor").2;
    s.keys("2l");
    assert_eq!(glyph(&s), "漢");
    s.keys("l");
    assert_eq!(glyph(&s), "字");
    s.keys("ll");
    assert_eq!(glyph(&s), "z", "combining marks are not separate stops");
    s.keys("$");
    assert_eq!(glyph(&s), "D");
    assert!(s.state.nav.h_scroll > 0);
    s.keys("0");
    assert_eq!((glyph(&s).as_str(), s.state.nav.h_scroll), ("a", 0));
}

#[test]
fn viewport_commands_move_view_and_cursor() {
    let text = (1..=200).map(|n| format!("line {n}\n")).collect::<String>();
    let mut s = Seam::new(plain(&text), ViewMode::Unified);
    // 20 rows - masthead, hairline, footer = 17 body rows.
    assert_eq!(s.keys("L").at().0, 16);
    assert_eq!(s.keys("M").at().0, 8);
    assert_eq!(s.keys("3H").at().0, 2);
    s.keys("100Gzt");
    assert_eq!((s.at().0, s.state.nav.scroll_top), (99, 99));
    s.keys("zz");
    assert_eq!(s.state.nav.scroll_top, 91);
    s.keys("zb");
    assert_eq!(s.state.nav.scroll_top, 83);
    s.keys("\u{4}");
    assert_eq!((s.at().0, s.state.nav.scroll_top), (107, 91));
    s.mouse(MouseKind::ScrollDown, 5, 5);
    assert_eq!((s.at().0, s.state.nav.scroll_top), (107, 94));
    for _ in 0..10 {
        s.mouse(MouseKind::ScrollDown, 5, 5);
    }
    assert_eq!(
        s.at().0,
        s.state.nav.scroll_top,
        "the wheel drags the cursor along"
    );
}

fn json() -> DocumentKind {
    let rows: Vec<String> = (0..40)
        .map(|i| format!("{{\"id\":{i},\"name\":\"n{i}\",\"ok\":true}}"))
        .collect();
    let text = format!("[{}]", rows.join(","));
    DocumentKind::JsonStream(JsonStreamDoc::parse("rows.json", text.as_bytes()).expect("json"))
}

fn hex() -> DocumentKind {
    let mut bytes = b"\x7fELF hello".to_vec();
    bytes.extend_from_slice(&[0; 256]);
    bytes.extend_from_slice(b"after the gap, more ascii text to walk over");
    DocumentKind::Hex(HexDocument::new("a.bin", bytes))
}

fn locations() -> DocumentKind {
    let text = "src/a.rs:3:7: first hit\nsrc/a.rs:9:1: second hit\nsrc/bb.rs:12:4: third\n";
    DocumentKind::Locations(parse_generic_loc_lines("rg", text.as_bytes()))
}

#[test]
fn no_color_keeps_cursor_and_selection_distinguishable() {
    let mut s = Seam::new(plain(CODE), ViewMode::Unified);
    let (.., style) = s.cursor_cell(ColorTier::NoColor).expect("cursor");
    assert!(style.reverse);
    s.keys("ve");
    let (x, y, _, style) = s.cursor_cell(ColorTier::NoColor).expect("cursor");
    assert!(!style.reverse && style.underline);
    let (grid, ..) = s.paint(ColorTier::NoColor);
    assert!(grid.get(x - 1, y).expect("selected").style.reverse);
}

/// Laws M-I / C-V under fire: any key and mouse soup keeps the cursor in bounds, on screen,
/// and never panics, for every document kind.
#[test]
fn random_input_keeps_the_cursor_in_bounds_and_visible() {
    const KEYS: &str = "hjklwbeWBE0^$fFtT;,%{}HMLggGG123yvVoiazzztzbza*#nN]c[c]f[f\"([pJKs \
        \u{4}\u{15}\u{6}\u{2}\u{17}\u{17}\u{1b}\u{1b}/a\ngtgbgeYyh";
    let keys: Vec<char> = KEYS.chars().collect();
    let docs = [
        (diff(), ViewMode::Split),
        (diff(), ViewMode::Unified),
        (plain(CODE), ViewMode::Unified),
        (json(), ViewMode::Unified),
        (hex(), ViewMode::Unified),
        (locations(), ViewMode::Unified),
        (plain(""), ViewMode::Unified),
    ];
    std::thread::scope(|scope| {
        for (salt, (doc, mode)) in (1u64..).zip(docs) {
            let keys = &keys;
            scope.spawn(move || fuzz(&doc, mode, keys, salt));
        }
    });
}

fn fuzz(doc: &DocumentKind, mode: ViewMode, keys: &[char], salt: u64) {
    let mut seed = salt.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut next = |n: u16| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        u16::try_from((seed >> 33) % u64::from(n)).expect("fits")
    };
    for _ in 0..6 {
        let mut s = Seam::new(doc.clone(), mode);
        for _ in 0..300 {
            match next(20) {
                0 => {
                    let (cols, rows) =
                        [(48, 12), (80, 24), (100, 9), (180, 40)][usize::from(next(4))];
                    s.event(InputEvent::Resize { cols, rows });
                }
                1 | 2 => {
                    let (x, y) = (next(180), next(40));
                    s.mouse(MouseKind::LeftDown, x, y);
                    s.mouse(MouseKind::LeftUp, x, y);
                }
                3 => s.mouse(MouseKind::ScrollDown, 1, 5),
                4 => s.mouse(MouseKind::ScrollUp, 1, 5),
                _ => {
                    let len = u16::try_from(keys.len()).expect("fits");
                    s.keys(&keys[usize::from(next(len))].to_string());
                }
            }
            assert_cursor_visible(&s);
        }
    }
}

#[track_caller]
fn assert_cursor_visible(s: &Seam) {
    let total = s.state.vidx.total_rows(s.state.effective_mode());
    assert!(s.at().0 < total.max(1), "row {} of {total}", s.at().0);
    if total == 0 || s.state.ui.focus_pane == FocusPane::Sidebar {
        return;
    }
    assert!(
        s.cursor_cell(ColorTier::TrueColor).is_some(),
        "cursor {:?} not painted; {:?}",
        s.at(),
        s.state.nav,
    );
}
