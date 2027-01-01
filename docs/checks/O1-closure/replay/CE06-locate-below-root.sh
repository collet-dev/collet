#!/bin/bash
# RFC-0010 s7: seame and cks open the editor on the location. Below the root the path is relative to the root, not to the shell.
. "$(dirname "$0")/lib.sh"; repo r; mkdir -p sub; echo a > sub/f; run git add .; run git commit -qm 1; echo b > sub/f; cd sub
tty $'quit\t\\r' bash -c "$V seame"
mkdir -p ../p/src; cd ../p/src; printf '[package]\nname="p"\nversion="0.1.0"\nedition="2021"\n' > ../Cargo.toml; echo 'pub fn f() -> u8 { "x" }' > lib.rs
[ -e "$W/stub/cargo" ] && tty $'loc 1/1\t\\r' bash -c "$V cks --offline"
grep -q '\[sub/f\]\|\[src/lib.rs\]' "$LOG" && verdict no "the editor, started in sub, is given sub/f (and in src, src/lib.rs): files that do not exist" || verdict ok
