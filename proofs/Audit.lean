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
  -- Collet.Proc
  `Collet.Proc.clampBasisPoints_le_10000,
]

private def refinementTheorems : List Name := [
  ``ColletAudit.tabWidth_accepted,
  ``ColletAudit.basisPoints_accepted,
  ``ColletAudit.schemaVersion_accepted,
  ``ColletAudit.viewportHeight_accepted,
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
  { fn := `Collet.Tui.clampViewportHeight,
    theorems := [`Collet.Tui.clampViewportHeight_pos],
    mutants := ["tui-clampViewportHeight"] },
  { fn := `Collet.Proc.clampBasisPoints,
    theorems := [`Collet.Proc.clampBasisPoints_le_10000],
    mutants := ["proc-clampBasisPoints"] },
]

run_cmd runCalibration `Collet `Collet colletSpecs
