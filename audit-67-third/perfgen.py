import os,random
d='/home/audit67c/perf'; os.makedirs(d,exist_ok=True)
PRE='''data Void
data Nat = Z | S Nat
use Nat.*
map : {a b : Type} -> (f : a -> b ! e) -> (xs : List a) -> List b ! e
map f Nil = Nil
map f (x :: xs) = f x :: map f xs
foldr : {a b : Type} -> (f : a -> b -> b ! e) -> b -> (xs : List a) -> b ! e
foldr f z Nil = z
foldr f z (x :: xs) = f x (foldr f z xs)
bindM : {a b : Type} -> Maybe a -> (a -> Maybe b) -> Maybe b
bindM Nothing k = Nothing
bindM (Just x) k = k x
mapM : {a b : Type} -> (a -> Maybe b) -> List a -> Maybe (List b)
mapM f Nil = Just Nil
mapM f (x :: xs) = bindM (f x) (\\y -> bindM (mapM f xs) (\\ys -> Just (y :: ys)))
'''
def w(n,s): open(d+'/'+n+'.idl','w').write(PRE+s)
def ast(N):
    cs=[]; 
    for i in range(N):
        cs.append(['C%d Int'%i,'C%d E E'%i,'C%d (List E)'%i,'C%d String E'%i,'C%d (Maybe E) (List (String, E))'%i][i%5])
    return 'data E = '+' | '.join(cs)+'\n'
def pats(N,f):
    o=[]
    for i in range(N):
        k=i%5
        p=['(E.C%d n)','(E.C%d a b)','(E.C%d xs)','(E.C%d s a)','(E.C%d m xs)'][k]%i
        o.append(f(i,k,p))
    return '\n'.join(o)+'\n'
for N in (20,60,120):
    s=ast(N)
    s+='sz : E -> Int\n'+pats(N,lambda i,k,p:'sz %s = '%p+['1','sz a + sz b','foldr (\\x n -> sz x + n) 0 xs','sz a','foldr (\\(p : (String, E)) (n : Int) -> case p of { (s, x) -> sz x + n }) (case m of { Nothing -> 0; Just x -> sz x }) xs'][k])
    s+='tr : (Int -> Int) -> E -> E\n'+pats(N,lambda i,k,p:'tr f %s = '%p+['E.C%d (f n)'%i,'E.C%d (tr f a) (tr f b)'%i,'E.C%d (map (tr f) xs)'%i,'E.C%d s (tr f a)'%i,'E.C%d (case m of { Nothing -> Nothing; Just x -> Just (tr f x) }) (map (\\(p : (String, E)) -> case p of { (s, x) -> (s, tr f x) }) xs)'%i][k])
    s+='ck : List String -> E -> Maybe E\n'+pats(N,lambda i,k,p:'ck g %s = '%p+['Just (E.C%d n)'%i,'bindM (ck g a) (\\x -> bindM (ck g b) (\\y -> Just (E.C%d x y)))'%i,'bindM (mapM (ck g) xs) (\\ys -> Just (E.C%d ys))'%i,'bindM (ck (s :: g) a) (\\x -> Just (E.C%d s x))'%i,'bindM (mapM (\\(p : (String, E)) -> case p of { (s, x) -> bindM (ck g x) (\\y -> Just (s, y)) }) xs) (\\ys -> Just (E.C%d m ys))'%i][k])
    s+='instance Debug E where\n'+pats(N,lambda i,k,p:'  debug %s = '%p+['debug n','debug a ++ debug b','debug xs','s ++ debug a','debug m ++ debug xs'][k])
    w('ast%d'%N,s)
# binds nested n deep
for N in (5,10,20,40):
    s='data E = N Int | B %s\n'%' '.join(['E']*N)
    s+='f : E -> Maybe E\nf (E.N n) = Just (E.N n)\nf (E.B %s) = '%' '.join('a%d'%i for i in range(N))
    s+=''.join('bindM (f a%d) (\\b%d -> '%(i,i) for i in range(N))+'Just (E.B %s)'%' '.join('b%d'%i for i in range(N))+')'*N+'\n'
    w('bind%d'%N,s)
# many mutually recursive functions each calling several others, with lambdas
for N in (20,60,150):
    r=random.Random(N); s='data T = L | Q T T (List T)\n'
    for i in range(N):
        j=[r.randrange(N) for _ in range(5)]
        s+='f%d : T -> Int -> Int\nf%d T.L n = n\nf%d (T.Q a b xs) n = f%d a (f%d b n) + foldr (\\x m -> f%d x m) n xs + foldr (\\x m -> f%d x (m + f%d a n)) n xs\n'%(i,i,i,*j)
    w('mut%d'%N,s)
# independent recursive functions
for N in (200,600):
    s=''
    for i in range(N):
        s+='g%d : List Int -> Int -> Int\ng%d Nil n = n\ng%d (x :: xs) n = if x < n then g%d xs (n + 1) else g%d xs x + foldr (\\a b -> a + b) %d xs\n'%(i,i,i,i,i,i)
    w('ind%d'%N,s)
# many instances
for N in (20,80):
    s='trait Sh (a : Type) where\n  sh : a -> String\ninstance Sh Int where\n  sh n = showInt n\ninstance Sh a => Sh (List a) where\n  sh Nil = ""\n  sh (x :: xs) = sh x ++ sh xs\ninstance Sh a => Sh b => Sh (a, b) where\n  sh (a, b) = sh a ++ sh b\n'
    s+=''.join('data D%d = L%d | N%d (List (Int, D%d)) (Pair D%d D%d)\n'%(i,i,i,i,(i+1)%N,(i*7+3)%N) for i in range(N))
    s+=''.join('instance Sh D%d where\n  sh D%d.L%d = ""\n  sh (D%d.N%d xs p) = sh xs ++ sh p\n'%(i,i,i,i,i) for i in range(N))
    w('inst%d'%N,s)
# closed computing in a recursion
w('closed','''loop : Int -> Int -> Int
loop i acc = if i < 3000000 then loop (i + 1) (acc + i) else acc
h : Nat -> Nat
h Z = if loop 0 0 > 5 then Z else S Z
h (S n) = h n
''')
w('closed2','''loop : Int -> Int -> Int
loop i acc = if i < 3000000 then loop (i + 1) (acc + i) else acc
h : Nat -> Nat
h Z = Z
h (S n) = case loop 0 0 > 5 of { True -> h n; False -> Z }
''')
w('closed3','''ack : Nat -> Nat -> Nat
ack Z n = S n
ack (S m) Z = ack m (S Z)
ack (S m) (S n) = ack m (ack (S m) n)
six = S (S (S (S (S (S (S (S Z)))))))
h : Nat -> Nat
h Z = Z
h (S n) = case ack (S (S (S Z))) six of { Z -> Z; S k -> h n }
''')
# deep if chain / string of tests
for N in (10,40,100):
    s='cl : Int -> Int -> Int\ncl n m = if n <= 0 then m else '+''.join('if n %% %d == %d or m < n then cl (n - 1) (m + %d) else '%(i+2,i+1,i) for i in range(N))+'cl (n - 1) m\n'
    w('ifs%d'%N,s)
for N in (6,10,14):
    s='cl : Int -> Int -> Int\ncl n m = let x = '+' + '.join('(if n %% %d == 1 then 1 else 2)'%(i+2) for i in range(N))+' in if n <= x - x then m else if n <= 0 then 0 else cl (n - 1) x\n'
    w('lets%d'%N,s)
# functions composed
for N in (8,30):
    s='data T = L | Q T T\n'+'f : T -> Int -> Int\nf T.L = \\n -> n\nf (T.Q a b) = let g0 = f a in '+''.join('let g%d = \\n -> g%d (g%d (n + f b %d)) in '%(i+1,i,i,i) for i in range(N))+'g%d\n'%N
    w('comp%d'%N,s)
