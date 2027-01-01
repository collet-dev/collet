#!/bin/bash
# RFC-0003 s2.4: seam --pick-hunk | git apply --cached. Refused when the last line gains a newline, for Latin-1 text, and for a tab in the name.
. "$(dirname "$0")/lib.sh"; bad=0
try() { ( repo "$1"; printf "$3" > "$2"; run git add .; run git commit -qm 1; printf "$4" > "$2"
  tty $'.\t\\r\n.\tq' bash -c 'seam --pick-hunk | git apply --cached 2>> $LOG; echo "'"$1"': status ${PIPESTATUS[*]}; staged: $(git diff --cached --numstat)" >> $LOG'
  run git diff --quiet ) || bad=1; cd "$W/w"; }
try 'append a line to a file without a final newline' f 'a\nb' 'a\nb\nc\n'
try 'add only the final newline' f 'a\nb' 'a\nb\n'
try 'Latin-1 text next to the edit' f 'a\ncaf\351\n' 'a\nb\ncaf\351\n'
try 'tab in the file name' $'t\tab' 'a\n' 'a\nb\n'
try 'control: plain edit' f 'a\n' 'a\nb\n'
[ $bad = 0 ] && verdict ok || verdict no "git apply refuses the patch, or nothing is staged"
