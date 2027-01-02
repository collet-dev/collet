"""A command that Bash does not number anew is not recorded."""
from world import *
n = W + '/home/n'; cmd = f'echo x >> {n}; wc -l < {n}'; got = {}
for rc in ('HISTCONTROL=', 'HISTCONTROL=ignoredups', 'set +o history'):
    open(n, 'w').close(); s = Session(rc); s.type(cmd, cmd, cmd); got[rc] = [b[3].strip().decode() for b in s.blocks()]; s.close()
    print(f'{rc:24} ran {len(open(n).readlines())} times | outputs in the ring: {got[rc]}')
if got['HISTCONTROL='] != ['1', '2', '3']: sys.exit(2)
verdict(got['HISTCONTROL=ignoredups'] != ['1', '2', '3'], 'runs are missing from the ring')
