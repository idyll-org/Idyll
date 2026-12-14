# fz8.py SEED N [front]: closures inside each other, each with calls of the group in it: all smaller, and so to be
# accepted; or one given the whole again, and so to be refused
import random,sys,os
exec(open('p.py',encoding='utf8').read().split('if __name__')[0])
from collections import Counter
PRE='''data Nat = Z | S Nat
use Nat.*
w : (Nat -> (Nat -> Nat) -> Nat) -> Nat -> (Nat -> Nat) -> Nat -> Nat
w h k g = \\x -> h k g
z : (Nat -> Nat) -> Nat -> Nat
z g = \\x -> g x
co : (Nat -> Nat) -> (Nat -> Nat) -> Nat -> Nat
co g f = \\x -> g (f x)
di : (Nat -> Nat) -> (Nat -> Nat) -> Nat -> Nat
di f g = \\x -> let u = f x in g x
'''
def gen(r):
    two=r.random()<.3; fs=['f','g'] if two else ['f']; cnt=[0]
    def small(): return '(%s h n)'%r.choice(fs)
    def body(d):
        c=r.random()
        if c<.25 and d>0: cnt[0]+=1; return 'let u%d = %s in %s'%(cnt[0],small(),body(d-1))
        return small() if c<.5 else r.choice(['Z','x','S x'])
    def fun(d):
        c=r.random()
        if d<=0 or c<.1: return '(\\(x : Nat) -> %s)'%body(2)
        if c<.7:
            n=r.choice([1,2,3,4,5,6,8]); f=fun(d-n)
            same=small(); k=r.choice(['w','w','z'])
            for _ in range(n): f='(w h %s %s)'%(same if r.random()<.8 else r.choice([small(),'n','Z']),f) if k=='w' else '(z %s)'%f
            return f
        return '(%s %s %s)'%(r.choice(['co','di']),fun(d-2),fun(d-2))
    src=PRE
    for f in fs: src+='%s : (Nat -> (Nat -> Nat) -> Nat) -> Nat -> Nat\n%s h Z = Z\n%s h (S n) = %s %s\n'%(f,f,f,fun(r.choice([2,4,6,9])),r.choice(['Z','n']))
    bad=r.random()<.5 
    if bad:
        i=src.index('\nf : '); at=[m.start()+i for m in re.finditer(r'\([fg] h n\)',src[i:])]
        if not at: bad=False
        else:
            a=r.choice(at); own=src[src.rfind('\n',0,a)+1]; src=src[:a]+'(%s h (S n))'%own+src[a+7:]
    return src+'f (\\k g -> g Z) (S Z)\n',bad
seed,n=int(sys.argv[1]),int(sys.argv[2]); r=random.Random(seed); os.makedirs('fz8',exist_ok=True); L=[]; B={}
for i in range(n):
    fn=os.path.abspath('fz8/s%d_%d.idl'%(seed,i)); s,b=gen(r); open(fn,'w',newline='\n').write(s); L.append(fn); B[fn]=b
X=os.environ.get('EXE',N)
with T(12) as ex: R=list(ex.map(lambda x:run([X,'--ascii',x],20),L))
c=Counter(); shown=0; res={}
for fn,o in zip(L,R):
    v='CRASH' if 'panicked' in o else 'REJ' if 'may not terminate' in o else 'ILL' if 'Error' in o else 'ok'
    res[fn]=v; k=(v,'loops' if B[fn] else 'ends'); c[k]+=1
    if k not in (('REJ','loops'),('ok','ends')) and shown<6: shown+=1; print('UNSOUND' if k==('ok','loops') else 'REFUSED' if k==('REJ','ends') else v,fn)
print(seed,dict(c))
if len(sys.argv)>3:
    m=front('messages',L,NF); d=0
    for f in L:
        t=m[os.path.basename(f)]; fv='REJ' if 'may not terminate' in t else 'ok' if not t.strip() else 'ILL'
        if fv!=res[f]: d+=1; print('FRONT',fv,res[f],f)
    print('front differs on',d)
