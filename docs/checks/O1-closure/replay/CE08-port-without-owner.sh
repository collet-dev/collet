#!/bin/bash
# TB s3: port -> pick -> signal. A port whose owner is not visible has pid null; gauge signal calls that line invalid JSONL.
. "$(dirname "$0")/lib.sh"
cat > s.py <<'P'
import socket,subprocess,sys
l,r=socket.socketpair();s=socket.socket();s.bind(("0.0.0.0",41000));s.listen();socket.send_fds(l,[b"x"],[s.fileno()]);s.close()  # open in no process
subprocess.run(["bash","-c",r"gauge --ports --jsonl | tee -a $LOG | stride pick --jsonl --show command,local_port --filter=41000 | gauge signal --stdin-jsonl >> $LOG 2>&1; echo status ${PIPESTATUS[*]} >> $LOG"])
P
run unshare --user --map-root-user --pid --net --fork --mount-proc -- python3 -I s.py </dev/null
grep -q 'invalid JSONL' "$LOG" && verdict no "the row emitted by gauge --ports is refused as malformed" || verdict ok
