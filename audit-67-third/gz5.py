# gz1.py SEED N [front] : groups over trees with function branches, lists, records, effects and handlers, states,
# indexed types; each accepted one is run
import random,sys,os,re
sys.path.insert(0,'/home/audit67c'); import h
from concurrent.futures import ThreadPoolExecutor as T
PRE='''data Nat = Z | S Nat
use Nat.*
data T = L | B T T | K (Nat -> T) | M (List T) | W (Pair (Maybe T) Nat)
use T.*
data Re (a : Type) = Re (Nat -> a) a
record Ob = { run : Nat -> Nat, kid : T }
data St a = St (Nat -> (a, Nat))
data Fr a = Pure a | Get (Nat -> Fr a) | Put Nat (Fr a)
data Vc : Nat -> Type where
  V0 : Vc Z
  VS : {n : Nat} -> T -> Vc n -> Vc (S n)
effect Ask where
  ask : Nat -> Nat
effect Giv (a : Type) where
  giv : a -> Nat
ad : Nat -> Nat -> Nat
ad Z m = m
ad (S n) m = S (ad n m)
map : {a b : Type} -> (f : a -> b ! e) -> (xs : List a) -> List b ! e
map f Nil = Nil
map f (x :: xs) = f x :: map f xs
foldr : {a b : Type} -> (f : a -> b -> b ! e) -> b -> (xs : List a) -> b ! e
foldr f z Nil = z
foldr f z (x :: xs) = f x (foldr f z xs)
each : {a : Type} -> (f : a -> Nat ! e) -> (xs : List a) -> Nat ! e
each f xs = foldr (\\x n -> ad (f x) n) Z xs
run : {a : Type} -> St a -> Nat -> (a, Nat)
run (St.St f) s = f s
ret : {a : Type} -> a -> St a
ret x = St.St (\\s -> (x, s))
bind : {a b : Type} -> St a -> (a -> St b) -> St b
bind m k = St.St (\\s -> case run m s of { (x, t) -> run (k x) t })
fbind : {a b : Type} -> Fr a -> (a -> Fr b) -> Fr b
fbind (Fr.Pure x) k = k x
fbind (Fr.Get g) k = Fr.Get (\\n -> fbind (g n) k)
fbind (Fr.Put n m) k = Fr.Put n (fbind m k)
frun : Fr Nat -> Nat -> Nat
frun (Fr.Pure x) s = ad x s
frun (Fr.Get g) s = frun (g s) s
frun (Fr.Put n m) s = frun m n
withA : {a : Type} -> (Nat -> Nat ! e) -> (() -> a ! {Ask | e}) -> a ! e
withA f b = handle b () with
  return x -> x
  ask n k -> k (f n)
onceA : {a : Type} -> (Nat -> a ! e) -> (() -> a ! {Ask | e}) -> a ! e
onceA f b = handle b () with
  return x -> x
  ask n k -> f n
withG : {a : Type} -> (a -> Nat) -> (() -> Nat ! Giv a) -> Nat
withG f b = handle b () with
  return x -> x
  giv x k -> S (k (f x))
pick : Nat -> T -> T
pick Z t = t
pick (S n) (B a b) = pick n a
pick (S n) t = t
app1 : {a b : Type} -> (a -> b ! e) -> a -> b ! e
app1 f x = f x
trait Mm (a : Type) where
  mm : Nat -> Nat
  lo : T -> List (Nat -> Nat)
lf : Nat -> (Nat -> Nat) -> List (Nat -> Nat)
lf Z g = g :: Nil
lf (S n) g = (\\x -> g x) :: lf n g
ch : (Nat -> Nat) -> Nat -> (Nat -> Nat)
ch g Z = g
ch g (S n) = \\x -> g (ch g n x)
mkO : Nat -> (Nat -> Nat) -> Ob
mkO Z g = Ob { run = g, kid = L }
mkO (S n) g = mkO n (\\x -> S (g x))
mkM : Nat -> (Nat -> Nat) -> Mm Int
mkM Z g = Mm { mm = g, lo = \\t -> lf Z g }
mkM (S n) g = mkM n g
tf : (Nat -> Nat) -> T -> (Nat -> Nat)
tf g L = g
tf g (B a b) = cmp (tf g a) (tf g b)
tf g (K k) = \\x -> tf g (k x) x
tf g (M (t :: ts)) = tf g t
tf g t = \\x -> x
apa : List (Nat -> Nat) -> Nat -> Nat
apa Nil n = n
apa (g :: gs) n = ad (g n) (apa gs n)
obz : Ob
obz = Ob { run = \\q -> Z, kid = L }
cmp : {a b c : Type} -> (b -> c) -> (a -> b) -> a -> c
cmp f g = \\x -> f (g x)
'''
TY={'Q':'List (Nat -> Nat)','D':'Mm Int','N':'Nat','T':'T','L':'List T','G':'(T -> Nat)','F':'(Nat -> Nat)','O':'Ob','S':'St Nat','R':'Fr Nat','Y':'Maybe T','P':'(T, Nat)'}
SAMPLE={'Q':['(lf Z (\\x -> x))'],'D':['(mkM Z (\\x -> x))'],'N':['Z','S (S Z)'],'T':['L','B (B L L) (K (\\n -> B L L))','M (B L L :: L :: Nil)','K (\\n -> case n of { Z -> B L L; S k -> W (Just L, k) })'],'L':['(B L L :: L :: Nil)'],
 'G':['(\\t -> S Z)'],'F':['(\\n -> S n)'],'O':['(Ob { run = \\n -> n, kid = B L L })'],'S':['(ret (S Z))'],'R':['(Fr.Get (\\n -> Fr.Put n (Fr.Pure n)))'],'Y':['(Just (B L L))'],'P':['(B L L, S Z)']}
def gen(r):
    cnt=[0]
    def new(p): cnt[0]+=1; return p+str(cnt[0])
    nf=r.choice([1,1,2,2,3]); sig=[]
    for i in range(nf):
        a=[r.choice('TTTTNNNNNLOQD')] + [r.choice('TNNLFFOQD') for _ in range(r.choice([0,0,1,1,2]))]
        sig.append((a,r.choice('NNNNTFFQQDDOR'),r.random()<.12))
    good=r.choice([.7,.9,1,1,1]) # how often a smaller thing is used
    def pickv(env,t,small=True):
        vs=[v for v,k,s in env if k==t]; sm=[v for v,k,s in env if k==t and s]
        if sm and small and r.random()<good: return r.choice(sm)
        return r.choice(vs) if vs else None
    def split(env,v,t,ty,d,eff):
        # a case on a variable
        def e(bs): return ex(ty,[x for x in env]+bs,d-1,eff)
        n=[new('x') for _ in range(4)]
        if t=='N': return '(case %s of { Z -> %s; S %s -> %s })'%(v,e([]),n[0],e([(n[0],'N',1)]))
        if t=='T': return '(case %s of { L -> %s; B %s %s -> %s; K %s -> %s; M %s -> %s; W %s -> %s })'%(v,e([]),n[0],n[1],e([(n[0],'T',1),(n[1],'T',1)]),n[2],e([(n[2],'KT',1)]),n[3],e([(n[3],'L',1)]),n[0]+'w','(case %s of { (%s, %s) -> %s })'%(n[0]+'w',n[0],n[1],e([(n[0],'Y',1),(n[1],'N',1)])))
        if t=='L': return '(case %s of { Nil -> %s; %s :: %s -> %s })'%(v,e([]),n[0],n[1],e([(n[0],'T',1),(n[1],'L',1)]))
        if t=='Q': return '(case %s of { Nil -> %s; %s :: %s -> %s })'%(v,e([]),n[0],n[1],e([(n[0],'F',0),(n[1],'Q',1)]))
        if t=='Y': return '(case %s of { Nothing -> %s; Just %s -> %s })'%(v,e([]),n[0],e([(n[0],'T',1)]))
        if t=='P': return '(case %s of { (%s, %s) -> %s })'%(v,n[0],n[1],e([(n[0],'T',1),(n[1],'N',1)]))
        if t=='O': return '(case %s of { Ob.Ob %s %s -> %s })'%(v,n[0],n[1],e([(n[0],'F',0),(n[1],'T',1)]))
        if t=='R': return '(case %s of { Fr.Pure %s -> %s; Fr.Get %s -> %s; Fr.Put %s %s -> %s })'%(v,n[0],e([(n[0],'N',1)]),n[1],e([(n[1],'KR',1)]),n[2],n[3],e([(n[2],'N',1),(n[3],'R',1)]))
        if t=='S': return '(case run %s Z of { (%s, %s) -> %s })'%(v,n[0],n[1],e([(n[0],'N',0),(n[1],'N',0)]))
    def lam(args,ty,env,d,eff,sm=0):
        xs=[new('y') for _ in args]
        return '(\\%s -> %s)'%(' '.join(xs),ex(ty,env+[(x,a,sm) for x,a in zip(xs,args)],d,eff))
    def call(ty,env,d,eff):
        c=[i for i in range(nf) if sig[i][1]==ty and (eff or not sig[i][2])]
        if not c: return None
        i=r.choice(c); return '(f%d %s)'%(i,' '.join(arg(t,env,d,eff) for t in sig[i][0]))
    def arg(t,env,d,eff):
        v=pickv(env,t)
        if v and r.random()<.8: return v
        return ex(t,env,d-1 if d>0 else 0,False if t in 'GF' else eff)
    def ex(ty,env,d,eff):
        if d<=0:
            v=pickv(env,ty)
            if v and r.random()<.85: return v
            if ty=='T':
                v=pickv(env,'KT')
                if v: return '(%s %s)'%(v,pickv(env,'N') or 'Z')
            if ty=='R':
                v=pickv(env,'KR')
                if v: return '(%s %s)'%(v,pickv(env,'N') or 'Z')
            return {'Q':'(Nil : List (Nat -> Nat))','D':'(mkM Z (\\q -> q))','N':'Z','T':'L','L':'(Nil : List T)','G':'(\\q -> Z)','F':'(\\q -> q)','O':'(Ob { run = \\q -> q, kid = L })','S':'(ret Z)','R':'(Fr.Pure Z)','Y':'(Nothing : Maybe T)','P':'(L, Z)'}[ty]
        w=r.random()
        if w<.28:
            vs=[(v,k) for v,k,s in env if k in 'NTLYPORSQ' and len(k)==1]
            if vs: v,k=r.choice(vs[-6:]); return split(env,v,k,ty,d,eff)
        gs=[(v,k) for v,k,q in env if k.startswith('GO')]
        if gs and not eff and r.random()<.3:
            m=[(v,k) for v,k in gs if k[4]==ty]
            if m: v,k=r.choice(m[-3:]); return '(%s %s %s)'%(v,arg(k[2],env,d-1,eff),arg(k[3],env,d-1,eff))
            m=[(v,k) for v,k in gs if ty=='F' and k[4]=='N' and k[3]=='N']
            if m: v,k=r.choice(m); return '(%s %s)'%(v,arg(k[2],env,d-1,eff))
        if w<.52:
            c=call(ty,env,d-1,eff)
            if c: return c
        if w<.58:
            u=new('u'); t=r.choice('NNTF'); a=ex(t,env,d-1,eff); return '(let %s : %s = %s in %s)'%(u,TY[t],a,ex(ty,env+[(u,t,0)],d-1,eff))
        if w<.64 and d>=2:
            g=new('go'); t=r.choice('NTL'); a=r.choice('NTL'); x=new('z'); x2=new('z')
            e2=env+[(g,'GO'+t+a+ty,0)]
            en=[q for q in env]+[(g,'GO'+t+a+ty,0),(x,t,0),(x2,a,0)]; body=split(en,x,t,ty,d,False) if r.random()<.8 else ex(ty,en,d-1,False)
            return '(let %s : %s -> %s -> %s = \\%s %s -> %s in %s %s %s)'%(g,TY[t],TY[a],TY[ty],x,x2,body,g,arg(t,env,d-1,eff),arg(a,env,d-1,eff))
        if eff and ty=='N' and w<.72: return '(ask %s)'%arg('N',env,d-1,eff)
        if not eff and w<.68:
            return '(%s %s (\\u -> %s))'%('withA',lam(['N'],'N',env,d-1,False),ex(ty,env,d-1,True)) if r.random()<.6 else '(onceA %s (\\u -> %s))'%(lam(['N'],ty,env,d-1,False),ex(ty,env,d-1,True))
        if not eff and ty=='N' and w<.71:
            t=r.choice('TNL'); return '(withG {%s} %s (\\u -> giv {%s} %s))'%(TY[t],lam([t],'N',env,d-1,False),TY[t],arg(t,env,d-1,False)) if False else '(withG %s (\\u -> giv %s))'%(lam([t],'N',env,d-1,False).replace('\\y','\\(y',1).replace(' ->',' : %s) ->'%TY[t],1),arg(t,env,d-1,False))
        if w<.78 and ty=='N':
            v=pickv(env,'L') or '(Nil : List T)'; return '(each %s %s)'%(lam(['T'],'N',env,d-1,eff),v)
        if w<.80:
            a=r.choice('TN'); return '(app1 %s %s)'%(lam([a],ty,env,d-1,eff).replace('\\y','\\(y',1).replace(' ->',' : %s) ->'%TY[a],1),arg(a,env,d-1,eff))
        fa=lambda: arg('F',env,d-1,False)
        sn=lambda: r.choice(['Z','(S Z)',arg('N',env,d-1,eff)])
        if ty=='Q' : return r.choice([lambda:'(lf %s %s)'%(sn(),fa()),lambda:'(lo {Int} @{%s} %s)'%(arg('D',env,d-1,eff),arg('T',env,d-1,eff)),lambda:'(%s :: %s)'%(fa(),arg('Q',env,d-1,eff)),lambda:'(map (\\%s -> %s) %s)'%(lambda y:(y,ex('F',env+[(y,'T',0)],d-1,False)),0,0) if False else '(lf Z %s)'%fa()])()
        if ty=='D' : return r.choice([lambda:'(mkM %s %s)'%(sn(),fa()),lambda:'(Mm { mm = %s, lo = \\t -> %s })'%(fa(),ex('Q',env+[('t','T',0)],d-1,False))])()
        if ty=='F' and r.random()<.7: return r.choice([lambda:'(ch %s %s)'%(fa(),sn()),lambda:'(tf %s %s)'%(fa(),arg('T',env,d-1,eff)),lambda:'(mm {Int} @{%s})'%arg('D',env,d-1,eff),lambda:'(Ob.run %s)'%arg('O',env,d-1,eff),lambda:'(apa %s)'%arg('Q',env,d-1,eff)])()
        if ty=='O' and r.random()<.6: return '(mkO %s %s)'%(sn(),fa())
        if ty=='N' and r.random()<.35: return r.choice([lambda:'(apa %s %s)'%(arg('Q',env,d-1,eff),arg('N',env,d-1,eff)),lambda:'(mm {Int} @{%s} %s)'%(arg('D',env,d-1,eff),arg('N',env,d-1,eff)),lambda:'((Ob.run %s) %s)'%(arg('O',env,d-1,eff),arg('N',env,d-1,eff))])()
        if ty=='N':
            o=r.random()
            if o<.2: return '(S %s)'%ex('N',env,d-1,eff)
            if o<.5: return '(ad %s %s)'%(ex('N',env,d-1,eff),ex('N',env,d-1,eff))
            if o<.65: g=pickv(env,'G') or ex('G',env,d-1,False); return '(%s %s)'%(g,arg('T',env,d-1,eff))
            if o<.8: g=pickv(env,'F') or ex('F',env,d-1,False); return '(%s %s)'%(g,arg('N',env,d-1,eff))
            if o<.87: return '((Ob.run %s) %s)'%(ex('O',env,d-1,eff),arg('N',env,d-1,eff))
            if o<.94: return '(frun %s %s)'%(ex('R',env,d-1,eff),arg('N',env,d-1,eff))
            p,q=new('p'),new('q'); return '(case run %s %s of { (%s, %s) -> ad %s %s })'%(ex('S',env,d-1,eff),arg('N',env,d-1,eff),p,q,p,q)
        if ty=='T':
            o=r.random(); a=lambda t,**k:arg(t,env,d-1,eff)
            if o<.3: return '(B %s %s)'%(a('T'),a('T'))
            if o<.5: return '(K %s)'%lam(['N'],'T',env,d-1,False)
            if o<.7: v=pickv(env,'L'); return '(M (map %s %s))'%(lam(['T'],'T',env,d-1,eff),v or '(Nil : List T)')
            if o<.8: return '(W (%s, %s))'%(a('Y'),a('N'))
            return ex('T',env,0,eff)
        if ty=='L': return '(%s :: %s)'%(arg('T',env,d-1,eff),arg('L',env,d-1,eff))
        if ty=='G': return lam(['T'],'N',env,d-1,False)
        if ty=='F': return lam(['N'],'N',env,d-1,False) if r.random()<.8 else '(cmp %s %s)'%(arg('F',env,d-1,False),arg('F',env,d-1,False))
        if ty=='O': return '(Ob { run = %s, kid = %s })'%(arg('F',env,d-1,False),arg('T',env,d-1,eff))
        if ty=='Y': return '(Just %s)'%arg('T',env,d-1,eff)
        if ty=='P': return '(%s, %s)'%(arg('T',env,d-1,eff),arg('N',env,d-1,eff))
        if ty=='S':
            o=r.random()
            if o<.3: return '(ret %s)'%arg('N',env,d-1,eff)
            if o<.8: return '(bind %s %s)'%(ex('S',env,d-1,eff),lam(['N'],'S',env,d-1,False))
            x=new('s'); return '(St.St (\\%s -> (%s, %s)))'%(x,ex('N',env+[(x,'N',0)],d-1,False),x)
        if ty=='R':
            o=r.random()
            if o<.3: return '(Fr.Get %s)'%lam(['N'],'R',env,d-1,False)
            if o<.5: return '(Fr.Put %s %s)'%(arg('N',env,d-1,eff),ex('R',env,d-1,eff))
            if o<.9: return '(fbind %s %s)'%(ex('R',env,d-1,eff),lam(['N'],'R',env,d-1,False))
            return '(Fr.Pure %s)'%arg('N',env,d-1,eff)
        return ex(ty,env,0,eff)
    s=PRE; main=[]
    for i,(a,t,e) in enumerate(sig):
        ps=['a%d'%j for j in range(len(a))]; env=[(p,k,0) for p,k in zip(ps,a)]
        d=r.choice([3,4,4,5]); b=split(env,ps[0],a[0],t,d,e) if a[0] not in 'GFD' else ex(t,env,d,e)
        s+='f%d : %s -> %s%s\nf%d %s = %s\n'%(i,' -> '.join(TY[k] for k in a),TY[t],' ! Ask' if e else '',i,' '.join(ps),b)
    fin={'Q':'apa (%s) (S Z)','D':'(mm {Int} @{%s} Z)','O':'(Ob.run (%s)) Z','N':'%s','T':'(let q : T = %s in Z)','F':'(%s) (S Z)','G':'(%s) (B L L)','S':'(case run (%s) Z of { (x, y) -> y })','R':'frun (%s) (S Z)'}
    for i,(a,t,e) in enumerate(sig):
        import itertools
        for c in list(itertools.product(*[SAMPLE[k] for k in a]))[:5]:
            x=fin[t]%('f%d %s'%(i,' '.join('(%s)'%y for y in c))); main.append('withA (\\n -> n) (\\u -> %s)'%x if e else x)
    if os.environ.get('PR'):
        big={'Q':'(lf Z (\\q -> q))','D':'(mkM Z (\\q -> q))','N':'(S %s)','T':'(B %s %s)','L':'(L :: %s)','Y':'(Just L)','P':'(L, Z)','G':'(\\u -> Z)','F':'(\\u -> S (%s u))','O':'obz','S':'(bind %s (\\q -> ret q))','R':'(Fr.Put Z %s)'}
        s+='data Eq : {a : Type} -> a -> a -> Type where\n  Refl : {a : Type} -> {x : a} -> Eq x x\n'
        for i,(a,t,e) in enumerate(sig):
            if e: continue
            b=' -> '.join('(a%d : %s)'%(j,TY[k]) for j,k in enumerate(a)); v=['a%d'%j for j in range(len(a))]; v2=[big[k].replace('%s',x) for k,x in zip(a,v)]
            def th(n,l,m): return 'pr%d%s : %s -> Eq (f%d %s) (f%d %s)\npr%d%s %s = Eq.Refl\n'%(i,n,b,i,' '.join(l),i,' '.join(m),i,n,' '.join(v))
            s+=th('a',v,v)+th('b',v2,v2)+th('c',v2,v)
            s+='pr%dd : (u : ()) -> Eq (\\%s -> f%d %s) (\\%s -> f%d %s)\npr%dd u = Eq.Refl\n'%(i,' '.join('(%s : %s)'%(x,TY[k]) for x,k in zip(v,a)),i,' '.join(v),' '.join('(%s : %s)'%(x,TY[k]) for x,k in zip(v,a)),i,' '.join(v2),i)
        return s
    s+='main1 : Nat\nmain1 = '+'ad (%s) ('%main[0]+' '.join('ad (%s) ('%m for m in main[1:])+'Z'+')'*len(main)+'\n'
    return s+'\ncase main1 of { Z -> 1; S k -> 2 }\n'
def main():
    seed,n=int(sys.argv[1]),int(sys.argv[2]); d='/home/audit67c/gz5%s/s%d'%(os.environ.get('PR',''),seed); os.makedirs(d,exist_ok=True); P=[]
    for k in range(n):
        f='%s/p%d.idl'%(d,k); open(f,'w').write(gen(random.Random(seed*100003+k))); P.append(f)
    fr=len(sys.argv)>3
    with T(11) as ex:
        rn=list(ex.map(lambda p:h.rust('n',p),P)); rm=list(ex.map(lambda p:h.rust('m',p),P)) if fr else None; fn=list(ex.map(lambda p:h.front('n',p),P)) if fr else None
    from collections import Counter; C=Counter()
    for k,(f,(st,e,o)) in enumerate(zip(P,rn)):
        other=[x for x in e if 'terminate' not in x and not x.startswith('Warning') and not (os.environ.get('PR') and 'type mismatch' in x)]
        C[st if not other else 'odd']+=1
        if other: 
            if C['odd']<4 : print('ODD',f,other[:2])
            continue
        if st not in('ok','REJ'): print(st,f,o[-150:].replace('\n',' '))
        if fr:
            if (fn[k][0]=='REJ')!=(st=='REJ') or fn[k][0] not in('ok','REJ'): print('DIFFER',f,st,fn[k][0],fn[k][1][:2]); C['differ']+=1
            if rm[k][0]!='REJ' and st=='REJ': C['newly refused']+=1
            if rm[k][0]=='REJ' and st!='REJ': C['newly ok']+=1
    print(seed,dict(C),flush=True)
main()
