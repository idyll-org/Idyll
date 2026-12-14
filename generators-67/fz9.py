# fz9.py SEED N [front]: recursions with a `case` inside something, used afterwards on variables, in other recursions and in
# types: none is to run out of stack or go on for ever; what each comes to on a tree without variables is known here
import random,sys,os
exec(open('p.py',encoding='utf8').read().split('if __name__')[0])
from collections import Counter
go=run
PRE='''data Nat = Z | S Nat
use Nat.*
data Eq : {a : Type} -> a -> a -> Type where
  Refl : {a : Type} -> {x : a} -> Eq x x
data T = L | U T | B T T
use T.*
data Two = Two Nat Nat
add : Nat -> Nat -> Nat
add Z m = m
add (S n) m = S (add n m)
fst2 : Two -> Nat
fst2 (Two.Two a b) = a
id2 : Nat -> Nat
id2 n = n
ap : (Nat -> Nat) -> Nat -> Nat
ap f n = f n
'''
def ev(e,env):
    k=e[0]
    if k=='n': return e[1]
    if k=='S': return 1+ev(e[1],env)
    if k=='+': return ev(e[1],env)+ev(e[2],env)
    if k=='call': return runs(env['fs'],e[1],env[e[2]],env)
    if k=='let': v=ev(e[2],env); return ev(e[3],{**env,e[1]:v})
    if k=='v': return env[e[1]]
    if k in('two','id','ap'): return ev(e[1],env)
    if k=='nc': v=ev(e[1],env); return ev(e[2],env) if v==0 else ev(e[4],{**env,e[3]:v-1})
    if k=='case':
        t=env[e[1]]; alt=e[2][t[0]]; return ev(alt[1],{**env,**dict(zip(alt[0],t[1:]))})
cost=[0]
def runs(fs,i,t,env):
    cost[0]+=1
    if cost[0]>3000: raise OverflowError
    return ev(fs[i],{'fs':fs,'t':t})
def sh(e):
    k=e[0]
    if k=='n': return 'S ('*e[1]+'Z'+')'*e[1]
    if k=='S': return 'S (%s)'%sh(e[1])
    if k=='+': return 'add (%s) (%s)'%(sh(e[1]),sh(e[2]))
    if k=='call': return 'f%d %s'%(e[1],e[2])
    if k=='let': return 'let %s = %s in %s'%(e[1],sh(e[2]),sh(e[3]))
    if k=='v': return e[1]
    if k=='two': return 'fst2 (Two.Two (%s) (%s))'%(sh(e[1]),sh(e[2]))
    if k=='id': return 'id2 (%s)'%sh(e[1])
    if k=='ap': return 'ap (\\q -> %s) Z'%sh(e[1])
    if k=='nc': return 'case %s of { Z -> %s; S %s -> %s }'%(sh(e[1]),sh(e[2]),e[3],sh(e[4]))
    if k=='case': return 'case %s of { %s }'%(e[1],'; '.join('%s -> %s'%(' '.join([c]+list(a[0])),sh(a[1])) for c,a in e[2].items()))
def gen(r):
    m=r.choice([1,1,2]); cnt=[0]
    def new(p): cnt[0]+=1; return p+str(cnt[0])
    def ex(small,nums,whole,d):
        c=r.random()
        if d<=0:
            if small and c<.6: return ('call',r.randrange(m),r.choice(small))
            return ('v',r.choice(nums)) if nums and c<.8 else ('n',r.randrange(2))
        if c<.15: return ('S',ex(small,nums,whole,d-1))
        if c<.35: return ('+',ex(small,nums,whole,d-1),ex(small,nums,whole,d-1))
        if c<.45: x=new('u'); return ('let',x,ex(small,nums,whole,d-1),ex(small,nums+[x],whole,d-1))
        if c<.50: return ('two',ex(small,nums,whole,d-1),ex(small,nums,whole,d-1))
        if c<.55: return ('id',ex(small,nums,whole,d-1))
        if c<.60: return ('ap',ex(small,nums,whole,d-1))
        if c<.70: x=new('n'); return ('nc',ex(small,nums,whole,d-1),ex(small,nums,whole,d-2),x,ex(small,nums+[x],whole,d-2))
        on=r.choice([whole,whole]+small); a,b,e=new('a'),new('b'),new('e')
        return ('case',on,{'L':((),ex(small,nums,whole,d-2)),'U':((a,),ex(small+[a],nums,whole,d-1)),'B':((b,e),ex(small+[b,e],nums,whole,d-1))})
    fs=[r.choice([('S',ex([],[],'t',4)),('+',('n',1),ex([],[],'t',4)),ex([],[],'t',4),ex([],[],'t',5)]) for _ in range(m)]
    s=PRE
    for i,f in enumerate(fs): s+='f%d : T -> Nat\nf%d t = %s\n'%(i,i,sh(f))
    s+='total : List T -> Nat\ntotal Nil = Z\ntotal (x :: xs) = add (f0 x) (total xs)\n'
    s+='deep : T -> Nat\ndeep L = Z\ndeep (U a) = S (add (f%d a) (deep a))\ndeep (B a b) = case f0 a of { Z -> deep b; S n -> add (deep a) n }\n'%(m-1)
    for i in range(m): s+='p%d : (x : T) -> Eq (add (f%d x) Z) (add (f%d x) Z)\np%d x = Eq.Refl\n'%(i,i,i,i)
    s+='pu : (x y : T) -> Eq (f0 (B x y)) (f0 (B x y))\npu x y = Eq.Refl\n'
    def tree(d): return ('L',) if d<=0 or r.random()<.2 else ('U',tree(d-1)) if r.random()<.5 else ('B',tree(d-1),tree(d-1))
    st=lambda t:t[0] if len(t)==1 else '(%s)'%' '.join([t[0]]+[st(x) for x in t[1:]])
    want='ok'; bad=r.random()<.3
    for i in range(m):
        t=tree(3); cost[0]=0
        try: n=runs(fs,i,t,None)
        except (OverflowError,RecursionError): continue
        if n>60: continue
        s+='c%d : Eq (f%d %s) (%s)\nc%d = Eq.Refl\n'%(i,i,st(t),sh(('n',n+(1 if bad and i==0 else 0))),i)
        if bad and i==0: want='REJ'
    return s,want
seed,n=int(sys.argv[1]),int(sys.argv[2]); r=random.Random(seed); os.makedirs('fz9',exist_ok=True); L=[]; W={}
for i in range(n):
    fn=os.path.abspath('fz9/s%d_%d.idl'%(seed,i)); s,w=gen(random.Random(seed*100003+i)); open(fn,'w',newline='\n').write(s); L.append(fn); W[fn]=w
X=os.environ.get('EXE',N)
with T(12) as ex: R=list(ex.map(lambda x:go([X,'--ascii',x],30),L))
c=Counter(); shown=0; res={}
for fn,o in zip(L,R):
    e=[x for x in brief(o) if x.startswith('Error')]
    v='TIMEOUT' if o=='TIMEOUT' else 'CRASH' if 'overflowed' in o or 'panicked' in o else 'NOTEND' if any('terminate' in x for x in e) else 'MISMATCH' if e and all('type mismatch' in x for x in e) else 'ILL' if e else 'ok'
    res[fn]=v; k=(v,W[fn]); c[k]+=1
    if (v in('TIMEOUT','CRASH','ILL','NOTEND') or k==('ok','REJ') or k==('MISMATCH','ok')) and shown<8: shown+=1; print(v,W[fn],fn,e[:1])
print(seed,dict(c))
if len(sys.argv)>3:
    m=front('messages',L,NF); d=0
    for f in L:
        t=m[os.path.basename(f)]; fv='NOTEND' if 'may not terminate' in t else 'MISMATCH' if 'type mismatch' in t else 'ok' if not t.strip() else 'ILL'
        if fv!=res[f]: d+=1; print('FRONT',fv,res[f],f,t[:200])
    print('front differs on',d)
