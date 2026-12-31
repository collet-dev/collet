//! Bash integration script generator (`stride init bash [--with-z] [--cmd <name>]`,
//! RFC-0004 §6, Issue #20).
//!
//! Emits a zero-fork `PS0` timer, single-invocation `PROMPT_COMMAND` calling `stride hook`,
//! `Ctrl-R` inline drawer Readline binding, Stage B `libstride.so` `enable -f` probe with
//! automatic silent Stage A fallback, and optional `z` / `zi` directory jumper functions.

/// Options for `stride init bash`.
#[derive(Debug, Clone)]
pub struct InitBashOpts {
    pub with_z: bool,
    pub cd_cmd: Option<String>,
    pub stride_bin: String,
}

/// Render the deterministic Bash 5.x integration script.
#[must_use]
pub fn render_bash_init(opts: &InitBashOpts) -> String {
    let bin = shell_single_quote(&opts.stride_bin);
    let mut out = String::with_capacity(2048);
    out.push_str("# stride bash integration (Stage A + optional Stage B libstride.so)\n");
    out.push_str(&format!("__STRIDE_BIN={bin}\n"));
    out.push_str("__stride_pad=\"x\"\n");
    out.push_str("__stride_start_us=0\n");
    out.push_str("__stride_last_hist_num=\"\"\n");
    out.push_str("__stride_stage=\"A\"\n\n");

    out.push_str(
        r#"__stride_try_stage_b() {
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

__stride_prompt_hook() {
  local last_status=$?
  local dur_ms=0
  if (( __stride_start_us > 0 )); then
    local now_us=$(( 10#${EPOCHREALTIME/./} ))
    if (( now_us > __stride_start_us )); then
      dur_ms=$(( (now_us - __stride_start_us) / 1000 ))
    fi
  fi
  __stride_start_us=0

  local job_count=0
  local jobs_out
  jobs_out="$(builtin jobs -p 2>/dev/null)"
  if [[ -n "$jobs_out" ]]; then
    local _j
    while IFS= read -r _j; do
      [[ -n "$_j" ]] && job_count=$((job_count + 1))
    done <<< "$jobs_out"
  fi

  local cmd_to_record=""
  local hist_line
  hist_line="$(HISTTIMEFORMAT='' builtin history 1 2>/dev/null)"
  if [[ "$hist_line" =~ ^[[:space:]]*([0-9]+)[[:space:]]+(.*)$ ]]; then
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

PS0='${__stride_pad:0:$((__stride_start_us=10#${EPOCHREALTIME/./}, 0))}'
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
