#!/bin/bash
# TB s3: commit history -> pick -> diff viewer. seam gets a bare commit id and shows commit..worktree, not the commit.
. "$(dirname "$0")/lib.sh"; repo r
for i in 1 2 3; do echo "line $i" >> f; run git add f; run git commit -qm "commit $i"; done
stub seam 'echo "seam called with: $*" >> "$LOG"; '"$BIN"'/seam --inline --color never "$@" >> "$LOG"'
tty $'select\tcommit 2\nselect|commit\t\\r' bash -c $'git log --format=$\'%h\\t%cr\\t%an\\t%s\' | stride pick --delimiter=$\'\\t\' --show 1,2,3,4 --emit 1 | xargs -r seam'
echo "--- the picked commit, by git show:" >> "$LOG"; run git show --format=%s HEAD~1 | grep -E '^(commit|[+-]line)' >> "$LOG"
sed '/by git show/,$d' "$LOG" | grep -q '+line 2' && verdict ok || verdict no "commit 2 adds 'line 2'; seam shows the addition of 'line 3'"
