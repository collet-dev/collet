"""One row without an owner between two good rows: no process is signalled."""
from world import *
a, b = spawn(), spawn(); time.sleep(.1)
row = lambda p: json.dumps({'pid': p, 'start_ticks': ticks(p)}) + '\n'
null = '{"kind":"gauge.port.v1","local_port":8080,"pid":null,"start_ticks":null,"comm":null,"grove":null}\n'
good = row(a), row(b)
r = run('gauge', 'signal', '--stdin-jsonl', '--sig', 'TERM', input=good[0] + null + good[1]); f = fate(a), fate(b)
print('with the row:', (r.stdout + r.stderr).strip(), '| exit', r.returncode, '|', f)
c = run('gauge', 'signal', '--stdin-jsonl', '--sig', 'TERM', input=''.join(good)); g = fate(a), fate(b)
print('without it: exit', c.returncode, '|', g)
if 'alive' in g: sys.exit(2)
verdict(f == ('alive', 'alive'), 'neither of the two good rows was acted on')
