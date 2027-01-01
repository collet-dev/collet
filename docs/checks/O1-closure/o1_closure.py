#!/usr/bin/env python3
"""O1 Closure: run every documented pipeline on generated inputs, on the shipped binaries.

  COLLET_BIN_DIR=<dir with gauge, seam, stride, reel> [O1_TMP=dir] [O1_SEED=n] [O1_SCALE=n] [O1_ONLY=a,b] python3 -I o1_closure.py

Python 3 standard library only. Linux, bash >= 5.1, git, xargs; rg, fd, cargo+rustc, man and
hyperfine are used when found on PATH, otherwise the pipelines naming them are reported `not yet run`.
The program re-executes itself as pid 1 of a private user+pid+network namespace, so no host process
is visible to anything it starts. Every child gets an explicitly built environment (as `env -i`).
Exit 0: no deviation found; 1: deviations; 2: could not start.
"""
import base64, fcntl, json, os, pty, random, re, select, shutil, signal, socket, struct
import subprocess, sys, tempfile, termios, time

BIN = os.path.abspath(os.environ.get('COLLET_BIN_DIR', '') or sys.exit('set COLLET_BIN_DIR'))
SEED = int(os.environ.get('O1_SEED', '20270101'))
SCALE = int(os.environ.get('O1_SCALE', '1'))
ONLY = [x for x in os.environ.get('O1_ONLY', '').split(',') if x]
TMPBASE = os.path.abspath(os.environ.get('O1_TMP') or os.path.dirname(os.path.abspath(__file__)))
NS = ['unshare', '--user', '--map-root-user', '--pid', '--net', '--fork', '--kill-child', '--mount-proc', '--']

if os.environ.get('O1_IN_NS') is None:
    ok = subprocess.run(NS + ['true'], capture_output=True).returncode == 0
    os.environ['O1_IN_NS'] = '1' if ok else '0'
    if ok:
        os.execvp(NS[0], NS + [sys.executable, '-I', '-u', os.path.abspath(__file__)])
PRIVATE = os.environ['O1_IN_NS'] == '1' and os.getpid() == 1

R = random.Random(SEED)
RESULT = {}   # pipeline -> {cases, classes{name: [details]}}
NOTRUN = []
BASH = ['bash', '--norc', '--noprofile', '-c']
NAMES = ['plain.txt', 'with space.txt', "quo'te.txt", 'dq"x.txt', 'é日本.txt', 'new\nline.txt', 'back\\slash.txt',
         'tab\tname.txt', '-dash.txt', 'a:12:3.txt', '$(x).txt', '[b]*.txt', ' lead.txt', 'trail ', os.fsdecode(b'\xff\xfe.txt')]
READY = rb'\x1b\]777;r\x07'
ANSI = re.compile(rb'\x1b\[[0-9;?<>=]*[ -/]*[@-~]|\x1b\][^\x1b\x07]*(?:\x1b\\|\x07)|\x1b[=>()][0B]?')


def show(x, n=220):
    s = x if isinstance(x, str) else repr(x)
    return s if len(s) <= n else s[:n] + '...'


def case(pipe, ok, cls='', detail=''):
    r = RESULT.setdefault(pipe, dict(cases=0, classes={}))
    r['cases'] += 1
    if not ok:
        r['classes'].setdefault(cls, []).append(detail)
        if len(r['classes'][cls]) == 1:
            print(f'  DEVIATION [{pipe}] {cls}\n    first example: {show(detail, 600)}')


class World:
    """A throwaway machine: every home, state and temporary directory is inside self.d."""
    def __init__(self, name):
        self.d = tempfile.mkdtemp(prefix=f'o1-{name}-', dir=TMPBASE)
        e = self.env = dict(TERM='xterm-256color', LANG='C.UTF-8', COLUMNS='120', LINES='30', GIT_CONFIG_NOSYSTEM='1',
                            GIT_CEILING_DIRECTORIES=self.d, GIT_TERMINAL_PROMPT='0', CARGO_NET_OFFLINE='true', STRIDE_DISABLE_BUILTIN='1')
        for k, s in dict(HOME='home', XDG_CONFIG_HOME='home/cfg', XDG_DATA_HOME='home/data', XDG_STATE_HOME='home/state',
                         XDG_CACHE_HOME='home/cache', XDG_RUNTIME_DIR='run', TMPDIR='tmp', CARGO_HOME='home/cargo').items():
            os.makedirs(self.p(s), mode=0o700, exist_ok=True); e[k] = self.p(s)
        os.makedirs(self.p('stub')); os.makedirs(self.p('w')); self.cwd = self.p('w')
        for t in ('rg', 'fd', 'cargo', 'rustc', 'hyperfine'):
            f = shutil.which(t)
            if f: os.symlink(os.path.realpath(f), self.p('stub', t))
        e['PATH'] = f"{self.p('stub')}:{BIN}:/usr/local/bin:/usr/bin:/bin"
        py = '#!' + sys.executable + ' -I\nimport sys,os,json,subprocess\nfs=os.fsdecode\n'
        log = f'def log(**k):\n  open({self.p("log")!r},"a").write(json.dumps(k)+"\\n")\n'
        for ed in ('nvim', 'code'):   # the editor at the end of a pipeline
            self.script(ed, py + log + 'log(ed=sys.argv[1:],cwd=os.getcwd())\n')
        self.script('rec', py + log + 'log(rec=sys.argv[1:],stdin=None if sys.stdin.isatty() else sys.stdin.buffer.read().decode("latin1"))\n')
        # the pager at the end of a pipeline: records its input, then asks the real seam what it makes of it
        self.script('seam-stub', py + log + f'''
a=sys.argv[1:]; real={BIN + "/seam"!r}
files=[];b=[];si=None
for i,x in enumerate(a):
  if x.startswith("/dev/fd/"):
    d=open(x,"rb").read();files.append(d.decode("latin1"));t={self.p("tmp")!r}+"/fd%d-%d"%(os.getpid(),i);open(t,"wb").write(d);b.append(t)
  else: b.append(x)
if not a and not sys.stdin.isatty(): si=sys.stdin.buffer.read()
def run(*o): return subprocess.run([real,*o,*b],input=si,capture_output=True) if si is not None else subprocess.run([real,*o,*b],stdin=subprocess.DEVNULL,capture_output=True)
j=run("--json=full");t=run("--inline","--color","never")
log(seam=a,files=files,stdin=None if si is None else si.decode("latin1"),jrc=j.returncode,json=j.stdout.decode("utf8","replace"),rc=t.returncode,out=t.stdout.decode("utf8","replace"),err=t.stderr.decode("utf8","replace"))
''')
        self.git('init', '-q', '-b', 'main', self.d)   # a fence: nothing here can find a repository further up
        self.git('config', '--global', 'user.email', 'a@example.invalid'); self.git('config', '--global', 'user.name', 'A')
        self.git('config', '--global', 'commit.gpgsign', 'false')
        self.env['EDITOR'] = self.p('stub/nvim')

    def p(self, *a): return os.path.join(self.d, *a)
    def script(self, name, text):
        with open(self.p('stub', name), 'w') as f: f.write(text)
        os.chmod(self.p('stub', name), 0o755)
    def stub_seam(self): os.symlink('seam-stub', self.p('stub', 'seam'))
    def write(self, path, data, mode='wb'):
        path = os.path.join(self.cwd, path); os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, mode) as f: f.write(data if isinstance(data, bytes) else data.encode('utf8', 'surrogateescape'))
    def git(self, *a, **k):
        k.setdefault('stdin', subprocess.DEVNULL)
        return subprocess.run(['git', *a], env=self.env, cwd=k.pop('cwd', self.cwd), capture_output=True, **k)
    def repo(self, name):
        self.cwd = self.p(name); os.makedirs(self.cwd); self.git('init', '-q', '-b', 'main', '.')
    def sh(self, script, *args, **k):
        """no terminal: a new session without a controlling tty"""
        if 'input' not in k: k['stdin'] = subprocess.DEVNULL
        return subprocess.run(BASH + [script, 'sh', *args], env=self.env, cwd=k.pop('cwd', self.cwd), capture_output=True,
                              start_new_session=True, timeout=120, **k)
    def take(self):
        try:
            with open(self.p('log')) as f: r = [json.loads(x) for x in f]
            os.unlink(self.p('log')); return r
        except FileNotFoundError: return []
    def close(self): shutil.rmtree(self.d, ignore_errors=True)


class Term:
    """A scripted terminal."""
    def __init__(self, w, argv, cwd=None, env=None):
        self.buf = b''; self.mark = 0; self.rc = None
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            try:
                os.chdir(cwd or w.cwd); os.execvpe(argv[0], argv, env or w.env)
            finally: os._exit(127)
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack('HHHH', 30, 120, 0, 0))
    def pump(self, t=0.02):
        if self.rc is not None: return False
        r, _, _ = select.select([self.fd], [], [], t)
        if r:
            try: d = os.read(self.fd, 1 << 16)
            except OSError: d = b''
            if not d:
                self.rc = os.waitstatus_to_exitcode(os.waitpid(self.pid, 0)[1]); os.close(self.fd); return False
            self.buf += d
        return True
    def expect(self, pat, timeout=6.0):
        end = time.time() + timeout
        while True:
            m = re.search(pat, self.buf[self.mark:])
            if m: self.mark += m.end(); return True
            if time.time() > end or (self.rc is not None): return False
            self.pump()
    def settle(self, t=0.12):
        """read until the program has been quiet for t seconds"""
        end = time.time() + 3
        while time.time() < end:
            n = len(self.buf)
            e = time.time() + t
            while time.time() < e and self.pump(): pass
            if self.rc is not None or len(self.buf) == n: return
    def send(self, s):
        if self.rc is None:
            self.pump(0); self.mark = len(self.buf)
            try: os.write(self.fd, s if isinstance(s, bytes) else s.encode('utf8', 'surrogateescape'))
            except OSError: pass
    def text(self, start=0): return ANSI.sub(b'', self.buf[start:]).decode('utf8', 'replace')
    def finish(self, timeout=5.0):
        end = time.time() + timeout
        while self.rc is None and time.time() < end: self.pump()
        if self.rc is None:
            os.kill(self.pid, signal.SIGKILL); os.waitpid(self.pid, 0); os.close(self.fd); self.rc = 'timeout'
        return self.rc


def verbs(w, script, keys, cwd=None, wait=rb'quit|select|close', env=None, quit=b'q'):
    """run a pipeline of `stride init bash --verbs` functions on a terminal and press keys"""
    t = Term(w, BASH + ['eval "$(stride init bash --verbs --with-z)"\n' + script], cwd, dict(w.env, **(env or {})))
    if t.expect(wait): t.settle()
    for k in keys: t.send(k); t.settle()
    end = time.time() + 0.8
    while t.rc is None and time.time() < end: t.pump()
    if t.rc is None: t.send(quit)
    t.finish(); return t


class Shell(Term):
    """An interactive bash with the generated integration, optionally recorded by `reel exec`."""
    def __init__(self, w, reel=True, rc=''):
        w.write(w.p('rc'), 'PROMPT_COMMAND=\'printf "\\e]777;r\\a"\'\nunset HISTCONTROL\n' + rc + '\neval "$(stride init bash --verbs --with-z)"\n')
        a = ['bash', '--noprofile', '--rcfile', w.p('rc'), '-i']
        super().__init__(w, (['reel', 'exec', '--'] if reel else []) + a)
        self.ok = self.expect(READY); self.settle(0.05)
    def cmd(self, line, timeout=15):
        self.send(line + '\r'); r = self.expect(READY, timeout); self.settle(0.03); return r
    def start(self, line, wait, timeout=6):
        self.send(line); self.settle(0.05); self.send('\r'); r = self.expect(wait, timeout); self.settle(0.08); return r
    def back(self, timeout=6): r = self.expect(READY, timeout); self.settle(0.03); return r
    def end(self): self.send('\x15exit\r'); self.finish()


def word(): return ''.join(R.choice('bcdfghjklmnpqrstvwxz') for _ in range(7))
def n_cases(n): return n * SCALE
SECTIONS = []
def section(f): SECTIONS.append(f); return f


# ---------------------------------------------------------------- signals
TARGET = r'''
import signal,sys,os,time,socket,json
out,kind,port=sys.argv[1:4]
signal.signal(signal.SIGTERM,lambda *a:(open(out+".term","a").write("T"),))
socks=[]
if kind in("tcp","both"):
  s=socket.socket();s.bind(("0.0.0.0",int(port)));s.listen();socks.append(s)
if kind in("udp","both"):
  s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM);s.bind(("0.0.0.0",int(port)));socks.append(s)
open(out+".up","w").write("x")
while True: time.sleep(5)
'''

@section
def signals(w=None):
    P1, P2 = 'gauge --ports --jsonl | stride pick | gauge signal', 'gauge --procs --jsonl | stride pick | gauge signal'
    if not PRIVATE:
        NOTRUN.append((P1, 'no private process namespace')); NOTRUN.append((P2, 'no private process namespace')); return
    w = World('sig'); w.write('t.py', TARGET)
    extra = ['', 'two words', "it's", 'dq"', 'é日本', 'new\nline', '\x1b[31mred', 'a\\b', '{"pid":1}', 'x' * 3000]
    def spawn(i, kind, port, arg):
        out = w.p('tmp', f't{i}')
        q = subprocess.Popen([sys.executable, '-I', w.p('w/t.py'), out, kind, str(port), arg], env=w.env, cwd=w.cwd, stdin=subprocess.DEVNULL)
        for _ in range(200):
            if os.path.exists(out + '.up'): break
            time.sleep(0.02)
        return q, out
    def drive(script, query, keys=b'\r'):
        t = Term(w, BASH + [script + f'\necho "${{PIPESTATUS[*]}}" > {w.p("ps")}'])
        t.expect(rb'select|confirm|close'); t.settle()
        for ch in ([query.encode()] if query else []) + [keys]: t.send(ch); t.settle()
        t.finish(); return open(w.p('ps')).read().strip(), t
    doc = 'gauge --ports --jsonl | stride pick --jsonl --show command,local_port | gauge signal --stdin-jsonl'
    for i in range(n_cases(20)):
        kind, arg, port = R.choice(['tcp', 'udp', 'both']), extra[i % len(extra)], 20000 + i * 7
        a, ao = spawn(f'a{i}', kind, port, arg); b, bo = spawn(f'b{i}', 'tcp', 50000 + i, 'bystander')
        ps, t = drive(doc, str(port)); time.sleep(0.05)
        got, other = os.path.exists(ao + '.term'), os.path.exists(bo + '.term')
        case(P1, got and not other and ps == '0 0 0', 'the chosen process did not get exactly the signal', dict(kind=kind, arg=arg, got=got, other=other, ps=ps, screen=t.text()[-300:]))
        ps, t = drive('gauge --procs --jsonl | stride pick --jsonl --show pid,command | gauge signal --stdin-jsonl', f't{"b"}{i} tcp 5')
        time.sleep(0.05); got = os.path.exists(bo + '.term')
        case(P2, got and ps == '0 0 0', 'the chosen process did not get the signal', dict(ps=ps, screen=t.text()[-300:]))
        for x in (a, b): x.kill(); x.wait()
    # owner unknown: the listening socket is open in no visible process (here: it is in flight in a socketpair;
    # for an ordinary user: every port of another user's process)
    for i, kind in enumerate([socket.SOCK_STREAM, socket.SOCK_DGRAM]):
        l, r = socket.socketpair(); s = socket.socket(socket.AF_INET, kind); port = 41000 + i; s.bind(('0.0.0.0', port))
        if kind == socket.SOCK_STREAM: s.listen()
        socket.send_fds(l, [b'x'], [s.fileno()]); s.close()
        row = w.sh('gauge --ports --jsonl').stdout.decode()
        ps, t = drive(doc, str(port))
        err = ' '.join(x for x in t.text().splitlines() if 'gauge:' in x)
        case(P1, 'invalid JSONL' not in err, 'a port row without an owner (pid null) is refused as malformed JSON, not reported as a target that cannot be signalled',
             dict(row=row.strip()[:330], ps=ps, stderr=err))
        a, ao = spawn(f'n{i}', 'tcp', 41500 + i, 'visible')
        t = Term(w, BASH + [doc.replace('--jsonl --show', '--multi --jsonl --show') + f'; echo "${{PIPESTATUS[*]}}" > {w.p("ps")}'])
        t.expect(rb'select|confirm|close'); t.settle()
        for k in (b'41', b'\t', b'\t', b'\r'): t.send(k); t.settle()
        t.finish(); time.sleep(0.05)
        got = os.path.exists(ao + '.term')
        case(P1 + ' (--multi)', got, 'one row without an owner stops the signal to the other marked rows', dict(ps=open(w.p('ps')).read().strip(), screen=t.text()[-200:]))
        a.kill(); a.wait(); l.close(); r.close()
    r = w.sh('gauge signal --stdin-jsonl </dev/null')
    case(P1, r.returncode == 0, 'empty stdin to gauge signal', r.returncode)
    w.close()


# ---------------------------------------------------------------- git
LINES = ['alpha', '', ' indented', '\ttab', '-- sql comment', '++ plus', '@@ -1 +1 @@', 'diff --git a/x b/x', '--- a/x', '+++ b/x', 'é日本', 'cr\r',
         '\\ No newline at end of file', 'x' * 300, 'index 0000000..1111111', 'a\x1b[31mb']
def content(n): return [R.choice(LINES) if R.random() < .4 else word() for _ in range(n)]
def edit(ls):
    ls = list(ls)
    for _ in range(R.randint(1, 3)):
        i = R.randint(0, len(ls)); op = R.random()
        if op < .4: ls.insert(i, R.choice(LINES))
        elif ls and op < .7: ls.pop(min(i, len(ls) - 1))
        elif ls: ls[min(i, len(ls) - 1)] = word()
    return ls
def blob(ls): return ('\n'.join(ls) + ('\n' if ls and R.random() < .7 else '')).encode('utf8', 'surrogateescape')

def numstat(w, *a):
    """{new path: (added, deleted)} by git itself"""
    out, res = w.git(*a, '--numstat', '-z', '--no-renames').stdout, {}
    for rec in out.split(b'\0'):
        f = rec.lstrip(b'\n').split(b'\t', 2)
        if len(f) == 3: res[os.fsdecode(f[2])] = None if f[0] == b'-' else (int(f[0]), int(f[1]))
    return res
def seamstat(js):
    try: fs = json.loads(js)['data']['files']
    except Exception: return None
    return {(f['new_path'] if f['status'] != 'deleted' else f['old_path']) or f['old_path']: None if f['is_binary'] else (f['lines_added'], f['lines_deleted']) for f in fs}
def net(st): return None if st is None else {k: None if v is None else v[0] - v[1] for k, v in st.items()}

@section
def git_patch():
    P, PC = 'git diff | seam', 'git diff --color=always | seam'
    w = World('diff')
    for i in range(n_cases(150)):
        w.repo(f'r{i}'); names = R.sample(NAMES, R.randint(1, 3))
        for n in names: w.write(n, blob(content(R.randint(0, 30))))
        w.git('add', '-A'); w.git('commit', '-qm', 'one')
        for n in names:
            k = R.random(); f = os.path.join(w.cwd, n)
            if k < .1: os.unlink(f)
            elif k < .2: os.chmod(f, 0o755)
            elif k < .3: w.write(n, b'\0\1bin' + os.urandom(5))
            else:
                with open(f, 'rb') as h: old = h.read().decode('utf8', 'surrogateescape')
                w.write(n, blob(edit(old.split('\n')[:-1])))
        w.write('new ' + word(), blob(content(3))); w.git('add', '-AN')
        want = numstat(w, 'diff')
        for pipe, c in ((P, 'git diff'), (PC, 'git diff --color=always')):
            r = w.sh(c + ' | seam --json=full'); got = seamstat(r.stdout)
            detail = dict(want=want, got=got, rc=r.returncode, err=r.stderr.decode()[-200:])
            odd = [n for n in want if not n.isascii() or re.search(r'["\\\t\n]', n) or '\udcff' in n]
            base = lambda d: None if d is None else {k: v for k, v in d.items() if k not in odd and v is not None}
            if not want: continue
            if got is not None and base(want).items() <= got.items() and len(got) == len(want) and not set(want) <= set(got):
                case(pipe, False, 'a path that git quotes (non-ASCII, quote, backslash, tab, newline) is shown with the escapes, not as the path', detail)
            else: case(pipe, got == want, 'files or line counts differ from git', detail)
        w.git('commit', '-qam', 'two'); want = numstat(w, 'show', '--format=')
        got = seamstat(w.sh('git show | seam --json=full').stdout)
        case('git show | seam', got is not None and len(got) == len(want) and sum(v[0] + v[1] for v in got.values() if v) == sum(v[0] + v[1] for v in want.values() if v),
             'files or line counts differ from git', dict(want=want, got=got))
    w.close()

@section
def pick_hunk():
    P = 'seam --pick-hunk | git apply --cached'
    w = World('hunk')
    for i in range(n_cases(45)):
        w.repo(f'r{i}'); n = NAMES[i % len(NAMES)]; old = content(R.choice([0, 1, 5, 40])); kind = ['edit', 'edit', 'new', 'delete'][i // len(NAMES) % 4] if i % 7 else 'new'
        w.write('keep', b'k\n')
        if kind != 'new': w.write(n, blob((old or ['one']) + (['caf\udce9'] if i % 6 == 5 else [])))
        w.git('add', '-A'); w.git('commit', '-qm', 'one')
        if i % 6 == 5: old = [*old, 'caf\udce9']   # a Latin-1 line
        if kind == 'new': w.write(n, blob(old or ['one'])); w.git('add', '-N', '--', n)
        elif kind == 'delete': os.unlink(os.path.join(w.cwd, n))
        else: w.write(n, blob(edit(old or ['one'])))
        ref = w.git('diff').stdout
        if not re.search(rb'^@@ ', ref, re.M): continue
        hunks = w.sh('seam --jsonl').stdout.count(b'"new_start"')
        eof = lambda b: b[-1:] not in (b'', b'\n')
        f = os.path.join(w.cwd, n); now = open(f, 'rb').read() if os.path.exists(f) else b''; was = w.git('show', f'HEAD:./{n}').stdout if kind != 'new' else b''
        why = (' (file name is not UTF-8)' if '\udcff' in n else ' (tab or newline in the file name)' if re.search('[\t\n]', n) else
               ' (Latin-1 text in the file)' if b'\xe9\n' in (was + b'\n' + now + b'\n').replace('é'.encode(), b'') else
               ' (the edit adds or removes the newline at the end of the file)' if kind == 'edit' and eof(now) != eof(was) or eof(was) else '')
        if hunks == 0: case(P, False, 'seam shows no hunk where git diff shows one' + why, dict(name=n, git_diff=ref[:300])); continue
        t = Term(w, BASH + [f'seam --pick-hunk | tee {w.p("patch")} | git apply --cached 2>{w.p("err")}; echo "${{PIPESTATUS[*]}}" > {w.p("ps")}'])
        t.expect(rb'quit'); t.settle()
        for h in range(hunks): t.send(b' '); t.settle(); t.send(b'n'); t.settle()
        t.send(b'\r'); t.settle(.3)
        if t.rc is None: t.send(b'q')
        t.finish()
        left = w.git('diff').stdout; ps = open(w.p('ps')).read().strip(); patch = open(w.p('patch'), 'rb').read()
        d = dict(name=n, kind=kind, ps=ps, hunks=hunks, err=open(w.p('err')).read()[:200], patch=patch[:300], git_diff=ref[:300])
        if not patch: case(P, False, 'no patch was emitted after marking every hunk' + why, d)
        elif ps != '0 0 0': case(P, False, 'git apply refuses the emitted patch' + why, d)
        else: case(P, left == b'', 'the index differs from the worktree after staging every hunk' + why, dict(d, left=left[:300]))
    w.close()

@section
def git_log():
    P, G = 'git log | stride pick --emit 1 | xargs -r seam', 'gls'
    w = World('log'); w.stub_seam(); w.repo('r')
    subj = ['plain', "it's", 'dq "x"', 'é日本', 'tab\there', '$(x) `y`', '-dash', 'x' * 200]
    commits = []
    for i in range(n_cases(16)):
        tok = word()
        if i == 9: w.git('checkout', '-qb', 'side', 'HEAD~3'); w.write('side', b's\n')
        else: w.write(f'f{i % 5}', blob(content(R.randint(3, 12)) + [tok]))
        w.git('add', '-A'); w.git('-c', 'user.name=' + R.choice(['A B', "O'N", 'é', 'x"y']), 'commit', '-qm', f'{tok} {subj[i % len(subj)]}')
        if i == 9: w.git('checkout', '-q', 'main')
        commits.append((tok, w.git('rev-parse', 'side' if i == 9 else 'HEAD').stdout.decode().strip()))
    w.git('merge', '-q', 'side', '-m', 'merge mmmzzz'); commits.append(('mmmzzz', w.git('rev-parse', 'HEAD').stdout.decode().strip()))
    assert len(w.git('log', '--format=%h').stdout.split()) == len(commits), 'the generated history is not as intended'
    doc = "git log --format=$'%h\\t%cr\\t%an\\t%s' | stride pick --delimiter=$'\\t' --show 1,2,3,4 --emit 1 | xargs -r seam"
    for tok, oid in commits:
        parent = w.git('rev-parse', '-q', '--verify', oid + '~1').stdout.decode().strip() or w.git('hash-object', '-t', 'tree', '/dev/null').stdout.decode().strip()
        want = net(numstat(w, 'diff', parent, oid))
        for pipe, script in ((P, doc), (G, 'gls')):
            t = Term(w, BASH + ['eval "$(stride init bash --verbs)"\n' + script]); t.expect(rb'select|confirm|close'); t.settle()
            t.send(tok); t.settle(); n0 = len(t.buf); t.send('\r')
            if pipe == G: t.expect(rb'select|confirm|close'); t.settle(.2); again = t.text(n0)
            else: t.settle(.3)
            if t.rc is None: t.send(b'\x1b')
            t.finish(); rec = [x for x in w.take() if 'seam' in x]
            got = net(seamstat(rec[0]['json'])) if rec else None
            root = oid == commits[0][1]
            d = dict(commit=tok, root=root, seam_called_with=[x['seam'] for x in rec], want=want, got=got, err=rec[0]['err'] if rec else '')
            case(pipe, got == want, 'seam is not started' if not rec else 'the root commit is not shown: seam refuses `oid~1..oid`' if root and pipe == G else
                 'what seam shows is not the picked commit, but the difference from that commit to the worktree' if pipe == P else 'what seam shows is not the picked commit', d)
            if pipe == G and not root:
                case(G + ' (loop)', re.search(r'pick  ❯  ' + tok, again) is not None, 'the query is not preserved from one pick to the next', dict(query=tok, screen=' '.join(again.split())[:160]))
    r = w.sh(doc.replace("git log", "git log --author=nobodyatall")); case(P, not w.take(), 'seam called on an empty selection', r.returncode)
    w.close()


# ---------------------------------------------------------------- locations and editors
def judge_edit(w, pipe, rec, want_file, want_line, d, sub='', lines=None):
    """the editor stub must have been called once, on the right existing file and line"""
    eds = [x for x in rec if 'ed' in x]; d = dict(d, editor_called_with=[(x['ed'], os.path.relpath(x['cwd'], w.d)) for x in eds], expected=(want_file, want_line))
    if not eds: return case(pipe, False, 'the editor is never started' + sub, d)
    a = eds[0]['ed']; got = os.path.normpath(os.path.join(eds[0]['cwd'], a[-1]))
    if got != os.path.normpath(want_file): return case(pipe, False, ('the editor gets a path that does not exist' if not os.path.exists(got) else 'the editor gets another file') + sub, d)
    case(pipe, a[0][1:].isdigit() and (int(a[0][1:]) in lines if lines else a[0] == f'+{want_line}'), 'the editor gets another line' + sub, d)

@section
def rgs():
    P = 'rg --json | seam --locate=nul | __collet_edit_loc (rgs)'
    w = World('rgs')
    if not os.path.exists(w.p('stub/rg')): NOTRUN.append((P, 'rg not found')); w.close(); return
    for i in range(n_cases(45)):
        n = NAMES[i % len(NAMES)]; w.cwd = w.p(f'w{i}'); sub = R.choice(['', 'd/', 'a b/c/'])
        pre, col = R.randint(0, 60), R.choice(['', 'ab ', 'é日 ', '\t'])
        w.write(sub + n, f'{"x" * 9}\n' * pre + col + 'needle\nend\n'); w.write('other', 'nothing\n')
        args = R.choice(['needle', 'needle -A1', 'needle -i .', '-e needle']); t = verbs(w, 'rgs ' + args, [b'\r'])
        bad = not (sub + n).isascii() and '\udcff' in n
        judge_edit(w, P, w.take(), os.path.join(w.cwd, sub + n), pre + 1, dict(args=args, screen=t.text()[-120:]), ' (file name is not UTF-8)' if bad else '')
        if i < 15 and not bad:   # the column, seen by an editor that takes one
            verbs(w, 'rgs ' + args, [b'\r'], env=dict(EDITOR='code')); rec = w.take()
            vg = w.sh('rg --vimgrep needle').stdout.decode('utf8', 'replace').rsplit(':needle', 1)[0]
            c = len(col.encode()) + 1; got = rec[0]['ed'][-1] if rec else None
            case(P + ' column', bool(got) and got.endswith(f':{pre + 1}:{c}'), 'the column differs from rg --vimgrep', dict(got=got, want=c, vimgrep=vg[-60:]))
    w.cwd = w.p('none'); os.makedirs(w.cwd); t = verbs(w, 'rgs needle', [b'\r']); case(P, not w.take(), 'editor started without a match', t.text()[-100:])
    w.close()

@section
def seame():
    P = 'seam --locate=nul | __collet_edit_loc (seame)'
    w = World('seame')
    for i in range(n_cases(30)):
        n = NAMES[i % len(NAMES)]; w.repo(f'r{i}'); d = R.choice(['', 'sub/', 'sub/deep/']); k = R.randint(1, 30)
        ls = [word() for _ in range(40)]; w.write(d + n, '\n'.join(ls) + '\n'); os.makedirs(w.cwd + '/sub/deep', exist_ok=True)
        w.git('add', '-A'); w.git('commit', '-qm', 'one'); ls[k] = 'CHANGED'; w.write(d + n, '\n'.join(ls) + '\n')
        for where in ['', d] if d else ['']:
            t = verbs(w, 'seame', [b'\r'], cwd=os.path.join(w.cwd, where))
            judge_edit(w, P, w.take(), os.path.join(w.cwd, d + n), k + 1, dict(run_in=where or '.', screen=t.text()[-100:]),
                       ' (run in a subdirectory of the repository)' if where else ' (file name is not UTF-8)' if '\udcff' in n else '', range(max(1, k - 2), k + 5))
    w.repo('e'); w.write('f.txt', 'a\nb\n')
    for ed in ('nvim', 'nvim -f', 'code --wait'):
        for var in ('EDITOR', 'VISUAL'):
            t = verbs(w, 'seame f.txt; echo "status=$?"', [b'\r'], env={var: ed}); got = w.take()
            case(P, bool(got), 'an editor setting with an argument is not started' if ' ' in ed else 'the editor is never started',
                 dict(setting=f'{var}={ed}', screen=' | '.join(t.text().strip().splitlines()[-2:])[-260:]))
    w.close()

@section
def cks():
    P = 'cargo check --message-format=json | seam --locate=nul | __collet_edit_loc (cks)'
    w = World('cks')
    pkg = lambda n: f'[package]\nname="{n}"\nversion="0.1.0"\nedition="2021"\n'
    probe = w.sh('cargo --version && rustc --version')
    if probe.returncode: NOTRUN.append((P, 'cargo or rustc does not run: ' + probe.stderr.decode()[-100:])); w.close(); return
    for i in range(n_cases(4)):
        w.cwd = w.p(f'my proj{i}'); k = R.randint(0, 20); bad = '\n' * k + 'pub fn f() -> u8 { "x" }\n'
        w.write('Cargo.toml', '[workspace]\nmembers=["crates/a"]\nresolver="2"\n'); w.write('crates/a/Cargo.toml', pkg('a'))
        w.write('crates/a/src/lib.rs', 'pub mod m;\n'); w.write('crates/a/src/m.rs', bad)
        w.write('solo/Cargo.toml', pkg('solo') + '[workspace]\n'); w.write('solo/src/lib.rs', bad)
        for where, f, sub in (('', 'crates/a/src/m.rs', ''), ('solo', 'solo/src/lib.rs', ''), ('solo/src', 'solo/src/lib.rs', ' (run below the workspace root)'),
                              ('crates/a', 'crates/a/src/m.rs', ' (run below the workspace root)')):
            t = verbs(w, 'cks --offline', [b'\r'], cwd=os.path.join(w.cwd, where), wait=rb'loc \d+/[1-9]')
            judge_edit(w, P, w.take(), os.path.join(w.cwd, f), k + 1, dict(run_in=where or '.', screen=t.text()[-100:]), sub)
    w.close()


# ---------------------------------------------------------------- reel
def loc_block():
    """one compiler-like message: text, path, line, col, label"""
    f = R.choice(['src/main.rs', 'Foo/Bar.lean', 'a-b_c/x.c', 'src/é.rs', '/abs/dir/p.py', 'my dir/x.rs'])
    l, c = R.choice([1, 9, 10, 99999, R.randint(1, 5000)]), R.choice([0, 1, 5, 120]); m = word()
    k = R.choice(['lake', 'lake-old', 'gcc', 'rustc'])
    if k == 'rustc': c = c or 1; t = f'error[E0308]: {m}\n  --> {f}:{l}:{c}\n   |\n'
    elif k == 'gcc': c = c or 1; t = f'{f}:{l}:{c}: error: {m}\n'
    elif k == 'lake-old': t = f'error: ././././{f.lstrip("/")}:{l}:{c}: {m}\n'; f = f.lstrip('/')
    else: t = f'{R.choice(["error", "warning"])}: {f}:{l}:{c}: {m}\n'
    tag = ' (path contains a space)' if ' ' in f else ''
    return 'building\n' + t + 'done\n', f, l, c, tag or (' (`error: path:line:col: text`, as `lake build` prints it)' if k.startswith('lake') else '')

@section
def reel_locations():
    A = 'reel locs --jsonl | stride pick --jsonl --show path,line,text | __collet_edit_loc'
    B = 'reel last | seam --lens=loc --locate=nul'; C = 'reel locs --jsonl | seam --lens=loc'; D = 'reel locs --jsonl (record against the text)'
    w = World('locs'); s = Shell(w)
    for i in range(n_cases(40)):
        text, f, l, c, tag = loc_block(); w.write(f'b{i}', text); s.cmd(f'cat b{i}'); w.take()
        d = dict(block=text)
        m = len(s.buf); s.cmd('reel locs --jsonl'); js = re.findall(r'^\{.*collet\.loc\.v1.*\}', s.text(m).replace('\r', ''), re.M)
        recs = [json.loads(x) for x in js]; ok = [r for r in recs if os.path.normpath(r['path']) == os.path.normpath(f) and r['line'] == l]
        case(D, len(ok) == 1 and set(ok[0]) - {'code'} == {'col', 'line', 'path', 'schema', 'severity', 'text'}, 'the location is not extracted' + tag, dict(d, got=recs))
        # exactly as documented; then the same with an explicit end that records
        if recs:
            s.start(A, rb'select|confirm|close'); s.send('\r'); s.back(); judge_edit(w, A, w.take(), os.path.join(w.cwd, recs[0]['path']), recs[0]['line'], dict(d, screen=s.text()[-150:]))
            s.start(C + ' --locate=nul | rec', rb'quit'); s.send('\r')
            if not s.back(1.0): s.send('q'); s.back()
            got = w.take(); got = got[0]['stdin'].encode('latin1').decode().split('\0') if got else None
            case(C, got == [recs[0]['path'], str(recs[0]['line']), str(recs[0]['col']), ''], 'the record is not read back as the same location', dict(d, rec=recs[0], got=got))
        s.start(B + ' | rec', rb'quit'); s.send('\r')
        if not s.back(1.0): s.send('q'); s.back()
        got = w.take(); got = got[0]['stdin'].encode('latin1').decode().split('\0') if got else []
        case(B, len(got) == 4 and os.path.normpath(got[0]) == os.path.normpath(f) and got[1] == str(l) and got[2] in (str(c), str(c or 1)), 'the location is not offered or differs' + tag, dict(d, got=got, want=(f, l, c)))
    s.end(); w.close()

def output():
    k = R.random()
    if k < .1: return ''
    if k < .2: return 'no newline at end'
    if k < .25: return 'caf\udce9 latin-1\n'
    if k < .3: return '\n' * 3
    if k < .4: return ''.join(f'{i} {word()}\n' for i in range(5000))
    return ''.join(R.choice([word(), 'é日本 x', 'tab\there', '  lead', "q'\"\\", 'x' * 400, '']) + '\n' for _ in range(R.randint(1, 8)))

@section
def reel_blocks():
    K = 'reel list --jsonl | stride pick --jsonl --show seq,exit,cmd | reel out --stdin-jsonl --raw | seam'
    L = 'seam <(reel out -2) <(reel out -1)'; M = 'marks of stride init bash -> reel (record of cmd, cwd, exit)'; S = 'ring -> stride doctor'
    w = World('blocks'); w.stub_seam(); s = Shell(w); made = []
    for i in range(n_cases(30)):
        a, b = output(), output(); w.write(f'a{i}', a); w.write(f'b{i}', b); t1, t2 = word(), word(); ex = R.choice([0, 1, 2, 127, 255])
        s.cmd(f'cat a{i} #{t1}'); s.cmd(f'cat b{i}; (exit {ex}) #{t2}'); made += [(t1, a, f'cat a{i} #{t1}', 0), (t2, b, f'cat b{i}; (exit {ex}) #{t2}', ex)]
        w.take(); s.cmd(L); r = w.take()
        case(L, bool(r) and [x.encode('latin1').decode('utf8', 'surrogateescape') for x in r[0]['files']] == [a, b] and r[0]['rc'] == 0, 'the two outputs are not what seam receives' + (' (output is not UTF-8)' if '\udce9' in a + b else ''), dict(a=show(a), b=show(b), got=show(r)))
        if i < 5:
            s.cmd(L); r = w.take()
            case(L, bool(r) and [x.encode('latin1').decode('utf8', 'surrogateescape') for x in r[0]['files']] == [a, b], 'run a second time, it compares its own empty block instead of the same two commands',
                 dict(a=show(a, 60), b=show(b, 60), got=show(r and r[0]['files'])))
    for tok, text, cmd, ex in R.sample(made[-60:], min(len(made), n_cases(25))):
        s.start(K, rb'select|confirm|close'); s.send(tok); s.settle(); s.send('\r'); s.back(); r = w.take()
        case(K, bool(r) and r[0]['stdin'].encode('latin1').decode('utf8', 'surrogateescape').replace('\r\n', '\n') == text and r[0]['rc'] == 0, 'seam does not receive the picked block', dict(cmd=cmd, text=show(text), got=show(r)))
    s.end()
    # fidelity of the record: odd commands, directories and history settings
    dirs = ['plain', 'two words', "q'uote", 'é日本', 'semi;colon', 'new\nline']
    for rc in ('', 'HISTTIMEFORMAT="%F %T "', 'HISTCONTROL=ignoreboth'):
        s = Shell(w, rc=rc); n0 = len(s.buf); want = []
        for i, d in enumerate(dirs):
            os.makedirs(w.p('w', d), exist_ok=True); w.write(w.p('cdto'), f'cd {base64.b64encode(os.fsencode(w.p("w", d))).decode()}')
            s.cmd(f'cd "$(base64 -d <<<{base64.b64encode(os.fsencode(w.p("w", d))).decode()})"')
            for arg in ("'é日本'", '"a  b"', "'x;y'", r"'\033[0m'", "'1\n2'", "$'t\\tb'"):
                e = R.choice([0, 3, 200]); c = f'echo {word()} {arg}; (exit {e})'; s.cmd(c); want.append((c, w.p('w', d), e))
        s.cmd(f'cd {w.cwd}'); s.cmd(f'reel list -n 256 --jsonl | rec'); r = w.take()
        got = [json.loads(x) for x in r[0]['stdin'].encode('latin1').decode().splitlines()] if r else []
        idx = {(g['cmd'], g['cwd'], g['exit']) for g in got}
        for x in want: case(M, x in idx, f'a command is recorded with another text, directory or exit status', dict(rc=rc, want=x, near=[g for g in got if x[0].split()[1] in g['cmd']][:1]))
        # the same command line twice, with a different output the second time: edit, build, edit, build
        for _ in range(n_cases(4)):
            w.write('out', 'first ' + word() + '\n'); s.cmd('cat out'); new = 'second ' + word() + '\n'; w.write('out', new); s.cmd('cat out')
            w.take(); s.cmd('reel last | rec'); r = w.take()
            case('reel last after repeating a command line', bool(r) and r[0]['stdin'] == new, 'the repeated command is not recorded: the earlier output is returned' + (f' (with {rc})' if rc else ''), dict(rc=rc, want=new, got=r and r[0]['stdin']))
            s.cmd(f'true {word()}')
        s.cmd('stride doctor --json | rec'); r = w.take()
        try: chk = [x for x in json.loads(r[0]['stdin'])['data']['checks'] if x['id'] == 'reel'][0]
        except Exception as e: chk = dict(status=repr(e))
        case(S, chk['status'] == 'ok' and 'active' in chk.get('detail', ''), 'doctor does not see the ring', chk)
        s.end()
    w.close()


# ---------------------------------------------------------------- pick widgets, jump
@section
def widgets():
    T, A, Z = 'fd --print0 | stride pick --read0 --print0 --multi (Ctrl-T)', 'Alt-C: fd -t d -0 | stride pick --read0 --print0 -> cd', 'z / zi'
    w = World('wid')
    if not os.path.exists(w.p('stub/fd')): NOTRUN.append((T, 'fd not found'))
    else:
        for i in range(n_cases(30)):
            w.cwd = w.p(f'w{i}'); n = NAMES[i % len(NAMES)]; w.write(n, 'x'); w.write(R.choice(NAMES[:5]) + '.b', 'x')
            s = Shell(w, reel=False); before = R.choice(['rec ', 'rec é ', 'rec "a b" ']); s.send(before); s.settle()
            s.send(b'\x14'); s.expect(rb'select|confirm|close'); s.settle()
            for k in (b'\t', b'\t', b'\r'): s.send(k); s.settle()
            s.send(b'\r'); s.back(); r = w.take(); s.end()
            args = r[0]['rec'] if r else []; args = args[len(before.split('"')) - 1 if '"' in before else len(before.split()) - 1:] if '"' not in before else args[1:]
            want = set(os.listdir(w.cwd)); tag = ' (file name is not UTF-8)' if any('\udcff' in x for x in want) else ''
            case(T, {a.removeprefix('./') for a in args} == want, 'the inserted words are not the picked files' + tag, dict(before=before, want=sorted(map(repr, want)), got=args, screen=s.text()[-150:]))
    for i in range(n_cases(4)):
        w.cwd = w.p(f'c{i}'); d = word(); os.makedirs(os.path.join(w.cwd, d)); s = Shell(w, reel=False); s.send(b'\x1bc'); s.settle(.5); s.send(d); s.settle(); scr = s.text()[-400:]
        s.send(b'\r'); s.settle(.3); s.send(b'\x1b'); s.settle(.3); s.send(b'\x15'); s.cmd('rec "$PWD"'); r = w.take(); s.end()
        case(A, bool(r) and r[0]['rec'] == [os.path.join(w.cwd, d)], 'the directories below the current one are not offered', dict(dir=d, pwd=r and r[0]['rec'], screen=scr))
    for i, n in enumerate(NAMES + ['ends with newline\n']):
        if '\udcff' in n: n = 'plain2'
        tok = word(); d = w.p('z', tok + n); os.makedirs(d); w.cwd = w.d
        w.sh('stride jump add "$1"', d); r = w.sh(f'eval "$(stride init bash --with-z)"; z {tok}; printf %s "$PWD"'); tag = ' (name ends in a newline)' if n[-1] == '\n' else ''
        case(Z, r.stdout == os.fsencode(d), 'z does not change to the recorded directory' + tag, dict(want=d, got=r.stdout, err=r.stderr))
        t = verbs(w, f'zi {tok}; rec "$PWD"', [b'\r'], quit=b'\x1b'); r = w.take(); case(Z, bool(r) and r[-1]['rec'] == [d], 'zi does not change to the chosen directory' + tag, dict(want=d, got=r, screen=t.text()[-200:]))
    w.close()

@section
def pick_bounds():
    P = 'stride pick: limits of the input'
    w = World('cap')
    for n in (199999, 200000, 200001, 250000):
        r = w.sh(f'seq {n} | stride pick --filter={n}'); case(P, r.stdout.decode().split('\n')[0] == str(n), 'records beyond 200 000 are dropped without a message; the last one is "no match"', dict(records=n, rc=r.returncode, err=r.stderr.decode()))
    for size in (32 * 2**20 - 2000, 32 * 2**20 + 2000):
        r = w.sh(f'{{ yes {"a" * 999} | head -c {size // 1000 * 1000}; echo LASTLINE; }} | stride pick --filter=LASTLINE'); case(P, r.stdout == b'LASTLINE\n', 'records beyond 32 MiB are dropped without a message; the last one is "no match"', dict(bytes=size, rc=r.returncode, err=r.stderr.decode()))
    for _ in range(n_cases(150)):   # records come out unchanged
        recs = [json.dumps({'path': R.choice(NAMES[:-1]), 'n': R.choice([None, 1, 'x\n']), **({'text': word()} if R.random() < .5 else {})}, ensure_ascii=R.random() < .5) for _ in range(R.randint(0, 20))]
        r = w.sh('stride pick --jsonl --show path,line,text --filter=', input='\n'.join(recs).encode()); out = r.stdout.decode().splitlines()
        case('stride pick --jsonl (records unchanged)', sorted(out) == sorted(recs) and r.returncode == (0 if recs else 1), 'a record is changed or lost', dict(recs=recs[:3], out=out[:3], rc=r.returncode))
    w.close()


# ---------------------------------------------------------------- viewers and other tools
@section
def viewers():
    w = World('view')
    for c in ('gauge --jsonl -n 1', 'gauge --jsonl -n 3 -i 20', 'gauge --json', 'gauge --ports --json', 'gauge --procs --jsonl'):
        for o in ('', ' --lens=json'):
            r = w.sh(f'{c} | seam --inline --color never{o}'); case('gauge JSON | seam', r.returncode == 0 and b'gauge' in r.stdout, 'the JSON is not shown', dict(cmd=c + o, rc=r.returncode, out=r.stdout[:200], err=r.stderr))
    for i in range(n_cases(60)):   # xh, duckdb -json, hyperfine: generated documents of their shapes
        rows = [{'id': R.choice([j, None, j + .5]), 'na me': R.choice([word(), 'é日', None, 'a"b', 'x\ny'])} for j in range(R.randint(0, 5))]
        doc = json.dumps(R.choice([rows, {'results': rows, 'ok': True}]), ensure_ascii=False, indent=R.choice([None, 2]))
        r = w.sh('seam --inline --color never --lens=json', input=doc.encode()); case('generated JSON | seam --inline', r.returncode == 0 and (not rows or bool(r.stdout.strip())), 'the JSON is not shown', dict(doc=doc, rc=r.returncode, err=r.stderr))
    P = 'hyperfine JSON | seam --inline'
    r = w.sh('hyperfine -N -r 2 --export-json h.json true >/dev/null 2>&1 && seam --inline --color never h.json')
    if os.path.exists(w.p('w/h.json')): case(P, r.returncode == 0 and bool(r.stdout), 'the JSON is not shown', r.stderr)
    else: NOTRUN.append((P, 'hyperfine not available'))
    P = 'man | seam --man'
    pages = [p for p in ('ls', 'bash', 'git', 'tar', 'xargs') if w.sh(f'man -w {p}').returncode == 0]
    if not pages: NOTRUN.append((P, 'no manual pages installed'))
    for p in pages:
        raw = w.sh(f'MAN_KEEP_FORMATTING=1 MANWIDTH=90 MANPAGER=cat man {p}').stdout
        plain = lambda b: re.sub(r'\s+', '', re.sub('.\x08', '', ANSI.sub(b'', b).decode('utf8', 'replace')))
        r = w.sh(f"MAN_KEEP_FORMATTING=1 MANWIDTH=90 MANPAGER='seam --man --inline --color never' man {p}"); case(P, plain(r.stdout) == plain(raw), 'the text of the page differs', dict(page=p, rc=r.returncode))
    P = 'stride theme apply -> git'
    for pal in json.loads(w.sh('stride theme list --json').stdout)['palettes']:
        for d in (w.p('th'), w.p("th me's é")):
            r = w.sh('stride theme apply "$1" --dir "$2" && git config --file "$2/gitconfig-colors" --list && git -c include.path="$2/gitconfig-colors" -c color.ui=always log -1 --oneline 2>&1; '
                     'eval "$(stride theme env "$1" --dir "$2")" && test "$COLLET_THEME" = "$1" && test -z "${RIPGREP_CONFIG_PATH:-}" -o -r "${RIPGREP_CONFIG_PATH:-/}" && { ! command -v rg >/dev/null || echo zz | rg -q zz; }', pal, d)
            case(P, r.returncode == 0 and b'bad ' not in r.stdout + r.stderr, 'git, bash or rg does not accept the files', dict(pal=pal, dir=d, rc=r.returncode, out=r.stdout[-200:], err=r.stderr[-200:]))
    NOTRUN.append(('stride theme apply -> tmux, yazi, ghostty, alacritty, eza, glamour, fastfetch, Windows Terminal', 'these programs were not started; to run: load each file in its program'))
    P = 'stride history/doctor/jump JSON -> pick or seam (merely possible)'
    w.sh('stride record --cmd "echo é" --cwd /tmp; stride jump add "$PWD"')
    for c in ("stride history --jsonl | stride pick --jsonl --show data.cmd_text --filter=echo", 'stride jump list --json | seam --inline --color never', 'stride doctor --json | seam --inline --color never'):
        r = w.sh(c); case(P, r.returncode == 0 and bool(r.stdout), 'not accepted', dict(cmd=c, rc=r.returncode, err=r.stderr))
    NOTRUN.append(('stride pick --json -> any Collet reader (merely possible)', 'the facts name no reader'))
    w.close()


def main():
    v = subprocess.run
    vers = [v([os.path.join(BIN, b), '--version'], capture_output=True, text=True, env={}).stdout.strip() for b in ('gauge', 'seam', 'stride', 'reel')]
    print(f'O1 Closure  seed={SEED} scale={SCALE}  private namespace={PRIVATE}\nversions: {", ".join(vers)}')
    for t in ('bash', 'git', 'rg', 'fd', 'cargo', 'hyperfine', 'man'):
        f = shutil.which(t); print(f'  {t}:', v([f, '--version'], capture_output=True, text=True, env=dict(HOME=TMPBASE, PATH='/usr/bin:/bin')).stdout.split('\n')[0] if f else 'absent')
    for f in SECTIONS:
        if ONLY and f.__name__ not in ONLY: continue
        t0 = time.time(); print(f'== {f.__name__}'); R.seed(f'{SEED}-{f.__name__}'); f(); print(f'   {time.time() - t0:.0f} s')
    print('\n=== RESULT BY PIPELINE')
    bad = 0
    for p, r in RESULT.items():
        print(f'{p}\n    generated cases run: {r["cases"]}' + ('' if r['classes'] else '; no deviation found'))
        for c, ds in r['classes'].items(): bad += 1; print(f'    DEVIATION x{len(ds)}: {c}')
    for p, why in NOTRUN: print(f'not yet run: {p}: {why}')
    print(f'\n{bad} kinds of deviation'); return 1 if bad else 0

sys.exit(main())
