//! Interactive `CellGrid` and `--inline` renderers for `DocumentKind::Locations(LocationDoc)`
//! (RFC-0010 §3.2–§3.3, Issue #46).
//!
//! Pure (`effects = []`), `#![forbid(unsafe_code)]`, zero panics, zero slice indexing.

use collet_schema::{ColletLocV1, LocSeverity};
use collet_term::{
    ColorTier, MIN_MUTED_CONTRAST_X100, MIN_WCAG_CONTRAST_X100, SemanticTokens, SgrStyle,
    TermColor, display_width_sanitized, sanitize,
};
use collet_tui::{CellGrid, cut};

use crate::locations::LocationDoc;
use crate::reducer::SeamState;
use crate::render_inline_table::push_styled;
use crate::render_panes::{PaintCtx, fill_span};
use crate::syntax_contrast::clamp_fg_for_bg;

fn severity_badge(sev: LocSeverity, tokens: &SemanticTokens) -> (&'static str, TermColor) {
    match sev {
        LocSeverity::Error => ("ERR", tokens.accents.danger),
        LocSeverity::Warning => ("WRN", tokens.accents.warn),
        LocSeverity::Info => ("INF", tokens.accents.info),
        LocSeverity::Match => ("HIT", tokens.accents.ok),
    }
}

fn format_path_col(loc: &ColletLocV1) -> String {
    format!("{}:{}:{}", sanitize(&loc.path), loc.line, loc.col)
}

pub(crate) fn format_msg_col(loc: &ColletLocV1) -> String {
    match loc.code {
        Some(ref c) if !c.is_empty() => format!("[{}] {}", sanitize(c), sanitize(&loc.text)),
        _ => sanitize(&loc.text),
    }
}

pub(crate) fn compute_path_width(doc: &LocationDoc, avail: u16) -> u16 {
    let mut widest = 12usize;
    for item in doc.items.iter().take(256) {
        let w = display_width_sanitized(&format_path_col(item));
        if w > widest {
            widest = w;
        }
    }
    let cap = usize::from(avail.saturating_mul(45) / 100).max(16);
    u16::try_from(widest.min(cap)).unwrap_or(24)
}

/// Paint interactive `Locations` body rows into `grid` from the scroll offset, marking the cursor row.
pub(crate) fn paint_locations_body(
    state: &SeamState,
    doc: &LocationDoc,
    body_rows: u16,
    ctx: PaintCtx<'_>,
    grid: &mut CellGrid,
) {
    if body_rows == 0 {
        return;
    }
    if doc.is_empty() {
        let fg = clamp_fg_for_bg(
            ctx.tokens.inks.muted,
            ctx.tokens.planes.ground,
            ctx.tokens,
            MIN_MUTED_CONTRAST_X100,
        );
        grid.put_str(
            ctx.base_col.saturating_add(2),
            2,
            ctx.pane_cols.saturating_sub(3),
            "No locations.",
            SgrStyle::fg(fg).with_bg(ctx.tokens.planes.ground),
        );
        return;
    }

    let cursor = state.cursor.row;
    let max_top = state
        .vidx
        .total_rows(crate::virtual_index::ViewMode::Unified)
        .saturating_sub(u32::from(body_rows));
    let scroll_top = state.nav.scroll_top.min(max_top);
    let path_w = compute_path_width(doc, ctx.pane_cols.saturating_sub(8));

    for off in 0..body_rows {
        let idx = scroll_top.saturating_add(u32::from(off));
        let Some(item) = doc.get(idx as usize) else {
            break;
        };
        let screen_y = 2u16.saturating_add(off);
        let is_selected = idx == cursor;
        let is_active_hit = ctx.active_hit_row == Some(idx);
        paint_location_row(
            grid,
            screen_y,
            item,
            path_w,
            is_selected,
            is_active_hit,
            ctx,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_location_row(
    grid: &mut CellGrid,
    row_y: u16,
    item: &ColletLocV1,
    path_w: u16,
    is_selected: bool,
    is_active_hit: bool,
    ctx: PaintCtx<'_>,
) {
    let bg = if is_selected {
        ctx.tokens.planes.cursorline
    } else if is_active_hit {
        ctx.tokens.planes.flash
    } else {
        ctx.tokens.planes.ground
    };
    fill_span(
        grid,
        ctx.base_col,
        row_y,
        ctx.pane_cols,
        SgrStyle::PLAIN.with_bg(bg),
    );
    if is_selected {
        grid.set(
            ctx.base_col,
            row_y,
            "▌",
            SgrStyle::fg(ctx.tokens.accents.focus).with_bg(bg),
        );
    }

    let limit = ctx.base_col.saturating_add(ctx.pane_cols);
    let mut x = ctx.base_col.saturating_add(2);
    if x >= limit {
        return;
    }

    let (badge, raw_badge_fg) = severity_badge(item.severity, ctx.tokens);
    let badge_fg = clamp_fg_for_bg(raw_badge_fg, bg, ctx.tokens, MIN_WCAG_CONTRAST_X100);
    let badge_st = SgrStyle::fg(badge_fg).with_bg(bg).with_bold();
    x = x.saturating_add(grid.put_str(x, row_y, limit.saturating_sub(x), badge, badge_st));
    x = x.saturating_add(2);
    if x >= limit {
        return;
    }

    let path_str = format_path_col(item);
    let fitted_path = cut::fit_front(usize::from(path_w), &path_str);
    let path_fg = clamp_fg_for_bg(
        ctx.tokens.accents.info,
        bg,
        ctx.tokens,
        MIN_WCAG_CONTRAST_X100,
    );
    let mut path_st = SgrStyle::fg(path_fg).with_bg(bg);
    if is_selected {
        path_st = path_st.with_bold();
    }
    let col_cap = path_w.min(limit.saturating_sub(x));
    let _ = grid.put_str(x, row_y, col_cap, &fitted_path, path_st);
    x = x.saturating_add(col_cap).saturating_add(2);
    if x >= limit {
        return;
    }

    let msg_str = format_msg_col(item);
    let msg_avail = limit.saturating_sub(x);
    let fitted_msg = cut::fit_back(usize::from(msg_avail), &msg_str);
    let msg_fg = clamp_fg_for_bg(ctx.tokens.inks.ink, bg, ctx.tokens, MIN_WCAG_CONTRAST_X100);
    let mut msg_st = SgrStyle::fg(msg_fg).with_bg(bg);
    if is_selected {
        msg_st = msg_st.with_bold();
    }
    let _ = grid.put_str(x, row_y, msg_avail, &fitted_msg, msg_st);
}

/// Render a [`LocationDoc`] as a crisp aligned inline table (`SGR 39/49` ground inheritance).
#[must_use]
pub fn render_locations_inline(
    doc: &LocationDoc,
    width: u16,
    tokens: &SemanticTokens,
    tier: ColorTier,
) -> String {
    let mut out = String::new();
    let cols = width.max(40);
    if doc.is_empty() {
        push_styled(
            &mut out,
            "No locations.\n",
            SgrStyle::fg(tokens.inks.muted),
            tier,
        );
        return out;
    }
    let path_w = usize::from(compute_path_width(doc, cols.saturating_sub(8)));
    let path_st = SgrStyle::fg(tokens.accents.info);
    let sep_st = SgrStyle::fg(tokens.inks.border);
    let msg_st = SgrStyle::fg(tokens.inks.ink);

    for item in &doc.items {
        let (badge, badge_fg) = severity_badge(item.severity, tokens);
        push_styled(&mut out, badge, SgrStyle::fg(badge_fg).with_bold(), tier);
        push_styled(&mut out, " · ", sep_st, tier);

        let path_str = format_path_col(item);
        let fitted = cut::fit_front(path_w, &path_str);
        let w = display_width_sanitized(&fitted);
        push_styled(&mut out, &fitted, path_st, tier);
        for _ in w..path_w {
            out.push(' ');
        }

        let msg_str = format_msg_col(item);
        if !msg_str.is_empty() {
            push_styled(&mut out, " · ", sep_st, tier);
            push_styled(&mut out, &msg_str, msg_st, tier);
        }
        out.push('\n');
    }
    out
}
