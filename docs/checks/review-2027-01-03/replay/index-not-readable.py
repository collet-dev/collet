"""A damaged or unreadable git index reads as `no changes`."""
from world import *
os.makedirs('r'); os.chdir('r'); g = lambda *a: run('git', *a)
g('init', '-q'); open('f', 'w').write('one\n'); g('add', 'f'); g('-c', 'user.name=a', '-c', 'user.email=a@example.invalid', 'commit', '-qm', 'x'); open('f', 'w').write('two\n')
good = open('.git/index', 'rb').read(); res = {}
def look(what, *pre):
    s = run(*pre, 'seam', '--jsonl'); d = run(*pre, 'git', 'diff', '--name-only')
    res[what] = (s.stdout.count('seam.file_diff'), s.returncode); print(f'{what:18} seam: {res[what][0]} files, exit {s.returncode}, stderr {s.stderr!r} | git diff: exit {d.returncode} {d.stderr.strip()}')
look('intact'); open('.git/index', 'wb').write(good[:20]); look('cut to 20 bytes'); open('.git/index', 'wb').write(good); os.chmod('.git/index', 0)
look('mode 000', 'setpriv', '--bounding-set=-dac_override,-dac_read_search')
if res['intact'] != (1, 0): sys.exit(2)
verdict(res['cut to 20 bytes'] == res['mode 000'] == (0, 0), 'an index that could not be read is shown as an empty diff, exit 0')
