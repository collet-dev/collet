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
        label: "cycle",
        short_label: Some("next"),
        rank: 0,
    },
    KeyChord {
        key: "S-Tab",
        label: "prev",
        short_label: Some("prv"),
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
        label: "dismiss",
        short_label: Some("esc"),
        rank: 0,
    },
];

/// Rendering parameters for [`render_completion_card`] (`7` fields <= 12).
#[derive(Debug, Clone, Copy)]
pub struct CompletionCardOpts<'a> {
    pub cmd_label: &'a str,
    pub matched_prefix: &'a str,
    pub items: &'a [CompletionItem],
    pub selected: usize,
    pub source_hint: &'a str,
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
    let card_h = u16::try_from(vis_count.saturating_add(5)).unwrap_or(13);

    let surface = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.surface);
    let mut grid = CellGrid::new(card_w, card_h);
    grid.clear(surface);

    paint_top_border(&mut grid, opts, tokens);
    paint_side_borders(&mut grid, card_h, tokens);

    let scroll = compute_scroll(opts.selected, vis_count, opts.items.len());
    for slot in 0..vis_count {
        let idx = scroll.saturating_add(slot);
        let row = u16::try_from(slot.saturating_add(2)).unwrap_or(2);
        if let Some(item) = opts.items.get(idx) {
            paint_candidate_row(
                &mut grid,
                row,
                item,
                idx == opts.selected,
                opts.matched_prefix,
                tokens,
            );
        }
    }

    paint_footer_divider(&mut grid, card_h.saturating_sub(3), tokens);
    let footer_row = card_h.saturating_sub(2);
    paint_card_footer(&mut grid, footer_row, opts.source_hint, tokens);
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
    x = x.saturating_add(grid.put_str(x, 0, w.saturating_sub(x), "completions", title_st));

    let total = opts.items.len();
    let sel_1 = opts.selected.saturating_add(1).min(total.max(1));
    let count_txt = format!(" {sel_1} / {total} ");
    let count_w = u16::try_from(display_width_sanitized(&count_txt)).unwrap_or(0);
    let right_start = w.saturating_sub(1).saturating_sub(count_w);

    let clean_cmd = sanitize(opts.cmd_label);
    if !clean_cmd.is_empty() {
        let sub = format!(" · {clean_cmd} ");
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
    let label_budget = (w / 4).clamp(14, 22).min(inner_end.saturating_sub(5));
    let label_clean = sanitize(&item.display);
    let label_fit = cut::fit(CutMode::Back, usize::from(label_budget), &label_clean);
    let prefix_bytes = matched_prefix_bytes(&label_fit, matched_prefix);
    let hi_st = if is_sel {
        SgrStyle::fg(tokens.inks.ink).with_bg(bg).with_bold()
    } else {
        SgrStyle::fg(tokens.accents.focus).with_bg(bg).with_bold()
    };
    let rest_st = if is_sel {
        SgrStyle::fg(tokens.inks.ink).with_bg(bg)
    } else {
        SgrStyle::fg(tokens.inks.secondary).with_bg(bg)
    };
    let mut lx: u16 = 4;
    if prefix_bytes > 0
        && let Some(pre) = label_fit.get(..prefix_bytes)
    {
        lx = lx.saturating_add(grid.put_str(lx, row, label_budget, pre, hi_st));
    }
    if let Some(rest) = label_fit.get(prefix_bytes..)
        && !rest.is_empty()
    {
        let rem = 4u16.saturating_add(label_budget).saturating_sub(lx);
        grid.put_str(lx, row, rem, rest, rest_st);
    }

    let kind_col = 4u16.saturating_add(label_budget).saturating_add(2);
    if kind_col.saturating_add(5) < inner_end {
        let (ktag, kcolor) = kind_tag_and_color(item.kind, tokens);
        grid.put_str(kind_col, row, 4, ktag, SgrStyle::fg(kcolor).with_bg(bg));
        let desc_col = kind_col.saturating_add(6);
        if desc_col < inner_end && !item.desc.is_empty() {
            let desc_w = inner_end.saturating_sub(desc_col);
            let desc_fit = cut::fit_back(usize::from(desc_w), &sanitize(&item.desc));
            let desc_st = if is_sel {
                SgrStyle::fg(tokens.inks.ink).with_bg(bg)
            } else {
                SgrStyle::fg(tokens.inks.muted).with_bg(bg)
            };
            grid.put_str(desc_col, row, desc_w, &desc_fit, desc_st);
        }
    }
}

fn matched_prefix_bytes(label: &str, prefix: &str) -> usize {
    let needle = prefix.trim_start_matches(['"', '\'']);
    if needle.is_empty() {
        return 0;
    }
    let mut l_chars = label.char_indices();
    let mut end: usize = 0;
    for pc in needle.chars() {
        let Some((idx, lc)) = l_chars.next() else {
            return 0;
        };
        if !lc.eq_ignore_ascii_case(&pc) {
            return 0;
        }
        end = idx.saturating_add(lc.len_utf8());
    }
    end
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

fn paint_card_footer(
    grid: &mut CellGrid,
    row: u16,
    source_hint: &str,
    tokens: &SemanticTokens,
) -> KeycapPlan {
    let w = grid.cols();
    let bg = tokens.planes.surface;
    let usable = w.saturating_sub(4);
    let hint_clean = sanitize(source_hint);
    let right_w = u16::try_from(display_width_sanitized(&hint_clean)).unwrap_or(0);
    let plan = fit_keycap_rail(usable, 0, &CARD_KEYCHORDS, right_w);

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

    if plan.show_right && right_w > 0 {
        let rx = w.saturating_sub(3).saturating_sub(right_w);
        let hint_st = SgrStyle::fg(tokens.inks.faint).with_bg(bg).with_dim();
        grid.put_str(rx, row, right_w, &hint_clean, hint_st);
    }
    plan
}
