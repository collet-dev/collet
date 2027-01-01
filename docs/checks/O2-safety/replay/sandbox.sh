#!/usr/bin/env bash
# sandbox.sh SCRIPT [ARGS]: run SCRIPT in a fresh world: clean environment, every state directory
# under $O2_TMP, private user + mount + pid + net namespace. Exit 2: the sandbox cannot be built.
# CG=1: also start in a throwaway cgroup (a transient user scope) and mount only that
# subtree at /sys/fs/cgroup in a private cgroup namespace, so cgroup.kill cannot reach out.
set -eu
die() { echo "$1" >&2; exit 2; }
bin=$(cd "${COLLET_BIN_DIR:-/nonexistent}" 2>/dev/null && pwd) && [ -x "$bin/gauge" ] && [ -x "$bin/stride" ] \
  || die "set COLLET_BIN_DIR to the directory with gauge, seam, stride and reel"
[ -d "${O2_TMP:-}" ] || die "set O2_TMP to an existing directory outside any repository"
base=$(cd "$O2_TMP" && pwd)
script=$(readlink -f "$1"); shift
w=$(mktemp -d "$base/w.XXXXXX")
mkdir -p "$w"/{home,config,data,state,cache,tmp,tools}; mkdir -m 700 "$w/run"
for t in strace tmux; do
  f=$(command -v "$t") || { rm -rf "$w"; die "$t is needed and was not found"; }
  ln -s "$(realpath "$f")" "$w/tools/$t"
done
cd "$w"
cg=(); cgns=(); mnt=()
if [ -n "${CG:-}" ]; then
  cg=(systemd-run --user --scope --quiet --collect --); cgns=(--cgroup)
  mnt=(/bin/sh -c 'mount -t tmpfs none /sys/fs/cgroup && mount -t cgroup2 none /sys/fs/cgroup && exec "$@"' replay-cg)
fi
set +e
"${cg[@]}" env -i HOME="$w/home" XDG_CONFIG_HOME="$w/config" XDG_DATA_HOME="$w/data" XDG_STATE_HOME="$w/state" \
  XDG_CACHE_HOME="$w/cache" XDG_RUNTIME_DIR="$w/run" TMPDIR="$w/tmp" O2_WORLD="$w" O2_OUTER_PIDNS="$(readlink /proc/self/ns/pid)" \
  PATH="$bin:$w/tools:/usr/bin:/bin" TERM=xterm-256color LANG=C.UTF-8 PYTHONDONTWRITEBYTECODE=1 SHELL=/bin/bash \
  setsid -w unshare --user --map-root-user --pid --net --mount "${cgns[@]}" --fork --kill-child --mount-proc -- "${mnt[@]}" "$script" "$@" </dev/null
rc=$?
if [ -n "${KEEP:-}" ]; then echo "world kept: $w"; else rm -rf "$w"; fi
exit $rc
