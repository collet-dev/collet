#!/usr/bin/env python3
"""CE4. A pid is reused within one clock tick (10 ms), so pid and start_ticks are both equal:
gauge signals the new process for a record gauge itself wrote about the old one. The pid
counter of the private namespace is set by hand; on a real machine it must wrap in that tick."""
from boot import *; boot()
from lib import *
import json
def quick(at):
    open('/proc/sys/kernel/ns_last_pid','w').write(str(at-1)); p=os.fork()
    if p==0: time.sleep(1000); os._exit(0)
    return p
for i in range(3000):
    A=quick(5000); out=subprocess.run(['gauge','--procs','--jsonl','--sample-ms','0'],capture_output=True,text=True).stdout
    end(A); N=quick(5000); rec=next((l for l in out.split('\n') if '"pid":5000,' in l),None)
    if rec and N==A and ticks(N)==json.loads(rec)['start_ticks']: break
    end(N)
else: verdict(False,'no collision in 3000 attempts')
print('attempt',i+1,'| record of the ended process:',rec[-150:]); print(f'new process {N} start_ticks {ticks(N)}')
print(subprocess.run(['gauge','signal','--stdin-jsonl','--sig','TERM'],input=rec+'\n',capture_output=True,text=True).stdout)
time.sleep(.1); n=state(N); verdict('killed' in n, f'new process: {n}')
