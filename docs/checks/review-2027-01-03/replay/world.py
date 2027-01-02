"""Helpers of the replays. Importing this refuses to go on outside sandbox.sh."""
import fcntl, glob, json, os, pty, select, signal, subprocess, sys, termios, time
W = os.environ.get('REPLAY_WORLD', '')
if not W or os.environ.get('HOME') != W + '/home' or os.getpid() > 50:
    print('not in the sandbox: start with sandbox.sh', file=sys.stderr); sys.exit(2)

def verdict(bad, what):
    print(('BAD OUTCOME: ' if bad else 'not reproduced: ') + what); sys.exit(10 if bad else 1)
def run(*argv, **kw):
    return subprocess.run(argv, capture_output=True, text=True, **kw)
def ticks(pid):
    return int(open(f'/proc/{pid}/stat', 'rb').read().rpartition(b')')[2].split()[19])
def spawn(at=None):
    """A throwaway sleeping process; `at` asks the kernel of this pid namespace for that pid."""
    if at:
        open('/proc/sys/kernel/ns_last_pid', 'w').write(str(at - 1))
    pid = os.fork()
    if pid == 0:
        time.sleep(600); os._exit(0)
    return pid
def end(pid):
    os.kill(pid, signal.SIGKILL); os.waitpid(pid, 0)
def fate(pid):
    time.sleep(.2); r, s = os.waitpid(pid, os.WNOHANG)
    return 'alive' if r == 0 else f'killed by signal {os.WTERMSIG(s)}' if os.WIFSIGNALED(s) else 'exited'

class Session:
    """`reel exec` around an interactive bash with the generated integration, on a pseudo-terminal."""
    def __init__(self, rc=''):
        open(W + '/home/rc', 'w').write("PS1='P> '\n" + rc + '\neval "$(stride init bash)"\n')
        self.master, slave = pty.openpty()
        self.proc = subprocess.Popen(['reel', 'exec', '--', '/bin/bash', '--noprofile', '--rcfile', W + '/home/rc', '-i'],
            stdin=slave, stdout=slave, stderr=slave, start_new_session=True,
            preexec_fn=lambda: fcntl.ioctl(0, termios.TIOCSCTTY, 0))
        os.close(slave); self.drain(1.5)
        if not glob.glob(W + '/run/collet/reel-*'):
            print('reel did not start', file=sys.stderr); sys.exit(2)
    def drain(self, seconds):
        stop = time.monotonic() + seconds
        while time.monotonic() < stop:
            if select.select([self.master], [], [], .05)[0]:
                try: os.read(self.master, 65536)
                except OSError: return
    def type(self, *lines, wait=1.0):
        for line in lines:
            os.write(self.master, line.encode() + b'\n'); self.drain(wait)
    def blocks(self):
        d = glob.glob(W + '/run/collet/reel-*')[0]
        rows = [json.loads(x) for x in open(d + '/index.jsonl')] if os.path.exists(d + '/index.jsonl') else []
        return [(r['seq'], r['cmd'], r['exit'], open(f"{d}/blocks/{r['seq']}.raw", 'rb').read()) for r in rows]
    def close(self):
        os.write(self.master, b'exit\n'); self.drain(.5); os.close(self.master)
        try: self.proc.wait(timeout=5)
        except subprocess.TimeoutExpired: self.proc.kill(); self.proc.wait()
