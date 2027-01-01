#!/bin/bash
# stride pick reads at most 200 000 records (or 32 MiB): later ones are dropped without a message.
. "$(dirname "$0")/lib.sh"
run bash -c 'seq 200001 | stride pick --filter=200001; echo "seq 200001 | stride pick --filter=200001: status ${PIPESTATUS[*]}"' > "$LOG" 2>&1
grep -qx 200001 "$LOG" && verdict ok || verdict no "the record exists on stdin; the answer is 'no match' and stderr is empty"
