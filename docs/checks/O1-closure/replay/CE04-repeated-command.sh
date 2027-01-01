#!/bin/bash
# RFC-0013 s6: "the last command". With HISTCONTROL=ignoreboth (Debian's default .bashrc) a command line repeated at once is not
# recorded: here the file changes from another terminal between two runs of the same command.
. "$(dirname "$0")/lib.sh"; repo r; echo 'first output' > out
stub show 'cat out; echo "second output" > out'
shell 'HISTCONTROL=ignoreboth' $'777;r\tshow\\r
777;r\tshow\\r
777;r\treel last | cat > $LOG\\r
777;r\texit\\r'
grep -q second "$LOG" && verdict ok || verdict no "the last command printed 'second output'; reel last returns the run before it"
