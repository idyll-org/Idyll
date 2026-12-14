# gq.py SEED N [front]: recursions with cases inside anything (lets, arguments, scrutinees, applied functions, pairs, shadowed
# names), what each comes to computed here and by the type checker (Refl), and by running; wrong answers are to be refused
import random,sys,os,re
sys.path.insert(0,'/home/audit67d/w'); import h
from concurrent.futures import ThreadPoolExecutor as TP
from collections import Counter
PRE='''data Nat = Z | S Nat
use Nat.*
data Eq : {a : Type} -> a -> a -> Type where
  Refl : {a : Type} -> {x : a} -> Eq x x
data T = L | U T | B T T
use T.*
data PP (a : Type) (b : Type) = Pr a b
use PP.*
twice : Int -> Int
twice n = n + n
snd2 : PP Int T -> T
snd2 (Pr a b) = b
ap : (Int -> Int) -> Int -> Int
ap f n = f n
comp : (Int -> Int) -> (Int -> Int) -> Int -> Int
comp f g x = f (g x)
sz : T -> Int
sz L = 1
sz (U a) = 1 + sz a
sz (B a b) = sz a + sz b
'''
TY={'I':'Int','T':'T','P':'PP Int T','F':'(Int -> Int)'}
class Big(Exception): pass
cost=[0]; SZ={}; KEEP=[]
def ev(e,env,fs):
    cost[0]+=1
    if cost[0]>6000: raise Big
    k=e[0]
    if k=='lit': return e[1]
    if k=='v': return env[e[1]]
    if k=='op':
        a,b=ev(e[2],env,fs),ev(e[3],env,fs); r=a+b if e[1]=='+' else a-b if e[1]=='-' else a*b
        if abs(r)>1<<50: raise Big
        return r
    if k=='if': return ev(e[3] if ev(e[1],env,fs)<ev(e[2],env,fs) else e[4],env,fs)
    if k=='let': v=ev(e[2],env,fs); return ev(e[3],{**env,e[1]:v},fs)
    if k=='con':
        q=tuple(ev(x,env,fs) for x in e[2:]); z=1+sum(SZ.get(id(x),1) if isinstance(x,tuple) else 1 for x in q)
        if z>400: raise Big
        o=(e[1],)+q; SZ[id(o)]=z; KEEP.append(o); return o
    if k=='lam': return (lambda env2:(lambda v: ev(e[2],{**env2,e[1]:v},fs)))(env)
    if k=='app': return ev(e[1],env,fs)(ev(e[2],env,fs))
    if k=='comp': f,g=ev(e[1],env,fs),ev(e[2],env,fs); return lambda v:f(g(v))
    if k=='call':
        a=[ev(x,env,fs) for x in e[2]]; ps,b=fs[e[1]]; return ev(b,dict(zip(ps,a)),fs)
    if k=='twice': return 2*ev(e[1],env,fs)
    if k=='snd': return ev(e[1],env,fs)[2]
    if k=='sz':
        def s(t): return 1 if t[0]=='L' else 1+s(t[1]) if t[0]=='U' else s(t[1])+s(t[2])
        return s(ev(e[1],env,fs))
    if k in('ap','beta'): a=ev(e[3],env,fs); return ev(e[2],{**env,e[1]:a},fs)
    if k=='case':
        v=ev(e[1],env,fs)
        for p,b in e[2]:
            m=match(p,v)
            if m is not None: return ev(b,{**env,**m},fs)
        raise AssertionError
def match(p,v):
    if p[0]=='_': return {}
    if p[0]=='v': return {p[1]:v}
    if p[0]=='lit': return {} if v==p[1] else None
    if p[0]!=v[0]: return None
    m={}
    for q,w in zip(p[1:],v[1:]):
        n=match(q,w)
        if n is None: return None
        m.update(n)
    return m
def sp(p): return '_' if p[0]=='_' else p[1] if p[0]=='v' else str(p[1]) if p[0]=='lit' else p[0] if len(p)==1 else '(%s)'%' '.join([p[0]]+[sp(x) for x in p[1:]])
def num(n): return str(n) if n>=0 else '(0 - %d)'%-n
def sh(e):
    k=e[0]
    if k=='lit': return num(e[1])
    if k=='v': return e[1]
    if k=='op': return '(%s %s %s)'%(sh(e[2]),e[1],sh(e[3]))
    if k=='if': return '(if %s < %s then %s else %s)'%tuple(sh(x) for x in e[1:])
    if k=='let': return '(let %s = %s in %s)'%(e[1],sh(e[2]),sh(e[3]))
    if k=='con': return e[1] if len(e)==2 else '(%s)'%' '.join([e[1]]+[sh(x) for x in e[2:]])
    if k=='call': return '(f%d %s)'%(e[1],' '.join(sh(x) for x in e[2]))
    if k=='lam': return '(\\(%s : Int) -> %s)'%(e[1],sh(e[2]))
    if k=='app': return '(%s %s)'%(sh(e[1]),sh(e[2]))
    if k=='comp': return '(comp %s %s)'%(sh(e[1]),sh(e[2]))
    if k=='twice': return '(twice %s)'%sh(e[1])
    if k=='snd': return '(snd2 %s)'%sh(e[1])
    if k=='sz': return '(sz %s)'%sh(e[1])
    if k=='ap': return '(ap (\\%s -> %s) %s)'%(e[1],sh(e[2]),sh(e[3]))
    if k=='beta': return '((\\(%s : Int) -> %s) %s)'%(e[1],sh(e[2]),sh(e[3]))
    if k=='case': return '(case %s of { %s })'%(sh(e[1]),'; '.join('%s -> %s'%(sp(p),sh(b)) for p,b in e[2]))
def gen(r,nolam):
    m=r.choice([1,1,2,3]); sig=[(['T']+r.choice([[],['I'],['I'],['T'],['I','T'],['F']]),r.choice('FFIFP')) for _ in range(m)]
    NM=['a','b','c','n','t','u']
    def nm(): return r.choice(NM)
    def vs(env,ty,small=False): return [x for x,(t,s) in env.items() if t==ty and (s or not small)]
    def ext(env,*xs):
        e=dict(env)
        for x,t,s in xs: e[x]=(t,s)
        return e
    def pats(on,env):
        sm=on[0]=='v' and (env[on[1]][1] or env[on[1]][0]=='T') and env[on[1]][1]!='no'
        s=sm
        def two():
            a=nm(); b=nm()
            while b==a: b=nm()
            return a,b
        c=r.random(); a,b=two()
        if c<.5:
            return [(('L',),[]),(('U',('v',a)),[(a,'T',s)]),(('B',('v',a),('v',b)),[(a,'T',s),(b,'T',s)])]
        if c<.65: return [(('U',('U',('v',a))),[(a,'T',s)]),(('B',('v',a),('U',('v',b))),[(a,'T',s),(b,'T',s)]),(('v',a),[(a,'T','no' if s else False)]) if r.random()<.5 else (('_',),[])]
        if c<.8: return [(('B',('L',),('v',a)),[(a,'T',s)]),(('B',('v',b),('_',)),[(b,'T',s)]),(('U',('v',a)),[(a,'T',s)]),(('L',),[])]
        return [(('L',),[]),(('U',('v',a)),[(a,'T',s)]),(('_',),[])]
    def ex(ty,env,d):
        c=r.random(); rec=vs(env,'T',True); rec=[x for x in rec if env[x][1] is True]
        fs=[i for i in range(m) if sig[i][1]==ty]
        if rec and fs and c<(.3 if d>0 else .6):
            i=r.choice(fs); return ('call',i,[('v',r.choice(rec))]+[ex(t,env,min(d-1,1)) for t in sig[i][0][1:]])
        if d>0 and r.random()<.75:
            c=r.random()
            if c<.22: t=r.choice('IITTPFF'); e1=ex(t,env,d-1); x=r.choice([q for q in NM if not re.search(r'\b%s\b'%q,sh(e1))] or ['zz']); return ('let',x,e1,ex(ty,ext(env,(x,t,False)),d-1))
            if c<.62:
                if r.random()<.65 and vs(env,'T'): on=('v',r.choice(vs(env,'T')))
                else: on=ex('T',env,d-1)
                return ('case',on,[(p,ex(ty,ext(env,*b),d-1)) for p,b in pats(on,env)])
            if c<.72: a,b=r.sample(NM,2); return ('case',ex('P',env,d-1),[(('Pr',('v',a),('v',b)),ex(ty,ext(env,(a,'I',False),(b,'T',False)),d-1))])
            if c<.80: return ('if',ex('I',env,d-1),ex('I',env,d-2),ex(ty,env,d-1),ex(ty,env,d-1))
            if c<.86:
                x=nm(); return ('case',ex('I',env,d-1),[(('lit',0),ex(ty,env,d-1)),(('lit',r.randrange(1,4)),ex(ty,env,d-2)),(('v',x),ex(ty,ext(env,(x,'I',False)),d-2))])
        if ty=='I' and d>0 and r.random()<.3: return ('app',ex('F',env,d-1),ex('I',env,d-2))
        if ty=='I':
            if d<=0 or c<.25:
                v=vs(env,'I'); return ('v',r.choice(v)) if v and r.random()<.7 else ('lit',r.randrange(6))
            if c<.8: return ('op',r.choice('++-*'),ex('I',env,d-1),ex('I',env,d-1))
            if c<.86: return ('twice',ex('I',env,d-1))
            if c<.92 or nolam: return ('sz',ex('T',env,d-1))
            x=nm(); return (r.choice(['ap','beta']),x,ex('I',ext(env,(x,'I',False)),d-1),ex('I',env,d-1))
        if ty=='I' and d>0 and r.random()<.35: return ('app',ex('F',env,d-1),ex('I',env,d-2))
        if ty=='F':
            v=vs(env,'F')
            if v and c<.4: return ('v',r.choice(v))
            if c<.6 and d>0: return ('comp',ex('F',env,d-1),ex('F',env,d-1))
            x=nm(); return ('lam',x,ex('I',ext(env,(x,'I',False)),d-1))
        if ty=='T':
            v=vs(env,'T')
            if v and c<.5: return ('v',r.choice(v))
            if d<=0 or c<.6: return ('con','L')
            if c<.75: return ('con','U',ex('T',env,d-1))
            if c<.9: return ('con','B',ex('T',env,d-1),ex('T',env,d-1))
            return ('snd',ex('P',env,d-1))
        return ('con','Pr',ex('I',env,d-1),ex('T',env,d-1))
    fs=[]
    for a,t in sig:
        ps=r.sample(['t','n','u','a'],len(a)); env={p:(k,False) for p,k in zip(ps,a)}; env[ps[0]]=('T',None)
        # (a split of the first argument is smaller)
        for q in range(50):
            b=ex(t,env,r.choice([3,4,4,5]))
            if len(sh(b))<1600 and 'case' in sh(b): break
        fs.append((ps,b))
    return sig,fs
def fix(e): return e
def tree(r,d): return ('L',) if d<=0 or r.random()<.15 else ('U',tree(r,d-1)) if r.random()<.5 else ('B',tree(r,d-1),tree(r,d-1))
def val(v): return num(v) if isinstance(v,int) else v[0] if len(v)==1 else '(%s)'%' '.join([v[0]]+[val(x) for x in v[1:]])
def mutate(r,e):
    # one number in it changed
    n=[0]
    def count(x):
        if isinstance(x,tuple):
            if x and x[0]=='lit' and len(x)==2 and isinstance(x[1],int): n[0]+=1
            else: [count(y) for y in x]
        elif isinstance(x,list): [count(y) for y in x]
    def go(x,pat=False):
        if isinstance(x,tuple):
            if x and x[0]=='lit' and len(x)==2 and isinstance(x[1],int):
                k[0]-=1; return ('lit',x[1]+1) if k[0]==-1 else x
            return tuple(go(y) for y in x)
        if isinstance(x,list): return [go(y) for y in x]
        return x
    count(e)
    if not n[0]: return e
    k=[r.randrange(n[0])]; return go(e)
def prog(r):
    sig,fs=gen(r,r.random()<.7); lines=PRE.split('\n')[:-1]; exp={}; runs=[]
    for i,((a,t),(ps,b)) in enumerate(zip(sig,fs)):
        lines+=['f%d : %s -> %s'%(i,' -> '.join(TY[k] for k in a),TY[t]),'f%d %s = %s'%(i,' '.join(ps),sh(b))]
    k=0
    for i,(a,t) in enumerate(sig):
        for _ in range(4):
            args=[tree(r,3 if j==0 else 2) if x=='T' else r.randrange(5) for j,x in enumerate(a)]; cost[0]=0; fa=r.randrange(1,4); X=r.randrange(5)
            args=[(lambda v,q=fa: v+q) if x=='F' else y for x,y in zip(a,args)]
            try:
                v=ev(fs[i][1],dict(zip(fs[i][0],args)),fs)
                if t=='F': v=v(X)
            except (Big,RecursionError): continue
            c='f%d %s'%(i,' '.join('(\\(q : Int) -> q + %d)'%fa if y=='F' else val(x) for x,y in zip(args,a)))+(' %d'%X if t=='F' else '')
            bad=r.random()<.3; w=v
            if bad: w=v+1 if t in 'IF' else ('Pr',v[1]+1,v[2]) if r.random()<.5 else ('Pr',v[1],('U',v[2]))
            lines+=['c%d : Eq (%s) %s'%(k,c,val(w)),'c%d = Eq.Refl'%k]; exp[len(lines)]='bad' if bad else 'good'; k+=1
            runs.append((c if t in 'IF' else '(case %s of { Pr x y -> x * 1000 + sz y })'%c, v if t in 'IF' else v[1]*1000+ev(('sz',('v','q')),{'q':v[2]},fs)))
        rest=['(\\(q : Int) -> q + 1)' if x=='F' else val(r.randrange(4)) if x=='I' else val(tree(r,1)) for x in a[1:]]
        for pat,bs in (('x','x'),('(U x)','x'),('(B x y)','x y')):
            lines+=['o%d : (%s : T) -> Eq (f%d %s %s) (f%d %s %s)'%(k,bs,i,pat,' '.join(rest),i,pat,' '.join(rest)),'o%d %s = Eq.Refl'%(k,bs)]; exp[len(lines)]='open'; k+=1
        u={'I':'%s','F':'(%s) 2','P':'(case %s of { Pr x y -> x })'}[t]
        lines+=['h%d : T -> Int'%i,'h%d L = '%i+u%('f%d L %s'%(i,' '.join(rest))),'h%d (U a) = '%i+u%('f%d a %s'%(i,' '.join(rest)))+' + h%d a'%i,
                'h%d (B a b) = '%i+u%('f%d (B b a) %s'%(i,' '.join(rest)))+' + h%d a + h%d b'%(i,i),'oh%d : (x y : T) -> Eq (h%d (B x (U y))) (h%d (B x (U y)))'%(i,i,i),'oh%d x y = Eq.Refl'%i]
        exp[len(lines)]='open'
    lines.append(' :: '.join('%s'%c for c,_ in runs)+' :: (Nil : List Int)'); 
    return '\n'.join(lines)+'\n',exp,[v for _,v in runs]
def main():
    seed,n=int(sys.argv[1]),int(sys.argv[2]); d='/home/audit67d/gr/s%d'%seed; os.makedirs(d,exist_ok=True); P=[]
    for k in range(n):
        f='%s/p%d.idl'%(d,k); SZ.clear(); KEEP.clear(); s,e,v=prog(random.Random(seed*100003+k)); open(f,'w').write(s); P.append((f,e,v))
    fr=len(sys.argv)>3
    with TP(int(os.environ.get('J','8'))) as ex:
        R=list(ex.map(lambda p:h.rust('n',p[0]),P)); F=list(ex.map(lambda p:h.front('n',p[0]),P)) if fr else None
        # run: the checks taken away
        def runit(p):
            t=open(p[0]).read().split('\n'); keep=[l for l in t if not re.match(r'(c|o|oh)\d+ ',l)]
            g=p[0][:-4]+'_r.idl'; open(g,'w').write('\n'.join(keep)); return h.run([h.RN,'--ascii',g])
        X=list(ex.map(runit,P))
    C=Counter()
    for q,((f,e,v),(st,er,o)) in enumerate(zip(P,R)):
        if st not in('ok','REJ') and not st.startswith('rc'): print(st,f,o[-200:].replace('\n',' ')); C[st]+=1; continue
        if any('terminate' in x for x in er): C['notend']+=1; nt=True
        else: nt=False
        bad=[x for x in er if not x.startswith('Warning') and 'type mismatch' not in x and 'terminate' not in x]
        if bad: C['odd']+=1; C['odd']<5 and print('ODD',f,bad[:2]); continue
        at={int(re.search(r'@(\d+):',x).group(1)):x for x in er if 'type mismatch' in x}
        if any(a not in e for a in at): C['odd2']+=1; C['odd2']<3 and print('OTHER LINES',f,[x for a,x in at.items() if a not in e][:1]); continue
        for ln,k in e.items():
            x=at.pop(ln,None)
            if k in('bad','openbad') and x is None and not nt: print('WRONG ACCEPTED',k,f,ln); C['WRONG']+=1
            elif k=='good' and x is not None and not nt:
                # stuck (names a function still), or a wrong number?
                got=re.findall(r'expected Eq (?:Int|\(PP Int T\)) (.*?), but',x)
                if 'f0' in x or 'f1' in x or 'f2' in x: C['good stuck']+=1
                else: print('GOOD REFUSED',f,ln,x[:300]); C['GOODREF']+=1
            elif not nt: C[k+(' ok' if x is None else ' refused')]+=1
        if at: print('OTHER LINES',f,list(at.items())[:1])
        if fr:
            txt=open(f).read(); fl=set(txt.count('\n',0,int(m))+1 for m in re.findall(r'(?m)^(\d+)-\d+ ',"\n".join(F[q][1])) ) if F[q][0] in('ok','REJ') else F[q][0]
            rl=set(int(re.search(r'@(\d+):',x).group(1)) for x in er if '@?' not in x)
            if fl!=rl: C['DIFFER']+=1; C['DIFFER']<6 and print('DIFFER',f,'rust',sorted(rl-fl) if isinstance(fl,set) else '', 'front',sorted(fl-rl) if isinstance(fl,set) else fl,F[q][1][:1])
        c,out=X[q]
        if not nt:
            m=re.search(r'(?m)^(.*) : List Int\s*$',out); got=None
            if m:
                try: got=[int(x.strip().strip('()').replace(' ','')) for x in re.sub(r':: Nil$|^Nil$','',m.group(1).strip()).split('::') if x.strip()]
                except ValueError: pass
            if got!=v: C['RUN']+=1; C['RUN']<6 and print('RUN',f,out[-200:].replace('\n',' '),v)
    print(seed,dict(C),flush=True)
if __name__=='__main__': main()
