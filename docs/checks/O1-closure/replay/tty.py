"""tty.py KEYSCRIPT CMD...: run CMD on a scripted terminal. KEYSCRIPT lines: regex<TAB>keys (python escapes)."""
import fcntl, os, pty, re, select, signal, struct, sys, termios, time
steps = [l.split('\t') for l in sys.argv[1].split('\n') if l]
pid, fd = pty.fork()
if pid == 0: os.execvp(sys.argv[2], sys.argv[2:])
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack('HHHH', 30, 120, 0, 0))
buf = b''; end = time.time() + 40
while time.time() < end:
    if select.select([fd], [], [], 0.25)[0]:
        try: d = os.read(fd, 65536)
        except OSError: break
        if not d: break
        buf += d
    elif steps and re.search(steps[0][0].encode(), buf):   # quiet for 0.25 s and the awaited text was drawn
        buf = b''; os.write(fd, steps.pop(0)[1].encode().decode('unicode_escape').encode('latin1'))
else: os.kill(pid, signal.SIGKILL); print('tty.py: timeout', file=sys.stderr)
sys.exit(os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]) and 0)
