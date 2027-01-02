"""The kernel keeps 15 bytes of a program's name. When the cut falls inside a character, gauge neither
lists the process nor signals it. Nothing is forced."""
from world import *
import shutil
ps = {}
for name in ('éééééééé', 'plain'):
    shutil.copy('/bin/bash', f'{W}/tmp/{name}'); ps[name] = subprocess.Popen([f'{W}/tmp/{name}', '-c', 'read x'], stdin=subprocess.PIPE)
time.sleep(.3); listed = run('gauge', '--procs', '--jsonl', '--sample-ms', '0'); res = {}
for name, p in ps.items():
    s = run('gauge', 'signal', '--pid', str(p.pid), '--start-ticks', str(ticks(p.pid)), '--sig', 'TERM'); time.sleep(.2)
    res[name] = (f'"pid":{p.pid},' in listed.stdout, p.poll() is None)
    print(name, open(f'/proc/{p.pid}/comm', 'rb').read() if p.poll() is None else '', '| listed:', res[name][0], '|', s.stdout.strip(), '| alive:', res[name][1])
print('gauge --procs: exit', listed.returncode, '| stderr:', repr(listed.stderr))
if res['plain'] != (True, False): sys.exit(2)
verdict(res['éééééééé'] == (False, True), 'the process is missing from the list, without a word, and cannot be signalled')
