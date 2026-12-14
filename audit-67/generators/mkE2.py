# the same analysis with N fields, over 8 constructors
import sys
C=['N Int','V Int','Ad E E','Su E E','Mu E E','Ng E','Iff E E E','Lt E E']
for N in (6,7,8):
    s='data E = '+' | '.join(C)+'\nrecord Info = { '+', '.join('x%d : Int'%i for i in range(N))+' }\ninfo : E -> Info\ninfo e =\n'
    for i in range(N):
        f=lambda a:'(info %s).x%d'%(a,i)
        s+='  let x%d = case e of { E.N n -> %d; E.V x -> 1; '%(i,i)+'; '.join('E.%s a b -> 1 + %s + %s'%(c,f('a'),f('b')) for c in('Ad','Su','Mu'))+'; E.Ng a -> %s; E.Iff a b c -> %s + %s + %s; E.Lt a b -> %s + %s } in\n'%tuple(f(x) for x in 'aabcab')
    s+='  Info { '+', '.join('x%d = x%d'%(i,i) for i in range(N))+' }\n'
    open('E2_%d.idl'%N,'w').write(s)
