import sys,os; sys.path.insert(0,'/home/audit67c'); import h
from concurrent.futures import ThreadPoolExecutor as T
d='/home/audit67c/big'
P='''data Nat = Z | S Nat
use Nat.*
map : {a b : Type} -> (f : a -> b) -> (xs : List a) -> List b
map f Nil = Nil
map f (x :: xs) = f x :: map f xs
fold : {a b : Type} -> (a -> b -> b) -> b -> List a -> b
fold f z Nil = z
fold f z (x :: xs) = f x (fold f z xs)
data P a = P (List Int -> Maybe (a, List Int))
run : {a : Type} -> P a -> List Int -> Maybe (a, List Int)
run (P.P f) s = f s
pure : {a : Type} -> a -> P a
pure x = P.P (\\s -> Just (x, s))
bind : {a b : Type} -> P a -> (a -> P b) -> P b
bind p k = P.P (\\s -> case run p s of { Nothing -> Nothing; Just (x, r) -> run (k x) r })
alt : {a : Type} -> P a -> P a -> P a
alt p q = P.P (\\s -> case run p s of { Nothing -> run q s; Just r -> Just r })
tok : Int -> P Int
tok t = P.P (\\s -> case s of { Nil -> Nothing; x :: xs -> if x == t then Just (x, xs) else Nothing })
fail : {a : Type} -> P a
fail = P.P (\\s -> Nothing)
many : {a : Type} -> Nat -> P a -> P (List a)
many Z p = pure Nil
many (S n) p = alt (bind p (\\x -> bind (many n p) (\\xs -> pure (x :: xs)))) (pure Nil)
data E = N Int | A Int E E | C Int (List E)
'''
def E(N,f): return 'data T = N Int | '+' | '.join('C%d %s'%(i,f) for i in range(N))+'\n'
def gram(N,k):
    s='';
    for i in range(N):
        body='fail'
        for j in range(k):
            a,b=(i*3+j+1)%N,(i*5+2*j+3)%N
            body='alt (bind (tok %d) (\\t -> bind (r%d n) (\\x -> bind (tok %d) (\\u -> bind (r%d n) (\\y -> pure (E.A %d x y)))))) (%s)'%(i*7+j,a,j,b,i,body)
        s+='r%d : Nat -> P E\nr%d Z = fail\nr%d (S n) = %s\n'%(i,i,i,body)
    return s
S={
'gram1':lambda N:gram(N,1),'gram3':lambda N:gram(N,3),'gram8':lambda N:gram(N,8),
'one rule many alts':lambda N:'r0 : Nat -> P E\nr0 Z = fail\nr0 (S n) = '+''.join('alt (bind (tok %d) (\\t -> bind (r0 n) (\\x -> bind (r0 n) (\\y -> pure (E.A %d x y))))) ('%(i,i) for i in range(N))+'fail'+')'*N+'\n',
'many list':lambda N:''.join('r%d : Nat -> P E\nr%d Z = fail\nr%d (S n) = bind (many n (r%d n)) (\\xs -> bind (many n (r%d n)) (\\ys -> pure (E.C %d ys)))\n'%(i,i,i,(i+1)%N,(i*3+1)%N,i) for i in range(N)),
'bind5 ast':lambda N:E(N,'T T T T')+'f : T -> P T\nf (T.N n) = pure (T.N n)\n'+''.join('f (T.C%d a b c d) = bind (f a) (\\w -> bind (f b) (\\x -> bind (f c) (\\y -> bind (f d) (\\z -> pure (T.C%d w x y z)))))\n'%(i,i) for i in range(N)),
'map nest':lambda N:E(N,'(List (List T))')+'f : T -> T\nf (T.N n) = T.N n\n'+''.join('f (T.C%d a) = T.C%d (map (\\xs -> map (\\x -> f x) xs) a)\n'%(i,i) for i in range(N)),
'helper hof':lambda N:E(N,'T T')+'two : (T -> Int) -> T -> T -> Int\ntwo g a b = g a + g b\nf : T -> Int\nf (T.N n) = n\n'+''.join('f (T.C%d a b) = two f a b + two (\\x -> f x) b a\n'%i for i in range(N)),
'let chain':lambda N:'data B = L | Q B B\nf : B -> Int\nf B.L = 0\nf (B.Q a b) = let g0 = \\(x : B) -> f x in '+''.join('let g%d = \\(x : B) -> g%d x + 1 in '%(i+1,i) for i in range(N))+'g%d a\n'%N,
'if chain':lambda N:'data B = L | Q B B\nf : B -> Int -> Int\nf B.L n = 0\nf (B.Q a b) n = '+''.join('if n == %d then f a (n + %d) else '%(i,i) for i in range(N))+'f b n\n',
'bool chain':lambda N:'data B = L | Q B B\nf : B -> Int -> Bool\nf B.L n = True\nf (B.Q a b) n = '+' and '.join('(f a (n + %d) or n < %d)'%(i,i) for i in range(N))+'\n',
'append chain':lambda N:'data B = L | Q B B\napp : {a : Type} -> List a -> List a -> List a\napp Nil ys = ys\napp (x :: xs) ys = x :: app xs ys\nf : B -> List Int\nf B.L = Nil\nf (B.Q a b) = '+''.join('app (f a) (' for i in range(N))+'f b'+')'*N+'\n',
'comb given f':lambda N:'data B = L | Q B B\nwith : {a b : Type} -> a -> (a -> b) -> b\nwith x k = k x\nf : B -> Int\nf B.L = 0\nf (B.Q a b) = '+''.join('with (f a) (\\x%d -> '%i for i in range(N))+'f b'+')'*N+'\n',
}
def least(nm,x='n'):
    def ok(N):
        f='%s/c_%s_%d%s.idl'%(d,nm.replace(' ','_'),N,x); open(f,'w').write(P+S[nm](N)); r=h.rust(x,f)
        if r[0]!='ok': why[nm,x]=(r[0],r[1][:1])
        return r[0]=='ok'
    if not ok(2): return 'fails at 2'
    lo,hi=2,4
    while ok(hi):
        lo,hi=hi,hi*2
        if hi>150: return '>128'
    while hi-lo>1:
        m=(lo+hi)//2
        if ok(m): lo=m
        else: hi=m
    return hi
why={}
J=[(n,x) for n in S for x in 'nm']
def go(a): r=least(*a); print('%-20s %s first refused at N=%s  %s'%(a[0],a[1],r,why.get(a,'')),flush=True)
with T(12) as ex: list(ex.map(go,J))
