//! Bash integration script generator (`stride init bash [--with-z] [--cmd <name>]`,
//! RFC-0004 §6, RFC-0007 §7.4, RFC-0009 §7.2, Issues #20 & #42).
//!
//! Emits `COLLET_STRIDE_INIT="v3:osc133"`, a zero-fork `PS0` timer + raw `OSC 133;C`,
//! a single-invocation `PROMPT_COMMAND` emitting raw `OSC 133;D;<exit>` after commands,
//! zero-fork `${_j@P}` job count, Bash 5.1–5.3 safe zero-fork history helper, `Ctrl-R`
//! inline drawer Readline binding, Stage B `libstride.so` `enable -f` probe with
//! automatic silent Stage A fallback, and optional `z` / `zi` directory jumper functions.

/// Exported shell integration protocol marker checked by `stride doctor`.
pub const STRIDE_INIT_VERSION: &str = "v3:osc133";

/// Options for `stride init bash`.
#[derive(Debug, Clone)]
pub struct InitBashOpts {
    pub with_z: bool,
    pub verbs: bool,
    pub cd_cmd: Option<String>,
    pub stride_bin: String,
}

/// Render the deterministic Bash 5.1–5.3 integration script.
#[must_use]
pub fn render_bash_init(opts: &InitBashOpts) -> String {
    let bin = shell_single_quote(&opts.stride_bin);
    let mut out = String::with_capacity(2400);
    out.push_str("# stride bash integration (Stage A + optional Stage B libstride.so)\n");
    out.push_str(&format!(
        "export COLLET_STRIDE_INIT=\"{STRIDE_INIT_VERSION}\"\n"
    ));
    out.push_str(&format!("__STRIDE_BIN={bin}\n"));
    out.push_str("__stride_pad=\"x\"\n");
    out.push_str("__stride_start_us=0\n");
    out.push_str("__stride_has_cmd=0\n");
    out.push_str("__stride_last_hist_num=\"\"\n");
    out.push_str("__stride_stage=\"A\"\n");
    out.push_str("__collet_reel_nonce=\"${COLLET_REEL_NONCE:-}\"\n");
    out.push_str("unset COLLET_REEL_NONCE\n\n");

    out.push_str(
        r#"if (( BASH_VERSINFO[0] > 5 || (BASH_VERSINFO[0] == 5 && BASH_VERSINFO[1] >= 3) )); then
  eval '__stride_read_hist1() { __stride_hist_line="${ HISTTIMEFORMAT="" builtin history 1; }"; }'
else
  __stride_read_hist1() { __stride_hist_line="$(HISTTIMEFORMAT='' builtin history 1 2>/dev/null)"; }
fi

__stride_try_stage_b() {
  if [[ "${STRIDE_DISABLE_BUILTIN:-0}" == "1" ]]; then
    return 0
  fi
  local lib=""
  local cand
  for cand in \
    "${STRIDE_LIB:-}" \
    "${HOME}/.local/lib/bash/libstride.so" \
    "/usr/lib64/bash/libstride.so" \
    "/run/host/usr/lib64/bash/libstride.so"; do
    if [[ -n "$cand" && -r "$cand" ]]; then
      lib="$cand"
      break
    fi
  done
  if [[ -n "$lib" ]]; then
    if enable -f "$lib" stride 2>/dev/null; then
      if stride attach 2>/dev/null; then
        __stride_stage="B"
      fi
    fi
  fi
}

__stride_b64() {
  local LC_ALL=C s="$1" t="ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
  local i=0 n=${#s} out="" a b c v
  while (( i < n )); do
    printf -v a '%d' "'${s:i:1}"
    if (( i + 1 < n )); then printf -v b '%d' "'${s:i+1:1}"; else b=0; fi
    if (( i + 2 < n )); then printf -v c '%d' "'${s:i+2:1}"; else c=0; fi
    v=$(( (a << 16) | (b << 8) | c ))
    out+="${t:(v>>18)&63:1}${t:(v>>12)&63:1}"
    if (( i + 1 < n )); then out+="${t:(v>>6)&63:1}"; else out+="="; fi
    if (( i + 2 < n )); then out+="${t:v&63:1}"; else out+="="; fi
    i=$(( i + 3 ))
  done
  __stride_b64_out="$out"
}

__stride_emit_osc133_c() {
  local __stride_hist_line="" __stride_b64_out="" cmd_b64="IA==" cwd_b64=""
  __stride_read_hist1
  if [[ "$__stride_hist_line" =~ ^[[:space:]]*([0-9]+)[*[:space:]][[:space:]](.*)$ ]]; then
    local hnum="${BASH_REMATCH[1]}"
    local raw_cmd="${BASH_REMATCH[2]}"
    if [[ "$hnum" != "$__stride_last_hist_num" ]]; then
      __stride_b64 "$raw_cmd"
      cmd_b64="$__stride_b64_out"
    fi
  fi
  __stride_b64 "$PWD"
  cwd_b64="$__stride_b64_out"
  printf '\033]133;C;nonce=%s;cmd=%s;cwd=%s\033\\' "$__collet_reel_nonce" "$cmd_b64" "$cwd_b64"
}

__stride_prompt_hook() {
  local last_status=$?
  if (( __stride_has_cmd )); then
    if [[ -n "$__collet_reel_nonce" ]]; then
      printf '\e]133;D;%d;nonce=%s\e\\' "$last_status" "$__collet_reel_nonce"
    else
      printf '\e]133;D;%d\e\\' "$last_status"
    fi
    __stride_has_cmd=0
  fi

  local dur_ms=0
  if (( __stride_start_us > 0 )); then
    local now_us=$(( 10#${EPOCHREALTIME/./} ))
    if (( now_us > __stride_start_us )); then
      dur_ms=$(( (now_us - __stride_start_us) / 1000 ))
    fi
  fi
  __stride_start_us=0

  local _j='\j'
  local job_count="${_j@P}"

  local cmd_to_record=""
  local __stride_hist_line=""
  __stride_read_hist1
  if [[ "$__stride_hist_line" =~ ^[[:space:]]*([0-9]+)[*[:space:]][[:space:]](.*)$ ]]; then
    local hnum="${BASH_REMATCH[1]}"
    if [[ "$hnum" != "$__stride_last_hist_num" ]]; then
      __stride_last_hist_num="$hnum"
      cmd_to_record="${BASH_REMATCH[2]}"
    fi
  fi

  local -a extra_args=()
  if [[ -n "${STRIDE_STAMP:-}" ]]; then
    extra_args+=(--stamp "$STRIDE_STAMP")
  fi
  if [[ "${STRIDE_CLOCK:-0}" == "1" ]]; then
    local __stride_clock=""
    printf -v __stride_clock '%(%H:%M)T' -1
    extra_args+=(--clock "$__stride_clock")
  fi
  if [[ -n "${STRIDE_STYLE:-}" ]]; then
    extra_args+=(--style "$STRIDE_STYLE")
  fi

  PS1="$("$__STRIDE_BIN" hook \
    --status "$last_status" \
    --duration-ms "$dur_ms" \
    --jobs "$job_count" \
    --cols "${COLUMNS:-80}" \
    --session "$$" \
    --cmd "$cmd_to_record" \
    "${extra_args[@]}" 2>/dev/null)" || PS1='\$ '
}

__stride_ctrl_r() {
  local selected
  local rc=0
  selected="$("$__STRIDE_BIN" search --inline --query "$READLINE_LINE" --session "$$")" || rc=$?
  if (( rc == 130 )); then
    return 0
  fi
  if [[ -n "$selected" ]]; then
    READLINE_LINE="$selected"
    READLINE_POINT=${#READLINE_LINE}
  fi
  return $rc
}

if [[ -n "$__collet_reel_nonce" ]]; then
  if (( BASH_VERSINFO[0] > 5 || (BASH_VERSINFO[0] == 5 && BASH_VERSINFO[1] >= 3) )); then
    eval 'PS0='\''${__stride_pad:0:$((__stride_start_us=10#${EPOCHREALTIME/./}, __stride_has_cmd=1, 0))}${ __stride_emit_osc133_c; }'\'''
  else
    PS0='${__stride_pad:0:$((__stride_start_us=10#${EPOCHREALTIME/./}, __stride_has_cmd=1, 0))}$(__stride_emit_osc133_c)'
  fi
else
  PS0='${__stride_pad:0:$((__stride_start_us=10#${EPOCHREALTIME/./}, __stride_has_cmd=1, 0))}\e]133;C\e\\'
fi
if [[ -z "${PROMPT_COMMAND:-}" ]]; then
  PROMPT_COMMAND="__stride_prompt_hook"
elif [[ "$PROMPT_COMMAND" != *"__stride_prompt_hook"* ]]; then
  PROMPT_COMMAND="__stride_prompt_hook;${PROMPT_COMMAND}"
fi

if [[ $- == *i* ]]; then
  builtin bind -x '"\C-r":__stride_ctrl_r' 2>/dev/null || true
  __stride_try_stage_b
fi
"#,
    );

    if opts.with_z {
        out.push_str(
            r#"
z() {
  if [[ $# -eq 0 ]]; then
    builtin cd -- "$HOME" || return $?
    return 0
  fi
  if [[ $# -eq 1 && -d "$1" ]]; then
    builtin cd -- "$1" || return $?
    return 0
  fi
  local dest
  dest="$("$__STRIDE_BIN" jump query "$@")" || return $?
  if [[ -n "$dest" ]]; then
    builtin cd -- "$dest"
  fi
}

zi() {
  local dest
  local rc=0
  dest="$("$__STRIDE_BIN" jump interactive --query "$*")" || rc=$?
  if (( rc == 130 )); then
    return 0
  fi
  if (( rc != 0 )); then
    return $rc
  fi
  if [[ -n "$dest" ]]; then
    builtin cd -- "$dest"
  fi
}
"#,
        );
    }

    if opts.verbs {
        append_bash_verbs(&mut out);
    }

    if let Some(ref alias_cmd) = opts.cd_cmd
        && !alias_cmd.is_empty()
        && alias_cmd
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        out.push_str(&format!(
            "\n{alias_cmd}() {{\n  builtin cd \"$@\" && \"$__STRIDE_BIN\" jump add \"$PWD\" 2>/dev/null\n}}\n"
        ));
    }

    out
}

fn append_bash_verbs(out: &mut String) {
    out.push_str(
        r#"
__collet_edit_loc() {
  local path="" line="" col=""
  if (( $# > 0 )); then
    path="$1"
    line="${2:-1}"
    col="${3:-1}"
  else
    IFS= read -r -d '' path || return 0
    IFS= read -r -d '' line || line=1
    IFS= read -r -d '' col || col=1
  fi
  [[ -z "$path" ]] && return 0
  line="${line:-1}"
  col="${col:-1}"
  local ed="${VISUAL:-${EDITOR:-vi}}"
  local ed_base="${ed##*/}"
  local -a cmd=()
  case "$ed_base" in
    strop) cmd=("$ed" "+${line}" "$path") ;;
    hx) cmd=("$ed" "${path}:${line}:${col}") ;;
    nvim|vim|vi) cmd=("$ed" "+${line}" "$path") ;;
    code|code-insiders) cmd=("$ed" --goto "${path}:${line}:${col}") ;;
    emacs|emacsclient) cmd=("$ed" "+${line}:${col}" "$path") ;;
    nano) cmd=("$ed" "+${line},${col}" "$path") ;;
    *) cmd=("$ed" "$path") ;;
  esac
  if [[ -r /dev/tty ]]; then
    "${cmd[@]}" </dev/tty
  else
    "${cmd[@]}"
  fi
}

if [[ -z "$(type -t seame 2>/dev/null)" ]]; then
  seame() {
    local rc=0
    seam --locate=nul "$@" | __collet_edit_loc
    rc="${PIPESTATUS[0]:-0}"
    if (( rc == 130 || rc == 1 )); then
      return 0
    fi
    return "$rc"
  }
fi

if [[ -z "$(type -t rgs 2>/dev/null)" ]]; then
  rgs() {
    local rc=0
    rg --json "$@" | seam --locate=nul | __collet_edit_loc
    rc="${PIPESTATUS[1]:-0}"
    if (( rc == 130 || rc == 1 )); then
      return 0
    fi
    return "$rc"
  }
fi

if [[ -z "$(type -t cks 2>/dev/null)" ]]; then
  cks() {
    local rc=0
    cargo check --message-format=json "$@" | seam --locate=nul | __collet_edit_loc
    rc="${PIPESTATUS[1]:-0}"
    if (( rc == 130 || rc == 1 )); then
      return 0
    fi
    return "$rc"
  }
fi

if [[ -z "$(type -t gls 2>/dev/null)" ]]; then
  gls() {
    local oid="" rc=0
    while true; do
      rc=0
      oid="$(git log --format=$'%h\t%cr\t%an\t%s' "$@" | "$__STRIDE_BIN" pick --delimiter=$'\t' --show 1,2,3,4 --emit 1)" || rc=$?
      if (( rc == 130 || rc == 1 )); then
        return 0
      fi
      if (( rc != 0 )); then
        return "$rc"
      fi
      [[ -z "$oid" ]] && return 0
      seam "${oid}~1..${oid}" || true
    done
  }
fi

__stride_ctrl_t() {
  local out="" item="" q=""
  while IFS= read -r -d '' item; do
    printf -v q '%q' "$item"
    out+="${out:+ }${q}"
  done < <(fd --print0 2>/dev/null | "$__STRIDE_BIN" pick --read0 --print0 --multi)
  if [[ -n "$out" ]]; then
    READLINE_LINE="${READLINE_LINE:0:$READLINE_POINT}${out}${READLINE_LINE:$READLINE_POINT}"
    READLINE_POINT=$(( READLINE_POINT + ${#out} ))
  fi
  return 0
}

__stride_alt_c() {
  local dest="" rc=0
  dest="$("$__STRIDE_BIN" jump interactive)" || rc=$?
  if (( rc == 130 || rc == 1 )); then
    return 0
  fi
  if [[ -n "$dest" ]]; then
    builtin cd -- "$dest" || return 0
  fi
  return 0
}

if [[ $- == *i* ]]; then
  builtin bind -x '"\C-t":__stride_ctrl_t' 2>/dev/null || true
  builtin bind -x '"\ec":__stride_alt_c' 2>/dev/null || true
fi
"#,
    );
}

fn shell_single_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len().saturating_add(2));
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bash_init_emits_osc133_zero_fork_jobs_and_bash51_53_safe_history() {
        let script = render_bash_init(&InitBashOpts {
            with_z: true,
            verbs: false,
            cd_cmd: None,
            stride_bin: "/usr/local/bin/stride".into(),
        });
        assert!(script.contains(r#"export COLLET_STRIDE_INIT="v3:osc133""#));
        assert!(script.contains(r#"local _j='\j'"#));
        assert!(script.contains(r#"local job_count="${_j@P}""#));
        assert!(!script.contains("builtin jobs -p"));
        assert!(script.contains(r#"printf '\e]133;D;%d\e\\' "$last_status""#));
        assert!(script.contains(r#"\e]133;C\e\\'"#));
        assert!(!script.contains("\x01"));
        assert!(!script.contains("\x02"));
        assert!(script.contains("BASH_VERSINFO[1] >= 3"));
        assert!(script.contains(r#"eval '__stride_read_hist1()"#));
        assert!(script.contains(r#"__collet_reel_nonce="${COLLET_REEL_NONCE:-}""#));
        assert!(script.contains("unset COLLET_REEL_NONCE"));
        assert!(script.contains(
            r#"printf '\e]133;D;%d;nonce=%s\e\\' "$last_status" "$__collet_reel_nonce""#
        ));
        assert!(script.contains("133;C;nonce=%s;cmd=%s;cwd=%s"));
    }
}
