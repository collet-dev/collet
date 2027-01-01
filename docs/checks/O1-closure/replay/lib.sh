# Shared by the replays: a throwaway world with a clean environment. Usage: . lib.sh
set -u
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
BIN=$(cd "${COLLET_BIN_DIR:-/nonexistent}" && pwd) && [ -x "$BIN/seam" ] || { echo "set COLLET_BIN_DIR to the directory with gauge, seam, stride and reel" >&2; exit 2; }
W=$(mktemp -d "${O1_TMP:-$here}/w.XXXXXX"); trap 'rm -rf "$W"' EXIT
mkdir -p "$W"/{home,run,tmp,stub,w}; chmod 700 "$W/run"; LOG=$W/log; : > "$LOG"; cd "$W/w"
for t in rg fd cargo rustc; do f=$(command -v $t) && ln -s "$(realpath "$f")" "$W/stub/$t"; done
run() { env -i PATH="$W/stub:$BIN:/usr/bin:/bin" HOME="$W/home" XDG_CONFIG_HOME="$W/home/c" XDG_DATA_HOME="$W/home/d" XDG_STATE_HOME="$W/home/s" \
  XDG_CACHE_HOME="$W/home/k" XDG_RUNTIME_DIR="$W/run" TMPDIR="$W/tmp" CARGO_HOME="$W/home/cargo" GIT_CONFIG_NOSYSTEM=1 GIT_CEILING_DIRECTORIES="$W" \
  TERM=xterm-256color LANG=C.UTF-8 EDITOR="${ED:-$W/stub/nvim}" LOG="$LOG" nice -n 19 "$@"; }
stub() { printf '#!/bin/bash\n%s\n' "$2" > "$W/stub/$1"; chmod +x "$W/stub/$1"; }
stub nvim 'printf "editor started in %s with:" "${PWD##*/}" >> "$LOG"; printf " [%s]" "$@" >> "$LOG"; echo >> "$LOG"'
# tty KEYSCRIPT CMD...: run CMD on a scripted terminal. KEYSCRIPT: lines of  regex<TAB>keys
tty() { local k=$1; shift; run python3 -I "$here/tty.py" "$k" "$@" </dev/null; }
# shell RC KEYSCRIPT: the same for an interactive bash with the generated integration, recorded by reel
shell() { printf 'PROMPT_COMMAND=\047printf "\\e]777;r\\a"\047\nunset HISTCONTROL\n%s\neval "$(stride init bash --verbs --with-z)"\n' "$1" > "$W/rc"
  tty "$2" reel exec -- bash --noprofile --rcfile "$W/rc" -i; }
repo() { run git init -q -b main "$1"; run git config --global user.email a@example.invalid; run git config --global user.name A; cd "$1"; }
V='eval "$(stride init bash --verbs --with-z)"; '
verdict() { echo "--- record of the stub at the end:"; cat "$LOG"; if [ "$1" = ok ]; then echo "RESULT: as documented"; exit 0; else echo "RESULT: NOT as documented: $2"; exit 1; fi; }
