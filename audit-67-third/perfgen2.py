exec(open('/home/audit67c/perfgen.py').read().split("for N in (20,60,120):")[0])
d='/home/audit67c/perf2'; os.makedirs(d,exist_ok=True)
# ordinary big files master takes: first-order structural code
for N in (100,300):
    s=''
    for i in range(N):
        s+='''data E@@ = N@@ Int | A@@ E@@ E@@ | L@@ (List E@@) | V@@ String
ev@@ : E@@ -> Int
ev@@ (E@@.N@@ n) = n
ev@@ (E@@.A@@ a b) = ev@@ a + ev@@ b
ev@@ (E@@.L@@ xs) = go@@ xs
ev@@ (E@@.V@@ s) = 0
go@@ : List E@@ -> Int
go@@ Nil = 0
go@@ (x :: xs) = ev@@ x + go@@ xs
instance PartialEq E@@ where
  (E@@.N@@ a) == (E@@.N@@ b) = a == b
  (E@@.A@@ a b) == (E@@.A@@ c d) = a == c and b == d
  (E@@.L@@ a) == (E@@.L@@ b) = a == b
  (E@@.V@@ a) == (E@@.V@@ b) = a == b
  a == b = False
instance Debug E@@ where
  debug (E@@.N@@ a) = debug a
  debug (E@@.A@@ a b) = debug a ++ debug b
  debug (E@@.L@@ a) = debug a
  debug (E@@.V@@ a) = a
'''.replace('@@',str(i))
    w('mod%d'%N,s)
# one big first-order interpreter: N constructors, each case with nested ifs and lets
for N in (40,120):
    s='data E = '+' | '.join('C%d E E Int'%i for i in range(N))+' | Z0\n'
    s+='ev : E -> Int -> Int\nev E.Z0 k = k\n'+''.join('ev (E.C%d a b n) k = let x = ev a k in let y = ev b (k + n) in if x < y then (if n < x then x + y else ev a y) else (if y == n then x - y else ev b (x + 1))\n'%i for i in range(N))
    w('interp%d'%N,s)
# an optimiser with nested patterns
for N in (20,60):
    s='data E = N Int | '+' | '.join('C%d E E'%i for i in range(N))+'\n'
    s+='op : E -> E\nop (E.N n) = E.N n\n'+''.join('op (E.C%d (E.N 0) b) = op b\nop (E.C%d (E.C%d a b) c) = E.C%d (op a) (E.C%d (op b) (op c))\nop (E.C%d a b) = E.C%d (op a) (op b)\n'%(i,i,i,i,i,i,i) for i in range(N))
    w('opt%d'%N,s)
# mutual recursion of N first-order functions each calling 5
for N in (40,120):
    r=random.Random(N); s='data T = L | Q T T\n'
    for i in range(N):
        j=[r.randrange(N) for _ in range(5)]
        s+='f%d : T -> Int -> Int\nf%d T.L n = n\nf%d (T.Q a b) n = f%d a (f%d b n) + (if n < 3 then f%d b n else f%d a (f%d a n))\n'%(i,i,i,*j)
    w('fo%d'%N,s)
# mutual recursion on two arguments that change places
for N in (6,12,24):
    r=random.Random(N); s='data T = L | Q T T\n'
    for i in range(N):
        s+='s%d : T -> T -> T -> Int\ns%d T.L y z = 0\n'%(i,i)
        s+='s%d (T.Q a b) y z = '%i+' + '.join('s%d %s'%(r.randrange(N),' '.join(r.sample(['a','y','z'],3))) for _ in range(3))+'\n'
    w('perm%d'%N,s)
