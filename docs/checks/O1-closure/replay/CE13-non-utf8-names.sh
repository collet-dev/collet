#!/bin/bash
# fd -0 | stride pick --read0 --print0 (Ctrl-T) and rgs: a file name that is not UTF-8 comes out as another name.
. "$(dirname "$0")/lib.sh"; repo r; n=$'caf\351.txt'; echo needle > "$n"
run bash -c 'printf "%s\0" *.txt | od -An -c; printf "%s\0" *.txt | stride pick --read0 --print0 --filter= | od -An -c' >> "$LOG"
tty $'quit\t\\r' bash -c "$V rgs needle"
[ "$(sed -n 1p "$LOG")" = "$(sed -n 2p "$LOG")" ] && verdict ok || verdict no "the emitted path names no file"
