#!/bin/bash
# RFC-0013 s6 no. 2: pick a file:line from the last failed build. `lake build` prints "error: path:line:col: text":
# reel locs finds nothing, while seam --lens=loc reads the same text.
. "$(dirname "$0")/lib.sh"; repo r; echo 'error: Foo/Bar.lean:3:5: unknown identifier' > out
shell '' $'777;r\tcat out\\r
777;r\treel locs --jsonl > ../locs; echo "reel locs: status $?, $(wc -l < ../locs) records" >> $LOG\\r
777;r\texit\\r'
echo "seam --lens=loc on the same text: $(run seam --lens=loc --inline --color never < out)" >> "$LOG"
grep -q ' 1 records' "$LOG" && verdict ok || verdict no "reel locs extracts no location from a Lean error"
