#!/usr/bin/env python3
"""CE6. 'adopt --write' looks, finds no symlink; a dotfiles manager links the path; the rename
replaces the link that adopt promises never to overwrite. strace only delays the rename."""
from boot import *; boot()
from lib import *
d='config/collet/theme'; os.mkdir('dotfiles'); open('dotfiles/env.sh','w').write('export MINE=1\n')
p=subprocess.Popen('strace -f -o tr -e trace=renameat,readlink,newfstatat,lstat -e inject=renameat:delay_enter=1500000:when=1 stride theme adopt --write',shell=True,stdout=subprocess.PIPE,text=True)
time.sleep(.8); os.symlink(W+'/dotfiles/env.sh',d+'/env.sh'); print('link installed:',os.readlink(d+'/env.sh')[-16:])
o=p.communicate()[0]; print('refusals printed:',o.count('refused'),'| exit',p.returncode)
verdict(not os.path.islink(d+'/env.sh'),'the link was replaced by a regular file, no refusal')
