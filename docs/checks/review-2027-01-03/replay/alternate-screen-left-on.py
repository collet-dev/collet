"""A program ends without leaving the alternate screen: every later block is empty."""
from world import *
s = Session(); s.type('echo before', r"printf '\033[?1049h'", 'echo after-one', 'echo after-two'); b = s.blocks()
d = glob.glob(W + '/run/collet/reel-*')[0]; flags = [json.loads(x)['alt_screen_skipped'] for x in open(d + '/index.jsonl')]; s.close()
for x, f in zip(b, flags): print('block', x, '| alt_screen_skipped:', f)
if not b or b[0][3] != b'before\r\n': sys.exit(2)
verdict([x[3] for x in b[2:]] == [b'', b''], 'later commands printed text, and their blocks are empty')
