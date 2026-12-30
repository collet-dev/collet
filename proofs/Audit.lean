import Lean
import Audit.Bounds
import TautenMachine.Calibrate

/-!
# Axiom Audit & Single-Session In-Lean Calibration for Collet

Checks:
1. Every domain theorem and emitted refinement bound uses ONLY Lean's standard
   three axioms (`propext`, `Classical.choice`, `Quot.sound` — zero `sorry`,
   zero `native_decide`, zero `ofReduceBool`).
2. Runs `Tauten.Calibrate.runCalibration` across Collet's domain definitions
   and theorems in a single Lean kernel session (`failures = 0`).
-/

open Lean Elab Command Tauten.Calibrate

private def allowedAxioms : List Name :=
  [``propext, ``Classical.choice, ``Quot.sound]

private def auditedTheorems : List Name := [
  -- Collet.Term
  `Collet.Term.clampTabWidth_bounds,
  `Collet.Term.nextTabStop_gt,
  `Collet.Term.nextTabStop_le_add,
  `Collet.Term.nextTabStop_multiple,
  `Collet.Term.sanitize_no_forbidden,
  `Collet.Term.sanitize_safe_identity,
  `Collet.Term.sanitize_idempotent,
  `Collet.Term.renderPrompt_balanced_and_width,
  `Collet.Term.wcagContrastFromLum_symm,
  `Collet.Term.wcagContrastFromLum_ge_100,
  `Collet.Term.ansi16_contrast_sound,
  -- Collet.Tui
  `Collet.Tui.clampViewportHeight_pos,
  `Collet.Tui.cutWidths_sum_le_maxCols,
  `Collet.Tui.cutWidths_identity_of_fits,
  `Collet.Tui.apportionTable_length,
  `Collet.Tui.apportionTable_sum_le_avail,
  `Collet.Tui.apportionTable_preserves_mins,
  `Collet.Tui.clampScroll_cursor_lt,
  `Collet.Tui.clampScroll_in_window,
  `Collet.Tui.clampScroll_idempotent,
  `Collet.Tui.writeCell_length,
  `Collet.Tui.writeCell_preserves_wellFormed,
  -- Collet.Draw (RFC-0006 Laws I–VII: 18 domain theorems)
  `Collet.Draw.fractionalBar_width_exact,
  `Collet.Draw.fractionalBar_eighths_bounded_and_monotone,
  `Collet.Draw.fractionalBar_endpoints,
  `Collet.Draw.stackedBar_width_conservation,
  `Collet.Draw.stackedBar_full_saturation,
  `Collet.Draw.sparkLevel_bounded_and_monotone,
  `Collet.Draw.keycapRail_fits_within_cols,
  `Collet.Draw.keycapRail_whole_chords_only,
  `Collet.Draw.keycapRail_preserves_rank0,
  `Collet.Draw.alignedColumns_disjoint_and_in_bounds,
  `Collet.Draw.alignedColumns_gutter_separation,
  `Collet.Draw.alignedColumns_right_edge_invariant,
  `Collet.Draw.splitDock_partition_exact,
  `Collet.Draw.splitDock_disjoint_and_min_preserved,
  `Collet.Draw.overlayDiff_clears_stale_tail,
  `Collet.Draw.overlayDiff_cursor_exact,
  `Collet.Draw.overlayDiff_trace_sound,
  `Collet.Draw.wadaPaletteAudit_sound,
  -- Collet.Proc (Clamps + Law Groups I–IV: 14 domain theorems)
  `Collet.Proc.clampBasisPoints_le_10000,
  `Collet.Proc.clampCoreCount_bounds,
  `Collet.Proc.clampPositiveMicros_pos,
  `Collet.Proc.clampValidPid_bounds,
  `Collet.Proc.cpuUnitBps_le_10000,
  `Collet.Proc.cpuUnitBps_zero_of_regressed,
  `Collet.Proc.cpuUnitBps_monotone_busy,
  `Collet.Proc.triSegment_sum_le_10000,
  `Collet.Proc.procCpuBps_bounded_and_antitone_dt,
  `Collet.Proc.signal_rejected_on_pid_reuse,
  `Collet.Proc.signal_deliver_iff_exact_match,
  `Collet.Proc.rateJoin_disjoint_across_startTicks,
  `Collet.Proc.cgroupKill_rejects_protected_slices,
  `Collet.Proc.attribute_exact_partition,
  `Collet.Proc.attribute_deepest_prefix_wins,
  `Collet.Proc.attribute_rss_and_count_conserved,
  `Collet.Proc.forest_respects_temporal_causality,
  `Collet.Proc.flattenForest_exact_permutation_and_parent_precedes_child,
  -- Collet.Diff (Clamps + Laws I–VI)
  `Collet.Diff.clampContextRadius_le_10000,
  `Collet.Diff.clampSimilarityBps_le_10000,
  `Collet.Diff.clampPaneCols_bounds,
  `Collet.Diff.apply_diff_sound,
  `Collet.Diff.apply_invert_diff_sound,
  `Collet.Diff.diff_self_no_changes,
  `Collet.Diff.script_length_conservation,
  `Collet.Diff.coalesceHunks_coherent,
  `Collet.Diff.splitPair_preserves_old,
  `Collet.Diff.splitPair_preserves_new,
  `Collet.Diff.splitLayout_divider_exact,
  `Collet.Diff.trimPrefixSuffix_in_bounds,
  `Collet.Diff.trimPrefixSuffix_self_empty,
  `Collet.Diff.trimPrefixSuffix_reconstructs,
  `Collet.Diff.lookupVirtualRow_sound,
  `Collet.Diff.toggleFold_preserves_totals,
  `Collet.Diff.hunkNav_empty_safe,
  `Collet.Diff.nextHunk_prevHunk_inverse,
  `Collet.Diff.clampScroll_bounds,
  `Collet.Diff.hex_row_offset_bijection,
  `Collet.Diff.json_fold_preserves_preorder,
  -- Collet.Index (Clamps + Laws I–VI: all 16 domain theorems + 5 clamps)
  `Collet.Index.clampPromptBudgetCols_bounds,
  `Collet.Index.clampNestingDepth_le_64,
  `Collet.Index.clampUndoCapacity_bounds,
  `Collet.Index.clampDecayShiftBits_le_31,
  `Collet.Index.clampDecayLutFactor_bounds,
  `Collet.Index.fitPrompt_width_le_budget,
  `Collet.Index.fitPrompt_escapes_framed,
  `Collet.Index.fitPrompt_preserves_vital_signal,
  `Collet.Index.decidePersist_ignorespace,
  `Collet.Index.redact_idempotent,
  `Collet.Index.redact_eliminates_modeled_secrets,
  `Collet.Index.prefixSuggest_sound_and_unredacted,
  `Collet.Index.decayQ16_antitone_and_unit,
  `Collet.Index.stepFrecency_monotone_and_bounded,
  `Collet.Index.compareCandidate_strictWeakOrder,
  `Collet.Index.fuzzyScore_some_iff_subseq,
  `Collet.Index.fuzzyScore_prefix_dominates_gapped,
  `Collet.Index.editorStep_preserves_valid2D,
  `Collet.Index.editor_undo_restores_text_and_cursor,
  `Collet.Index.completeness_unclosed_quote_incomplete,
  `Collet.Index.completeness_compound_balance,
]

private def refinementTheorems : List Name := [
  ``ColletAudit.tabWidth_accepted,
  ``ColletAudit.basisPoints_accepted,
  ``ColletAudit.schemaVersion_accepted,
  ``ColletAudit.viewportHeight_accepted,
  ``ColletAudit.unitBps_accepted,
  ``ColletAudit.cpuUnitBps_accepted,
  ``ColletAudit.coreCount_accepted,
  ``ColletAudit.positiveMicros_accepted,
  ``ColletAudit.validPid_accepted,
  ``ColletAudit.contextRadius_accepted,
  ``ColletAudit.similarityBps_accepted,
  ``ColletAudit.paneCols_accepted,
  ``ColletAudit.decayShiftBits_accepted,
  ``ColletAudit.decayLutFactor_accepted,
  ``ColletAudit.promptBudgetCols_accepted,
  ``ColletAudit.nestingDepth_accepted,
  ``ColletAudit.undoCapacity_accepted,
  ``ColletAudit.first_invalid_rejected,
]

run_cmd do
  for thm in auditedTheorems ++ refinementTheorems do
    unless (← getEnv).contains thm do
      throwError "missing audited theorem: {thm}"
    let axioms ← liftCoreM (Lean.collectAxioms thm)
    let bad := axioms.toList.filter fun a => !allowedAxioms.contains a
    unless bad.isEmpty do
      throwError "theorem {thm} uses disallowed axiom(s): {bad}"
  IO.println s!"AXIOM AUDIT PASSED: {auditedTheorems.length} domain + {refinementTheorems.length} refinement theorems (standard axioms only, zero sorry)."

private def colletSpecs : List ClaimSpec := [
  -- Collet.Term
  { fn := `Collet.Term.clampTabWidth,
    theorems := [`Collet.Term.clampTabWidth_bounds],
    mutants := ["term-clampTabWidth"] },
  { fn := `Collet.Term.nextTabStop,
    theorems := [
      `Collet.Term.nextTabStop_gt,
      `Collet.Term.nextTabStop_le_add,
      `Collet.Term.nextTabStop_multiple,
    ],
    mutants := ["term-nextTabStop"] },
  { fn := `Collet.Term.sanitize,
    theorems := [
      `Collet.Term.sanitize_no_forbidden,
      `Collet.Term.sanitize_safe_identity,
      `Collet.Term.sanitize_idempotent,
    ],
    mutants := ["term-sanitize"] },
  { fn := `Collet.Term.renderPrompt,
    theorems := [`Collet.Term.renderPrompt_balanced_and_width],
    mutants := ["term-renderPrompt"] },
  { fn := `Collet.Term.ansi16PaletteContrastOk,
    theorems := [`Collet.Term.ansi16_contrast_sound],
    mutants := ["term-ansi16PaletteContrastOk"] },
  -- Collet.Tui
  { fn := `Collet.Tui.clampViewportHeight,
    theorems := [`Collet.Tui.clampViewportHeight_pos],
    mutants := ["tui-clampViewportHeight"] },
  { fn := `Collet.Tui.cutWidths,
    theorems := [
      `Collet.Tui.cutWidths_sum_le_maxCols,
      `Collet.Tui.cutWidths_identity_of_fits,
    ],
    mutants := ["tui-cutWidths"] },
  { fn := `Collet.Tui.apportionTable,
    theorems := [
      `Collet.Tui.apportionTable_length,
      `Collet.Tui.apportionTable_sum_le_avail,
      `Collet.Tui.apportionTable_preserves_mins,
    ],
    mutants := ["tui-apportionTable"] },
  { fn := `Collet.Tui.clampScroll,
    theorems := [
      `Collet.Tui.clampScroll_cursor_lt,
      `Collet.Tui.clampScroll_in_window,
      `Collet.Tui.clampScroll_idempotent,
    ],
    mutants := ["tui-clampScroll"] },
  { fn := `Collet.Tui.writeCell,
    theorems := [
      `Collet.Tui.writeCell_length,
      `Collet.Tui.writeCell_preserves_wellFormed,
    ],
    mutants := ["tui-writeCell"] },
  -- Collet.Draw (RFC-0006 §5.8 calibration matrix: Laws I–VII)
  { fn := `Collet.Draw.fractionalBar,
    theorems := [
      `Collet.Draw.fractionalBar_width_exact,
      `Collet.Draw.fractionalBar_eighths_bounded_and_monotone,
      `Collet.Draw.fractionalBar_endpoints,
    ],
    mutants := ["draw-fractionalBar"] },
  { fn := `Collet.Draw.stackedBar,
    theorems := [
      `Collet.Draw.stackedBar_width_conservation,
      `Collet.Draw.stackedBar_full_saturation,
    ],
    mutants := ["draw-stackedBar"] },
  { fn := `Collet.Draw.sparkLevel,
    theorems := [`Collet.Draw.sparkLevel_bounded_and_monotone],
    mutants := ["draw-sparkLevel"] },
  { fn := `Collet.Draw.fitKeycapRail,
    theorems := [
      `Collet.Draw.keycapRail_fits_within_cols,
      `Collet.Draw.keycapRail_whole_chords_only,
      `Collet.Draw.keycapRail_preserves_rank0,
    ],
    mutants := ["draw-keycapRail"] },
  { fn := `Collet.Draw.layoutAlignedColumns,
    theorems := [
      `Collet.Draw.alignedColumns_disjoint_and_in_bounds,
      `Collet.Draw.alignedColumns_gutter_separation,
    ],
    mutants := ["draw-alignedColumns"] },
  { fn := `Collet.Draw.placeAlignedCell,
    theorems := [`Collet.Draw.alignedColumns_right_edge_invariant],
    mutants := ["draw-placeAlignedCell"] },
  { fn := `Collet.Draw.resolveSplitDock,
    theorems := [
      `Collet.Draw.splitDock_partition_exact,
      `Collet.Draw.splitDock_disjoint_and_min_preserved,
    ],
    mutants := ["draw-splitDock"] },
  { fn := `Collet.Draw.applyInlineOverlay,
    theorems := [
      `Collet.Draw.overlayDiff_clears_stale_tail,
      `Collet.Draw.overlayDiff_cursor_exact,
      `Collet.Draw.overlayDiff_trace_sound,
    ],
    mutants := ["draw-overlayDiff"] },
  { fn := `Collet.Draw.wadaPaletteAudit,
    theorems := [`Collet.Draw.wadaPaletteAudit_sound],
    mutants := ["draw-wadaPaletteAudit"] },
  -- Collet.Proc (6 RFC-0002 §7.3 calibration specs)
  { fn := `Collet.Proc.cpuUnitBps,
    theorems := [
      `Collet.Proc.cpuUnitBps_le_10000,
      `Collet.Proc.cpuUnitBps_zero_of_regressed,
      `Collet.Proc.cpuUnitBps_monotone_busy,
    ],
    mutants := ["proc-cpuUnitBps"] },
  { fn := `Collet.Proc.triSegmentBps,
    theorems := [`Collet.Proc.triSegment_sum_le_10000],
    mutants := ["proc-triSegmentBps"] },
  { fn := `Collet.Proc.verifySignal,
    theorems := [
      `Collet.Proc.signal_rejected_on_pid_reuse,
      `Collet.Proc.signal_deliver_iff_exact_match,
    ],
    mutants := ["proc-verifySignal"] },
  { fn := `Collet.Proc.validateCgroupKill,
    theorems := [`Collet.Proc.cgroupKill_rejects_protected_slices],
    mutants := ["proc-validateCgroupKill"] },
  { fn := `Collet.Proc.attributeSnapshot,
    theorems := [
      `Collet.Proc.attribute_exact_partition,
      `Collet.Proc.attribute_deepest_prefix_wins,
      `Collet.Proc.attribute_rss_and_count_conserved,
    ],
    mutants := ["proc-attributeSnapshot"] },
  { fn := `Collet.Proc.flattenForest,
    theorems := [
      `Collet.Proc.forest_respects_temporal_causality,
      `Collet.Proc.flattenForest_exact_permutation_and_parent_precedes_child,
    ],
    mutants := ["proc-flattenForest"] },
  -- Collet.Diff (Law I–II calibration)
  { fn := `Collet.Diff.diffOpsFuel,
    theorems := [
      `Collet.Diff.apply_diff_sound,
      `Collet.Diff.apply_invert_diff_sound,
      `Collet.Diff.diff_self_no_changes,
    ],
    mutants := ["diff-anchor-offset"] },
  { fn := `Collet.Diff.coalesceHunks,
    theorems := [`Collet.Diff.coalesceHunks_coherent],
    mutants := ["diff-coalesceHunks"] },
  { fn := `Collet.Diff.trimPrefixSuffix,
    theorems := [
      `Collet.Diff.trimPrefixSuffix_in_bounds,
      `Collet.Diff.trimPrefixSuffix_self_empty,
      `Collet.Diff.trimPrefixSuffix_reconstructs,
    ],
    mutants := ["diff-prefix-suffix-overlap"] },
  { fn := `Collet.Diff.splitPair,
    theorems := [
      `Collet.Diff.splitPair_preserves_old,
      `Collet.Diff.splitPair_preserves_new,
    ],
    mutants := ["diff-split-flush"] },
  { fn := `Collet.Diff.lookupVirtualRow,
    theorems := [`Collet.Diff.lookupVirtualRow_sound],
    mutants := ["diff-virtual-offbyone"] },
  { fn := `Collet.Diff.prevHunk,
    theorems := [
      `Collet.Diff.hunkNav_empty_safe,
      `Collet.Diff.nextHunk_prevHunk_inverse,
    ],
    mutants := ["diff-hunk-wrap"] },
  { fn := `Collet.Diff.clampScroll,
    theorems := [`Collet.Diff.clampScroll_bounds],
    mutants := ["diff-clampScroll"] },
  { fn := `Collet.Diff.hexRowColToOffset,
    theorems := [`Collet.Diff.hex_row_offset_bijection],
    mutants := ["diff-hex-bijection"] },
  { fn := `Collet.Diff.visiblePreorder,
    theorems := [`Collet.Diff.json_fold_preserves_preorder],
    mutants := ["diff-json-fold-preorder"] },
  -- Collet.Index (Laws I–IV calibration: M_IDX_01..M_IDX_04 + fuzzy)
  { fn := `Collet.Index.fitPromptLine1,
    theorems := [
      `Collet.Index.fitPrompt_width_le_budget,
      `Collet.Index.fitPrompt_escapes_framed,
      `Collet.Index.fitPrompt_preserves_vital_signal,
    ],
    mutants := ["M_IDX_01-prompt-framing"] },
  { fn := `Collet.Index.redactLexStream,
    theorems := [
      `Collet.Index.redact_idempotent,
      `Collet.Index.redact_eliminates_modeled_secrets,
    ],
    mutants := ["M_IDX_02-redact-export-kv"] },
  { fn := `Collet.Index.prefixSuggestStep,
    theorems := [`Collet.Index.prefixSuggest_sound_and_unredacted],
    mutants := ["M_IDX_03-prefix-redacted"] },
  { fn := `Collet.Index.decayQ16,
    theorems := [
      `Collet.Index.decayQ16_antitone_and_unit,
      `Collet.Index.stepFrecency_monotone_and_bounded,
    ],
    mutants := ["M_IDX_04-decay-lut-boundary"] },
  { fn := `Collet.Index.stepNextCell,
    theorems := [
      `Collet.Index.fuzzyScore_some_iff_subseq,
      `Collet.Index.fuzzyScore_prefix_dominates_gapped,
    ],
    mutants := ["index-fuzzy-step"] },
  { fn := `Collet.Index.editorStep,
    theorems := [
      `Collet.Index.editorStep_preserves_valid2D,
      `Collet.Index.editor_undo_restores_text_and_cursor,
    ],
    mutants := ["M_IDX_05-editor-2d-clamp"] },
  { fn := `Collet.Index.bashLexStep,
    theorems := [
      `Collet.Index.completeness_unclosed_quote_incomplete,
      `Collet.Index.completeness_compound_balance,
    ],
    mutants := ["M_IDX_06-single-quote-escape"] },
]

run_cmd runCalibration `Collet `Collet colletSpecs
