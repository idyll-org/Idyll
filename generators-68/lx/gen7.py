# gen7.py N SEED PREFIX : what matches on Rep / Eq say of type variables, in every place; g7/PREFIXnnnn.idl
import random, sys, os
PRE = r'''
data Rep : Type -> Type 1 where
  RI : Rep Int
  RS : Rep String
  RF : Rep Float
  RB : Rep Bool
use Rep.*
data Eq (a : Type) : Type -> Type where
  Refl : Eq a a
use Eq.*
data Bx a = Bx a Int | Fn (Int -> a)
use Bx.*
record Rc (a : Type) = { v : a, k : a -> Int, n : Int }
effect Op where
  op : {a : Type} -> Rep a -> a -> a
  nx : () -> Int
effect Ce (s : Type) where
  rd : () -> s
  wr : s -> ()
rnc : {s a : Type} -> s -> (() -> a ! Ce s) -> (a, s)
rnc s f = (thr f) s
thr : {s a : Type} -> (() -> a ! Ce s) -> (s -> (a, s))
thr f = handle f () with
  return x -> \s -> (x, s)
  rd u k -> \(s : [] s) -> k s s
  wr v k -> \s -> k () v
idd : {a : Type} -> a -> a
idd x = x
app : {a b : Type} -> (a -> b) -> a -> b
app f x = f x
hd : {a : Type} -> a -> List a -> a
hd d Nil = d
hd d (x :: xs) = x
len : {a : Type} -> List a -> Int
len Nil = 0
len (x :: xs) = 1 + len xs
fs : {a b : Type} -> (a, b) -> a
fs (x, y) = x
sn : {a b : Type} -> (a, b) -> b
sn (x, y) = y
ub : {a : Type} -> Bx a -> a
ub (Bx x n) = x
ub (Fn f) = f 2
it : {a : Type} -> (n : [] Int) -> (f : [] (a -> a)) -> a -> a
it n f x = if n <= 0 then x else it (n - 1) f (f x)
fold : {a b : Type} -> (f : [] (b -> a -> b)) -> b -> List a -> b
fold f z Nil = z
fold f z (x :: xs) = fold f (f z x) xs
mk : {a : Type} -> Rep a -> a
mk RI = 13
mk RS = "mk"
mk RF = 2.5
mk RB = True
sz : {a : Type} -> Rep a -> a -> Int
sz RI n = n % 1000
sz RS s = stringByteLength s
sz RF x = if x > 1.0 then 2 else 1
sz RB b = if b then 5 else 6
run : {b : Type} -> (() -> b ! Op) -> b
run f = handle f () with
  return x -> x
  op r x k -> case r of { RI -> k (x % 100 + 1); RS -> k (stringSlice x 0 3); RF -> k (x / 2.0); RB -> k (if x then False else True) }
  nx u k -> k 7
'''.strip()
C = {'Int': 'RI', 'String': 'RS', 'Float': 'RF', 'Bool': 'RB'}
B = list(C)
class G:
    def __init__(s, r): s.r = r; s.n = 0; s.fns = []
    def nm(s, h='v'): s.n += 1; return f"{h}{s.n}"
    # known: var -> concrete or var. norm of a type
    def no(s, t, K):
        if isinstance(t, str):
            while t in K: t = K[t]
            return t
        return (t[0],) + tuple(s.no(x, K) for x in t[1:])
    def ts(s, t):
        if isinstance(t, str): return t
        a = [s.ts(x) for x in t[1:]]
        return {'L': lambda: f"(List {a[0]})", 'P': lambda: f"({a[0]}, {a[1]})", 'F': lambda: f"({a[0]} -> {a[1]})", 'M': lambda: f"(Maybe {a[0]})", 'X': lambda: f"(Bx {a[0]})", 'R': lambda: f"(Rc {a[0]})"}[t[0]]()
    def rty(s, vs, d=1):
        r = s.r
        if d <= 0 or r.random() < .65: return r.choice(vs + vs + B)
        k = r.choice('LPFMXR')
        if k in 'PF': return (k, s.rty(vs, d - 1), s.rty(vs, d - 1))
        return (k, s.rty(vs, d - 1))
    def rep(s, t, K):
        t = s.no(t, K)
        return C.get(t) or f"r_{t}"
    def alias(s, t, K, vs):  # another name for the same type
        t0 = s.no(t, K)
        if isinstance(t0, tuple): return (t0[0],) + tuple(s.alias(x, K, vs) for x in t0[1:])
        c = [v for v in vs if s.no(v, K) == t0]
        return s.r.choice(c + [t0])
    def e(s, t, env, K, d):
        r = s.r; nt = s.no(t, K); vs = s.vs
        have = [v for v, u in env if s.no(u, K) == nt]
        if d <= 0:
            if have and r.random() < .8: return r.choice(have)
            return s.leaf(nt, env, K)
        free = [v for v in vs if s.no(v, K) == v and not K.get("#" + v)]
        x = r.random()
        if free and x < .25: return s.split(t, env, K, d, r.choice(free))
        if x < .32 and s.eqs:
            c = [q for q in s.eqs if s.no(q[1], K) != s.no(q[2], K)]
            if c:
                q = r.choice(c); p, w = s.no(q[1], K), s.no(q[2], K); K2 = dict(K)
                if K.get("#" + str(w)) or K.get("#" + str(p)): K2["#" + str(w)] = K2["#" + str(p)] = 1
                if w in vs: K2[w] = p
                else: K2[p] = w
                return f"((case {q[0]} of Refl -> {s.e(t, env, K2, d - 1)}) : {s.ts(s.alias(t, K, vs))})"
        if x < .42:
            u = s.rty(vs); v = s.nm()
            if r.random() < .5: return f"(let {{ {v} : {s.ts(u)}; {v} = {s.e(u, env, K, d - 1)} }} in {s.e(t, env + [(v, u)], K, d - 1)})"
            return f"((\\({v} : [] {s.ts(u)}) -> {s.ann(t, env + [(v, u)], K, d - 1, vs)}) {s.e(u, env, K, d - 1)})"
        if x < .50:
            u = s.rty(vs); g, v, i = s.nm('g'), s.nm(), s.nm('i')
            ty = s.ts(s.alias(t, K, vs))
            if r.random() < .5:
                return f"(let {{ {g} : (i : [] Int) -> ({v} : [] {s.ts(u)}) -> {ty}; {g} {i} {v} = if {i} <= 0 then {s.e(t, env + [(v, u)], K, d - 1)} else {g} ({i} - 1) {s.e(u, env + [(v, u)], K, d - 2)} }} in {g} {r.randint(0, 3)} {s.e(u, env, K, d - 2)})"
            return f"(let {{ {g} : ({v} : [] {s.ts(u)}) -> {ty}; {g} {v} = {s.e(t, env + [(v, u)], K, d - 1)} }} in {s.e(t, env + [(g, ('F', u, t))], K, d - 1)})"
        if x < .56: return f"(if {s.e('Bool', env, K, d - 1)} then {s.e(t, env, K, d - 1)} else {s.e(t, env, K, d - 1)})"
        if x < .62: return f"(idd {{{s.ts(s.alias(t, K, vs))}}} {s.e(t, env, K, d - 1)})"
        if x < .67:
            u = s.rty(vs); a, b = s.nm('p'), s.nm('q')
            return f"(case ({s.ann(t, env, K, d - 1, vs)}, {s.ann(u, env, K, d - 1, vs)}) of ({a}, {b}) -> {s.e(t, env + [(a, t), (b, u)], K, d - 1)})"
        if x < .71 and not isinstance(nt, tuple) and not os.environ.get('NOOP'): return f"(run (\\(w : ()) -> op {s.rep(t, K)} {'(' + s.e(t, env, K, d - 1) + ')'}))"
        if os.environ.get('CE') and x < .78 and r.random() < .8:
            u = s.rty(vs, 0); v = s.nm('w'); U = s.ts(u)
            w = lambda z: z
            body = f"(let {{ _ = wr {{{U}}} {w(s.e(u, env, K, d - 1))} }} in ((\\({v} : [] {U}) -> {s.ann(t, env + [(v, u)], K, d - 1, vs)}) (rd {{{U}}} ())))"
            return f"(fs (rnc {{{U}}} {{{s.ts(s.alias(t, K, vs))}}} {s.e(u, env, K, d - 1)} (\\(z : ()) -> {body})))"
        if x < .75: return f"(it {{{s.ts(s.alias(t, K, vs))}}} {r.randint(0, 3)} (\\({s.lam(t, env, K, d)}) {s.e(t, env, K, d - 1)})"
        if x < .79: return f"(ub (Bx {s.ann(t, env, K, d - 1, vs)} {s.e('Int', env, K, 0)}))"
        if x < .82: return f"((Rc {{ v = {s.ann(t, env, K, d - 1, vs)}, k = \\z -> 3, n = 1 }}).v)"
        if x < .87 and s.fns:
            f = r.choice(s.fns); m = {v: r.choice(B + vs) for v in f['vs']}
            return s.call(f, m, t, env, K, d)
        fn = [(v, u) for v, u in env if isinstance(u, tuple) and u[0] == 'F' and s.no(u[2], K) == nt]
        if fn and x < .95:
            v, u = r.choice(fn); return f"({v} {s.e(u[1], env, K, d - 1)})"
        pr = [(v, u) for v, u in env if isinstance(u, tuple) and u[0] == 'P' and nt in (s.no(u[1], K), s.no(u[2], K))]
        if pr:
            v, u = r.choice(pr); return f"(fs {v})" if s.no(u[1], K) == nt else f"(sn {v})"
        return s.intro(nt, env, K, d)
    def lam(s, t, env, K, d):
        v = s.nm(); return f"{v} : [] {s.ts(s.alias(t, K, s.vs))}) -> {s.ann(t, env + [(v, t)], K, d - 1, s.vs)}"
    def ann(s, t, env, K, d, vs): return f"({s.e(t, env, K, d)} : {s.ts(s.alias(t, K, vs))})"
    def call(s, f, m, t, env, K, d):
        sub = lambda u: (u[0],) + tuple(sub(x) for x in u[1:]) if isinstance(u, tuple) else m.get(u, u)
        for q in f['eqs']: m[q[2]] = m[q[1]]
        al = [s.rep(m[v], K) for v in f['vs']] + ["Refl"] * len(f['eqs']) + [s.e(sub(u), env, K, min(d - 2, 1)) for v, u in f['args']]
        im = " ".join("{" + s.ts(m[v]) + "}" for v in f['vs'])
        res = sub(f['res']); c = f"({f['name']} {im} {' '.join(al)})"
        if s.no(res, K) == s.no(t, K): return c
        v = s.nm('c'); return f"(let {{ {v} : {s.ts(res)}; {v} = {c} }} in {s.e(t, env + [(v, res)], K, d - 1)})"
    def leaf(s, t, env, K):
        r = s.r
        if t == 'Int': return str(r.randint(0, 99))
        if t == 'String': return '"' + 'abcdef'[:r.randint(0, 6)] + '"'
        if t == 'Float': return r.choice(['1.5', '0.25', '7.5'])
        if t == 'Bool': return r.choice(['True', 'False'])
        if isinstance(t, str): return f"(mk r_{t})"
        k = t[0]; f = lambda i: s.leaf(t[i], env, K) if not [1 for v, u in env if s.no(u, K) == t[i]] else r.choice([v for v, u in env if s.no(u, K) == t[i]])
        if k == 'L': return r.choice(['Nil', f"({f(1)} :: Nil)"])
        if k == 'M': return r.choice(['Nothing', f"(Just {f(1)})"])
        if k == 'P': return f"({f(1)}, {f(2)})"
        if k == 'F': return f"(\\(z : {s.ts(t[1])}) -> {f(2)})"
        if k == 'X': return r.choice([f"(Bx {f(1)} 1)", f"(Fn (\\(z : Int) -> {f(1)}))"])
        if k == 'R': return f"(Rc {{ v = {f(1)}, k = \\(z : {s.ts(t[1])}) -> 4, n = 2 }})"
    def intro(s, t, env, K, d):
        r = s.r; g = lambda u: s.e(u, env, K, d - 1)
        if t == 'Int':
            x = r.randrange(5)
            if x == 0: u = s.rty(s.vs, 0); return f"(sz {s.rep(u, K)} {g(u)})"
            if x == 1: u = s.rty(s.vs, 0); return f"(len {{{s.ts(u)}}} {g(('L', u))})"
            if x == 2: u = s.rty(s.vs, 0); v, w = s.nm(), s.nm(); return f"(fold {{{s.ts(u)}}} {{Int}} (\\({v} : [] Int) ({w} : [] {s.ts(u)}) -> {s.e('Int', env + [(v, 'Int'), (w, u)], K, d - 1)}) 1 {g(('L', u))})"
            return f"({g('Int')} + {g('Int')})"
        if t == 'String': return f"(stringSlice ({g('String')} ++ {g('String')}) 0 5)"
        if t == 'Float': return f"({g('Float')} + {g('Float')})"
        if t == 'Bool':
            x = r.randrange(3)
            return f"({g('Int')} < {g('Int')})" if x == 0 else f"({g('Float')} < {g('Float')})" if x == 1 else f"({g('String')} == {g('String')})"
        if isinstance(t, str): return f"(hd {{{t}}} {g(t)} {g(('L', t))})"
        k = t[0]
        if k == 'L': return f"({g(t[1])} :: {g(t)})"
        if k == 'M': return f"(Just {g(t[1])})"
        if k == 'P': return f"({g(t[1])}, {g(t[2])})"
        if k == 'F': v = s.nm(); return f"(\\({v} : [] {s.ts(t[1])}) -> {s.e(t[2], env + [(v, t[1])], K, d - 1)})"
        if k == 'X': return f"(Bx {g(t[1])} {g('Int')})"
        if k == 'R': return f"(Rc {{ v = {g(t[1])}, k = {g(('F', t[1], 'Int'))}, n = {g('Int')} }})"
    def split(s, t, env, K, d, v):
        r = s.r; cs = r.sample(B, r.randint(1, 4)); al = []
        for c in cs: al.append(f"{C[c]} -> {s.e(t, env, {**K, v: c}, d - 1)}")
        if len(cs) < 4: al.append(f"o -> {s.e(t, env, {**K, '#' + v: 1}, d - 1)}")
        return f"((case r_{v} of {{ {'; '.join(al)} }}) : {s.ts(s.alias(t, K, s.vs))})"
    def fn(s, i):
        r = s.r; s.vs = ['a', 'b', 'c'][:r.randint(1, 3)]
        s.eqs = [('e1', 'a', 'b')] if len(s.vs) > 1 and r.random() < .35 else []
        args = [(f"x_{v}", v) for v in s.vs] + [(f"y{j}", s.rty(s.vs, 2)) for j in range(r.randint(0, 2))]
        res = r.choice(s.vs + ['Int', 'String', ('P', s.vs[0], 'Int'), ('M', s.vs[-1]), ('L', s.vs[0])])
        sig = f"f{i} : {{{' '.join(s.vs)} : Type}} -> " + "".join(f"(r_{v} : [] Rep {v}) -> " for v in s.vs) + "".join(f"({q[0]} : [] Eq {q[1]} {q[2]}) -> " for q in s.eqs) + "".join(f"({v} : [] {s.ts(u)}) -> " for v, u in args) + s.ts(res)
        lhs = f"f{i} " + " ".join("{" + v + "}" for v in s.vs) + " "
        out = [sig]; mode = r.random(); env = list(args)
        names = [f"r_{v}" for v in s.vs] + [q[0] for q in s.eqs] + [v for v, u in args]
        if mode < .5 and not s.eqs:
            # equations: rows over the reps, then one for what is left
            rows = []
            for _ in range(r.randint(1, 3)):
                K = {}; pats = []
                for v in s.vs:
                    if r.random() < .6: c = r.choice(B); K[v] = c; pats.append(C[c])
                    else: pats.append(f"r_{v}")
                if not K or any(all(q[v] == K.get(v) for v in q) for q in rows): continue
                # (a variable left may be known to be none of those above: the checker splits it, so it is not matched on again)
                rows.append(K); s2 = s.vs; keep = [v for v in s.vs if v in K or not any(v in q for q in rows)]
                s.vs = [v for v in s.vs]
                out.append(lhs + " ".join(pats + names[len(s.vs):]) + " = " + s.e(res, env, K, 3))
            s.plain = True
            out.append(lhs + " ".join(names) + " = " + s.last(res, env, rows))
        else: out.append(lhs + " ".join(names) + " = " + s.e(res, env, {}, 5))
        f = dict(name=f"f{i}", vs=s.vs, eqs=s.eqs, args=args, res=res); s.fns.append(f)
        return "\n".join(out)
    def last(s, res, env, rows):
        # only variables that no row matched on may still be split
        fr = [v for v in s.vs if not any(v in q for q in rows)]
        K = {}; vs = s.vs; e0 = s.split
        s.split = lambda t, env, K, d, v: e0(t, env, K, d, v) if v in fr else s.leafy(t, env, K, d)
        o = s.e(res, env, K, 3); s.split = e0; return o
    def leafy(s, t, env, K, d):
        nt = s.no(t, K); h = [v for v, u in env if s.no(u, K) == nt]
        return s.r.choice(h) if h else s.leaf(nt, env, K)
    def prog(s):
        r = s.r; out = [PRE] + [s.fn(i) for i in range(r.randint(1, 3))]
        calls = []
        for f in s.fns:
            s.vs = []; s.eqs = []; sv = s.fns; s.fns = []
            for _ in range(r.randint(2, 4)):
                m = {v: r.choice(B) for v in f['vs']}
                c = s.call(f, m, (lambda u: u)(s.sb(f['res'], m, f)), [], {}, 2); calls.append(c)
            s.fns = sv
        return "\n".join(out) + "\n(" + ", ".join(calls) + ")\n"
    def sb(s, u, m, f):
        for q in f['eqs']: m[q[2]] = m[q[1]]
        return (u[0],) + tuple(s.sb(x, m, f) for x in u[1:]) if isinstance(u, tuple) else m.get(u, u)
if __name__ == "__main__":
    n, seed, pre = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]; os.makedirs("g7", exist_ok=True)
    for i in range(n):
        g = G(random.Random(seed * 100003 + i)); p = g.prog()
        open(f"g7/{pre}{i:04d}.idl", "w", encoding="utf8", newline="\n").write(p)
