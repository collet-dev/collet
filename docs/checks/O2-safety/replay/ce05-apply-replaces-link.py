#!/usr/bin/env python3
"""CE5. A dotfiles manager has made the theme file a symlink: 'theme apply' replaces the link by
a regular file and says 'wrote'. No race is needed. ('adopt --write' refuses, shown for contrast.)"""
from boot import *; boot()
from lib import *
d='config/collet/theme'; os.makedirs(d); os.mkdir('dotfiles'); open('dotfiles/env.sh','w').write('export MINE=1\n'); os.chmod('dotfiles/env.sh',0o444)
os.symlink(W+'/dotfiles/env.sh',d+'/env.sh')
r=subprocess.run(['stride','theme','adopt','--write'],capture_output=True,text=True); print('adopt --write:',[l for l in r.stdout.split('\n') if 'refused' in l],'still a link:',os.path.islink(d+'/env.sh'))
r=subprocess.run(['stride','theme','apply'],capture_output=True,text=True); print('apply: exit',r.returncode,r.stdout.split('\n')[0])
verdict(not os.path.islink(d+'/env.sh'),'the dotfiles link is now a regular file')
