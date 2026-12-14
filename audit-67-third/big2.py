import sys,os; sys.path.insert(0,'/home/audit67c'); import h
from concurrent.futures import ThreadPoolExecutor as T
d='/home/audit67c/big'
P='''map : {a b : Type} -> (f : a -> b) -> (xs : List a) -> List b
map f Nil = Nil
map f (x :: xs) = f x :: map f xs
bindM : {a b : Type} -> Maybe a -> (a -> Maybe b) -> Maybe b
bindM Nothing k = Nothing
bindM (Just x) k = k x
fold : {a b : Type} -> (a -> b -> b) -> b -> List a -> b
fold f z Nil = z
fold f z (x :: xs) = f x (fold f z xs)
trait Sz (a : Type) where
  sz : a -> Int
  two : a -> Int
  two x = sz x + sz x
trait Sh (a : Type) where
  sh : Int -> a -> String
instance Sh Int where
  sh p n = showInt n
instance Sh a => Sh (List a) where
  sh p Nil = ""
  sh p (x :: xs) = sh p x ++ sh p xs
'''
def E2(N,f): return 'data E = N Int | '+' | '.join('C%d %s'%(i,f) for i in range(N))+'\n'
S={
'sz trait':lambda N:E2(N,'E E')+'instance Sz E where\n  sz (E.N n) = n\n'+''.join('  sz (E.C%d a b) = sz a + sz b\n'%i for i in range(N)),
'sh trait':lambda N:E2(N,'E E')+'instance Sh E where\n  sh p (E.N n) = sh p n\n'+''.join('  sh p (E.C%d a b) = sh 1 a ++ " + " ++ sh 2 b\n'%i for i in range(N)),
'sh list':lambda N:E2(N,'(List E)')+'instance Sh E where\n  sh p (E.N n) = sh p n\n'+''.join('  sh p (E.C%d xs) = "c" ++ sh 1 xs\n'%i for i in range(N)),
'eq':lambda N:E2(N,'E E')+'instance PartialEq E where\n  (E.N n) == (E.N m) = n == m\n'+''.join('  (E.C%d a b) == (E.C%d c d) = a == c and b == d\n'%(i,i) for i in range(N))+'  a == b = False\n',
'eq list':lambda N:E2(N,'(List E)')+'instance PartialEq E where\n  (E.N n) == (E.N m) = n == m\n'+''.join('  (E.C%d a) == (E.C%d c) = a == c\n'%(i,i) for i in range(N))+'  a == b = False\n',
'fn':lambda N:E2(N,'E E')+'f : E -> Int\nf (E.N n) = n\n'+''.join('f (E.C%d a b) = f a + f b\n'%i for i in range(N)),
'fn map':lambda N:E2(N,'(List E)')+'f : E -> Int\nf (E.N n) = n\n'+''.join('f (E.C%d xs) = fold (\\x n -> f x + n) 0 xs\n'%i for i in range(N)),
'fn maps':lambda N:E2(N,'(List E)')+'f : E -> E\nf (E.N n) = E.N n\n'+''.join('f (E.C%d xs) = E.C%d (map f xs)\n'%(i,i) for i in range(N)),
'fn bind':lambda N:E2(N,'E E')+'f : E -> Maybe E\nf (E.N n) = Just (E.N n)\n'+''.join('f (E.C%d a b) = bindM (f a) (\\x -> bindM (f b) (\\y -> Just (E.C%d x y)))\n'%(i,i) for i in range(N)),
'fn method':lambda N:E2(N,'E E')+'instance Debug E where\n  debug e = f e\n'+'f : E -> String\nf (E.N n) = debug n\n'+''.join('f (E.C%d a b) = f a ++ debug "x" ++ f b\n'%i for i in range(N)),
'fn pipe':lambda N:E2(N,'E E')+'f : E -> Int\nf (E.N n) = n\n'+''.join('f (E.C%d a b) = (a |> f) + (f <| b)\n'%i for i in range(N)),
'fn where':lambda N:E2(N,'E E')+'f : E -> Int\nf (E.N n) = n\n'+''.join('f (E.C%d a b) = g 1 + g 2 where g n = n + f a + f b\n'%i for i in range(N)),
'fn lets':lambda N:E2(N,'E E')+'f : E -> Int -> Int\nf (E.N n) k = n\n'+''.join('f (E.C%d a b) k = let g = \\(x : E) -> f x (k + 1) in g a + g b\n'%i for i in range(N)),
'fn st':lambda N:'data St s a = St (s -> (a, s))\nrun : {s a : Type} -> St s a -> s -> (a, s)\nrun (St.St f) s = f s\nret : {s a : Type} -> a -> St s a\nret x = St.St (\\s -> (x, s))\nbind : {s a b : Type} -> St s a -> (a -> St s b) -> St s b\nbind m k = St.St (\\s -> case run m s of { (a, t) -> run (k a) t })\n'+E2(N,'E E')+'f : E -> St Int E\nf (E.N n) = ret (E.N n)\n'+''.join('f (E.C%d a b) = bind (f a) (\\x -> bind (f b) (\\y -> ret (E.C%d x y)))\n'%(i,i) for i in range(N)),
}
def least(nm,x='n'):
    def ok(N):
        f='%s/b_%s_%d%s.idl'%(d,nm.replace(' ','_'),N,x); open(f,'w').write(P+S[nm](N)); r=h.rust(x,f); 
        if r[0]!='ok' and N<3: print(nm,x,r[0],r[1][:2])
        return r[0]=='ok'
    if not ok(1): return 'fails at 1'
    lo,hi=1,2
    while ok(hi):
        lo,hi=hi,hi*2
        if hi>500: return '>256'
    while hi-lo>1:
        m=(lo+hi)//2
        if ok(m): lo=m
        else: hi=m
    return hi
J=[(n,x) for n in S for x in 'nm']
with T(12) as ex: R=dict(zip(J,ex.map(lambda a:least(*a),J)))
for n in S: print('%-10s new: first refused at N=%s   master: %s'%(n,R[n,'n'],R[n,'m']))
