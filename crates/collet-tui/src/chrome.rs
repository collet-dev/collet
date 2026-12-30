//! Sanzo Wada chrome primitives: `KeycapRail`, `HankoStamp`, `RuledHeading`, and
//! `SelectionRail` mirroring `Collet.Draw` Law III (RFC-0006 §4.3).
//!
//! Strictly `effects = []`, `#![forbid(unsafe_code)]`, zero panics, zero indexing.

use collet_term::{SemanticTokens, SgrStyle, TermColor, display_width_sanitized};

use crate::grid::CellGrid;
use crate::layout::cut;

/// Single keybinding chord in a bottom [`KeycapRail`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyChord<'a> {
    pub key: &'a str,
    pub label: &'a str,
    pub short_label: Option<&'a str>,
    /// Priority rank (`0` = mandatory core chord; higher ranks drop first at narrow widths).
    pub rank: u8,
}

/// Pure display-width geometry of a [`KeyChord`] for Lean differential verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyChordSpec {
    pub key_width: u16,
    pub label_width: u16,
    pub short_label_width: Option<u16>,
    pub rank: u8,
}

impl KeyChordSpec {
    /// Width of `" <key> " + " " + "<label>"` (`key_width + 3 + label_width`).
    #[must_use]
    pub const fn full_chord_width(self) -> u16 {
        self.key_width
            .saturating_add(3)
            .saturating_add(self.label_width)
    }

    /// Width using `short_label_width` when present, else `label_width`.
    #[must_use]
    pub const fn short_chord_width(self) -> u16 {
        let lw = match self.short_label_width {
            Some(sw) => sw,
            None => self.label_width,
        };
        self.key_width.saturating_add(3).saturating_add(lw)
    }
}

/// One whole chord retained by [`fit_keycap_specs`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeptChord {
    pub index: usize,
    pub use_short: bool,
    pub width: u16,
}

/// Output plan of [`fit_keycap_specs`] guaranteeing zero mid-chord clipping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeycapPlan {
    pub kept: Vec<KeptChord>,
    pub show_right: bool,
    pub show_stamp: bool,
}

fn chords_total_width(kept: &[KeptChord]) -> usize {
    if kept.is_empty() {
        return 0;
    }
    let sum: usize = kept.iter().map(|c| usize::from(c.width)).sum();
    let gaps = kept.len().saturating_sub(1).saturating_mul(2);
    sum.saturating_add(gaps)
}

/// Exact total columns consumed by `plan` (matching `Collet.Draw.renderedRailWidth`).
#[must_use]
pub fn rendered_rail_width(stamp_w: u16, right_w: u16, plan: &KeycapPlan) -> usize {
    let cw = chords_total_width(&plan.kept);
    let left_w = if plan.show_stamp && stamp_w > 0 {
        let gap = if plan.kept.is_empty() { 0 } else { 2 };
        usize::from(stamp_w).saturating_add(gap).saturating_add(cw)
    } else {
        cw
    };
    let right_block = if plan.show_right && right_w > 0 {
        if left_w == 0 {
            usize::from(right_w)
        } else {
            usize::from(right_w).saturating_add(2)
        }
    } else {
        0
    };
    left_w.saturating_add(right_block)
}

fn collect_chords(
    specs: &[KeyChordSpec],
    max_rank: Option<u8>,
    prefer_short: bool,
) -> Vec<KeptChord> {
    let mut kept = Vec::new();
    for (index, &spec) in specs.iter().enumerate() {
        if let Some(limit) = max_rank
            && spec.rank > limit
        {
            continue;
        }
        let use_short = prefer_short && spec.short_label_width.is_some();
        let width = if use_short {
            spec.short_chord_width()
        } else {
            spec.full_chord_width()
        };
        kept.push(KeptChord {
            index,
            use_short,
            width,
        });
    }
    kept
}

fn greedy_rank0_prefix(cols: usize, stamp_w: u16, specs: &[KeyChordSpec]) -> KeycapPlan {
    let show_stamp = stamp_w > 0 && usize::from(stamp_w) <= cols;
    let mut plan = KeycapPlan {
        kept: Vec::new(),
        show_right: false,
        show_stamp,
    };
    for (index, &spec) in specs.iter().enumerate() {
        if spec.rank != 0 {
            continue;
        }
        let use_short = spec.short_label_width.is_some();
        let width = if use_short {
            spec.short_chord_width()
        } else {
            spec.full_chord_width()
        };
        plan.kept.push(KeptChord {
            index,
            use_short,
            width,
        });
        if rendered_rail_width(stamp_w, 0, &plan) > cols {
            plan.kept.pop();
            break;
        }
    }
    plan
}

/// Pure whole-chord rank budgeter matching `Collet.Draw.fitKeycapRail`.
///
/// 5-rung degradation ladder:
/// 1. Full labels, all ranks, with right telemetry.
/// 2. Short labels, all ranks, with right telemetry.
/// 3. Drop ranks strictly downward (`max_rank - 1 ..= 0`), short labels, keeping right telemetry.
/// 4. Drop right telemetry, keep all `rank == 0` chords (short labels).
/// 5. Maximal prefix of whole `rank == 0` chords fitting alongside `stamp_w`.
#[must_use]
pub fn fit_keycap_specs(
    cols: u16,
    stamp_w: u16,
    specs: &[KeyChordSpec],
    right_w: u16,
) -> KeycapPlan {
    let budget = usize::from(cols);
    let show_stamp = stamp_w > 0;
    let show_right = right_w > 0;

    if usize::from(stamp_w) > budget {
        return KeycapPlan {
            kept: Vec::new(),
            show_right: false,
            show_stamp: false,
        };
    }

    let r1 = KeycapPlan {
        kept: collect_chords(specs, None, false),
        show_right,
        show_stamp,
    };
    if rendered_rail_width(stamp_w, right_w, &r1) <= budget {
        return r1;
    }

    let r2 = KeycapPlan {
        kept: collect_chords(specs, None, true),
        show_right,
        show_stamp,
    };
    if rendered_rail_width(stamp_w, right_w, &r2) <= budget {
        return r2;
    }

    let max_rank = specs.iter().map(|s| s.rank).max().unwrap_or(0);
    let mut r = max_rank;
    while r > 0 {
        r -= 1;
        let cand = KeycapPlan {
            kept: collect_chords(specs, Some(r), true),
            show_right,
            show_stamp,
        };
        if rendered_rail_width(stamp_w, right_w, &cand) <= budget {
            return cand;
        }
    }

    let r4 = KeycapPlan {
        kept: collect_chords(specs, Some(0), true),
        show_right: false,
        show_stamp,
    };
    if rendered_rail_width(stamp_w, right_w, &r4) <= budget {
        return r4;
    }

    greedy_rank0_prefix(budget, stamp_w, specs)
}

/// Convert concrete [`KeyChord`] slices to [`KeyChordSpec`]s using sanitized cell widths.
#[must_use]
pub fn chord_specs_from(chords: &[KeyChord<'_>]) -> Vec<KeyChordSpec> {
    chords
        .iter()
        .map(|c| KeyChordSpec {
            key_width: u16::try_from(display_width_sanitized(c.key)).unwrap_or(u16::MAX),
            label_width: u16::try_from(display_width_sanitized(c.label)).unwrap_or(u16::MAX),
            short_label_width: c
                .short_label
                .map(|s| u16::try_from(display_width_sanitized(s)).unwrap_or(u16::MAX)),
            rank: c.rank,
        })
        .collect()
}

/// Fit concrete [`KeyChord`] items within `cols`.
#[must_use]
pub fn fit_keycap_rail(
    cols: u16,
    stamp_w: u16,
    chords: &[KeyChord<'_>],
    right_w: u16,
) -> KeycapPlan {
    let specs = chord_specs_from(chords);
    fit_keycap_specs(cols, stamp_w, &specs, right_w)
}

/// Solid kiln / hanko badge (`" LABEL "` bold `on_focus`/`focus` or `on_danger`/`danger`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HankoStamp<'a> {
    pub label: &'a str,
    pub fg: TermColor,
    pub bg: TermColor,
}

impl<'a> HankoStamp<'a> {
    /// Standard focus hanko stamp (`modes.on_focus` bold on `accents.focus`).
    #[must_use]
    pub const fn focus(label: &'a str, tokens: &SemanticTokens) -> Self {
        Self {
            label,
            fg: tokens.modes.on_focus,
            bg: tokens.accents.focus,
        }
    }

    /// Danger/error kiln stamp (`modes.on_danger` bold on `accents.danger`).
    #[must_use]
    pub const fn danger(label: &'a str, tokens: &SemanticTokens) -> Self {
        Self {
            label,
            fg: tokens.modes.on_danger,
            bg: tokens.accents.danger,
        }
    }

    /// Total display width including 1-cell leading and trailing padding (`label_w + 2`).
    #[must_use]
    pub fn width(&self) -> u16 {
        u16::try_from(display_width_sanitized(self.label))
            .unwrap_or(u16::MAX)
            .saturating_add(2)
    }

    /// Paint `" <label> "` at `(col, row)`, returning columns painted.
    pub fn paint(&self, grid: &mut CellGrid, col: u16, row: u16) -> u16 {
        let style = SgrStyle::fg(self.fg).with_bg(self.bg).with_bold();
        let w = self.width();
        let mut text = String::with_capacity(self.label.len().saturating_add(2));
        text.push(' ');
        text.push_str(self.label);
        text.push(' ');
        grid.put_str(col, row, w, &text, style)
    }
}

/// Bottom keycap rail painted on a calm surface plane with zero mid-chord clipping.
#[derive(Debug, Clone, Copy)]
pub struct KeycapRail<'a> {
    pub stamp: Option<HankoStamp<'a>>,
    pub chords: &'a [KeyChord<'a>],
    pub right_text: Option<&'a str>,
}

impl<'a> KeycapRail<'a> {
    /// Paint the rail across `row` (inset 1 cell on left/right when no stamp is present).
    pub fn paint(
        &self,
        grid: &mut CellGrid,
        row: u16,
        tokens: &SemanticTokens,
        bar_bg: TermColor,
    ) -> KeycapPlan {
        let base_style = SgrStyle::fg(tokens.inks.muted).with_bg(bar_bg);
        grid.fill_row(row, base_style);
        let cols = grid.cols();
        if cols == 0 {
            return KeycapPlan {
                kept: Vec::new(),
                show_right: false,
                show_stamp: false,
            };
        }
        let left_margin: u16 = if self.stamp.is_some() { 0 } else { 1 };
        let right_margin: u16 = 1;
        let usable_cols = cols
            .saturating_sub(left_margin)
            .saturating_sub(right_margin);
        let stamp_w = self.stamp.map_or(0, |s| s.width());
        let right_w = self.right_text.map_or(0, |r| {
            u16::try_from(display_width_sanitized(r)).unwrap_or(0)
        });
        let plan = fit_keycap_rail(usable_cols, stamp_w, self.chords, right_w);

        let mut x = left_margin;
        if plan.show_stamp
            && let Some(st) = self.stamp
        {
            x = x.saturating_add(st.paint(grid, x, row));
            if !plan.kept.is_empty() {
                x = x.saturating_add(2);
            }
        }

        let chip_style = SgrStyle::fg(tokens.accents.focus)
            .with_bg(tokens.planes.raised)
            .with_bold();
        for (pos, kept) in plan.kept.iter().enumerate() {
            if pos > 0 {
                x = x.saturating_add(2);
            }
            let Some(chord) = self.chords.get(kept.index) else {
                continue;
            };
            let label = if kept.use_short {
                chord.short_label.unwrap_or(chord.label)
            } else {
                chord.label
            };
            let chip = format!(" {} ", chord.key);
            let chip_w = u16::try_from(display_width_sanitized(&chip)).unwrap_or(0);
            x = x.saturating_add(grid.put_str(x, row, chip_w, &chip, chip_style));
            let lbl = format!(" {label}");
            let lbl_w = u16::try_from(display_width_sanitized(&lbl)).unwrap_or(0);
            x = x.saturating_add(grid.put_str(x, row, lbl_w, &lbl, base_style));
        }

        if plan.show_right
            && let Some(rt) = self.right_text
            && right_w > 0
        {
            let rx = cols.saturating_sub(right_margin).saturating_sub(right_w);
            grid.put_str(rx, row, right_w, rt, base_style);
        }
        plan
    }
}

/// Ruled section heading (`─ LABEL ──────── meta`).
#[derive(Debug, Clone, Copy)]
pub struct RuledHeading<'a> {
    pub label: &'a str,
    pub meta: Option<&'a str>,
    pub bg: TermColor,
}

impl<'a> RuledHeading<'a> {
    /// Paint a ruled heading across `[col, col + width)` on `row`.
    pub fn paint(
        &self,
        grid: &mut CellGrid,
        col: u16,
        row: u16,
        width: u16,
        tokens: &SemanticTokens,
    ) {
        if width == 0 {
            return;
        }
        let rule_style = SgrStyle::fg(tokens.inks.border).with_bg(self.bg);
        let label_style = SgrStyle::fg(tokens.inks.muted).with_bg(self.bg).with_bold();
        let meta_style = SgrStyle::fg(tokens.inks.muted).with_bg(self.bg);
        let end = col.saturating_add(width);

        for x in col..end {
            grid.set(x, row, "─", rule_style);
        }
        if width < 4 {
            return;
        }
        let fitted_label = cut::fit_back(usize::from(width.saturating_sub(3)), self.label);
        let head = format!(" {fitted_label} ");
        let head_w = u16::try_from(display_width_sanitized(&head)).unwrap_or(0);
        let after_head = col.saturating_add(1).saturating_add(grid.put_str(
            col.saturating_add(1),
            row,
            head_w,
            &head,
            label_style,
        ));

        if let Some(m) = self.meta {
            let meta_w = u16::try_from(display_width_sanitized(m)).unwrap_or(0);
            let needed = meta_w.saturating_add(3);
            if after_head.saturating_add(needed) <= end {
                let mx = end.saturating_sub(meta_w).saturating_sub(1);
                let padded = format!(" {m} ");
                grid.put_str(
                    mx.saturating_sub(1),
                    row,
                    meta_w.saturating_add(2),
                    &padded,
                    meta_style,
                );
            }
        }
    }
}

/// Selected row helper painting full-row `planes.selection` fill + col-0 `▌` rail in `accents.focus`.
pub struct SelectionRail;

impl SelectionRail {
    /// Fill `row` with `planes.selection` and place `▌` at `rail_col` in `accents.focus`.
    pub fn paint_row(grid: &mut CellGrid, row: u16, rail_col: u16, tokens: &SemanticTokens) {
        let sel_bg = SgrStyle::fg(tokens.inks.ink).with_bg(tokens.planes.selection);
        grid.fill_row(row, sel_bg);
        let rail_style = SgrStyle::fg(tokens.accents.focus).with_bg(tokens.planes.selection);
        grid.set(rail_col, row, "▌", rail_style);
    }
}

#[cfg(test)]
mod tests {
    use collet_term::PaletteId;

    use super::*;

    #[test]
    fn keycap_rail_degrades_gracefully_and_never_clips_mid_chord() {
        let chords = [
            KeyChord {
                key: "q",
                label: "quit",
                short_label: None,
                rank: 0,
            },
            KeyChord {
                key: "Enter",
                label: "inspect",
                short_label: Some("info"),
                rank: 0,
            },
            KeyChord {
                key: "F6",
                label: "ports",
                short_label: Some("port"),
                rank: 1,
            },
            KeyChord {
                key: "G",
                label: "groves",
                short_label: Some("grv"),
                rank: 2,
            },
        ];
        let specs = chord_specs_from(&chords);
        for cols in [12u16, 20, 32, 48, 60, 80, 120] {
            let plan = fit_keycap_specs(cols, 0, &specs, 12);
            assert!(rendered_rail_width(0, 12, &plan) <= usize::from(cols));
            for kc in &plan.kept {
                let s = specs[kc.index];
                let expected_w = if kc.use_short {
                    s.short_chord_width()
                } else {
                    s.full_chord_width()
                };
                assert_eq!(kc.width, expected_w);
            }
        }

        let tokens = SemanticTokens::for_palette(PaletteId::StropCopper);
        let mut grid = CellGrid::new(48, 1);
        let rail = KeycapRail {
            stamp: None,
            chords: &chords,
            right_text: Some("? help"),
        };
        let plan = rail.paint(&mut grid, 0, &tokens, tokens.planes.surface);
        assert!(grid.is_well_formed());
        assert!(plan.kept.len() >= 2);
    }
}
