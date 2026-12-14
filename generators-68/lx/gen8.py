# gen8.py N SEED PREFIX : gen7 with arrays (every native, whole and given part of its arguments), cells, Exn/Yield/State given
# what a match says is a string, erased equalities, dependent pairs; g8/PREFIXnnnn.idl
import random, sys, os, re
import gen7
from gen7 import G, C, B
STD = bool(os.environ.get("STD"))
FX = r'''
effect Exn (e : Type) where
  throw : {a : Type} -> e -> a
effect Yield (t : Type) where
  yield : t -> ()
effect State (s : Type) where
  get : () -> s
  put : s -> ()
toResult : {a b : Type} -> (body : (u : ()) -> b ! Exn a) -> Result a b
toResult body = handle body () with
  return x -> Ok x
  throw e k -> Err e
collect : {a : Type} -> (body : (u : ()) -> () ! Yield a) -> List a
collect body = handle body () with
  return u -> Nil
  yield x k -> x :: k ()
runState : {s a : Type} -> s -> (() -> a ! State s) -> (a, s)
runState s f = (threaded f) s
threaded : {s a : Type} -> (() -> a ! State s) -> (s -> (a, s))
threaded f = handle f () with
  return x -> \s -> (x, s)
  get u k -> \(s : [] s) -> k s s
  put v k -> \s -> k () v
'''.strip()
SX = '''use Std.Exn (Exn, throw, toResult)
use Std.Yield (Yield, yield, collect)
use Std.State (State, get, put, runState)
use Std.Collections.MArray as MA
use Std.St as St'''
XT = r'''
Of : Bool -> Type
Of True = String
Of False = Int
data Sg where
  Sg : (b : Bool) -> Of b -> Sg
unS : Sg -> String
unS (Sg.Sg True s) = s
unS (Sg.Sg False n) = "${n}"
unI : Sg -> Int
unI (Sg.Sg True s) = stringByteLength s
unI (Sg.Sg False n) = n
data Dyn : Type 1 where
  Dyn : {a : Type} -> Rep a -> a -> Dyn
dy : Dyn -> Int
dy (Dyn.Dyn r x) = sz r x
thrS : String -> Int ! Exn String
thrS s = throw s
a1 : {a : Type} -> a -> Array a
a1 x = #[x;]
a2 : {a : Type} -> (xs : [] Array a) -> (x : [] a) -> Array a
a2 xs x = arraySet (arrayPush xs x) 0 x
'''.strip()
class H(G):
    banned = set()
    def fr(s, K): return [v for v in s.vs if s.no(v, K) == v and not K.get("#" + v) and v not in s.banned]
    def rty(s, vs, d=1):
        if d > 0 and s.r.random() < .12: return ('A', s.rty(vs, d - 1))
        return super().rty(vs, d)
    def ts(s, t):
        if isinstance(t, tuple) and t[0] == 'A': return f"(Array {s.ts(t[1])})"
        return super().ts(t)
    def leaf(s, t, env, K):
        if isinstance(t, tuple) and t[0] == 'A':
            x = s.leaf(t[1], env, K); return s.r.choice([f"#[{x};]", f"#[{x}; {s.leaf(t[1], env, K)}]", f"(a1 {x})"])
        return super().leaf(t, env, K)
    def arr(s, u, env, K, d):
        r = s.r; U = s.ts(s.alias(u, K, s.vs)); x = lambda: s.e(u, env, K, d - 1); n = lambda: r.randint(0, 2)
        if d <= 0: return s.leaf(('A', s.no(u, K)), env, K)
        q = lambda: s.arr(u, env, K, d - 1)
        k = r.randrange(16 if STD else 14)
        if k == 0: return f"#[{x()}; {x()}]"
        if k == 1: return f"(arraySet {{{U}}} {q()} {n()} {x()})"
        if k == 2: return f"(arrayPush {{{U}}} {q()} {x()})"
        if k == 3: return f"(arrayPop {{{U}}} (arrayPush {q()} {x()}))"
        if k == 4: return f"(arraySlice {{{U}}} {q()} 0 {r.randint(1, 3)})"
        if k == 5: return f"(arrayConcat {{{U}}} {q()} {q()})"
        if k == 6: return f"(arrayFromList {{{U}}} ({x()} :: {s.e(('L', u), env, K, d - 1)}))"
        if k == 7: return f"(app {{{U}}} {{Array {U}}} (arrayPush {{{U}}} {q()}) {x()})"
        if k == 8: return f"(app {{{U}}} {{Array {U}}} (arraySet {q()} {n()}) {x()})"
        if k == 9: return f"(app {{Array {U}}} {{Array {U}}} (arrayConcat {q()}) {q()})"
        if k == 10: return f"(a2 {{{U}}} {q()} {x()})"
        if k == 11: return f"(a1 {{{U}}} {x()})"
        if k == 12: return f"(app {{{U}}} {{Array {U}}} a1 {x()})"
        if k == 13: return f"(arrayFromList (arrayToList {{{U}}} {q()}))"
        if k == 14: return f"(MA.freeze (MA.write (MA.new {{{U}}} {r.randint(1, 3)} {x()}) {n()} {x()}))"
        if k == 15: return f"(MA.freeze (MA.modify (MA.thaw {{{U}}} {q()}) {n()} (\\(z : [] {U}) -> {x()})))"
    def e0(s, t, env, K, d): return G.e(s, t, env, K, d)
    def bind(s, v, u, t, val, env, K, d): return f"((\\({v} : [] {s.ts(u)}) -> {s.ann(t, env + [(v, u)], K, d - 1, s.vs)}) {val})"
    def e(s, t, env, K, d):
        r = s.r
        if d <= 0 or r.random() > float(os.environ.get("MINE", ".35")):
            q0 = s.eqs; bad = lambda p, w: K.get("#" + str(p)) and w in C
            s.eqs = [q for q in q0 if not (bad(s.no(q[1], K), s.no(q[2], K)) or bad(s.no(q[2], K), s.no(q[1], K)) or s.no(q[1], K) in s.banned or s.no(q[2], K) in s.banned)]
            try: return s.e0(t, env, K, d)
            finally: s.eqs = q0
        nt = s.no(t, K); vs = s.vs; k = r.randrange(12); T = s.ts(s.alias(t, K, vs))
        free = s.fr(K)
        if k <= 2:
            if r.random() < .25: return f"(app (arrayGetOr {{{T}}} {s.e(t, env, K, d - 1)} {s.arr(t, env, K, d - 1)}) {r.randint(0, 3)})"
            return f"(arrayGetOr {{{T}}} {s.e(t, env, K, d - 1)} {s.arr(t, env, K, d - 1)} {r.randint(0, 3)})"
        if k == 3: return f"(hd {s.e(t, env, K, d - 1)} (arrayToList {{{T}}} {s.arr(t, env, K, d - 1)}))"
        if k in (4, 5):  # throw what a match says is a U, in a body that is of every type
            u = r.choice(['String', ('L', 'Int'), ('A', 'String'), 'Int']) if r.random() < .7 else s.rty(vs); v = s.nm(); U = s.ts(u)
            hs = [(v_, a) for v_, a in env if a in free]
            if hs and r.random() < .7:
                x, a = r.choice(hs); c = r.choice(B); K2 = {**K, a: c}; u = c; U = c
                y = x if r.random() < .6 else s.e(c, env, K2, d - 1)
                th = f"throw {{{U}}} {{{T}}} {y}"
                if r.random() < .3 and c == 'String': th = f"(let _ = thrS {y} in {s.leaf(nt, env, K)})"
                body = f"((case r_{a} of {{ {C[c]} -> {th}; o -> {s.e(t, env, {**K, '#' + a: 1}, d - 1)} }}) : {T})"
            else: body = f"(if {s.e('Bool', env, K, 0)} then throw {{{U}}} {{{T}}} {s.e(u, env, K, d - 1)} else {s.e(t, env, K, d - 2)})"
            if "toResult" in body or "collect" in body or "runState" in body or "rnc" in body: return super().e(t, env, K, d)
            return f"(case toResult {{{U}}} {{{T}}} (\\(z : ()) -> {body}) of {{ Ok {v}o -> {v}o; Err {v} -> {s.e(t, env + [(v, u)], K, d - 1)} }})"
        if k in (6, 7):
            hs = [(v_, a) for v_, a in env if a in free]
            if hs and r.random() < .6:
                x, a = r.choice(hs); u = c = r.choice(B); K2 = {**K, a: c}
                body = f"(case r_{a} of {{ {C[c]} -> (let _ = yield {{{c}}} {x} in yield {{{c}}} {s.leaf(c, env, K2)}); o -> yield {{{c}}} {s.leaf(c, env, K)} }})"
            else:
                u = t if r.random() < .5 else s.rty(vs); U = s.ts(s.alias(u, K, vs))
                a, b = s.e(u, env, K, d - 2), s.e(u, env, K, 0)
                if re.search("collect|toResult|runState|rnc", a): a = b
                body = f"(let _ = yield {{{U}}} {a} in yield {{{U}}} {b})"
            v = s.nm(); return s.bind(v, ('L', u), t, f"(collect {{{s.ts(u)}}} (\\(z : ()) -> {body}))", env, K, d)
        if k in (8, 9):
            hs = [(v_, a) for v_, a in env if a in free]; v = s.nm()
            if hs and r.random() < .6:
                x, a = r.choice(hs); u = c = r.choice(B); K2 = {**K, a: c}
                body = f"(case r_{a} of {{ {C[c]} -> (let _ = put {{{c}}} {x} in get {{{c}}} ()); o -> get {{{c}}} () }})"
            else:
                u = s.rty(vs); U = s.ts(s.alias(u, K, vs)); a = s.e(u, env, K, d - 2)
                if re.search("collect|toResult|runState|rnc", a): a = s.e(u, env, K, 0)
                body = f"(let _ = put {{{U}}} {a} in get {{{U}}} ())"
            U = s.ts(u); i = s.e(u, env, K, 0)
            return s.bind(v, ('P', u, u), t, f"(runState {{{U}}} {{{U}}} {i} (\\(z : ()) -> {body}))", env, K, d)
        if k == 10 and nt in ('Int', 'String'):
            f = 'unI' if nt == 'Int' else 'unS'
            return f"({f} {s.sg(env, K, d)})" if r.random() < .6 or nt == 'String' else f"(dy (Dyn.Dyn {s.rep(w, K)} {s.e(w, env, K, d - 1)}))" if (w := r.choice(vs + B)) else ''
        if k == 11 and STD: return f"(St.value (St.setRef (St.newRef {{{T}}} {s.e(t, env, K, d - 1)}) {s.e(t, env, K, d - 1)}))"
        return super().e(t, env, K, d)
    def sg(s, env, K, d):
        r = s.r; hs = [(v_, a) for v_, a in env if a in s.fr(K)]
        if hs and r.random() < .7:
            x, a = r.choice(hs); return f"((case r_{a} of {{ RS -> Sg.Sg True {x}; RI -> Sg.Sg False {x}; o -> Sg.Sg False 5 }}) : Sg)"
        return f"(Sg.Sg True {s.e('String', env, K, d - 1)})" if r.random() < .5 else f"(Sg.Sg False {s.e('Int', env, K, d - 1)})"
    def intro(s, t, env, K, d):
        if isinstance(t, tuple) and t[0] == 'A': return s.arr(t[1], env, K, d)
        return super().intro(t, env, K, d)
    def last(s, res, env, rows):
        s.banned = {v for v in s.vs if any(v in q for q in rows)}
        o = super().last(res, env, rows); s.banned = set(); return o
    def prog(s):
        p = super().prog()
        if not os.environ.get("NOER"): p = re.sub(r"\(e1 : \[\] Eq", lambda m: "(e1 : [0] Eq" if s.r.random() < .6 else m.group(0), p, count=0)
        h, t = p[:len(gen7.PRE)], p[len(gen7.PRE):]
        if STD: t = re.sub(r"(collect|runState|toResult) ((\{((?!\} ).)*\} )+)", r"\1 ", t)
        return (SX + "\n" + h if STD else h + "\n" + FX) + "\n" + XT + t
if __name__ == "__main__":
    n, seed, pre = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]; os.makedirs("g8", exist_ok=True)
    for i in range(n):
        g = H(random.Random(seed * 100003 + i)); p = g.prog()
        open(f"g8/{pre}{i:04d}.idl", "w", encoding="utf8", newline="\n").write(p)
