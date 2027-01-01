#!/usr/bin/env python3
"""CE2. A process leaves the group (setpgid, as a shell does for a new job) after gauge's last
sample and before Enter: it is signalled as a member of the group it has left."""
from boot import *; boot()
from lib import *
L=spawn('victim'); M=spawn('leaver',group=L)
t=Tmux('strace -f -o tr -e trace=pidfd_open,pidfd_send_signal gauge -i 5000')
t.keys('/'); t.text('victim'); t.keys('Enter'); t.keys('x'); t.keys('p'); print('bar:',t.last(1).strip())
os.setpgid(M,M); print(f'process {M} is now in group {pgid(M)}'); t.keys('Enter'); print('after Enter:',t.last(1).strip())
print(open('tr').read()); m=state(M); t.close()
verdict('killed' in m, f'process {M}, no longer in group {L}: {m}')
