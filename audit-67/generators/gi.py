# gi.py SEED N [front]: hand-written instances with parameters, defaults, superclasses, dictionaries wrapped and passed about, with
# functions in the same group, over trees, lists of trees, pairs and polymorphic trees. Accepted ones are run.
import random,sys,os,re
sys.path.insert(0,'/home/audit67d/w'); import h
from concurrent.futures import ThreadPoolExecutor as TP
from collections import Counter
PRE='''data T = L | U T | B T T | M (List T) | W (Wr T)
use T.*
data Wr a = E0 | Wr a (List (Wr a))
data D = D T Int | Q (List D) | R D T
trait Sz (a : Type) where
  siz : a -> Int
  two : a -> Int -> Int
  two x n = siz x + n
trait Sz a => Big (a : Type) where
  big : a -> Int
  big x = siz x + 1
fold : {a : Type} -> (a -> Int -> Int) -> Int -> List a -> Int
fold f z Nil = z
fold f z (x :: xs) = f x (fold f z xs)
map : {a b : Type} -> (f : a -> b) -> (xs : List a) -> List b
map f Nil = Nil
map f (x :: xs) = f x :: map f xs
wrap : {a : Type} -> Sz a -> Sz a
wrap d = Sz.Sz (\\x -> siz @{d} x + 1) (\\x n -> two @{d} x n)
flip : {a : Type} -> Sz a -> Sz a
flip d = Sz.Sz (\\x -> two @{d} x 1) (\\x n -> siz @{d} x + n)
by : {a : Type} -> (a -> Int) -> Sz a
by f = Sz.Sz (\\x -> f x) (\\x n -> f x + n)
with : {a : Type} -> Sz a -> (Sz a -> Int) -> Int
with d k = k d
ap : {a : Type} -> (a -> Int) -> a -> Int
ap f x = f x
eqd : {a : Type} -> Sz a => a -> a -> Bool
eqd x y = siz x < siz y
instance Sz Int where
  siz n = n
instance Sz a => Sz b => Sz (a, b) where
  siz p = case p of { (x, y) -> siz x + siz y }
'''.replace('with :','wth :').replace('with d k','wth d k')
LISTI={'a':'''instance Sz a => Sz (List a) where
  siz Nil = 0
  siz (x :: xs) = siz x + siz xs
''','b':'''instance Sz a => Sz (List a) where
  siz xs = 1 + (case xs of { Nil -> 0; x :: r -> two x (siz r) })
''','c':'''instance Sz a => Sz (List a) where
  siz xs = fold (\\x n -> two x n) 0 xs
''','d':'''instance Sz a => Sz (List a) where
  siz Nil = 0
  siz (x :: xs) = two xs (siz x)
  two Nil n = n
  two (x :: xs) n = siz xs + two x n
'''}
WI={'a':'''instance Sz a => Sz (Wr a) where
  siz Wr.E0 = 1
  siz (Wr.Wr x ks) = siz x + siz ks
''','b':'''instance Sz a => Sz (Wr a) where
  siz w = 1 + (case w of { Wr.E0 -> 0; Wr.Wr x ks -> two x (fold (\\k n -> siz k + n) 0 ks) })
'''}
DI={'T':'it','D':'idd','LT':'li @{it}','LD':'li @{idd}','WT':'wi @{it}','LW':'li @{wi @{it}}','PT':'pi2 @{it} @{it}'}
TYS={'T':'T','LT':'List T','PT':'(T, T)','WT':'Wr T','D':'D','LD':'List D','LW':'List (Wr T)','I':'Int'}
NM=['a','b','c','d','p','q']
def gen(r):
    bad=r.choice([0,0,.08,.2]); cnt=[0]; nfun=r.randrange(0,3); funs=[r.choice([['T'],['D'],['T','I'],['LT'],['T','D'],['D','T']]) for _ in range(nfun)]
    def new(): cnt[0]+=1; return 'v%d'%cnt[0]
    def split(v,ty,env,d,whole):
        # cases on v, with what comes out smaller if v is the argument or smaller itself
        s=env[v][1]; s2={0:1,1:1,2:2}[s]
        n=[new() for _ in range(2)]; E=lambda *b: {**env,**{x:(t,s2) for x,t in b}}
        a=lambda x:ex(x,d-1)
        if ty=='T': return 'case %s of { L -> %s; U %s -> %s; B %s %s -> %s; M %s -> %s; W %s -> %s }'%(v,a(env),n[0],a(E((n[0],'T'))),n[0],n[1],a(E((n[0],'T'),(n[1],'T'))),n[0],a(E((n[0],'LT'))),n[0],a(E((n[0],'WT'))))
        if ty[0]=='L': k={'LT':'T','LD':'D','LW':'WT'}[ty]; return 'case %s of { Nil -> %s; %s :: %s -> %s }'%(v,a(env),n[0],n[1],a(E((n[0],k),(n[1],ty))))
        if ty=='PT': return 'case %s of { (%s, %s) -> %s }'%(v,n[0],n[1],a(E((n[0],'T'),(n[1],'T'))))
        if ty=='WT': return 'case %s of { Wr.E0 -> %s; Wr.Wr %s %s -> %s }'%(v,a(env),n[0],n[1],a(E((n[0],'T'),(n[1],'LW'))))
        if ty=='D': return 'case %s of { D.D %s %s -> %s; D.Q %s -> %s; D.R %s %s -> %s }'%(v,n[0],n[1],a(E((n[0],'T'),(n[1],'I'))),n[0],a(E((n[0],'LD'))),n[0],n[1],a(E((n[0],'D'),(n[1],'T'))))
    # env: name -> (type, 0 whole | 1 smaller | 2 made)
    def small(env,ty=None): return [x for x,(t,s) in env.items() if t!='I' and s==1 and (ty is None or t==ty)]
    def whole(env,ty=None): return [x for x,(t,s) in env.items() if t!='I' and s!=1 and (ty is None or t==ty)]
    def arg(env,ty=None):
        c=small(env,ty)
        if r.random()<bad: c=whole(env,ty) or c
        return r.choice(c) if c else None
    def lit(ty): return {'T':'L','LT':'(Nil : List T)','PT':'(L, L)','WT':'(Wr.E0 : Wr T)','D':'(D.D L 1)','LD':'(Nil : List D)','LW':'(Nil : List (Wr T))','I':'1'}[ty]
    def ex(env,d):
        c=r.random()
        if d<=0 or c<.1: 
            v=[x for x,(t,s) in env.items() if t=='I']; return r.choice(v) if v and r.random()<.5 else str(r.randrange(4))
        if c<.3: return '(%s + %s)'%(ex(env,d-1),ex(env,d-1))
        if c<.4:
            sp=[x for x,(t,s) in env.items() if t!='I']
            if sp: v=r.choice(sp); return '('+split(v,env[v][0],env,d,None)+')'
        if c<.46: x=new(); return '(let %s = %s in %s)'%(x,ex(env,d-1),ex({**env,x:('I',2)},d-1))
        if c<.52: return '(if %s < %s then %s else %s)'%(ex(env,d-2),ex(env,d-2),ex(env,d-1),ex(env,d-1))
        v=arg(env)
        if v is None: return ex(env,d-1) if r.random()<.5 else '1'
        ty=env[v][0]; TT='{%s}'%TYS[ty]
        if c<.60: return '(siz @{%s} %s)'%(DI[ty],v)
        if c<.64: return '(two @{%s} %s %s)'%(DI[ty],v,ex(env,d-1))
        if c<.67: return '(siz @{%s} %s)'%(DI[ty],v)
        if c<.74:
            x=new(); sh=r.choice(['wth (by (\\(X : TY) -> siz @{DI} X)) (\\e -> siz @{e} V)','ap (\\(X : TY) -> siz @{DI} X) V','ap (\\(X : TY) -> two @{DI} X 1) V','siz @{wrap (by (\\(X : TY) -> siz @{DI} X))} V','two @{flip (by (\\(X : TY) -> siz @{DI} X))} V 2','siz @{pi2 @{DI} @{DI}} (V, V)','siz @{li @{DI}} (V :: Nil)','siz @{wrap (DI)} V','two @{flip (wrap (DI))} V 1','wth (DI) (\\e -> siz @{e} V)'])
            return '(%s)'%sh.replace('X',x).replace('TY',TYS[ty]).replace('DI',DI[ty]).replace('V',v)
        if c<.84 and ty[0]=='L':
            x,n=new(),new(); k={'LT':'T','LD':'D','LW':'WT'}[ty]; return '(fold (\\(%s : %s) (%s : Int) -> %s) 0 %s)'%(x,TYS[k],n,ex({**env,x:(k,env[v][1]),n:('I',2)},d-1),v)
        if funs:
            i=r.randrange(len(funs)); a=[]
            for t in funs[i]:
                if t=='I': a.append(ex(env,d-2)); continue
                w=arg(env,t) or (r.choice(whole(env,t)) if whole(env,t) and r.random()<.5 else lit(t)); a.append(w)
            return '(f%d %s)'%(i,' '.join(a))
        return '(siz @{%s} %s)'%(DI[ty],v)
    def body(v,ty,env,d): return split(v,ty,env,d,None) if r.random()<.8 else '1 + (%s)'%split(v,ty,env,d,None)
    s0=PRE+LISTI[r.choice('aabcd')]+WI[r.choice('ab')]; s0+='''dic : {a : Type} -> {auto x : a} -> a
dic @{x} = x
li : {a : Type} -> {auto x : Sz a} -> Sz (List a)
li @{x} = dic
wi : {a : Type} -> {auto x : Sz a} -> Sz (Wr a)
wi @{x} = dic
pi2 : {a b : Type} -> {auto x : Sz a} -> {auto y : Sz b} -> Sz (a, b)
pi2 @{x} @{y} = dic
'''; s=''
    for i,f in enumerate(funs):
        ps=['x%d'%j for j in range(len(f))]; env={p:(t,0 if t!='I' else 2) for p,t in zip(ps,f)}
        s+='f%d : %s -> Int\nf%d %s = %s\n'%(i,' -> '.join(TYS[t] for t in f),i,' '.join(ps),body(ps[0],f[0],env,r.choice([2,3,4])))
    fs_=s; s=s0
    for ty in ('T','D'):
        s+='instance %s : Sz %s where\n  siz x = %s\n'%(DI[ty],ty,body('x',ty,{'x':(ty,0)},r.choice([2,3,4])))
        if r.random()<.6: s+='  two x n = %s\n'%body('x',ty,{'x':(ty,0),'n':('I',2)},r.choice([2,3]))
    s+=fs_
    SM=['L','(U L)','(B L (U L))','(M (L :: U L :: Nil))','(W (Wr.Wr (U L) (Wr.Wr L Nil :: Nil)))','(B (M (U L :: B L L :: Nil)) (W (Wr.Wr L Nil)))']
    SD=['(D.D (B L L) 1)','(D.Q (D.D L 2 :: D.R (D.D (U L) 1) (U (U L)) :: Nil))','(D.R (D.Q Nil) (B (U L) L))']
    m=['siz @{%s} %s'%(DI['T' if x in SM else 'D'],x) for x in SM+SD]+['two @{%s} %s 1'%(DI['T' if x in SM else 'D'],x) for x in SM+SD]
    for i,f in enumerate(funs): m+=['f%d %s'%(i,' '.join(r.choice(SM) if t=='T' else r.choice(SD) if t=='D' else '(L :: U (B L L) :: Nil)' if t=='LT' else '1' for t in f)) for _ in range(5)]
    return s+' :: '.join(m)+' :: (Nil : List Int)\n'
def main():
    seed,n=int(sys.argv[1]),int(sys.argv[2]); d='/home/audit67d/gi/s%d'%seed; os.makedirs(d,exist_ok=True); P=[]
    for k in range(n): f='%s/p%d.idl'%(d,k); open(f,'w').write(gen(random.Random(seed*100003+k))); P.append(f)
    with TP(int(os.environ.get('J','8'))) as ex:
        R=list(ex.map(lambda p:h.rust('n',p),P)); M=list(ex.map(lambda p:h.rust('m',p),P)); F=list(ex.map(lambda p:h.front('n',p),P)) if len(sys.argv)>3 else None
    C=Counter(); seen=0
    for k,f in enumerate(P):
        (st,er,o),(sm,em,om)=R[k],M[k]; bad=[x for x in er if 'terminate' not in x and not x.startswith('Warning')]
        if bad: C['odd']+=1; C['odd']<4 and print('ODD',f,bad[:2]); continue
        loop=lambda s,o: s in('TIMEOUT','CRASH') or 'overflow' in o or 'stack' in o or s.startswith('rc')
        if st=='REJ':
            ms='master refuses' if sm=='REJ' else 'loops on master' if loop(sm,om) else 'ran on master'; C['refused, '+ms]+=1
            if ms=='ran on master' and seen<6: seen+=1; print('REFUSED-RAN',f,[x[:110] for x in er[:2]])
        elif loop(st,o): C['ACCEPTED LOOPS']+=1; print('ACCEPTED LOOPS',f,st,o[-160:].replace('\n',' '))
        else: C['accepted'+(', master refuses' if sm=='REJ' else '')]+=1
        if F and (F[k][0]=='REJ')!=(st=='REJ'): C['DIFFER']+=1; print('DIFFER',f,st,F[k][0],F[k][1][:2])
    print(seed,dict(C),flush=True)
if __name__=='__main__': main()
