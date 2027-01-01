#!/usr/bin/env python3
"""CE9. 'theme apply' drops the user's whole text when it cannot read it as it expects, and exits 0:
one byte that is not UTF-8, no read permission, or a format without the managed block."""
from boot import *; boot()
from lib import *
d='config/collet/theme/'; os.makedirs(d); lost=[]
def case(name,f,body,mode=0o644,wrap=[]):
    open(d+f,'wb').write(body); os.chmod(d+f,mode)
    r=subprocess.run(wrap+['stride','theme','apply'],stdout=subprocess.DEVNULL); s=open(d+f,'rb').read(); k=b'MINE' in s
    print(f'{name:34} exit {r.returncode} user text kept: {k} mode {mode:o} -> {os.stat(d+f).st_mode&0o777:o}'); k or lost.append(name)
case('plain text (control)','env.sh',b'export MINE=1\n')
case('mode 0600','env.sh',b'export MINE=1\n',0o600)
case('one Latin-1 byte','env.sh',b'export MINE=1 # caf\xe9\n')
case('not readable','env.sh',b'export MINE=1\n',0o000,['setpriv','--inh-caps=-all','--bounding-set=-all'])
for f in('glamour.json','fastfetch.jsonc','windows-terminal.json'): case(f,f,b'{"MINE": 1}\n')
verdict(bool(lost),f'user text destroyed in: {lost}')
