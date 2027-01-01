#!/bin/bash
# RFC-0010 s7: gls loops "preserving cursor & query across picks", and shows each picked commit. The query is lost; the first commit cannot be shown.
. "$(dirname "$0")/lib.sh"; repo r
for i in first second; do echo $i >> f; run git add f; run git commit -qm "$i"; done
stub seam 'echo "seam called with: $*" >> "$LOG"; '"$BIN"'/seam --inline --color never "$@" >> "$LOG" 2>&1'
stub stride 'echo "drawer opened" >> "$LOG"; exec '"$BIN"'/stride "$@"'
# second pick: only Enter. With the query kept it would pick "first" again; without it, the newest commit.
run git log --format='%h %s' >> "$LOG"
tty $'select\tfirst\n.\t\\r\nselect\t\\r\nselect\t\\x1b' bash -c "$V gls"
a=$(grep -c 'no parent' "$LOG"); b=$(grep 'called with' "$LOG" | sort -u | wc -l)
[ "$a" = 0 ] && [ "$b" = 1 ] && verdict ok || verdict no "picking 'first': seam refuses it; Enter on the reopened drawer picks another commit"
