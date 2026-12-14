# gen9.py N SEED NAME: programs whose effects, and the types of what was bound before, are told by matching on a `Rep a`
import random, sys, os
N, SEED, NAME = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
R = random.Random(SEED)
BAD = float(os.environ.get('BAD', '0'))
PRE = '''effect Exn (e : Type) where
  throw : {a : Type} -> e -> a
effect Tick where
  tick : () -> Int
data Rep : Type -> Type 1 where
  RI : Rep Int
  RS : Rep String
  RL : {a : Type} -> Rep a -> Rep (List a)
  RP : {b c : Type} -> Rep b -> Rep c -> Rep (b, c)
use Rep.*
asS : String -> String
asS s = s
dflt : {a : Type} -> Rep a -> a
dflt RI = 7
dflt RS = "d"
dflt (RL r) = dflt r :: Nil
dflt (RP r s) = (dflt r, dflt s)
sh : {a : Type} -> Rep a -> a -> String
sh RI n = showInt n
sh RS s = s
sh (RL r) Nil = "."
sh (RL r) (x :: xs) = sh r x ++ "," ++ sh (RL r) xs
sh (RP r s) (x, y) = "<" ++ sh r x ++ ";" ++ sh s y ++ ">"
ticks : {a : Type} -> (() -> a ! {Tick | e}) -> a ! e
ticks f = handle f () with
  tick u k -> k 3
'''
class G:
    def __init__(s): s.n = 0
    def new(s, p): s.n += 1; return f"{p}{s.n}"
g = G()
# types: ('I',) ('S',) ('L',t) ('P',t,u) ('V',name of the rep that says it)
def sub(t, v, u):
    if t[0] == 'V': return u if t[1] == v else t
    return (t[0],) + tuple(sub(x, v, u) for x in t[1:])
def rep(t):
    k = t[0]
    if k == 'V': return t[1]
    if k in 'IS': return 'R' + k
    return f"(R{k} " + " ".join(rep(x) for x in t[1:]) + ")"
def ty(t):
    k = t[0]
    return {'I': 'Int', 'S': 'String'}.get(k) or (f"(List {ty(t[1])})" if k == 'L' else f"({ty(t[1])}, {ty(t[2])})")
def closed(d):
    k = R.choice('IS' if d <= 0 else 'ISLP')
    return (k,) if k in 'IS' else (k, closed(d - 1)) if k == 'L' else (k, closed(d - 1), closed(d - 1))
def wrap(c, t): return {'a': t, 'l': ('L', t), 'p': ('P', t, ('I',)), 'q': ('P', ('S',), t)}[c]
class Env:
    def __init__(s, a, reps, c, depth): s.a, s.reps, s.c, s.depth = a, reps, c, depth
def ex(e, t, d):
    if t == e.a and R.random() < .6: return R.choice(["x", "x", "(id' x)"])
    k = t[0]
    if R.random() < .15 or k == 'V': return f"(dflt {rep(t)})"
    if k == 'I': return R.choice([str(R.randint(0, 99)), "(tick' ())", f"(1 + {R.randint(0,9)})"])
    if k == 'S': return R.choice(['"a"', '"bc"', f"(\"z\" ++ {st(e, d - 1)})" if d > 0 else '""'])
    if k == 'L':
        if d <= 0 or R.random() < .2: return "Nil"
        return f"({ex(e, t[1], d - 1)} :: {ex(e, t, d - 1)})"
    return f"({ex(e, t[1], d - 1)}, {ex(e, t[2], d - 1)})"
def st(e, d):
    r = R.random()
    if d <= 0: return R.choice(['"e"', f"(sh {rep(e.a)} x)", f"(k {ex(e, e.a, 0)})"])
    if r < .25:
        t = wrap(e.c, e.a)
        if R.random() < BAD:  # one of another type: refused, or the same after all
            parts = lambda t: [t] + [q for x in t[1:] if t[0] != 'V' for q in parts(x)]
            t = R.choice([wrap(e.c, closed(1)), wrap(e.c, R.choice(parts(e.a))), R.choice(parts(e.a)), wrap(R.choice('alpq'), e.a)])
        return f"(asS (throw {ex(e, t, 2)}))"
    if r < .45: return f"(k {ex(e, e.a, 2)})"
    if r < .6: return f"({st(e, d - 1)} ++ {st(e, d - 1)})"
    if r < .68: return f"(if {R.choice(['True','False','1 < 2'])} then {st(e, d - 1)} else {st(e, d - 1)})"
    if r < .74: return f"(let {g.new('s')} = {st(e, d - 1)} in {st(e, d - 1)})"
    if r < .80: return f"(\\({g.new('u')} : [] Int) -> {st(e, d - 1)}) 1".join("()")
    if r < .86 and e.a[0] == 'L':
        y, ys = g.new('y'), g.new('ys'); t = e.a[1]
        return f"(case x of {{ Nil -> {st(e, d - 1)}; {y} :: {ys} -> sh {rep(t)} {y} }})"
    if r < .90 and CASES and e.reps and e.depth > 0 and d > 1:  # a clause that matches, and resumes there
        v = R.choice(e.reps); kk = g.new('kk')
        alts = []; ks = [k for k in 'ISLP' if R.random() < .6]
        one = lambda e2: R.choice([f"{kk} {R.randint(0, 9)}", f"{kk} 2", '"z"', f"(throw {ex(e2, wrap(e2.c, e2.a), 1)})"])
        for k in ks:
            new = [g.new('r') for _ in range({'L': 1, 'P': 2}.get(k, 0))]
            alts.append(f"R{k}{''.join(' ' + n for n in new)} -> {one(narrowed(e, v, (k,) + tuple(('V', n) for n in new), new, False))}")
        if len(ks) < 4: alts.append(f"_ -> {one(Env(e.a, [], e.c, 0))}")
        inner = Env(e.a, [r for r in e.reps if r != v], e.c, e.depth)
        return f"(handle {st(inner, d - 1)} ++ showInt (tick ()) with {{ tick u {kk} -> case {v} of {{ {'; '.join(alts)} }} }})"
    if r < .92:  # handled here, and thrown on
        return f"(handle (if {R.choice(['True','False'])} then {st(e, d - 1)} else throw {ex(e, wrap(e.c, e.a), 1)}) with {{ throw e k -> throw e }})"
    if e.reps and e.depth > 0 and CASES:
        v = R.choice(e.reps)
        return cases(e, v, d)
    return f"(sh {rep(e.a)} {ex(e, e.a, 1)})"
def narrowed(e, v, u, new, again):
    return Env(sub(e.a, v, u), [r for r in e.reps if r != v] + new, e.c, e.depth - 1)
def cases(e, v, d):
    alts = []; ks = [k for k in 'ISLP' if R.random() < .6]
    R.shuffle(ks)
    for k in ks:
        new = [g.new('r') for _ in range({'L': 1, 'P': 2}.get(k, 0))]
        u = (k,) + tuple(('V', n) for n in new)
        alts.append(f"R{k}{''.join(' ' + n for n in new)} -> {st(narrowed(e, v, u, new, False), d - 1)}")
    if len(ks) < 4:
        alts.append(f"_ -> {st(Env(e.a, [r for r in e.reps if r != v], e.c, e.depth - 1), d - 1)}")
    return f"(case {v} of {{ {'; '.join(alts)} }})"
def pat(d):
    k = R.choice('ISLPV' if d > 0 else 'ISVV')
    if k == 'V': return ('V', g.new('r'))
    return (k,) if k in 'IS' else (k,) + tuple(pat(d - 1) for _ in range(1 if k == 'L' else 2))
def ps(p): return p[1] if p[0] == 'V' else 'R' + p[0] if len(p) == 1 else f"(R{p[0]} " + " ".join(ps(q) for q in p[1:]) + ")"
def inst(p, q):  # p is an instance of q
    if q[0] == 'V': return True
    return p[0] == q[0] and all(inst(a, b) for a, b in zip(p[1:], q[1:]))
def vs(p): return [p[1]] if p[0] == 'V' else [v for q in p[1:] for v in vs(q)]
def fill(p): return closed(1) if p[0] == 'V' else (p[0],) + tuple(fill(q) for q in p[1:])
os.makedirs("g9", exist_ok=True)
for i in range(N):
    g.n = 0; CASES = R.random() < .5; c = R.choice('aalpq'); out = [PRE]; uses = []
    out.append("id' : {a : Type} -> a -> a\nid' x = x\ntick' : () -> Int ! Tick\ntick' u = tick ()")
    row = f"! {{Exn {{}}, Tick}}"
    for fn in range(R.randint(1, 2)):
        wt = {'a': 'a', 'l': '(List a)', 'p': '(a, Int)', 'q': '(String, a)'}[c]
        f = f"f{fn}"
        out.append(f"{f} : {{a : Type}} -> Rep a -> (x : [] a) -> (k : [] (a -> String)) -> String ! {{Exn {wt}, Tick}}")
        eqs = []; tys = []
        if not CASES:
            for _ in range(R.randint(1, 4)):
                p = pat(R.randint(1, 3))
                if any(inst(p, q) for q in eqs) or p[0] == 'V': continue
                eqs.append(p); tys.append(fill(p))
        eqs.append(('V', g.new('r')))
        for p in eqs: out.append(f"{f} {ps(p)} x k = {st(Env(p, vs(p) if CASES else [], c, 3), R.randint(2, 4))}")
        tys += [closed(2) for _ in range(3)]
        for t in tys: uses.append((f, t))
    cr = {'a': 'r', 'l': '(RL r)', 'p': '(RP r RI)', 'q': '(RP RS r)'}[c]
    out.append(f"run : {{a : Type}} -> Rep a -> (() -> String ! {{Exn {wt}, Tick}}) -> String\nrun r f = handle ticks f with\n  throw e k -> \"!\" ++ sh {cr} e")
    e0 = lambda t: Env(None, [], c, 0)
    items = []
    for f, t in uses:
        items.append(f"run {rep(t)} (\\u -> {f} {rep(t)} (dflt {rep(t)}) (\\v -> \"k\" ++ sh {rep(t)} v))")
    out.append("(" + ",\n ".join(items) + ")")
    open(f"g9/{NAME}{i:04d}.idl", "w", newline="\n").write("\n".join(out) + "\n")
