#!/usr/bin/env python3
"""CE3. Signal bar on a container's cgroup; the container stops and is started again (same path,
new cgroup) before Enter: the new container is killed, although the target process is gone."""
from boot import *; boot(cg=True)
from lib import *
R='/sys/fs/cgroup'; assert not os.path.exists(R+'/user.slice') and not os.path.exists(R+'/init.scope')
C=f'{R}/machine.slice/libpod-'+'a'*64+'.scope'
def put(pid): open(C+'/cgroup.procs','w').write(str(pid))
os.makedirs(C); V=spawn('victim'); put(V); ino=os.stat(C).st_ino
t=Tmux('strace -f -o tr -e trace=openat gauge')
t.keys('/'); t.text('victim'); t.keys('Enter'); t.keys('x'); t.keys('c'); print('bar:',t.last(1).strip())
end(V); time.sleep(.1); os.rmdir(C); os.mkdir(C); N=spawn('bystander'); put(N)
print(f'cgroup inode {ino} removed, {os.stat(C).st_ino} created at the same path with process {N}')
time.sleep(2.2); t.keys('Enter'); print('after Enter:',t.last(1).strip())
print(''.join(l for l in open('tr') if 'cgroup.kill' in l)); n=state(N); t.close()
verdict('killed' in n, f'process {N} in the new cgroup: {n}')
