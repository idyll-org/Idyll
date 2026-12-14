import sys
P='data T = L | U T | B T T\nuse T.*\n'
d='/home/audit67d/lets/'
import os; os.makedirs(d,exist_ok=True)
def w(n,s): open(d+n+'.idl','w').write(P+s)
for N in range(6,15):
    w('a%d'%N,'f : T -> Int\nf t = '+''.join('let x%d = case t of { L -> %d; U a -> f a; B a b -> f a + f b } in '%(i,i) for i in range(N))+'x0\n')
    w('b%d'%N,'f : T -> Int\nf t = '+''.join('let x%d = case t of { L -> %d; U a -> f a; B a b -> f a + f b } in '%(i,i) for i in range(N))+' + '.join('x%d'%i for i in range(N))+'\n')
    w('c%d'%N,'f : T -> Int\nf t = '+' + '.join('(case t of { L -> %d; U a -> f a; B a b -> f a + f b })'%i for i in range(N))+'\n')
    w('d%d'%N,'f : T -> Int\nf L = 0\nf (U a) = f a\nf (B a b) = '+''.join('let x%d = if f a == %d then f b else %d in '%(i,i,i) for i in range(N))+' + '.join('x%d'%i for i in range(N))+'\n')
