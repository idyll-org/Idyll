import subprocess,sys,time,glob,os,resource
sys.path.insert(0,'/home/audit67c')
import h
L=300
def t(a):
    def lim(): resource.setrlimit(resource.RLIMIT_AS,(30<<30,30<<30))
    b=time.time()
    try: p=subprocess.run(a,capture_output=True,timeout=L,env=h.env,preexec_fn=lim); o=p.stdout.decode('utf8','replace')+p.stderr.decode('utf8','replace'); c=p.returncode
    except subprocess.TimeoutExpired: return '%6s'%'T/O'
    bad='E' if 'Error' in o or 'may not' in o else ' '
    return '%5.1f%s%s'%(time.time()-b,bad,'' if c>=0 else 'sig%d'%-c)
for f in sys.argv[1:] or sorted(glob.glob('/home/audit67c/perf/*.idl'),key=os.path.getsize):
    r=[t([h.RN,'--ascii',f]),t([h.RM,'--ascii',f])]+[t([h.TR[x]+h.F,'messages','--prelude',h.TR[x]+'/compiler/idyllic/src/prelude.idl',f]) for x in 'nm']
    print('%-10s Rn %s Rm %s | Fn %s Fm %s'%(os.path.basename(f)[:-4],*r),flush=True)
