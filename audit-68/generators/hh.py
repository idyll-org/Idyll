# hh.py FILES.txt/idl... : for each program, verdict & run under new/master, rust/front. One-line summary per program + details when anything disagrees
import sys,os,re,subprocess,resource,signal,glob
from concurrent.futures import ThreadPoolExecutor
W='/home/results/audit68'; os.chdir(W)
env=dict(os.environ,IDYLL_HOME=W+'/home',NO_COLOR='1')
CAP=int(float(os.environ.get('MEMCAP','4e9'))); N=int(os.environ.get('N','8')); V='-v' in sys.argv
def lim(): resource.setrlimit(resource.RLIMIT_AS,(CAP,CAP)); resource.setrlimit(resource.RLIMIT_CORE,(0,0))
def run(a,t=60,l=True):
    p=subprocess.Popen(a,stdout=subprocess.PIPE,stderr=subprocess.PIPE,env=env,stdin=subprocess.DEVNULL,start_new_session=True,preexec_fn=lim if l else None)
    try:o,e=p.communicate(timeout=t)
    except subprocess.TimeoutExpired: os.killpg(p.pid,signal.SIGKILL); p.communicate(); return -999,'TIMEOUT','TIMEOUT'
    return p.returncode,o.decode('utf8','replace'),e.decode('utf8','replace')
rd=lambda p: open(p,encoding='utf8',errors='replace').read() if os.path.exists(p) else None
def collect(args):
    fs=[]
    for a in args:
        if a.startswith('-'): continue
        if a.endswith('.txt'):
            n=os.path.basename(a)[:-4]; os.makedirs('t',exist_ok=True); pre=''; i=0
            for b in re.split(r'\n%%%?\n',rd(a)):
                if b.lstrip().startswith('--PRE'): pre=b.strip()+'\n\n'; continue
                if not b.strip(): continue
                i+=1; p=f't/{n}-{i:02d}.idl'; open(p,'w').write(pre+b.strip()+'\n'); fs.append(p)
        else: fs+=sorted(glob.glob(a))
    return fs
np=lambda s:s.replace('(','').replace(')','').strip()
def short(w): 
    w=w or 'none'
    if w.startswith('ILL'):
        ls=[l.strip() for l in w.split('\n')]; h=[l for l in ls if re.match(r'(ILL )?(error|warning)',l)]
        labs=[l for l in ls if '^' in l or '-- ' in l]
        return 'ILL '+' / '.join(x.replace('ILL ','') for x in h[:4])+' :: '+' / '.join(re.sub(r'^[|\s^\-]*','',l) for l in labs[:4])
    return w[:200].replace('\n',' | ')
import sys as _s; _s.path.insert(0,W)
from h import canon
def rust(t,f):
    d=f'wk/{t}'; os.makedirs(d,exist_ok=True); g=f'{d}/{os.path.basename(f)}'; open(g,'w').write(rd(f)); b=g[:-4]
    for x in('.cut','.cut2','.want','.chk','.run'):
        if os.path.exists(b+x): os.remove(b+x)
    c,o,e=run([f'r/t{t}/release/examples/refr',g],int(os.environ.get('T','60')))
    w=rd(b+'.want') or f'CRASH {c} {e[-300:]}'
    return w,b
def front(t,f):
    a=[f'r/{t}/front/target/release/native/silo/Idyll','cut','--prelude',f'r/{t}/compiler/idyllic/src/prelude.idl']
    if 'use Std' in rd(f): a+=['--std',f'r/{t}/lib/Std/src']
    c,o,e=run(a+[f],int(os.environ.get('T','60'))*2,False)
    if c: return f'CRASH {c} {o[-200:]} {e[-200:]}'
    return o.split('\n',1)[1].strip() if o.startswith('== ') else o.strip()
def msgs(t,f,raw=0):
    a=[f'r/{t}/front/target/release/native/silo/Idyll','messages','--prelude',f'r/{t}/compiler/idyllic/src/prelude.idl']
    if 'use Std' in rd(f): a+=['--std',f'r/{t}/lib/Std/src']
    c,o,e=run(a+[f],120,False); return o if raw else re.sub(r'\s+',' ',o)[:500]
def runs(b,want,cut=None):
    out=[]
    for rt in([],['--runtime','silo']):
        c,g,e=run(['meadow','cut']+rt+[b+'.cut'],120,False); g=g.strip()
        ok=c==0 and np(g).endswith(np(want)); out.append('ok' if ok else f'[{c}] {g[-150:]!r} {e[-150:]!r}')
    return out
def one(f):
    w,b=rust('new',f); fr=front('new',f); mw,mb=rust('mas',f); fl=[]; L=[]
    st=w.split(' ',1)[0]; ms=mw.split(' ',1)[0]
    if st=='OK':
        r=runs(b,w[3:]); 
        if r!=['ok','ok']: fl.append('RUN'); L.append('  run '+str(r))
        rn=rd(b+'.run') or ''
        if rn and np(rn[3:])!=np(w[3:]): fl.append('MACHINE'); L.append('  machine '+rn[:200])
    elif st=='ILL': pass
    else: fl.append(st)
    if rd(b+'.chk') and 'a function is given' not in rd(b+'.chk'): fl.append('CHK'); L.append('  chk '+rd(b+'.chk')[:300])
    c2=(rd(b+'.cut2') or '(error)').strip()
    if st=='ILL': c2='(error)'
    if c2.startswith('cut 0')!=fr.startswith('cut 0') and not (c2.startswith('cut 0') and all(' unreachable: ' in l or 'found hole' in l for l in msgs('new',f,1).split('\n')[1:] if l.strip())): fl.append('FRONTVERDICT'); L.append('  front '+fr[:300]+' '+msgs('new',f))
    elif fr.startswith('cut 0') and c2.startswith('cut 0') and canon(c2)!=canon(fr): fl.append('CUTDIFF')
    elif not c2.startswith('cut 0') and c2!=fr: fl.append('FRONTSAYS'); L.append('  front '+fr[:300])
    if st=='ILL' and ms!='ILL': fl.append('NEWREFUSAL')
    if st not in('ILL',) and ms=='ILL' : L.append('  (master refused: '+short(mw)[:260]+')')
    if st=='OK' and ms=='OK' and w!=mw: fl.append('ANSWER'); L.append('  master '+mw[:200])
    if '-m' in sys.argv and st=='ILL': L.append('  front says '+msgs('new',f))
    if 'NEWREFUSAL' in fl: L.append('  master '+short(mw)); L.append('  master runs '+str(runs(mb,mw[3:])) if ms=='OK' else '')
    return f,fl,short(w),L
if __name__=='__main__':
    fs=collect(sys.argv[1:]); n={}
    with ThreadPoolExecutor(N) as ex:
        for f,fl,s,L in ex.map(one,fs):
            k=s.split(' ',1)[0]; n[k]=n.get(k,0)+1
            for x in fl: n['!'+x]=n.get('!'+x,0)+1
            if fl or V: print(('!! '+','.join(fl) if fl else 'ok'),f,s); [print(l) for l in L if l]; sys.stdout.flush()
    print('programs',len(fs),n)
