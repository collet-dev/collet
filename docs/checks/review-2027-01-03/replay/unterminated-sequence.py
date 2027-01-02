"""A command prints `ESC ]` and never ends it: its block is lost."""
from world import *
s = Session(); s.type(r"printf 'first-out\n'", r"printf 'first-out\033]unterminated\n'", 'echo second-out'); b = s.blocks(); s.close()
for x in b: print('block', x)
if not b or b[0][3] != b'first-out\r\n': sys.exit(2)
verdict(len(b) == 2, 'three commands ran, two blocks: the one with the open sequence is missing')
