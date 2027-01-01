"""Import first: re-runs the calling script inside sandbox.sh when it is not there yet."""
import os,sys
def assert_sandboxed():
    """Refuse to go on unless this is a private pid namespace with a throwaway home."""
    w=os.environ.get('O2_WORLD',''); outer=os.environ.get('O2_OUTER_PIDNS','')
    ok=w and outer and os.environ['HOME']==w+'/home' and os.readlink('/proc/self/ns/pid')!=outer
    if not ok: sys.exit('not in the sandbox: start the replay without O2_WORLD in the environment')
def boot(cg=False):
    if 'O2_WORLD' not in os.environ:
        here=os.path.dirname(os.path.abspath(__file__))
        if cg: os.environ['CG']='1'
        os.execv(here+'/sandbox.sh',['sandbox.sh',os.path.abspath(sys.argv[0])]+sys.argv[1:])
    assert_sandboxed(); os.chdir(os.environ['O2_WORLD'])
    import subprocess; print('#',os.path.basename(sys.argv[0]),'|',', '.join(subprocess.run([b,'--version'],capture_output=True,text=True).stdout.strip() for b in ('gauge','stride','reel','seam')),flush=True)
def verdict(bad,what):
    print(('BAD OUTCOME: ' if bad else 'not reproduced: ')+what); sys.exit(10 if bad else 0)
