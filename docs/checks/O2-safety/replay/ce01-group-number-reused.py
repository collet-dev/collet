#!/usr/bin/env python3
"""CE1. Signal bar on a process group; the group ends, its number is reused by another group,
gauge takes one more sample, the user presses Enter: the other group is signalled."""
from boot import *; boot()
from lib import *
L=spawn('victim-old'); M=spawn('victim-member',group=L); old=ticks(L)
t=Tmux('strace -f -o tr -e trace=pidfd_open,pidfd_send_signal gauge')
t.keys('/'); t.text('victim'); t.keys('Enter'); t.keys('x'); t.keys('p'); print('bar before:',t.last(1).strip())
end(M); end(L); N=spawn('bystander',at=L); N2=spawn('bystander2',group=N)
print(f'group {L} (leader started {old}) ended; new group {N}, leader started {ticks(N)}, member {N2}')
time.sleep(2.5); print('bar just before Enter:',t.last(1).strip()); t.keys('Enter'); print('after Enter:',t.last(1).strip())
print(open('tr').read()); a,b=state(N),state(N2); t.close()
verdict('killed' in a+b, f'new leader: {a}; its member: {b}')
