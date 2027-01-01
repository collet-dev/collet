#!/bin/bash
# TB s3, RFC-0013 s6 no. 2: pick a location of the previous command and open it in the editor. The editor is never started.
. "$(dirname "$0")/lib.sh"; repo r
mkdir src; echo 'fn main(){}' > src/main.rs; printf ' --> src/main.rs:1:4\n' > out
shell '' $'777;r\tcat out\\r
777;r\treel locs --jsonl | stride pick --jsonl --show path,line,text | __collet_edit_loc\\r
select\t\\r
777;r\techo "pipeline status: ${PIPESTATUS[*]}" >> $LOG; exit\\r'
grep -q 'editor started.*src/main.rs' "$LOG" && verdict ok || verdict no "a location was picked, the status is 0, and the editor was never started"
