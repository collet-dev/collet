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
  -- Collet.Proc
  `Collet.Proc.clampBasisPoints_le_10000,
  `Collet.Proc.clampCoreCount_bounds,
  `Collet.Proc.clampPositiveMicros_pos,
  `Collet.Proc.clampValidPid_bounds,
]

private def refinementTheorems : List Name := [
  ``ColletAudit.tabWidth_accepted,
  ``ColletAudit.basisPoints_accepted,
  ``ColletAudit.schemaVersion_accepted,
  ``ColletAudit.viewportHeight_accepted,
  ``ColletAudit.unitBps_accepted,
  ``ColletAudit.coreCount_accepted,
  ``ColletAudit.positiveMicros_accepted,
  ``ColletAudit.validPid_accepted,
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
  -- Collet.Proc
  { fn := `Collet.Proc.clampBasisPoints,
    theorems := [`Collet.Proc.clampBasisPoints_le_10000],
    mutants := ["proc-clampBasisPoints"] },
]

run_cmd runCalibration `Collet `Collet colletSpecs
