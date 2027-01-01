#!/bin/bash
# RFC-0010 s6.3, s7: interactive edit handoff. EDITOR="nvim -f" (git and others accept this form) is run as one program name.
. "$(dirname "$0")/lib.sh"; repo r; echo a > f
ED='nvim -f' tty $'quit\t\\r' bash -c "$V"'seame f 2>> $LOG; echo "status of seame: $?" >> $LOG'
grep -q 'editor started' "$LOG" && verdict ok || verdict no "the editor is not started, and seame returns 0"
