#!/usr/bin/env bash
# Dual-Home packaging & ELF ABI verification gate (RFC-0001 §5.1, Issue #5).
#
# Verifies:
# 1. Static `x86_64-unknown-linux-musl` binaries (`gauge`, `seam`, `stride`, `reel`) have
#    ZERO `PT_INTERP` dynamic interpreter segments.
# 2. `libstride.so` (`stride-builtin`) exports strictly `{stride_builtin, stride_struct}`,
#    sets SONAME `libstride.so`, links only allowed baseline system libraries, stays
#    <= 512 KiB, and stays within the configured glibc symbol version ceiling (default `2.28`).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

MAX_GLIBC="${COLLET_MAX_GLIBC:-2.28}"
RUN_MUSL=1
RUN_LIBSTRIDE=1
VERIFY_STATIC_BIN=""
VERIFY_LIBSTRIDE_SO=""

usage() {
  cat <<'EOF' >&2
usage: scripts/verify-packaging.sh [options]
  --musl-only                 Build & verify static musl binaries only
  --libstride-only            Build & verify libstride.so ABI only
  --max-glibc <MAJOR.MINOR>   Maximum allowed GLIBC symbol version (default: 2.28)
  --verify-static-bin <PATH>  Verify an existing binary has no PT_INTERP (no build)
  --verify-libstride <PATH>   Verify an existing libstride.so ELF ABI (no build)
EOF
  exit 2
}

while (( $# > 0 )); do
  case "$1" in
    --musl-only) RUN_LIBSTRIDE=0; shift ;;
    --libstride-only) RUN_MUSL=0; shift ;;
    --max-glibc)
      (( $# >= 2 )) || usage
      MAX_GLIBC="$2"; shift 2 ;;
    --verify-static-bin)
      (( $# >= 2 )) || usage
      VERIFY_STATIC_BIN="$2"; shift 2 ;;
    --verify-libstride)
      (( $# >= 2 )) || usage
      VERIFY_LIBSTRIDE_SO="$2"; shift 2 ;;
    *) usage ;;
  esac
done

version_le() {
  # Returns 0 iff $1 <= $2 using dotted numeric comparison.
  local a="$1" b="$2"
  [[ "$(printf '%s\n%s\n' "$a" "$b" | sort -V | head -n 1)" == "$a" ]]
}

check_static_binary() {
  local bin="$1"
  if [[ ! -f "$bin" ]]; then
    echo "FAIL: missing binary $bin" >&2
    return 1
  fi
  if readelf -l "$bin" | grep -q 'INTERP'; then
    echo "FAIL: dynamic PT_INTERP segment leaked into static musl binary: $bin" >&2
    readelf -l "$bin" | grep -E 'INTERP|Requesting' >&2 || true
    return 1
  fi
  echo "OK: static musl binary (no PT_INTERP): $bin"
}

check_libstride_abi() {
  local so="$1"
  if [[ ! -f "$so" ]]; then
    echo "FAIL: missing shared library $so" >&2
    return 1
  fi

  # 1. Check SONAME
  local soname
  soname="$(readelf -d "$so" | sed -n 's/.*Library soname: \[\(.*\)\].*/\1/p')"
  if [[ "$soname" != "libstride.so" ]]; then
    echo "FAIL: unexpected SONAME '$soname' (expected 'libstride.so') in $so" >&2
    return 1
  fi

  # 2. Check NEEDED shared libraries
  local needed bad_needed=0
  while IFS= read -r needed; do
    [[ -z "$needed" ]] && continue
    case "$needed" in
      libc.so.6|libdl.so.2|libpthread.so.0|libgcc_s.so.1|ld-linux-x86-64.so.2) ;;
      *)
        echo "FAIL: unexpected DT_NEEDED library '$needed' in $so" >&2
        bad_needed=1
        ;;
    esac
  done < <(readelf -d "$so" | sed -n 's/.*Shared library: \[\(.*\)\].*/\1/p')
  if (( bad_needed != 0 )); then
    return 1
  fi

  # 3. Check exported defined GLOBAL dynamic symbols are strictly {stride_builtin, stride_struct}
  local exported
  exported="$(
    readelf -W --dyn-syms "$so" \
      | awk '$5 == "GLOBAL" && $6 == "DEFAULT" && $7 != "UND" && $8 != "" { sub(/@.*/, "", $8); print $8 }' \
      | sort -u
  )"
  local expected
  expected="$(printf 'stride_builtin\nstride_struct')"
  if [[ "$exported" != "$expected" ]]; then
    echo "FAIL: exported dynamic symbols mismatch in $so" >&2
    echo "Expected:" >&2
    printf '  %s\n' $expected >&2
    echo "Got:" >&2
    printf '  %s\n' ${exported:-<none>} >&2
    return 1
  fi

  # 4. Check GLIBC symbol version ceiling
  local ver bad_glibc=0 max_seen="0.0"
  while IFS= read -r ver; do
    [[ -z "$ver" ]] && continue
    if ! version_le "$ver" "$max_seen"; then
      max_seen="$ver"
    fi
    if ! version_le "$ver" "$MAX_GLIBC"; then
      echo "FAIL: GLIBC_$ver exceeds ceiling GLIBC_$MAX_GLIBC in $so" >&2
      bad_glibc=1
    fi
  done < <(
    readelf -W --version-info "$so" \
      | grep -oE 'GLIBC_[0-9]+\.[0-9]+(\.[0-9]+)?' \
      | sed 's/^GLIBC_//' \
      | sort -u
  )
  if (( bad_glibc != 0 )); then
    return 1
  fi

  echo "OK: libstride.so ABI clean (SONAME=libstride.so, exports={stride_builtin,stride_struct}, max GLIBC=$max_seen <= $MAX_GLIBC): $so"
}

if [[ -n "$VERIFY_STATIC_BIN" ]]; then
  check_static_binary "$VERIFY_STATIC_BIN"
  exit 0
fi

if [[ -n "$VERIFY_LIBSTRIDE_SO" ]]; then
  check_libstride_abi "$VERIFY_LIBSTRIDE_SO"
  exit 0
fi

if (( RUN_MUSL == 1 )); then
  echo "==> Building static x86_64-unknown-linux-musl binaries (gauge, seam, stride, reel)"
  RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+crt-static" \
    cargo build --release --locked \
      --target x86_64-unknown-linux-musl \
      -p gauge -p seam -p stride -p reel
  for bin in gauge seam stride reel; do
    check_static_binary "$ROOT/target/x86_64-unknown-linux-musl/release/$bin"
  done
fi

if (( RUN_LIBSTRIDE == 1 )); then
  echo "==> Building stride-builtin (libstride.so) for x86_64-unknown-linux-gnu"
  cargo build --release --locked -p stride-builtin --target x86_64-unknown-linux-gnu
  src_so="$ROOT/target/x86_64-unknown-linux-gnu/release/libstride_builtin.so"
  dst_so="$ROOT/target/x86_64-unknown-linux-gnu/release/libstride.so"
  cp -f "$src_so" "$dst_so"
  check_libstride_abi "$dst_so"
  so_bytes="$(stat -c%s "$dst_so")"
  if (( so_bytes > 524288 )); then
    echo "FAIL: libstride.so size ${so_bytes} bytes exceeds 512 KiB (524288 bytes) budget" >&2
    exit 1
  fi
  echo "OK: libstride.so size ${so_bytes} bytes <= 524288 bytes (512 KiB)"
fi

echo "scripts/verify-packaging.sh: PASSED"
