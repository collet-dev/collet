/*
 * Projected selection of `stride pick` (Law L-IVa: whole-record membership in input order).
 *
 * Prose:  docs/terminal-basis.md §1 (sigma), docs/rfcs/0010-universal-lenses.md (L-IVa)
 * Code:   crates/collet-index/src/pick_record.rs (`select_records`)
 *
 * The picker is modelled as the loop it is: one pass over the input that copies a record when
 * its index occurs in the vector of chosen indices. The specification does not mention the
 * loop: the k-th record written equals the k-th chosen record of the input, and as many are
 * written as were chosen. That is the one strictly increasing embedding of the output into the
 * input whose image is the choice, so order, multiplicity and equality of records all follow.
 *
 * Adversary: the vector of chosen indices is arbitrary. Rows are marked in any order and are
 * shown in rank order, not input order; the vector may repeat an index or point past the input,
 * and the input may contain equal records.
 *
 * An empty choice (cancel, or an empty list) is the case of zero chosen records: nothing is
 * written. Pressing Enter without a mark is not an empty choice; it chooses the cursor row.
 *
 * Not modelled: field projection (L-IVb), fuzzy ranking, rendering, byte framing (`--print0`),
 * and the read-only pager of `seam`. Lean (`lean/Collet/Lens.lean`) proves L-IVa for all
 * lengths; this file checks the loop against the specification at small lengths.
 */
module PickSelection

open util/ordering[Idx] as ord

sig Idx {}
sig Rec {}

one sig Call {
  input: Idx -> lone Rec,          // `inputs`
  chosen: Idx -> lone Idx,         // `chosen_indices`: a vector, position -> index
  var output: Idx -> lone Rec,     // `out`
  var scan: lone Idx               // loop index; none when the loop has ended
}

fact InputIsASequence {
  all i: Call.input.Rec | ord/prevs[i] in Call.input.Rec
}

pred emits[i: Idx] { i in Idx.(Call.chosen) }

pred copyRecord {
  emits[Call.scan]
  Call.output' = Call.output + ord/min[Idx - Call.output.Rec] -> Call.input[Call.scan]
}
pred skipRecord {
  not emits[Call.scan]
  Call.output' = Call.output
}

// One iteration. Once the loop has ended, `scan` is empty and this changes nothing.
pred loop {
  copyRecord or skipRecord
  Call.scan' = ord/next[Call.scan] & Call.input.Rec
}

fact Traces {
  no Call.output
  Call.scan = ord/first & Call.input.Rec
  always loop
}

fun selected: set Idx { Call.input.Rec & Idx.(Call.chosen) }

assert LIVa_OutputIsTheChosenSubsequence {
  always (no Call.scan implies {
    #Call.output = #selected
    all o: Call.output.Rec, i: selected |
      #(ord/prevs[o]) = #(ord/prevs[i] & selected) implies Call.output[o] = Call.input[i]
  })
}

check LIVa_OutputIsTheChosenSubsequence for 6 but 5 Int, 8 steps expect 0

// Attack survived: marked last-to-first, with a repeat and an index past the input.
run Attack_ReversedRepeatedAndStrayMarks {
  let a = ord/first, b = ord/next[a], c = ord/next[b], d = ord/next[c] {
    Call.input.Rec = a + b + c
    Call.chosen = a -> c + b -> a + c -> d + d -> a
    Call.input[a] != Call.input[c]
    eventually (no Call.scan and Call.output = a -> Call.input[a] + b -> Call.input[c])
  }
} for 6 but 5 Int, 8 steps expect 1

// Attack survived: equal records around a different one keep their places ([x, y, x]).
run Attack_EqualRecordsKeepTheirPlaces {
  let a = ord/first, b = ord/next[a], c = ord/next[b] {
    Call.input.Rec = a + b + c
    Call.input[a] = Call.input[c]
    Call.input[a] != Call.input[b]
    Call.chosen = a -> c + b -> a + c -> b
    eventually (no Call.scan and Call.output = Call.input)
  }
} for 6 but 5 Int, 8 steps expect 1

run EmptyChoiceWritesNothing {
  some Call.input
  no Call.chosen
  eventually (no Call.scan and no Call.output)
} for 6 but 5 Int, 8 steps expect 1
