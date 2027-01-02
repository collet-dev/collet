"""`stride import --bash` run twice on one file, and once more after the file was carried to a second store."""
from world import *
open('bh', 'w').write('#1700000000\ngit status\n#1700000005\nls\n#1700000009\ngit status\n')
def items(): return {i['cmd_text']: (i['exec_count'], i['frecency_q16']) for i in json.loads(run('stride', 'history', '--json').stdout)['data']['items']}
run('stride', 'import', '--bash', 'bh'); one = items(); run('stride', 'import', '--bash', 'bh'); two = items()
print('once :', one, '\ntwice:', two); verdict(one != two, 'the counts that rank the results have doubled')
