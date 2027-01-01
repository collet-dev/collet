#!/usr/bin/env python3
"""CE7. The user's editor saves text outside the managed block between the tool's read and its
rename: the text is lost. strace only delays the rename."""
from boot import *; boot()
from lib import *
f='config/collet/theme/env.sh'; subprocess.run(['stride','theme','apply'],stdout=subprocess.DEVNULL)
open(f,'a').write('export KEPT=1\n')
p=subprocess.Popen('strace -f -o tr -e trace=renameat -e inject=renameat:delay_enter=1500000:when=1 stride theme apply',shell=True,stdout=subprocess.DEVNULL)
time.sleep(.8); open(f,'a').write('export LOST=1\n'); p.wait(); s=open(f).read()
print('line saved before the read is kept:','KEPT' in s,'| line saved in the window is kept:','LOST' in s)
verdict('LOST' not in s,'a saved edit disappeared, exit 0') if p.returncode==0 else verdict(False,'tool failed')
