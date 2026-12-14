# fz6.py SEED N [front]: recursions over a tree that end by how they are made, each call being of a part of what was given,
# inside combinators, lambdas, tests, things thrown away and methods: every one is to be accepted
import random,sys,os,re
exec(open('p.py',encoding='utf8').read().split('if __name__')[0])
from collections import Counter
PRE='''data T = L Int | N (List T)
map : {a b : Type} -> (f : a -> b) -> List a -> List b
map f Nil = Nil
map f (x :: xs) = f x :: map f xs
filter : {a : Type} -> (p : (x : [] a) -> Bool) -> List a -> List a
filter p Nil = Nil
filter p (x :: xs) = if p x then x :: filter p xs else filter p xs
foldr : {a b : Type} -> (f : a -> b -> b) -> b -> List a -> b
foldr f z Nil = z
foldr f z (x :: xs) = f x (foldr f z xs)
foldl : {a b : Type} -> (f : b -> a -> b) -> b -> List a -> b
foldl f z Nil = z
foldl f z (x :: xs) = foldl f (f z x) xs
each : {a : Type} -> (f : a -> Int) -> List a -> Int
each f Nil = 0
each f (x :: xs) = let _ = f x in each f xs
sum : List Int -> Int
sum Nil = 0
sum (x :: xs) = x + sum xs
len : {a : Type} -> List a -> Int
len Nil = 0
len (x :: xs) = 1 + len xs
co : {a b c : Type} -> (g : b -> c) -> (f : a -> b) -> a -> c
co g f = \\x -> g (f x)
di : {a b : Type} -> (f : [] a -> b) -> (g : [] a -> b) -> (x : [] a) -> b
di f g = \\x -> let u = f x in g x
wr : {a b : Type} -> (f : a -> b) -> a -> b
wr f = \\x -> f x
data P a = P (Int -> Maybe (a, Int))
run : {a : Type} -> P a -> Int -> Maybe (a, Int)
run (P.P f) n = f n
pu : {a : Type} -> (x : [] a) -> P a
pu x = P.P (\\n -> Just (x, n))
bi : {a b : Type} -> (p : [] P a) -> (k : [] a -> P b) -> P b
bi p k = P.P (\\n -> case run p n of { Nothing -> Nothing; Just (x, r) -> run (k x) r })
ge : P Int -> Int
ge p = case run p 0 of { Nothing -> 0; Just (x, r) -> x + r }
'''
def gen(r):
    cnt=[0]; inst=r.random()<.5; two=r.random()<.4
    def new(p): cnt[0]+=1; return p+str(cnt[0])
    fs=['sz','dp'] if two else ['sz']
    # env: ('i',name) an Int, ('t',name) a part of what was given, ('l',name) a list of parts
    def pick(env,k): xs=[n for a,n in env if a==k]; return r.choice(xs) if xs else None
    def num(env,d):
        c=r.random(); t=pick(env,'t'); l=pick(env,'l'); i=pick(env,'i')
        if d<=0:
            if t and r.random()<.6: return '(%s %s)'%(r.choice(fs),t)
            return i if i and r.random()<.7 else str(r.randrange(5))
        if t and c<.18: return '(%s %s)'%(r.choice(fs),t)
        if c<.28: return '(%s + %s)'%(num(env,d-1),num(env,d-1))
        if c<.40: u=new('u'); return '(let %s = %s in %s)'%(u,num(env,d-1),num(env+[('i',u)],d-1))
        if c<.47: return '(let _ = %s in %s)'%(num(env,d-1),num(env,d-1))
        if c<.57: return '(if %s < %s then %s else %s)'%(num(env,d-2),num(env,0),num(env,d-1),num(env,d-1))
        if l and c<.88:
            k=new('k'); w=r.random(); e2=env+[('t',k)]
            if w<.3: return '(sum (map %s %s))'%(tfun(env,d-1),lst(env,l,d-1))
            if w<.5: a=new('a'); return '(foldr (\\(%s : T) (%s : Int) -> %s) %s %s)'%(k,a,num(e2+[('i',a)],d-1),num(env,0),lst(env,l,d-1))
            if w<.65: a=new('a'); return '(foldl (\\(%s : Int) (%s : T) -> %s) %s %s)'%(a,k,num(e2+[('i',a)],d-1),num(env,0),lst(env,l,d-1))
            if w<.85: return '(each %s %s)'%(tfun(env,d-1),lst(env,l,d-1))
            return '(len (filter (\\(%s : T) -> %s < %s) %s))'%(k,num(e2,d-1),num(env,0),l)
        n=r.choice([1,2,3,5,7]); 
        def chain(env,k):
            if k==0: return '(pu %s)'%num(env,d-1)
            v=new('r'); return '(bi (pu %s) (\\(%s : [] Int) -> %s))'%(num(env,0),v,chain(env+[('i',v)],k-1))
        return '(ge %s)'%chain(env,n)
    def lst(env,l,d):
        if r.random()<.75: return l
        k=new('k'); return '(filter (\\(%s : T) -> %s < 9) %s)'%(k,num(env+[('t',k)],d-1),l) if False else l
    def tfun(env,d):
        # a function of a part
        c=r.random(); k=new('k')
        if c<.2: return r.choice(fs)
        if c<.6: return '(\\(%s : T) -> %s)'%(k,num(env+[('t',k)],d))
        n=r.choice([1,2,4,6]); f=tfun(env,d-1) if d>0 else 'sz'
        for _ in range(n):
            w=r.random()
            if w<.35: f='(wr %s)'%f
            elif w<.65: x=new('x'); f='(co (\\(%s : Int) -> %s) %s)'%(x,num([e for e in env if e[0]!='t' or True]+[('i',x)],0),f)
            else: f='(di %s %s)'%(tfun(env,0),f)
        return f
    def body(): return num([('l','ks')],r.choice([2,3,4]))
    src=PRE
    if inst:
        ms=fs; src+='trait Me (a : Type) where\n'+''.join('  %s : a -> Int\n'%m for m in ms)+'instance Me T where\n'
        for m in ms: src+='  %s (T.L n) = n\n  %s (T.N ks) = %s\n'%(m,m,body())
    else:
        for m in fs: src+='%s : T -> Int\n%s (T.L n) = n\n%s (T.N ks) = %s\n'%(m,m,m,body())
    return src+'1\n'
seed,n=int(sys.argv[1]),int(sys.argv[2]); r=random.Random(seed); os.makedirs('fz6',exist_ok=True); L=[]
for i in range(n):
    fn=os.path.abspath('fz6/s%d_%d.idl'%(seed,i)); open(fn,'w',newline='\n').write(gen(r)); L.append(fn)
X=os.environ.get('EXE',N)
with T(2) as ex: R=list(ex.map(lambda x:run([X,'--ascii',x],40),L))
c=Counter(); res={}; shown=0
for fn,o in zip(L,R):
    es=errs(o); v='TIMEOUT' if o=='TIMEOUT' else 'CRASH' if 'overflowed' in o or 'panicked' in o else 'ok' if not rej(es) else 'REFUSED' if all('may not terminate' in x or 'Warning' in x for x in es) else 'ILL'
    res[fn]=v; c[v]+=1
    if v!='ok' and shown<6: shown+=1; print(v,fn,[x for x in es if 'may not' not in x][:1])
print(seed,dict(c))
if len(sys.argv)>3:
    m=front('messages',L,NF); d=0
    for f in L:
        t=m[os.path.basename(f)]; fv='REFUSED' if 'may not terminate' in t else 'ok' if not t.strip() else 'ILL'
        if fv!=res[f]: d+=1; print('DIFFER',f,res[f],fv,t[:150])
    print('front differs on',d)
