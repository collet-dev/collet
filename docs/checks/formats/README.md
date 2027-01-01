# Captured formats

Captured on 2027-01-01 from release binaries built at commit `6ecc7a6bc04f950191440a5580834de9c35d9bf4` (`cargo build --release --locked`).
`gauge`, `seam`, `stride` and `reel` each print version `0.7.0`; the Bash builtin `libstride_builtin.so` comes from the same build and has no version flag.

- `help/<binary>.txt`: `--help` of the binary and of every subcommand, at 100 columns without colour. Each block starts with its command.
- `samples/`: one file per machine output, byte for byte, except that the temporary directory is written `$TMP`.

**Conditions.** `HOME` and the `XDG_*` directories were empty temporary directories. The commands ran in new user, process, network and host-name namespaces, so `gauge` saw only throwaway processes (owner shown as `root`). The repository had one commit of `a.txt` and an unstaged edit. Two commands and two directories had been recorded in the history store. Times, pids, sizes and object ids differ on every run.

| Sample | Exit status | Command |
|---|---|---|
| `samples/gauge-summary.json` | 0 | `` gauge --summary --json `` |
| `samples/gauge-snapshot.json` | 0 | `` gauge --json `` |
| `samples/gauge-snapshot.jsonl` | 0 | `` gauge --jsonl -n 2 -i 200 `` |
| `samples/gauge-ports.json` | 0 | `` gauge --ports --json `` |
| `samples/gauge-ports.jsonl` | 0 | `` gauge --ports --jsonl `` |
| `samples/gauge-procs.jsonl` | 0 | `` gauge --procs --jsonl `` |
| `samples/gauge-signal.json` | 0 | `` gauge signal --pid 7 --start-ticks 1872063 --sig TERM --json `` |
| `samples/seam-diff.json` | 0 | `` seam --json `` |
| `samples/seam-diff-full.json` | 0 | `` seam --json=full `` |
| `samples/seam-diff.jsonl` | 0 | `` seam --jsonl `` |
| `samples/seam-error.json` | 3 | `` seam --json no-such-revision `` |
| `samples/stride-prompt.json` | 0 | `` stride prompt --json --status 0 --cwd $TMP/work/repo `` |
| `samples/stride-history.json` | 0 | `` stride history --json `` |
| `samples/stride-history.jsonl` | 0 | `` stride history --jsonl `` |
| `samples/stride-jump-query.json` | 0 | `` stride jump query --json alpha `` |
| `samples/stride-jump-list.json` | 0 | `` stride jump list --json `` |
| `samples/stride-pick.json` | 0 | `` printf "alpha\nbeta\n" \| stride pick --filter=alp --json `` |
| `samples/stride-pick.jsonl` | 0 | `` printf '{"name":"alpha","n":1}\n{"name":"beta","n":2}\n' \| stride pick --jsonl --show name --filter=alp `` |
| `samples/stride-pick.nul` | 0 | `` printf "a b.txt\0c.txt\0" \| stride pick --read0 --print0 --multi --filter=txt `` |
| `samples/stride-complete.json` | 0 | `` stride complete --json --line "git che" --cursor 7 `` |
| `samples/stride-theme-check.json` | 0 | `` stride theme check --json `` |
| `samples/stride-theme-list.json` | 0 | `` stride theme list --json `` |
| `samples/stride-doctor.json` | 1 | `` stride doctor --json `` |
| `samples/reel-list.json` | not recorded | `reel list --json` |
| `samples/reel-list.jsonl` | not recorded | `reel list --jsonl` |
| `samples/reel-locs.json` | not recorded | `reel locs -n 2 --json` |
| `samples/reel-locs.jsonl` | not recorded | `reel locs -n 2 --jsonl` |
| `samples/reel-status.json` | not recorded | `reel status --json` |

`seam-error.json` is standard output; a message also went to standard error. In `stride-pick.nul` each record ends with a NUL byte.
The `reel` samples were written by commands typed by a script into a recorded Bash session (`reel exec -- bash`, with `stride init bash` loaded) on a pseudo-terminal. That session had run `printf 'src/main.rs:3:5: error: example\n'` and `echo hello` before them.

**Not captured, because a person has to choose on an interactive terminal:** `seam --locate` and `seam --locate=nul` (`path:line:col`, or three fields each ended by NUL), `seam --pick-hunk` (one unified patch), `stride search`, `stride jump interactive`, and `stride pick` without `--filter`.
