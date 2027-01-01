# Objective checks

One check per objective of the [world charter](../world-charter.md). A check tries to break the objective on the shipped binaries. It reports counterexamples, or that none was found and up to what bound. It never says that an objective holds.

| Path | What it is |
| :--- | :--- |
| `<O-id>-<name>.md` | The report: counterexamples, their issues, what was searched without a find, the proposed status |
| `<O-id>-<name>/packet.md` | What the writer of the check was given. Known failures are left out on purpose |
| `<O-id>-<name>/review.md` | The review, by someone other than the writer |
| `<O-id>-<name>/` | The test program, its `run.log`, and `replay/`: one script per counterexample with its captured output |
| `formats/` | Help texts and machine output captured from the 0.7.0 binaries |

Only O1 is written and run. O2, O3 and O4 have a packet and no check yet (#109, #110, #111).

## Evidence, not a gate

`O1-closure/o1_closure.py` is evidence of what was found on 0.7.0. It is not one of the five gates and CI does not run it. It exits 1 while counterexamples are open. Each fix adds its own Rust test under `tests/`, and those run with `cargo test --workspace`.

## Run a replay

Build the binaries, name their directory in `COLLET_BIN_DIR`, and run from the root of the repository:

```sh
cargo build --workspace
export O1_TMP=$(mktemp -d)   # an absolute path, outside any repository
COLLET_BIN_DIR=target/debug bash docs/checks/O1-closure/replay/CE01-locs-pick-edit.sh
```

Exit 2 means that the binaries were not found. Exit 1 and `RESULT: NOT as documented` mean that the fault is still there. Compare with the `.out` file beside the script; commit ids, inodes and times differ on every run. The whole search:

```sh
COLLET_BIN_DIR=target/debug python3 -I docs/checks/O1-closure/o1_closure.py
```

Set `O1_TMP`: without it both write their temporary files beside themselves, inside the repository. They need Linux, Bash 5.1 or later, Python 3, git and `unshare` with user namespaces; `rg`, `fd`, `cargo`, `man` and `hyperfine` are used when present. Without one of them the search lists its pipelines as `not yet run`, and **that does not change the exit status**: read the end of the output.

A replay can exit 0 because nothing happened (CE03, CE06 and CE08; see the review). Before one becomes a regression test, it must assert the promised effect.

In the committed log, `$TMP` stands for the temporary directory of the run.

## Safety rules for a check

- **Clean environment.** Every program starts from an explicit environment (`env -i`), never an inherited one, including `VISUAL` and `EDITOR`.
- **Temporary home.** `HOME`, the `XDG_*` directories, `TMPDIR` and `CARGO_HOME` are inside a throwaway directory, and so is every repository. `GIT_CEILING_DIRECTORIES` stops git from looking above it.
- **Private process namespace.** Anything that sends a signal runs in its own user, process and network namespace, and sees only processes that the check started.
- Editors are stubs that record their arguments. Standard input is `/dev/null` unless the pipeline supplies it.
