#!/usr/bin/env python3
"""CE10. Another program ends a full-screen tool (kill, pkill, timeout, a closing session):
what the terminal (tmux, a real emulator) is left with, back at the parent shell."""
from boot import *; boot()
from lib import *
open('f.txt','w').write('line\n'*300); subprocess.run(['stride','record','--cmd','echo a']); bad=[]
def pid_of(n):
    for p in os.listdir('/proc'):
        if p.isdigit():
            try:
                if open(f'/proc/{p}/comm').read().strip()==n: return int(p)
            except OSError: pass
for parent in ('bash --norc -i','dash'):
  for name,cmd in (('gauge','gauge'),('seam','seam f.txt'),('stride','stride search --inline'),('reel','reel exec -- sleep 50')):
    for sig in ('TERM','HUP','INT','QUIT','KILL'):
        t=Tmux(parent); tt=t.t('display','-p','#{pane_tty}').strip(); t.text(cmd,wait=.1); t.keys('Enter',wait=.9); p=pid_of(name)
        if not p: print('tool did not start',name); t.close(); continue
        os.kill(p,getattr(signal,'SIG'+sig)); time.sleep(.5)
        f=t.t('display','-p','alt-screen=#{alternate_on} mouse=#{mouse_any_flag} cursor=#{cursor_flag}').strip()
        raw='-icanon' in subprocess.run(['stty','-a','-F',tt],capture_output=True,text=True).stdout.split() and parent=='dash' # bash edits lines in raw mode itself
        dirty='alt-screen=1' in f or 'mouse=1' in f or 'cursor=0' in f or raw
        print(f'{parent.split()[0]:5} {name:7} SIG{sig:5} {f} raw={raw} {"LEFT DIRTY" if dirty else "ok"}',flush=True)
        if dirty: bad.append((parent[:4],name,sig))
        t.close(); time.sleep(.1)
verdict(bool([b for b in bad if b[2]!='KILL']),f'{len(bad)} of 40 cases leave the terminal dirty, {len([b for b in bad if b[2]!="KILL"])} of them by a signal a tool can catch')
