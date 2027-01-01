#!/bin/bash
# TB s3, RFC-0013 s6 no. 1: diff the last two outputs. The pipeline is itself recorded, so a second run compares its own empty block.
. "$(dirname "$0")/lib.sh"; repo r
shell '' $'777;r\techo one\\r
777;r\techo two\\r
777;r\tseam <(reel out -2) <(reel out -1)\\r
quit\tq
777;r\treel list | cat > $LOG\\r
777;r\texit\\r'
grep -q 'seam <(' "$LOG" || verdict ok
verdict no "the seam pipeline is in the ring; -1 and -2 now name 'seam ...' and 'echo two', not the two commands"
