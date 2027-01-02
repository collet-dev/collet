"""`/proc/<pid>/stat` of a live process cannot be parsed: `gauge signal` says that the process is gone.
Forced: a file with a shortened line is mounted over the real one."""
from world import *
p = spawn(); time.sleep(.1); t = ticks(p); real = open(f'/proc/{p}/stat').read()
open(W + '/stat', 'w').write(' '.join(real.split()[:23]) + '\n')
subprocess.run(['mount', '--bind', W + '/stat', f'/proc/{p}/stat'], check=True)
r = run('gauge', 'signal', '--pid', str(p), '--start-ticks', str(t), '--sig', 'TERM')
subprocess.run(['umount', f'/proc/{p}/stat'], check=True)
f = fate(p); print('stat with 21 fields after the name:', r.stdout.strip(), '| exit', r.returncode, '| the process:', f)
c = run('gauge', 'signal', '--pid', str(p), '--start-ticks', str(t), '--sig', 'TERM'); print('control, the real stat:', c.stdout.strip(), '|', fate(p))
verdict('status=gone' in r.stdout and f == 'alive', 'reported gone while alive')
