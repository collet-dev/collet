"""A (pid, start tick) pair is written before any process has it. `gauge signal` refuses it, and later
honours the same line for the process that got the numbers. The replay chooses the pid and the tick."""
from world import *
probe = spawn(4000); off = ticks(probe) - int(time.clock_gettime(time.CLOCK_BOOTTIME) * 100); end(probe)
now = lambda: int(time.clock_gettime(time.CLOCK_BOOTTIME) * 100) + off
for attempt in range(1, 200):
    want = now() + 100                                       # one second from now
    line = json.dumps({'pid': 5000, 'start_ticks': want})
    early = run('gauge', 'signal', '--stdin-jsonl', '--sig', 'TERM', input=line + '\n')
    while now() < want: pass
    later = spawn(5000)
    if later == 5000 and ticks(later) == want: break
    end(later)
else: sys.exit(2)
print(f'attempt {attempt}: {line}\nno process 5000 yet: {early.stdout.strip()} | exit {early.returncode}')
late = run('gauge', 'signal', '--stdin-jsonl', '--sig', 'TERM', input=line + '\n')
print(f'process 5000 started: {late.stdout.strip()} | exit {late.returncode}')
f = fate(later); verdict('killed' in f, f'the process that started after the line was written: {f}')
