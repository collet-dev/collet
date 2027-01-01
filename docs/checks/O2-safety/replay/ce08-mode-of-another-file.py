#!/usr/bin/env python3
"""CE8. A dotfiles manager links the path between the tool's rename and its chmod (by path, which
follows links): the mode of the user's own file becomes 0644. strace only delays the chmod."""
from boot import *; boot()
from lib import *
f='config/collet/theme/env.sh'; os.mkdir('dotfiles'); open('dotfiles/env.sh','w').write('export PRIVATE=1\n'); os.chmod('dotfiles/env.sh',0o600)
p=subprocess.Popen('strace -f -o tr -e trace=fchmodat -e inject=fchmodat:delay_enter=1500000:when=1 stride theme adopt --write',shell=True,stdout=subprocess.DEVNULL)
time.sleep(.8); os.unlink(f); os.symlink(W+'/dotfiles/env.sh',f); a=oct(os.stat('dotfiles/env.sh').st_mode&0o777); p.wait()
b=oct(os.stat('dotfiles/env.sh').st_mode&0o777); verdict(a!=b,f'mode of dotfiles/env.sh: {a} before, {b} after')
