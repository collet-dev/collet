#!/bin/bash
# RFC-0010 s7: Alt-C is `fd -t d -0 | stride pick` -> cd. It offers the history of visited directories, not the directories here.
. "$(dirname "$0")/lib.sh"; repo r; mkdir childdir
stub rec 'echo "directory after Alt-C: ${PWD##*/}" >> "$LOG"'
shell '' $'777;r\tmkdir ../elsewhere; cd ../elsewhere\\r
777;r\tcd ../r\\r
777;r\t\\x1bc
close\t\\r
.\t\\x15rec\\r
777;r\texit\\r'
grep -q childdir "$LOG" && verdict ok || verdict no "the only directory below r is childdir; Enter on the first offer did not go there"
