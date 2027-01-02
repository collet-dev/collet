"""The prompt hook passes the command as typed, before redaction, as an argument of `stride hook`."""
from world import *
import threading
seen, go = set(), True
def watch():
    while go:
        for f in glob.glob('/proc/[0-9]*/cmdline'):
            try: a = open(f, 'rb').read().split(b'\0'); mode = os.stat(f).st_mode & 0o777
            except OSError: continue
            if b'hook' in a and b'--cmd' in a and a[a.index(b'--cmd') + 1]: seen.add((oct(mode), a[a.index(b'--cmd') + 1].decode()))
t = threading.Thread(target=watch); t.start(); s = Session('HISTCONTROL=')
s.type(*['API_KEY=EXAMPLE_TOKEN_not_real true', 'true'] * 5, wait=.6); go = False; t.join()
print('another process saw, as arguments of `stride hook`:', sorted(seen)); print('the ring:', sorted({b[1] for b in s.blocks()})); s.close()
print('the history:', sorted(run('stride', 'history').stdout.splitlines()))
verdict(any('EXAMPLE_TOKEN' in c for _, c in seen), 'the value that is redacted in both stores was readable in /proc/<pid>/cmdline')
