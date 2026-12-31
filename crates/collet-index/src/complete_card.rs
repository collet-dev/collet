//! Pure Sanzo Wada `R1a` rounded `CellGrid` completion popup card (`SurfaceMode::InlineDrawer`,
//! RFC-0006 §3.3 & §4.3, Issue #30).
//!
//! Shared between `bins/libstride` (live `Tab` completion popup) and `tests/look_plates`
//! (`r1a_tab_popup.plate` + `FrameAuditor` multi-palette/multi-width sweeps).
//! Locked at `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle, TermColor, display_width_sanitized, sanitize};
use collet_tui::{CellGrid, CutMode, KeyChord, KeycapPlan, cut, fit_keycap_rail};

use crate::complete::{CompletionItem, CompletionKind};
use crate::prompt::PromptInputs;
use crate::prompt_grid::{PromptGridMeta, render_prompt_grid};

const CARD_KEYCHORDS: [KeyChord<'static>; 4] = [
    KeyChord {
        key: "Tab",
        label: "next",
        short_label: None,
        rank: 0,
    },
    KeyChord {
        key: "S-Tab",
        label: "previous",
        short_label: Some("prev"),
        rank: 1,
    },
    KeyChord {
        key: "↵",
        label: "insert",
        short_label: Some("ok"),
        rank: 0,
    },
    KeyChord {
        key: "Esc",
        label: "close",
        short_label: Some("esc"),
        rank: 0,
    },
];

/// Rendering parameters for [`render_completion_card`] (`7` fields <= 12).
#[derive(Debug, Clone, Copy)]
pub struct CompletionCardOpts<'a> {
    /// What is listed, in bold: `commands` or `completions`.
    pub title: &'a str,
    /// What it is listed for, after the title: `matching gau` or `· cargo test`.
    pub subtitle: &'a str,
    pub matched_prefix: &'a str,
    pub items: &'a [CompletionItem],
    pub selected: usize,
    pub max_cols: u16,
    pub max_visible: u16,
}

/// Render an `R1a` rounded `CellGrid` completion card on `planes.surface`
/// (`width <= min(96, max_cols - 2)`), returning `(grid, footer_keycap_row)`.
#[must_use]
pub fn render_completion_card(
    opts: &CompletionCardOpts<'_>,
    tokens: &SemanticTokens,
) -> (CellGrid, u16) {
    let card_w = opts.max_cols.saturating_sub(2).clamp(32, 94);
    let max_vis = usize::from(opts.max_visible.clamp(1, 8));
    let vis_count = opts.items.len().min(max_vis).max(1);
    let card_h = u16::try_from(vis_count.saturating_add(4)).unwrap_or(12);

    let surface = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.surface);
    let mut grid = CellGrid::new(card_w, card_h);
    grid.clear(surface);

    paint_top_border(&mut grid, opts, tokens);
    paint_side_borders(&mut grid, card_h, tokens);

    // The name column is as wide as the longest name, so long branch names stay apart, but
    // takes no more than half the card. Every item counts, so scrolling does not move it.
    let widest = opts
        .items
        .iter()
        .map(|i| display_width_sanitized(&i.display));
    let widest = u16::try_from(widest.max().unwrap_or(0)).unwrap_or(u16::MAX);
    let label_budget = (card_w / 4).clamp(14, 22).max(widest.min(card_w / 2));
    let scroll = compute_scroll(opts.selected, vis_count, opts.items.len());
    for slot in 0..vis_count {
        let idx = scroll.saturating_add(slot);
        let row = u16::try_from(slot.saturating_add(1)).unwrap_or(1);
        if let Some(item) = opts.items.get(idx) {
            paint_candidate_row(
                &mut grid,
                row,
                item,
                label_budget,
                idx == opts.selected,
                opts.matched_prefix,
                tokens,
            );
        }
    }

    paint_footer_divider(&mut grid, card_h.saturating_sub(3), tokens);
    let footer_row = card_h.saturating_sub(2);
    paint_card_footer(&mut grid, footer_row, tokens);
    paint_bottom_border(&mut grid, card_h.saturating_sub(1), tokens);

    (grid, footer_row)
}

/// Composite a full `R1a` prompt + Insert command line + 1-row gap + rounded Tab popup card
/// onto a `cols × rows` [`CellGrid`] for `.plate` golden verification (`FrameAuditor`).
#[must_use]
pub fn render_tab_popup_plate(
    cols: u16,
    rows: u16,
    prompt_inp: &PromptInputs,
    cmd_line: &str,
    opts: &CompletionCardOpts<'_>,
    tokens: &SemanticTokens,
) -> (CellGrid, PromptGridMeta, u16) {
    let width = cols.max(48);
    let (mut grid, pmeta) =
        render_prompt_grid(width, rows.max(12), prompt_inp, tokens, Some(cmd_line));
    let mut card_opts = *opts;
    card_opts.max_cols = width;
    let (card, rel_keycap_row) = render_completion_card(&card_opts, tokens);

    let card_x: u16 = if width >= 60 {
        4
    } else if width >= 54 {
        2
    } else {
        1
    };
    let card_y = pmeta.caret_row.saturating_add(2);
    blit_card(&mut grid, &card, card_x, card_y);

    let abs_keycap_row = card_y.saturating_add(rel_keycap_row);
    (grid, pmeta, abs_keycap_row)
}

fn blit_card(dst: &mut CellGrid, src: &CellGrid, ox: u16, oy: u16) {
    for r in 0..src.rows() {
        let dy = oy.saturating_add(r);
        if dy >= dst.rows() {
            break;
        }
        for c in 0..src.cols() {
            let dx = ox.saturating_add(c);
            if dx >= dst.cols() {
                break;
            }
            if let Some(cell) = src.get(c, r) {
                dst.set(dx, dy, src.cell_str(cell), cell.style);
            }
        }
    }
}

fn compute_scroll(selected: usize, vis: usize, total: usize) -> usize {
    if total <= vis || selected < vis {
        return 0;
    }
    selected
        .saturating_add(1)
        .saturating_sub(vis)
        .min(total.saturating_sub(vis))
}

fn paint_top_border(grid: &mut CellGrid, opts: &CompletionCardOpts<'_>, tokens: &SemanticTokens) {
    let w = grid.cols();
    let bg = tokens.planes.surface;
    let border_st = SgrStyle::fg(tokens.inks.border).with_bg(bg);
    let title_st = SgrStyle::fg(tokens.inks.ink).with_bg(bg).with_bold();
    let cmd_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let cnt_st = SgrStyle::fg(tokens.inks.secondary).with_bg(bg);

    let mut x = grid.put_str(0, 0, w, "╭─ ", border_st);
    let title = sanitize(opts.title);
    x = x.saturating_add(grid.put_str(x, 0, w.saturating_sub(x), &title, title_st));

    let total = opts.items.len();
    let sel_1 = opts.selected.saturating_add(1).min(total.max(1));
    let count_txt = format!(" {sel_1} / {total} ");
    let count_w = u16::try_from(display_width_sanitized(&count_txt)).unwrap_or(0);
    let right_start = w.saturating_sub(1).saturating_sub(count_w);

    let clean_sub = sanitize(opts.subtitle);
    if !clean_sub.is_empty() {
        let sub = format!(" {clean_sub} ");
        let sub_w = u16::try_from(display_width_sanitized(&sub)).unwrap_or(0);
        if x.saturating_add(sub_w).saturating_add(2) < right_start {
            x = x.saturating_add(grid.put_str(x, 0, sub_w, &sub, cmd_st));
        }
    }

    while x < right_start {
        grid.set(x, 0, "─", border_st);
        x = x.saturating_add(1);
    }
    if right_start < w.saturating_sub(1) {
        grid.put_str(right_start, 0, count_w, &count_txt, cnt_st);
    }
    grid.set(w.saturating_sub(1), 0, "╮", border_st);
}

fn paint_side_borders(grid: &mut CellGrid, card_h: u16, tokens: &SemanticTokens) {
    let w = grid.cols();
    let border_st = SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.surface);
    for r in 1..card_h.saturating_sub(1) {
        grid.set(0, r, "│", border_st);
        grid.set(w.saturating_sub(1), r, "│", border_st);
    }
}

fn paint_footer_divider(grid: &mut CellGrid, row: u16, tokens: &SemanticTokens) {
    let w = grid.cols();
    let border_st = SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.surface);
    grid.set(0, row, "├", border_st);
    for x in 1..w.saturating_sub(1) {
        grid.set(x, row, "─", border_st);
    }
    grid.set(w.saturating_sub(1), row, "┤", border_st);
}

fn paint_bottom_border(grid: &mut CellGrid, row: u16, tokens: &SemanticTokens) {
    let w = grid.cols();
    let border_st = SgrStyle::fg(tokens.inks.border).with_bg(tokens.planes.surface);
    grid.set(0, row, "╰", border_st);
    for x in 1..w.saturating_sub(1) {
        grid.set(x, row, "─", border_st);
    }
    grid.set(w.saturating_sub(1), row, "╯", border_st);
}

fn paint_candidate_row(
    grid: &mut CellGrid,
    row: u16,
    item: &CompletionItem,
    label_budget: u16,
    is_sel: bool,
    matched_prefix: &str,
    tokens: &SemanticTokens,
) {
    let w = grid.cols();
    let bg = if is_sel {
        tokens.planes.selection
    } else {
        tokens.planes.surface
    };
    let fill = SgrStyle::fg(tokens.inks.ink).with_bg(bg);
    // Inset selection wash and ▌ rail by 1 col from left/right box borders (│ ▌ --nocapture).
    for x in 2..w.saturating_sub(2) {
        grid.set(x, row, " ", fill);
    }
    if is_sel {
        grid.set(2, row, "▌", SgrStyle::fg(tokens.accents.focus).with_bg(bg));
    }

    let inner_end = w.saturating_sub(3);
    let label_budget = label_budget.min(inner_end.saturating_sub(5));
    let label_clean = sanitize(&item.display);
    let label_fit = cut::fit(CutMode::Back, usize::from(label_budget), &label_clean);
    // Matched letters are bold and underlined, so they also show without colour.
    let hi_st = SgrStyle::fg(tokens.inks.ink)
        .with_bg(bg)
        .with_bold()
        .with_underline();
    let rest_st = if is_sel {
        SgrStyle::fg(tokens.inks.ink).with_bg(bg)
    } else {
        SgrStyle::fg(tokens.inks.secondary).with_bg(bg)
    };
    let label_end = 4u16.saturating_add(label_budget);
    let mut lx: u16 = 4;
    for (text, hit) in matched_runs(&label_fit, matched_prefix) {
        let st = if hit { hi_st } else { rest_st };
        lx = lx.saturating_add(grid.put_str(lx, row, label_end.saturating_sub(lx), &text, st));
    }

    let desc_st = if is_sel {
        SgrStyle::fg(tokens.inks.ink).with_bg(bg)
    } else {
        SgrStyle::fg(tokens.inks.muted).with_bg(bg)
    };
    let kind_col = label_end.saturating_add(2);
    if let Some((place, status)) = item.desc.split_once('\t') {
        // A command: where it lives, then whether it has been run (no kind tag needed).
        let place_w = inner_end.saturating_sub(kind_col).min(PLACE_COL_WIDTH);
        let place_fit = cut::fit_front(usize::from(place_w), place);
        grid.put_str(kind_col, row, place_w, &place_fit, desc_st);
        let status_col = kind_col.saturating_add(place_w).saturating_add(2);
        if status_col < inner_end {
            let status_w = inner_end.saturating_sub(status_col);
            let status_fit = cut::fit_back(usize::from(status_w), status);
            grid.put_str(status_col, row, status_w, &status_fit, desc_st);
        }
    } else if kind_col.saturating_add(5) < inner_end {
        let (ktag, kcolor) = kind_tag_and_color(item.kind, tokens);
        grid.put_str(kind_col, row, 4, ktag, SgrStyle::fg(kcolor).with_bg(bg));
        let desc_col = kind_col.saturating_add(6);
        if desc_col < inner_end && !item.desc.is_empty() {
            let desc_w = inner_end.saturating_sub(desc_col);
            let desc_fit = cut::fit_back(usize::from(desc_w), &item.desc);
            grid.put_str(desc_col, row, desc_w, &desc_fit, desc_st);
        }
    }
}

/// Width of the "where it lives" column of a command row.
const PLACE_COL_WIDTH: u16 = 22;

/// Split `label` into runs of matched and unmatched text for the letters of `typed`, taken
/// in order (`gau` marks `ga` and `u` in `gawkbug`). Nothing is marked unless every letter
/// of `typed` is found, so a path prefix such as `src/ma` never marks stray letters.
fn matched_runs(label: &str, typed: &str) -> Vec<(String, bool)> {
    let needle = typed.trim_start_matches(['"', '\'']);
    let mut runs: Vec<(String, bool)> = Vec::new();
    let mut wanted = needle.chars().peekable();
    for ch in label.chars() {
        let hit = wanted
            .next_if(|want| want.eq_ignore_ascii_case(&ch))
            .is_some();
        match runs.last_mut() {
            Some((text, last_hit)) if *last_hit == hit => text.push(ch),
            _ => runs.push((ch.to_string(), hit)),
        }
    }
    if wanted.peek().is_some() {
        return vec![(label.to_string(), false)];
    }
    runs
}

const fn kind_tag_and_color(
    kind: CompletionKind,
    tokens: &SemanticTokens,
) -> (&'static str, TermColor) {
    match kind {
        CompletionKind::Flag => ("flag", tokens.accents.info),
        CompletionKind::Subcommand => ("sub ", tokens.accents.warn),
        CompletionKind::Path => ("path", tokens.accents.info),
        CompletionKind::Dir => ("dir ", tokens.accents.ok),
        CompletionKind::GitRef => ("git ", tokens.accents.warn),
        CompletionKind::Command => ("cmd ", tokens.accents.ok),
        CompletionKind::Builtin => ("bltn", tokens.accents.ok),
        CompletionKind::EnvVar => ("env ", tokens.accents.warn),
        CompletionKind::Custom => ("comp", tokens.accents.info),
    }
}

fn paint_card_footer(grid: &mut CellGrid, row: u16, tokens: &SemanticTokens) -> KeycapPlan {
    let w = grid.cols();
    let bg = tokens.planes.surface;
    let usable = w.saturating_sub(4);
    let plan = fit_keycap_rail(usable, 0, &CARD_KEYCHORDS, 0);

    let chip_st = SgrStyle::fg(tokens.accents.focus)
        .with_bg(tokens.planes.raised)
        .with_bold();
    let lbl_st = SgrStyle::fg(tokens.inks.muted).with_bg(bg);
    let mut x: u16 = 2;
    for (pos, kept) in plan.kept.iter().enumerate() {
        if pos > 0 {
            x = x.saturating_add(2);
        }
        let Some(chord) = CARD_KEYCHORDS.get(kept.index) else {
            continue;
        };
        let label = if kept.use_short {
            chord.short_label.unwrap_or(chord.label)
        } else {
            chord.label
        };
        let chip = format!(" {} ", chord.key);
        let cw = u16::try_from(display_width_sanitized(&chip)).unwrap_or(0);
        x = x.saturating_add(grid.put_str(x, row, cw, &chip, chip_st));
        let lbl = format!(" {label}");
        let lw = u16::try_from(display_width_sanitized(&lbl)).unwrap_or(0);
        x = x.saturating_add(grid.put_str(x, row, lw, &lbl, lbl_st));
    }
    plan
}

#[cfg(test)]
mod tests {
    use collet_term::PaletteId;

    use super::*;

    fn row_text(grid: &CellGrid, row: u16) -> String {
        (0..grid.cols())
            .filter_map(|col| grid.get(col, row))
            .map(|cell| grid.cell_str(cell))
            .collect()
    }

    fn underlined(grid: &CellGrid, row: u16) -> String {
        (0..grid.cols())
            .filter_map(|col| grid.get(col, row))
            .filter(|cell| cell.style.underline && cell.style.bold)
            .map(|cell| grid.cell_str(cell))
            .collect()
    }

    fn command(name: &str, desc: &str) -> CompletionItem {
        CompletionItem {
            insert: name.to_string(),
            display: name.to_string(),
            desc: desc.to_string(),
            kind: CompletionKind::Command,
            score: 0,
        }
    }

    #[test]
    fn command_card_shows_where_a_command_lives_and_whether_it_was_run() {
        let tokens = SemanticTokens::for_palette(PaletteId::ColletDark);
        let items = [
            command("gauge", "~/.local/bin\tnot run yet"),
            command("gawkbug", "/usr/bin\tran 2 times, 3 weeks ago"),
            command("gapplication", "/usr/bin\t"),
        ];
        let opts = CompletionCardOpts {
            title: "commands",
            subtitle: "matching gau",
            matched_prefix: "gau",
            items: &items,
            selected: 0,
            max_cols: 120,
            max_visible: 8,
        };
        let (grid, footer_row) = render_completion_card(&opts, &tokens);
        assert!(grid.is_well_formed());
        // Title, three candidates directly below it, divider, keys, bottom border.
        assert_eq!((grid.cols(), grid.rows(), footer_row), (94, 7, 5));

        let title = row_text(&grid, 0);
        assert!(title.starts_with("╭─ commands matching gau ─"), "{title}");
        assert!(title.ends_with(" 1 / 3 ╮"), "{title}");

        let first = row_text(&grid, 1);
        assert!(first.starts_with("│ ▌ gauge "), "{first}");
        assert_eq!(
            first.find("~/.local/bin"),
            first.find("gauge").map(|x| x + 24)
        );
        assert!(first.contains("not run yet"), "{first}");
        let second = row_text(&grid, 2);
        assert!(second.contains("/usr/bin "), "{second}");
        assert!(second.contains("ran 2 times, 3 weeks ago"), "{second}");
        // No kind tag column: every row here is a command.
        assert!(!first.contains("cmd") && !second.contains("cmd"));

        // Matched letters are marked in order, without relying on colour.
        assert_eq!(underlined(&grid, 1), "gau");
        assert_eq!(underlined(&grid, 2), "gau");
        assert_eq!(matched_runs("gawkbug", "gau").len(), 4);
        // `gapplication` lacks a `u`: a partial match marks nothing.
        assert_eq!(underlined(&grid, 3), "");

        let keys = row_text(&grid, footer_row);
        for label in ["Tab  next", "S-Tab  previous", "↵  insert", "Esc  close"] {
            assert!(keys.contains(label), "{keys}");
        }
    }

    #[test]
    fn narrow_card_drops_the_history_column_before_the_place() {
        let tokens = SemanticTokens::for_palette(PaletteId::ColletDark);
        let items = [command(
            "explorer.exe",
            "/mnt/c/Users/someone/AppData/Local/Microsoft/WindowsApps\tnot run yet",
        )];
        let opts = CompletionCardOpts {
            title: "commands",
            subtitle: "matching expl",
            matched_prefix: "expl",
            items: &items,
            selected: 0,
            max_cols: 40,
            max_visible: 8,
        };
        let (grid, _) = render_completion_card(&opts, &tokens);
        assert!(grid.is_well_formed());
        let row = row_text(&grid, 1);
        // The end of a long directory is the informative part, so the front is cut.
        assert!(row.contains("…") && row.contains("WindowsApps"), "{row}");
        assert!(!row.contains("not run"), "{row}");
        assert_eq!(row.chars().count(), usize::from(grid.cols()));
    }

    #[test]
    fn long_names_get_a_wider_column_so_they_can_be_told_apart() {
        let tokens = SemanticTokens::for_palette(PaletteId::ColletDark);
        let branch = |name: &str| CompletionItem {
            insert: name.to_string(),
            display: name.to_string(),
            desc: "branch".to_string(),
            kind: CompletionKind::GitRef,
            score: 0,
        };
        let items = [
            branch("worktree-agent-a06ef7c2e30398cff9"),
            branch("worktree-agent-a7553c2e30398cff9"),
            branch("main"),
        ];
        let opts = CompletionCardOpts {
            title: "completions",
            subtitle: "· git",
            matched_prefix: "wor",
            items: &items,
            selected: 0,
            max_cols: 96,
            max_visible: 8,
        };
        let (grid, _) = render_completion_card(&opts, &tokens);
        assert!(grid.is_well_formed());
        assert!(row_text(&grid, 1).contains("worktree-agent-a06ef7c2e30398cff9  git"));
        assert!(row_text(&grid, 2).contains("worktree-agent-a7553c2e30398cff9   git"));
        // The kind column stays aligned on the short row.
        let col = |r: u16| {
            row_text(&grid, r)
                .find("git ")
                .map(|b| row_text(&grid, r)[..b].chars().count())
        };
        assert_eq!(col(1), col(3));

        // Half the card is the limit; beyond it the name is cut as before.
        let narrow = CompletionCardOpts {
            max_cols: 44,
            ..opts
        };
        let (grid, _) = render_completion_card(&narrow, &tokens);
        assert!(grid.is_well_formed());
        assert!(row_text(&grid, 1).contains('…'), "{}", row_text(&grid, 1));
    }
}
