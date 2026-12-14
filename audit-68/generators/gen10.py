# gen10.py N SEED NAME : several type variables told by Reps and equalities, hidden types, rows narrowed by a match, State/Exn/Yield/Say at what they say, closures made in alternatives, handlers round and in them
import random, sys, os
N, SEED, NAME = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
BAD = float(os.environ.get('BAD', '0')); OUT = os.environ.get('OUT', 'g10')
PRE = r'''effect Exn (e : Type) where
  throw : {a : Type} -> e -> a
effect State (s : Type) where
  get : () -> s
  put : s -> ()
effect Yield (t : Type) where
  yield : t -> ()
effect Say (t : Type) where
  say : t -> Int
effect Tick where
  tick : () -> Int
data Rep : Type -> Type 1 where
  RI : Rep Int
  RS : Rep String
  RL : {a : Type} -> Rep a -> Rep (List a)
  RP : {b c : Type} -> Rep b -> Rep c -> Rep (b, c)
data Pack : Type 1 where
  Mk : {t : Type} -> Rep t -> t -> Pack
data Eq (a : Type) : Type -> Type 1 where
  Refl : Eq a a
data Ef : Effect -> Type 1 where
  EN : Ef Tick2
  EY : {a : Type} -> Rep a -> Ef (Say a)
effect Tick2 where
  tick2 : () -> Int
use Rep.*
use Pack.*
use Eq.*
use Ef.*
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
tick2s : {a : Type} -> (() -> a ! {Tick2 | e}) -> a ! e
tick2s f = handle f () with
  tick2 u k -> k 4
says : {t : Type} -> Rep t -> (() -> String ! {Say t | e}) -> String ! e
says r f = handle f () with
  say x k -> sh r x ++ "&" ++ k 5
toR : {a b : Type} -> (() -> b ! {Exn a | e}) -> Result a b ! e
toR f = handle f () with
  return x -> Ok x
  throw e k -> Err e
runState : {s a : Type} -> s -> (() -> a ! {State s | e}) -> (a, s) ! e
runState s f = (thr f) s
thr : {s a : Type} -> (() -> a ! {State s | e}) -> (s -> (a, s) ! e) ! e
thr f = handle f () with
  return x -> \s -> (x, s)
  get u k -> \s -> (k s) s
  put v k -> \s -> (k ()) v
collect : {a : Type} -> (() -> () ! {Yield a | e}) -> List a ! e
collect body = handle body () with
  return u -> Nil
  yield x k -> x :: k ()
toR0 : {a b : Type} -> (() -> b ! {Exn a}) -> Result a b
toR0 f = handle f () with
  return x -> Ok x
  throw e k -> Err e
runState0 : {s a : Type} -> s -> (() -> a ! {State s}) -> (a, s)
runState0 s f = (thr0 f) s
thr0 : {s a : Type} -> (() -> a ! {State s}) -> (s -> (a, s))
thr0 f = handle f () with
  return x -> \s -> (x, s)
  get u k -> \s -> (k s) s
  put v k -> \s -> (k ()) v
collect0 : {a : Type} -> (() -> () ! {Yield a}) -> List a
collect0 body = handle body () with
  return u -> Nil
  yield x k -> x :: k ()
idf : {a : Type} -> a -> a
idf x = x
len : String -> Int
len s = stringByteLength s
ln : {a : Type} -> List a -> Int
ln Nil = 0
ln (x :: xs) = 1 + ln xs
'''
I, S = ('I',), ('S',)
class Ctx:
    def __init__(s, K, reps, named, env, effs, all_, uns):
        s.K, s.reps, s.named, s.env, s.effs, s.row, s.uns = K, reps, named, env, effs, all_, uns; s.done = set()
    def but(s, **k):
        c = Ctx(s.K, s.reps, s.named, s.env, s.effs, s.row, s.uns); c.done = s.done
        for a, b in k.items(): setattr(c, a, b)
        return c
def norm(t, K):
    if t[0] == 'V': return norm(K[t[1]], K) if t[1] in K else t
    return (t[0],) + tuple(norm(x, K) for x in t[1:])
def vsof(t): return {t[1]} if t[0] == 'V' else set().union(*[vsof(x) for x in t[1:]]) if len(t) > 1 else set()
class G:
    def __init__(g, R): g.R, g.n = R, 0
    def new(g, p): g.n += 1; return f"{p}{g.n}"
    def closed(g, d): 
        k = g.R.choice('IS' if d <= 0 else 'ISLP')
        return (k,) if k in 'IS' else (k, g.closed(d - 1)) if k == 'L' else (k, g.closed(d - 1), g.closed(d - 1))
    # a name for a type, in what is named; None if there is none
    def nm(g, c, t, d=0):
        t = norm(t, c.K); R = g.R
        al = [v for v in c.named if norm(('V', v), c.K) == t]
        k = t[0]
        if al and (k == 'V' or R.random() < .5): return R.choice(al)
        if k == 'V': return None
        if k == 'I': return 'Int'
        if k == 'S': return 'String'
        xs = [g.nm(c, x) for x in t[1:]]
        if None in xs: return R.choice(al) if al else None
        return f"(List {xs[0]})" if k == 'L' else f"({xs[0]}, {xs[1]})"
    def rep(g, c, t):
        t = norm(t, c.K); R = g.R
        al = [r for v, r in c.reps if norm(('V', v), c.K) == t]
        if al and (t[0] == 'V' or R.random() < .4): return R.choice(al)
        if t[0] == 'V': raise KeyError(t)
        if t[0] in 'IS': return 'R' + t[0]
        return f"(R{t[0]} " + ' '.join(g.rep(c, x) for x in t[1:]) + ')'
    def anyty(g, c, d=1):
        R = g.R; vs = [v for v, _ in c.reps]
        if vs and R.random() < .6: t = ('V', R.choice(vs))
        else: t = g.closed(0)
        if d > 0 and R.random() < .35: t = R.choice([('L', t), ('P', t, I), ('P', S, t)])
        return norm(t, c.K)
    def bad(g, c, t): return g.anyty(c, 1) if g.R.random() < BAD else t
    def ann(g, c, t, s):
        n = g.nm(c, t); return f"({s} : {n})" if n else None
    def ex(g, c, t, d):
        R = g.R; t = norm(t, c.K); k = t[0]
        vs = [x for x, u in c.env if norm(u, c.K) == t]
        if d <= 0:
            if vs and R.random() < .8: return R.choice(vs)
            return g.lit(c, t)
        if vs and R.random() < .25: return R.choice(vs)
        for _ in range(8):
            o = g.one(c, t, d)
            if o: return o
        return g.ex(c, t, 0)
    def lit(g, c, t):
        R = g.R; k = t[0]
        if k == 'I': return str(R.randint(0, 99))
        if k == 'S': return R.choice(['"a"', '"bc"', '""'])
        return f"(dflt {g.rep(c, t)})"
    def one(g, c, t, d):
        R = g.R; k = t[0]; w = R.random(); e = lambda t, q=1: g.ex(c, t, d - q)
        if w < .16:
            if k == 'I': return R.choice([lambda: f"({e(I)} + {e(I)})", lambda: f"(len {e(S)})", lambda: f"(ln {e(('L', g.anyty(c, 0)))})"])()
            if k == 'S': return R.choice([lambda: f"({e(S)} ++ {e(S)})", lambda: (lambda u: f"(sh {g.rep(c, u)} {e(u)})")(g.anyty(c))])()
            if k == 'L': return R.choice([lambda: f"({e(t[1])} :: {e(t)})", lambda: g.ann(c, t, "Nil")])()
            if k == 'P': return f"({e(t[1])}, {e(t[2])})"
            return f"(idf {e(t)})"
        if w < .24 and 'Tick' in c.effs and k == 'I': return "(tick ())"
        if w < .34 and 'Exn' in c.effs:
            u = g.bad(c, c.effs['Exn']); n = g.nm(c, t)
            return f"(throw {e(u)} : {n})" if n else f"(idf (throw {e(u)}))" if 0 else None
        if w < .44 and 'State' in c.effs:
            st = c.effs['State']
            if R.random() < .5 and norm(st, c.K) == t: return "(get ())"
            u = g.bad(c, st); x = g.new('_w')
            return f"(let {x} = put {e(u)} in {e(t)})"
        if w < .52 and 'Yield' in c.effs:
            u = g.bad(c, c.effs['Yield']); x = g.new('_w')
            return f"(let {x} = yield {e(u)} in {e(t)})"
        if w < .56 and 'Say' in c.effs:
            u = g.bad(c, c.effs['Say']); x = g.new('_w')
            return f"(let {x} = say {e(u)} in {e(t)})"
        if w < .58 and 'Tick2' in c.effs and k == 'I': return "(tick2 ())"
        if w < .76: return g.case(c, t, d)
        if w < .80:  # a function made here
            u = g.anyty(c); n = g.nm(c, u); x, f = g.new('z'), g.new('g')
            if not n: return None
            body = g.ex(c.but(env=c.env + [(x, u)]), t, d - 1)
            return f"(let {f} = \\({x} : [] {n}) -> {g.ann(c, t, body) or body} in {f} {g.ex(c.but(effs={}, uns=[]), u, 1)})"
        if w < .86:  # a closure made in an alternative, called outside
            n = g.nm(c, t); row = g.rowstr(c)
            if not n or not row: return None
            c2 = c.but(uns=c.uns)
            alts = g.alts(c, lambda c3: f"\\(u : ()) -> {g.ex(c3, t, d - 1)}")
            if not alts: return None
            f = g.new('h')
            return f"(let {f} = ({alts} : () -> {n} ! {row}) in {f} ())"
        if w < .97:  # a handler here
            h = R.choice(['Exn', 'Exn2', 'State', 'Yield'])
            base = h.rstrip('2'); u = g.anyty(c); cl = '0' if h != 'Exn2' and R.random() < .95 else ''; eff = {} if cl else dict(c.effs); eff[base] = u; c2 = c.but(effs=eff, row=None, uns=[q for q in c.uns if not cl or q[0] != 'ef'])
            un, tn = g.nm(c, u), g.nm(c, t); x, y = g.new('e'), g.new('o')
            if base == 'Yield':
                body = g.ex(c2, I, d - 1); l = g.new('l')
                if not un: return None
                return f"(case (collect{cl} {('{' + un + '}') if cl and un else ''} (\\(u : ()) -> (let _q = ({body} : Int) in yield {g.ex(c2, u, 0)})) : List {un}) of {{ Nil -> {e(t, 2)}; {x} :: {l} -> {g.ex(c.but(env=c.env + [(x, u), (l, ('L', u))]), t, d - 2)} }})"
            if base == 'State':
                if not (un and tn): return None
                return f"(case (runState{cl} {('{' + un + '} {' + tn + '}') if cl else ''} {e(u, 2)} (\\(u : ()) -> {g.ex(c2, t, d - 1)}) : ({tn}, {un})) of ({x}, {y}) -> {g.ex(c.but(env=c.env + [(x, t), (y, u)]), t, d - 2)})"
            if h == 'Exn':
                if not (un and tn): return None
                return f"(case (toR{cl} {('{' + un + '} {' + tn + '}') if cl else ''} (\\(u : ()) -> {g.ex(c2, t, d - 1)}) : Result {un} {tn}) of {{ Ok {y} -> {y}; Err {x} -> {g.ex(c.but(env=c.env + [(x, u)]), t, d - 2)} }})"
            if not (un and tn): return None
            thr = g.ex(c2, u, 1)
            return f"(handle (if {R.choice(['True', 'False'])} then (throw ({thr} : {un}) : {tn}) else {g.ex(c2, t, d - 1)}) with {{ throw {x} {y} -> {g.ex(c.but(env=c.env + [(x, u)]), t, d - 2)} }})"
        return f"(if {R.choice(['True', 'False', '1 < 2', 'len (' + e(S, 2) + ') < 2'])} then {e(t)} else {e(t)})"
    def rowstr(g, c):
        if c.row is None: return None
        return c.row
    def case(g, c, t, d):
        n = g.nm(c, t)
        s = g.alts(c, lambda c2: g.ex(c2, t, d - 1))
        return s and (f"({s} : {n})" if n else None)
    # (case .. of ..), each alternative made by `mk` knowing what it says
    def alts(g, c, mk):
        R = g.R; w = R.random()
        free = [(v, r) for v, r in c.reps if norm(('V', v), c.K) == ('V', v) and r not in c.done]
        if c.uns and w < .35:
            i = R.randrange(len(c.uns)); kind, x, info = c.uns[i]; rest = c.uns[:i] + c.uns[i + 1:]; c1 = c.but(uns=rest)
            if kind == 'pack':
                v, r, y = g.new('t'), g.new('r'), g.new('x')
                return f"(case {x} of {{ Mk {r} {y} -> {mk(c1.but(reps=c.reps + [(v, r)], env=c.env + [(y, ('V', v))]))} }})"
            if kind == 'eq':
                a, b = info; na, nb = norm(a, c.K), norm(b, c.K)
                if na == nb: return f"(case {x} of {{ Refl -> {mk(c1)} }})"
                if na[0] != 'V' and nb[0] != 'V' : return None
                if na[0] != 'V' or (nb[0] == 'V' and nb[1] > na[1]): na, nb = nb, na
                if na[1] in vsof(nb): return None
                return f"(case {x} of {{ Refl -> {mk(c1.but(K={**c.K, na[1]: nb}))} }})"
            if kind == 'ef':
                r, v = g.new('r'), g.new('t'); e1 = {**c.effs, 'Tick2': True}; e2 = {**c.effs, 'Say': ('V', v)}
                a = [f"EN -> {mk(c1.but(effs=e1))}", f"EY {r} -> {mk(c1.but(effs=e2, reps=c.reps + [(v, r)]))}"]
                R.shuffle(a)
                if R.random() < .3: a[1] = f"_ -> {mk(c1)}"
                return f"(case {x} of {{ {'; '.join(a)} }})"
        if free:
            v, r = R.choice(free); ks = [k for k in 'ISLP' if R.random() < .55] or ['L']; R.shuffle(ks); out = []
            for k in ks:
                new = [(g.new('t'), g.new('r')) for _ in range({'L': 1, 'P': 2}.get(k, 0))]
                if new and R.random() < .3:  # one level more
                    q = R.choice('IS'); w0 = new[0]; K = {**c.K, v: (k,) + tuple(('V', a) for a, _ in new), w0[0]: (q,)}
                    out.append(f"R{k} R{q}{''.join(' ' + b for _, b in new[1:])} -> {mk(c.but(K=K, reps=c.reps + new[1:]))}")
                else:
                    K = {**c.K, v: (k,) + tuple(('V', a) for a, _ in new)}
                    out.append(f"R{k}{''.join(' ' + b for _, b in new)} -> {mk(c.but(K=K, reps=c.reps + new))}")
            out.append(f"_ -> {mk(c.but(done=c.done | {r}))}")
            return f"(case {r} of {{ {'; '.join(out)} }})"
        return None
def prog(R):
    g = G(R); out = [PRE]; uses = []
    for fn in range(R.randint(1, 2)):
        f = f"f{fn}"; shape = R.choice(['none', 'eq', 'eql', 'eql2']); ef = R.random() < .35; pk = R.random() < .5
        c0 = Ctx({}, [('a', 'ra'), ('b', 'rb')], ['a', 'b'], [], {}, None, [])
        ty = lambda: R.choice([('V', 'a'), ('V', 'b'), ('L', ('V', 'a')), ('P', ('V', 'a'), ('V', 'b')), I, S, ('L', I)])
        effs = {}
        for e in ('Exn', 'State', 'Yield'):
            if R.random() < (.8 if e == 'Exn' else .45): effs[e] = ty()
        if R.random() < .4: effs['Tick'] = True
        tn = lambda t: g.nm(c0, t); row = [f"{e} {tn(t)}" if t is not True else e for e, t in effs.items()]
        R.shuffle(row); rs = "{" + ', '.join(row) + (" | e" if ef else "") + "}"
        if not row: rs = "e" if ef else "{Tick}"; effs = effs if ef else {'Tick': True}
        res = ty(); uns = []; args = ["Rep a", "Rep b"]; ps = ["ra", "rb"]
        if shape != 'none':
            q = {'eq': (('V', 'a'), ('V', 'b')), 'eql': (('V', 'b'), ('L', ('V', 'a'))), 'eql2': (('P', ('V', 'a'), I), ('V', 'b'))}[shape]
            args.append(f"Eq {tn(q[0])} {tn(q[1])}"); ps.append("q"); uns.append(('eq', 'q', q))
        if ef: args.append("Ef e"); ps.append("ef"); uns.append(('ef', 'ef', None))
        if pk: args.append("Pack"); ps.append("pk"); uns.append(('pack', 'pk', None))
        env = [('x', ('V', 'a')), ('y', ('V', 'b'))]
        args += ["(x : [] a)", "(y : [] b)"]; ps += ["x", "y"]
        c = Ctx({}, [('a', 'ra'), ('b', 'rb')], ['a', 'b'], env, effs, rs, uns)
        out.append(f"{f} : {{a b : Type}} -> {' -> '.join(args)} -> {tn(res)} ! {rs}")
        bi = "{e} {a} {b}" if ef else "{a} {b}"
        if R.random() < .4:  # equations
            p = R.choice(['RI', 'RS', 'RL', 'RP']); new = [(g.new('t'), g.new('r')) for _ in range({'RL': 1, 'RP': 2}.get(p, 0))]
            K = {'a': (p[1],) + tuple(('V', v) for v, _ in new)}
            q2 = [bi] + [x for x in ps]; q2[1] = p if not new else f"({p} {' '.join(r for _, r in new)})"
            c1 = c.but(K=K, reps=[('b', 'rb')] + new); c = c.but(done={'ra'}, uns=[q for q in uns if q[0] != 'eq'])
            if not (shape == 'eql2' and 0): out.append(f"{f} {' '.join(q2)} = {g.ex(c1, res, R.randint(2, 4))}")
        out.append(f"{f} {bi} {' '.join(ps)} = {g.ex(c, res, R.randint(3, 5))}")
        for _ in range(3):
            a = g.closed(1); b = {'none': None, 'eq': a, 'eql': ('L', a), 'eql2': ('P', a, I)}[shape] or g.closed(1)
            cl = Ctx({}, [], [], [], {}, None, [])
            inst = lambda t: norm(t, {'a': a, 'b': b}); r = lambda t: g.rep(cl, t)
            for e in ([R.choice(['EN', 'EY'])] if ef else [None]):
                et = g.closed(0); av = [r(a), r(b)] + (["Refl"] if shape != 'none' else []) + ([] if not ef else [e if e == 'EN' else f"(EY {r(et)})"]) + ([f"(Mk {r(p)} (dflt {r(p)}))" for p in [g.closed(1)]] if pk else []) + [f"(dflt {r(a)})", f"(dflt {r(b)})"]
                s = f"sh {r(inst(res))} ({f} {' '.join(av)})"
                for q, t in effs.items():
                    if q == 'Tick': s = f"ticks (\\(u : ()) -> {s})"
                    if q == 'Exn': s = f"(case toR (\\(u : ()) -> {s}) of {{ Ok o -> o; Err e -> \"!\" ++ sh {r(inst(t))} e }})"
                    if q == 'State': s = f"(case runState (dflt {r(inst(t))}) (\\(u : ()) -> {s}) of (o, st) -> o ++ \"|\" ++ sh {r(inst(t))} st)"
                    if q == 'Yield': s = f"sh (RL {r(inst(t))}) (collect (\\(u : ()) -> (let w = {s} in ())))"
                if e == 'EN': s = f"tick2s (\\(u : ()) -> {s})"
                if e == 'EY': s = f"says {r(et)} (\\(u : ()) -> {s})"
                uses.append(s)
    out.append("(" + ",\n ".join(uses) + ")")
    return "\n".join(out) + "\n"
os.makedirs(OUT, exist_ok=True)
for i in range(N): open(f"{OUT}/{NAME}{i:04d}.idl", "w", newline="\n").write(prog(random.Random(SEED * 100003 + i)))
