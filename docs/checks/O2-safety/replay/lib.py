"""Helpers for the replays. Everything runs inside sandbox.sh's private pid namespace."""
import os, signal, subprocess, sys, time, pty, termios, fcntl, struct, select, tty
W=os.environ['O2_WORLD']
def ticks(pid):
    return int(open(f'/proc/{pid}/stat').read().rsplit(')',1)[1].split()[19])
def pgid(pid): return int(open(f'/proc/{pid}/stat').read().rsplit(')',1)[1].split()[2])
def spawn(name, group=None, at=None):
    """Fork a throwaway sleeping process called NAME. group: None = own group, else join it.
    at: ask the kernel to hand out this pid (the pid counter of the private namespace)."""
    for _ in range(200):
        if at is not None:
            with open('/proc/sys/kernel/ns_last_pid','w') as f: f.write(str(at-1))
        pid=os.fork()
        if pid==0:
            try:
                os.setpgid(0, group or 0)
                open('/proc/self/comm','w').write(name)
                signal.signal(signal.SIGTERM, signal.SIG_DFL)
                while True: time.sleep(1000)
            finally: os._exit(9)
        if at is None or pid==at:
            time.sleep(0.02)
            return pid
        os.kill(pid,9); os.waitpid(pid,0)
    raise RuntimeError('could not recycle pid')
def end(pid):
    os.kill(pid,9); os.waitpid(pid,0)
def state(pid):
    """alive, or how it ended."""
    try: r,s=os.waitpid(pid,os.WNOHANG)
    except ChildProcessError: return 'gone'
    if r==0: return 'alive'
    return f'killed by signal {os.WTERMSIG(s)}' if os.WIFSIGNALED(s) else f'exit {os.WEXITSTATUS(s)}'
class Tmux:
    def __init__(s, cmd, w=150, h=45):
        s.t(f'new-session','-d','-x',str(w),'-y',str(h),cmd); time.sleep(1.5)
    def t(s,*a): return subprocess.run(['tmux','-S','s','-f','/dev/null',*a],cwd=W,capture_output=True,text=True).stdout
    def keys(s,*k,wait=.6): s.t('send-keys',*k); time.sleep(wait)
    def text(s,x,wait=.8): s.t('send-keys','-l',x); time.sleep(wait)
    def screen(s): return s.t('capture-pane','-p')
    def last(s,n=3): return '\n'.join([l for l in s.screen().split('\n') if l.strip()][-n:])
    def close(s): s.t('kill-server')
