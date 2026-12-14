# perf3.py : shapes for what is new: nested cases given things, inner cases, many of them, large tuples in inner cases
import os,random,re
d='/home/audit67d/perf3'; os.makedirs(d,exist_ok=True)
P='''data Nat = Z | S Nat
use Nat.*
data Eq : {a : Type} -> a -> a -> Type where
  Refl : {a : Type} -> {x : a} -> Eq x x
data T = L | U T | B T T
use T.*
data St a = St (Int -> (a, Int))
run : {a : Type} -> St a -> Int -> (a, Int)
run (St.St f) s = f s
bind : {a b : Type} -> St a -> (a -> St b) -> St b
bind m k = St.St (\\s -> case run m s of { (x, t) -> run (k x) t })
ret : {a : Type} -> a -> St a
ret x = St.St (\\s -> (x, s))
map : {a b : Type} -> (f : a -> b) -> (xs : List a) -> List b
map f Nil = Nil
map f (x :: xs) = f x :: map f xs
'''
def w(n,s): open('%s/%s.idl'%(d,n),'w').write(P+s)
def nestarg(N,inner):
    b='f a (q0 + 1)'
    for i in range(N): b='(case a of { L -> \\r%d -> r%d; U c%d -> \\r%d -> %s; B c%d e%d -> \\r%d -> f c%d r%d }) (q%d + 1)'%(i,i,i,i,b.replace('q0','r%d'%i) if i==0 else b.replace('QQ','r%d'%i),i,i,i,i,i,i+1)
    return b
for N in (4,8,12,16,20):
    # (case x of .. \r -> (case .. ) r) r nested
    def go(i,arg):
        if i==N: return 'f c%d (%s + 1)'%(i-1,arg)
        return '(case '+('a' if i==0 else 'c%d'%(i-1))+' of { L -> \\r%d -> r%d; U c%d -> \\r%d -> %s; B c%d e%d -> \\r%d -> f c%d r%d }) (%s + 1)'%(i,i,i,i,go(i+1,'r%d'%i),i,i,i,i,i,arg)
    w('nestarg%d'%N,'f : T -> Int -> Int\nf L n = n\nf (U a) n = %s\nf (B a b) n = f a (f b n)\n'%go(0,'n'))
    w('nestargtop%d'%N,'f : T -> Int -> Int\nf a n = %s\n'%go(0,'n'))
    def mon(i):
        if i==N: return 'ret (x0 + 1)'
        return 'bind {Int} {Int} (case a of { L -> ret 0; U c -> f c; B c e -> bind {Int} {Int} (f c) (\\y -> f e) }) (\\x%d -> %s)'%(i,mon(i+1))
    w('mon%d'%N,'f : T -> St Int\nf L = ret 0\nf (U a) = %s\nf (B a b) = bind (f a) (\\u -> f b)\n'%mon(0))
    w('montop%d'%N,'f : T -> St Int\nf a = %s\n'%mon(0))
    w('scr%d'%N,'f : T -> Int\nf t = 1 + '+'(case '*N+'(case t of { L -> L; U a -> a; B a b -> b })'+' of { L -> L; U a -> a; B a b -> b })'*(N-1)+' of { L -> 0; U a -> f a; B a b -> 2 })\n')
for N in (5,9,20,60):
    w('sum%d'%N,'f : T -> Int\nf t = '+' + '.join('(case t of { L -> %d; U a -> f a; B a b -> f a + f b })'%i for i in range(N))+'\n')
    w('lets%d'%N,'f : T -> Int\nf t = '+''.join('let x%d = case t of { L -> %d; U a -> f a; B a b -> f a + f b } in '%(i,i) for i in range(N))+'x0\n')
    w('nestalt%d'%N,'f : T -> Int\nf t = 1 + '+''.join('(case t of { L -> %d; B a b -> f a; U t -> 1 + '%i for i in range(N))+'f t'+' })'*N+'\n')
for N in (30,100,300):
    s='data E = '+' | '.join('C%d E E'%i for i in range(N))+' | Z0\n'
    s+='size : E -> Int\nsize e = 1 + (case e of { E.Z0 -> 0; '+'; '.join('E.C%d a b -> size a + size b'%i for i in range(N))+' })\n'
    s+='size2 : E -> Int -> Int\nsize2 e k = '+'(k + (case e of { E.Z0 -> 0; '+'; '.join('E.C%d a b -> size a + size2 b k'%i for i in range(N))+' })) * (case e of { E.Z0 -> k; _ -> 1 })\n'
    w('wide%d'%N,s)
    w('widelist%d'%N,s+'ev : E -> List Int\nev e = '+''.join('(k%d e) :: '%0 if 0 else '%d :: '%i for i in range(N))+'(case e of { E.Z0 -> Nil; '+'; '.join('E.C%d a b -> ev a'%i for i in range(N))+' })\n')
for N in (10,40,120):
    r=random.Random(N); s=''
    for i in range(N):
        j=[r.randrange(N) for _ in range(4)]
        s+='f%d : T -> Int -> Int\nf%d t n = n + (case t of { L -> 0; U a -> f%d a (f%d a n); B a b -> if n < 3 then f%d a n else f%d b 1 })\n'%(i,i,*j)
    w('mutin%d'%N,s)
for N in (1000,5000,20000):
    w('biglit%d'%N,'f : T -> List Int\nf L = Nil\nf (U a) = '+''.join('%d :: '%(i%100) for i in range(N))+'f a\nf (B a b) = f b\n')
    w('bignest%d'%N,'f : T -> Int\nf t = (case t of { L -> 0; U a -> f a; B a b -> f b })'+''.join(' + %d'%(i%100) for i in range(N))+'\n')
