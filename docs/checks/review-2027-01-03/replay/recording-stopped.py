"""The runtime directory fills up: recording stops for good, and `reel status` and `stride doctor` do not say so."""
from world import *
subprocess.run(['mount', '-t', 'tmpfs', '-o', 'size=256k,mode=700', 'none', W + '/run'], check=True)
s = Session(); ring = lambda: glob.glob(W + '/run/collet/reel-*')[0]
def status(what):
    s.type('reel status > ~/st; echo "exit $?" >> ~/st'); print(f'{what:26}', ' '.join(open(W + '/home/st').read().split()))
s.type('echo one', 'echo two'); status('two commands:'); open(ring() + '/stats.json', 'w').write('{broken'); status('stats.json damaged:')
s.type('echo three'); s.type('head -c 400000 /dev/zero | tr "\\0" x', wait=2); s.type('echo later1', 'echo later2'); status('after a full tmpfs:')
c = [b[1] for b in s.blocks()]; s.type('stride doctor > ~/doc'); d = [x for x in open(W + '/home/doc').read().splitlines() if 'reel' in x and 'ring' in x]; s.close()
print('later commands in the ring:', sum('later' in x for x in c), '| doctor:', d)
if 'echo three' not in c: sys.exit(2)
verdict(not any('later' in x for x in c) and 'degraded' not in open(W + '/home/st').read(), 'nothing is recorded any more and the status still says active')
