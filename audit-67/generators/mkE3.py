for K,N in ((40,3),(100,3),(100,2),(16,4)):
    s='data E = '+' | '.join('C%d E E'%i for i in range(K))+' | Z0\ninfo : E -> (Int, Int, Int)\ninfo e =\n'
    for i in range(N):
        s+='  let x%d = case e of { E.Z0 -> 0; '%i+'; '.join('E.C%d a b -> g%d (info a) + g%d (info b)'%(c,i%3,(i+c)%3) for c in range(K))+' } in\n'
    s+='  (x0, x1, %s)\n'%('x2' if N>2 else '0')
    s+=''.join('g%d : (Int, Int, Int) -> Int\ng%d (a, b, c) = %s\n'%(i,i,'abc'[i]) for i in range(3))
    open('E3_%d_%d.idl'%(K,N),'w').write(s)
