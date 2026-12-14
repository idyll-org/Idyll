# an instance with more than about 100 uses of its own trait's methods is refused: N = 50 is accepted, 51 is not
N=51
print('trait Sz (a : Type) where\n  sz : a -> Int\ndata E = N Int | '+' | '.join('C%d E E'%i for i in range(N))+'\ninstance Sz E where\n  sz (E.N n) = n\n'+''.join('  sz (E.C%d a b) = sz a + sz b\n'%i for i in range(N)),end='')
