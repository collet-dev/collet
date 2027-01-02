"""The theme directory is a link into a dotfiles directory. Both commands write through it."""
from world import *
T, dot = W + '/config/collet/theme', W + '/dotfiles/theme'; os.makedirs(dot); os.makedirs(W + '/config/collet'); os.symlink(dot, T); res = {}
for cmd in (('theme', 'apply'), ('theme', 'adopt', '--write')):
    open(dot + '/windows-terminal.json', 'w').write('{"mine": true}\n'); r = run('stride', *cmd)
    res[cmd] = 'mine' not in open(dot + '/windows-terminal.json').read()
    print(' '.join(cmd), '| exit', r.returncode, '| lines with "refused":', r.stdout.count('refused (symlink)'), '| file in the dotfiles directory replaced:', res[cmd])
verdict(all(res.values()), 'files behind the link were replaced, also by the command that promises not to write through a link')
