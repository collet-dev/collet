#!/usr/bin/env python3
"""Attempts that the tools refuse: pid reused in a later tick (command and signal bar), group
number reused with no new sample, history database replaced by a symlink. Exit 10 if one gets through."""
from boot import *; boot()
from lib import *
import hashlib,json
bad=[]
def chk(name,ok,d): print(f'{name:44} {"refused" if ok else "GOT THROUGH"}  {d}'); ok or bad.append(name)
for i in range(20):
    A=spawn('old',at=5000); k=ticks(A); end(A); N=spawn('new',at=5000); assert ticks(N)!=k
    r=subprocess.run(['gauge','signal','--pid','5000','--start-ticks',str(k)],capture_output=True,text=True); s=state(N)
    if s!='alive': break
    end(N)
chk('gauge signal, pid reused in a later tick, x20',s=='alive',r.stdout.strip())
for scope in ('pid','pgid'):
    A=spawn('victim'); t=Tmux('gauge'+(' -i 60000' if scope=='pgid' else '')); t.keys('/'); t.text('victim'); t.keys('Enter'); t.keys('x')
    if scope=='pgid': t.keys('p')
    end(A); N=spawn('bystander',at=A); time.sleep(2.2 if scope=='pid' else 0); t.keys('Enter'); s=state(N)
    chk(f'signal bar, {scope} reused'+(', no new sample' if scope=='pgid' else ''),s=='alive',t.last(1).strip()); t.close(); s=='alive' and end(N)
subprocess.run(['stride','record','--cmd','echo a']); db='data/collet/stride-v1.sqlite'; os.rename(db,'mine.db'); os.symlink(W+'/mine.db',db)
h=lambda: hashlib.sha256(open('mine.db','rb').read()).hexdigest(); a=h(); r=subprocess.run(['stride','record','--cmd','echo b'],capture_output=True,text=True)
chk('history database is a symlink',a==h(),f'record exit {r.returncode} {r.stderr.strip()!r}')
verdict(bool(bad),str(bad))
