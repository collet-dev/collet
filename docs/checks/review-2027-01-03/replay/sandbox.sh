#!/usr/bin/env bash
# sandbox.sh SCRIPT: run one replay in a fresh world. Clean environment, every state directory under
# $REPLAY_TMP, private user, pid, mount and network namespace: a signal reaches only what the replay started.
#   COLLET_BIN_DIR  the directory with gauge, seam, stride and reel
#   REPLAY_TMP      an existing directory outside any repository
# Exit 10: the bad outcome happened. 1: it did not. 2: the replay did not get there.
set -eu
die() { echo "$1" >&2; exit 2; }
bin=$(cd "${COLLET_BIN_DIR:-/nonexistent}" 2>/dev/null && pwd) && [ -x "$bin/gauge" ] && [ -x "$bin/reel" ] || die "set COLLET_BIN_DIR"
[ -d "${REPLAY_TMP:-}" ] || die "set REPLAY_TMP to an existing directory outside any repository"
here=$(cd "$(dirname "$0")" && pwd); script=$(readlink -f "$1")
w=$(mktemp -d "$(cd "$REPLAY_TMP" && pwd)/w.XXXXXX"); trap 'rm -rf "$w"' EXIT
mkdir -p "$w"/{home,config,data,state,cache,tmp}; mkdir -m 700 "$w/run"; cd "$w"
set +e
env -i HOME="$w/home" XDG_CONFIG_HOME="$w/config" XDG_DATA_HOME="$w/data" XDG_STATE_HOME="$w/state" XDG_CACHE_HOME="$w/cache" \
  XDG_RUNTIME_DIR="$w/run" TMPDIR="$w/tmp" REPLAY_WORLD="$w" PYTHONPATH="$here" PYTHONDONTWRITEBYTECODE=1 \
  GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null GIT_OPTIONAL_LOCKS=0 \
  PATH="$bin:/usr/bin:/bin" TERM=xterm-256color LANG=C.UTF-8 SHELL=/bin/bash \
  setsid -w unshare --user --map-root-user --pid --net --mount --fork --kill-child --mount-proc -- python3 "$script" </dev/null
exit $?
