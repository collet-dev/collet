"""`stride jump query` deletes the rows of every directory that is missing at that moment, also of those
that the query does not match: an unmounted disk, or a history carried to a machine without the clones yet."""
from world import *
def rows(): return sorted(i['dir_path'].replace(W, '$TMP') for i in json.loads(run('stride', 'jump', 'list', '--json').stdout)['data']['items'])
for d in ('alpha', 'beta', 'gamma'):
    os.makedirs(f'{W}/work/{d}'); run('stride', 'jump', 'add', f'{W}/work/{d}')
print('before:', rows()); os.rename(W + '/work', W + '/away')
r = run('stride', 'jump', 'query', 'alpha'); print('query "alpha" while they are away: exit', r.returncode, repr(r.stdout), repr(r.stderr))
os.rename(W + '/away', W + '/work'); after = rows(); print('directories back:', after)
verdict(after == [], 'one query deleted all three rows')
