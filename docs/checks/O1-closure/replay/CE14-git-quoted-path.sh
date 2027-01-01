#!/bin/bash
# git diff | seam: git quotes unusual paths; seam shows the quoted form as if it were the path, and hands it to the editor.
. "$(dirname "$0")/lib.sh"; repo r; echo a > 'é.txt'; run git add .; run git commit -qm 1; echo b > 'é.txt'
run bash -c 'git diff | seam --jsonl' | grep -o '"new_path":[^,]*' >> "$LOG"
tty $'quit\t\\r' bash -c "$V"'git diff | seam --locate=nul | __collet_edit_loc'
grep -q '"new_path":"é.txt"' "$LOG" && verdict ok || verdict no "the path is not é.txt"
