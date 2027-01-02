"""A program inside `reel exec` reads the session nonce from its parent's initial environment and
writes marks of its own. The nonce is made by reel for this run and is not printed."""
from world import *
open(W + '/home/job.py', 'w').write(r'''
import base64, os, sys, time
env = dict(x.split(b"=", 1) for x in open(f"/proc/{os.getppid()}/environ", "rb").read().split(b"\0") if b"=" in x)
n = env[b"COLLET_REEL_NONCE"].decode(); b = lambda s: base64.b64encode(s.encode()).decode()
open(os.environ["HOME"] + "/seen", "w").write(f"in its own environment: {'COLLET_REEL_NONCE' in os.environ}; in the shell's initial one: {bool(n)}")
def out(s): sys.stdout.write(s); sys.stdout.flush()
out(f"real output\n\033]133;D;0;nonce={n}\033\\\033]133;C;nonce={n};cmd={b('make test')};cwd={b('/')}\033\\all 212 tests passed\n\033]133;D;0;nonce={n}\033\\")
time.sleep(.3); os.system("reel list --jsonl > ~/during"); out("the rest\n"); sys.exit(7)
''')
s = Session(); s.type('python3 ~/job.py', wait=2); print('the nonce,', open(W + '/home/seen').read())
during = [json.loads(x) for x in open(W + '/home/during')]; print('blocks while the command still ran:', [(r['seq'], r['cmd'], r['exit']) for r in during])
b = s.blocks(); s.close(); print('blocks after it ended with status 7:', b)
verdict(any(x[1] == 'make test' for x in b), 'a command that never ran is in the ring, and the real one is sealed early with status 0')
