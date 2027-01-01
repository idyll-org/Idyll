//! Natural numbers at run time, as numbers.
//!
//! A type of natural numbers is a data type made like Std's `Nat`: one
//! constructor with no fields, its zero, and one whose one field is the type
//! itself, its successor (see `CtorInfo::nat`). Built as data, `1000` is a
//! thousand cells, and adding two of them builds one cell for each unit of
//! the first. So at run time a value of such a type is none of its
//! constructors but the number it counts, as a runtime's own integer that
//! grows without limit (a `ptr` to one, which the runtimes hold in a word
//! while it is small): the zero is `toBig(0)`, a successor `add(n, 1)`, and a
//! `case` on one asks whether it is `0`, giving the successor's field as
//! `sub(n, 1)`. What a program means is what it was: only how its numbers
//! are held is different, and so how long they take.
//!
//! That alone makes matching and building cost what they cost on an `Int`,
//! but a function that recurses down a number still takes as many steps as
//! the number is large: Std's `plus` would count `n + m` out one successor at
//! a time. So a recursive function whose case tree is seen to be one of two
//! shapes is made to take one step, its body kept as a `def` beside it, its
//! *base*, which it calls once with its arguments made small enough that the
//! base takes no step more. Nothing is trusted: a function that does
//! anything else runs as it is written, a step for each successor.
//!
//! The shapes are `idyllic_typecheck::counting`'s, which checking uses too.

use super::*;
pub(super) use idyllic_typecheck::counting::{Fast, Step};
use idyllic_typecheck::counting::{self, Asked};
use std::cell::RefCell;

/// The recursive definitions of the program that need not count (see
/// [`counting`]), by their uniques, each with how many arguments it takes.
pub(super) fn recognised(tc: &TypeCheckResult, live: &HashSet<usize>) -> HashMap<usize, (usize, Fast)> {
    let defs: HashMap<usize, &RecDef> = tc.rec_defs.iter().filter(|d| !d.local).map(|d| (d.unique, d)).collect();
    let nat = |c: usize| tc.ctors.get(&c).filter(|i| i.nat).map(|i| (i.data, i.fields == 1));
    let plus = RefCell::new(HashMap::<usize, bool>::new());
    let mut out = HashMap::new();
    let mut live: Vec<usize> = defs.keys().copied().filter(|u| live.contains(u)).collect();
    live.sort_unstable();
    for u in live {
        let d = defs[&u];
        let Some((arity, body)) = params(tc, &d.core) else { continue };
        let lvl = d.lvl;
        let int_add = |i: usize| {
            let at = (lvl + arity + 1).checked_sub(1 + i);
            at.and_then(|at| at.checked_sub(Builtin::ALL.len())).and_then(|p| Prim::ALL.get(p).copied()) == Some(Prim::IntAdd)
        };
        let is_plus = |p: usize| addition(tc, &defs, &plus, p);
        let asked = Asked { nat: &nat, plus: &is_plus, int_add: &int_add };
        if let Some(f) = counting::recognise(u, arity, body, &asked) {
            out.insert(u, (arity, f));
        }
    }
    out
}

/// Whether the definition `u` is an addition of natural numbers, as worked
/// out (and not while it is being worked out: an addition is no function of
/// itself).
fn addition(tc: &TypeCheckResult, defs: &HashMap<usize, &RecDef>, known: &RefCell<HashMap<usize, bool>>, u: usize) -> bool {
    if let Some(k) = known.borrow().get(&u) {
        return *k;
    }
    known.borrow_mut().insert(u, false);
    let nat = |c: usize| tc.ctors.get(&c).filter(|i| i.nat).map(|i| (i.data, i.fields == 1));
    let yes = defs.get(&u).and_then(|d| params(tc, &d.core)).is_some_and(|(arity, body)| {
        let no = |_: usize| false;
        let asked = Asked { nat: &nat, plus: &no, int_add: &no };
        counting::is_addition(u, arity, body, &asked)
    });
    known.borrow_mut().insert(u, yes);
    yes
}

/// A definition's parameters, if each is a natural number that is there at
/// run time: how many, and the case tree under them.
fn params<'c>(tc: &TypeCheckResult, c: &'c Rc<Core>) -> Option<(usize, &'c Rc<Core>)> {
    let mut at = c;
    let mut n = 0;
    loop {
        match &**at {
            Core::Runtime(Note::Binds { grade, ty }, inner) if matches!(&**inner, Core::Lam(..)) => {
                if grade.is_some_and(|g| g == Grade::ZERO) {
                    return None;
                }
                let Some(Core::Opaque(d, _)) = ty.as_deref() else { return None };
                if !tc.ctors.values().any(|i| i.data == *d && i.nat) {
                    return None;
                }
                let Core::Lam(_, body) = &**inner else { return None };
                at = body;
                n += 1;
            }
            Core::Runtime(_, inner) => at = inner,
            _ => break,
        }
    }
    Some((n, at))
}

/// The program with every type of natural numbers held as a number (see the
/// module's documentation): `zeros` and `succs` are their constructors, and
/// `fast` the definitions that need not count. `fresh` is above the number
/// of every name the lowering made.
pub(super) fn counted(mut p: Program, zeros: &HashSet<Symbol>, succs: &HashSet<Symbol>, fast: &HashMap<Symbol, (usize, Fast)>, fresh: usize) -> Program {
    if zeros.is_empty() {
        return p;
    }
    let mut r = Rewrite { zeros, succs, fresh, zero: None, package: p.entry.as_ref().map_or_else(String::new, |e| e.package.clone()) };
    // the definitions that need not count, each with its base beside it
    let mut defs = Vec::new();
    for d in std::mem::take(&mut p.defs) {
        match fast.get(&d.symbol) {
            Some(&(arity, how)) if d.params.len() == arity && d.params.iter().all(|b| b.rep == Rep::Ptr) && d.conts.len() == 1 && d.rep_vars.is_empty() => {
                // (its own names: a name is bound once in a program)
                let params: Vec<Binder> = d.params.iter().map(|b| Binder { name: r.name("x"), rep: b.rep.clone() }).collect();
                let conts = vec![r.name("k")];
                let base = Def { symbol: base_of(&d.symbol), ..d.clone() };
                let one = Def { params, conts, ..d };
                let body = r.fast(&base.symbol, &one, how);
                defs.push(Def { body, ..one });
                defs.push(base);
            }
            _ => defs.push(d),
        }
    }
    for d in &mut defs {
        d.body = r.statement(std::mem::replace(&mut d.body, Statement::Error(String::new())));
    }
    for v in &mut p.vals {
        v.body = r.statement(std::mem::replace(&mut v.body, Statement::Error(String::new())));
    }
    p.defs = defs;
    if let Some(zero) = r.zero.take() {
        let z = r.name("z");
        // (computed first: anything may use it)
        p.vals.insert(0, Val { symbol: zero, rep: Rep::Ptr, body: Statement::Prim("toBig".into(), vec![Producer::Int(0)], vec![Consumer::MuTilde(Binder { name: z.clone(), rep: Rep::Ptr }, Box::new(Statement::Cut(Producer::Var(z), Consumer::Halt)))]) });
    }
    // (no value of them is data now)
    p.datas.retain(|d| !d.ctors.iter().any(|(c, _)| zeros.contains(&d.symbol.child(c)) || succs.contains(&d.symbol.child(c))));
    p
}

/// The symbol of a definition's base: its body as written.
fn base_of(s: &Symbol) -> Symbol {
    s.child("#counted")
}

struct Rewrite<'a> {
    zeros: &'a HashSet<Symbol>,
    succs: &'a HashSet<Symbol>,
    fresh: usize,
    /// the value every zero is, once one is met
    zero: Option<Symbol>,
    package: String,
}

fn prim(op: &str, args: Vec<Producer>, x: Binder, then: Statement) -> Statement {
    Statement::Prim(op.into(), args, vec![Consumer::MuTilde(x, Box::new(then))])
}

fn ptr(name: &str) -> Binder {
    Binder { name: name.to_string(), rep: Rep::Ptr }
}

impl Rewrite<'_> {
    fn name(&mut self, hint: &str) -> String {
        self.fresh += 1;
        format!("{hint}_{}", self.fresh)
    }

    fn zero(&mut self) -> Producer {
        let s = self.zero.get_or_insert_with(|| Symbol::idyll(&self.package, "#nat.zero")).clone();
        Producer::Val(s)
    }

    /// The body of a definition that need not count, `d`, whose base is
    /// `base`.
    fn fast(&mut self, base: &Symbol, d: &Def, how: Fast) -> Statement {
        let arg = |i: usize| Producer::Var(d.params[i].name.clone());
        let k = Consumer::Var(d.conts[0].clone());
        match how {
            Fast::Down { split, step } => {
                let n = arg(split);
                let args: Vec<Producer> = (0..d.params.len()).map(|i| if i == split { self.zero() } else { arg(i) }).collect();
                let r = self.name("r");
                let (rep, then) = match step {
                    Step::Succ(0) => return Statement::Call(base.clone(), args, vec![k]),
                    Step::Succ(c) => (Rep::Ptr, self.times_added(n, Producer::Int(c as i64), Producer::Var(r.clone()), k)),
                    Step::Plus(j) => (Rep::Ptr, self.times_added(n, arg(j), Producer::Var(r.clone()), k)),
                    Step::Int(c) => {
                        let (t, u) = (self.name("t"), self.name("u"));
                        let add = Statement::Prim("add".into(), vec![Producer::Var(r.clone()), Producer::Var(u.clone())], vec![k]);
                        let mul = prim("mul", vec![Producer::Var(t.clone()), Producer::Int(c)], Binder { name: u, rep: Rep::I64 }, add);
                        (Rep::I64, prim("toInt", vec![n], Binder { name: t, rep: Rep::I64 }, mul))
                    }
                    Step::Boxed(c) => {
                        let (v, s) = (self.name("v"), self.name("s"));
                        let boxed = Statement::Cut(Producer::Tuple(vec![Producer::Var(s.clone())]), k);
                        let sum = self.times_added(n, Producer::Int(c as i64), Producer::Var(v.clone()), Consumer::MuTilde(ptr(&s), Box::new(boxed)));
                        let open = Consumer::Case(vec![Arm { ctor: None, fields: vec![ptr(&v)], body: sum }]);
                        return Statement::Call(base.clone(), args, vec![open]);
                    }
                };
                Statement::Call(base.clone(), args, vec![Consumer::MuTilde(Binder { name: r, rep }, Box::new(then))])
            }
            Fast::Both { wrap } => {
                let (a, b) = (arg(0), arg(1));
                let (j, m, u1, u2) = (self.name("j"), self.name("m"), self.name("u"), self.name("u"));
                let (c, a2, b2) = (self.name("c"), self.name("a"), self.name("b"));
                let jv = || Consumer::Var(j.clone());
                let unit = |x: &str| Binder { name: x.to_string(), rep: Rep::Unit };
                // the smaller
                let choose = Statement::Prim(
                    "if".into(),
                    vec![Producer::Var(c.clone())],
                    vec![
                        Consumer::MuTilde(unit(&u1), Box::new(Statement::Cut(b.clone(), jv()))),
                        Consumer::MuTilde(unit(&u2), Box::new(Statement::Cut(a.clone(), jv()))),
                    ],
                );
                let smaller = prim("lt", vec![a.clone(), b.clone()], Binder { name: c, rep: Rep::Bool }, choose);
                let call = |k: Consumer| Statement::Call(base.clone(), vec![Producer::Var(a2.clone()), Producer::Var(b2.clone())], vec![k]);
                let then = match wrap {
                    0 => call(k),
                    w => {
                        let r = self.name("r");
                        let added = self.times_added(Producer::Var(m.clone()), Producer::Int(w as i64), Producer::Var(r.clone()), k);
                        call(Consumer::MuTilde(ptr(&r), Box::new(added)))
                    }
                };
                let lowered = prim("sub", vec![a, Producer::Var(m.clone())], ptr(&a2), prim("sub", vec![b, Producer::Var(m.clone())], ptr(&b2), then));
                Statement::Cut(Producer::Mu(j, Box::new(smaller)), Consumer::MuTilde(ptr(&m), Box::new(lowered)))
            }
        }
    }

    /// `n * c + r`, a number each, to `k`; `c` is an `Int` literal or a
    /// number.
    fn times_added(&mut self, n: Producer, c: Producer, r: Producer, k: Consumer) -> Statement {
        let add = |t: Producer| Statement::Prim("add".into(), vec![r.clone(), t], vec![k.clone()]);
        if c == Producer::Int(1) {
            return add(n);
        }
        let t = self.name("t");
        prim("mul", vec![n, c], ptr(&t), add(Producer::Var(t.clone())))
    }

    fn statement(&mut self, s: Statement) -> Statement {
        let mut made = Vec::new();
        let out = match s {
            Statement::Cut(p, c) => {
                let p = self.producer(p, &mut made);
                Statement::Cut(p, self.consumer(c))
            }
            Statement::Call(f, ps, cs) => {
                let ps = ps.into_iter().map(|p| self.producer(p, &mut made)).collect();
                Statement::Call(f, ps, cs.into_iter().map(|c| self.consumer(c)).collect())
            }
            Statement::Prim(op, ps, cs) => {
                let ps = ps.into_iter().map(|p| self.producer(p, &mut made)).collect();
                Statement::Prim(op, ps, cs.into_iter().map(|c| self.consumer(c)).collect())
            }
            Statement::Let(x, p, body) => {
                let p = self.producer(p, &mut made);
                Statement::Let(x, p, Box::new(self.statement(*body)))
            }
            Statement::Handle(h) => {
                let h = *h;
                Statement::Handle(Box::new(Handle {
                    clauses: h.clauses.into_iter().map(|c| Clause { body: self.statement(c.body), ..c }).collect(),
                    ret: (h.ret.0, h.ret.1, self.statement(h.ret.2)),
                    body_cont: h.body_cont,
                    body: self.statement(h.body),
                    cont: self.consumer(h.cont),
                }))
            }
            Statement::Perform(op, ps, c) => {
                let ps = ps.into_iter().map(|p| self.producer(p, &mut made)).collect();
                Statement::Perform(op, ps, self.consumer(c))
            }
            Statement::At(pos, s) => Statement::At(pos, Box::new(self.statement(*s))),
            e @ Statement::Error(_) => e,
        };
        // each successor made before what it is in, the innermost first
        made.into_iter().rev().fold(out, |s, (x, n)| prim("add", vec![n, Producer::Int(1)], ptr(&x), s))
    }

    /// `p`, with each successor in it the variable it is computed into,
    /// named in `made` with what it is the successor of, in the order they
    /// are to be computed.
    fn producer(&mut self, p: Producer, made: &mut Vec<(String, Producer)>) -> Producer {
        match p {
            Producer::Con(c, ps) if self.zeros.contains(&c) && ps.is_empty() => self.zero(),
            Producer::Con(c, mut ps) if self.succs.contains(&c) && ps.len() == 1 => {
                let n = self.producer(ps.remove(0), made);
                let x = self.name("s");
                made.push((x.clone(), n));
                Producer::Var(x)
            }
            Producer::Con(c, ps) => Producer::Con(c, ps.into_iter().map(|p| self.producer(p, made)).collect()),
            Producer::Tuple(ps) => Producer::Tuple(ps.into_iter().map(|p| self.producer(p, made)).collect()),
            Producer::Array(ps) => Producer::Array(ps.into_iter().map(|p| self.producer(p, made)).collect()),
            Producer::Mu(k, s) => Producer::Mu(k, Box::new(self.statement(*s))),
            Producer::Cocase(ms) => Producer::Cocase(ms.into_iter().map(|m| Method { body: self.statement(m.body), ..m }).collect()),
            other => other,
        }
    }

    fn consumer(&mut self, c: Consumer) -> Consumer {
        match c {
            Consumer::Case(arms) if arms.iter().any(|a| a.ctor.as_ref().is_some_and(|c| self.zeros.contains(c) || self.succs.contains(c))) => {
                let mut zero = None;
                let mut succ = None;
                for a in arms {
                    let body = self.statement(a.body);
                    match a.ctor {
                        Some(c) if self.zeros.contains(&c) => zero = Some(body),
                        _ => succ = Some((a.fields.into_iter().next(), body)),
                    }
                }
                let t = self.name("n");
                let none = || Statement::Error("no alternative for this".into());
                let on_succ = match succ {
                    Some((Some(x), body)) => prim("sub", vec![Producer::Var(t.clone()), Producer::Int(1)], x, body),
                    Some((None, body)) => body,
                    None => none(),
                };
                let (b, u1, u2) = (self.name("b"), self.name("u"), self.name("u"));
                let unit = |x: String| Binder { name: x, rep: Rep::Unit };
                let branch = Statement::Prim(
                    "if".into(),
                    vec![Producer::Var(b.clone())],
                    vec![Consumer::MuTilde(unit(u1), Box::new(on_succ)), Consumer::MuTilde(unit(u2), Box::new(zero.unwrap_or_else(none)))],
                );
                let test = prim("eq", vec![Producer::Var(t.clone()), Producer::Int(0)], Binder { name: b, rep: Rep::Bool }, branch);
                Consumer::MuTilde(ptr(&t), Box::new(test))
            }
            Consumer::Case(arms) => Consumer::Case(arms.into_iter().map(|a| Arm { body: self.statement(a.body), ..a }).collect()),
            Consumer::MuTilde(x, s) => Consumer::MuTilde(x, Box::new(self.statement(*s))),
            Consumer::Method(m, ps, cs) => {
                // (what a method is given is values: any successor in it is
                // computed here, where it is)
                let mut made = Vec::new();
                let ps: Vec<Producer> = ps.into_iter().map(|p| self.producer(p, &mut made)).collect();
                let cs: Vec<Consumer> = cs.into_iter().map(|c| self.consumer(c)).collect();
                if made.is_empty() {
                    return Consumer::Method(m, ps, cs);
                }
                let o = self.name("o");
                let call = Statement::Cut(Producer::Var(o.clone()), Consumer::Method(m, ps, cs));
                let s = made.into_iter().rev().fold(call, |s, (x, n)| prim("add", vec![n, Producer::Int(1)], ptr(&x), s));
                Consumer::MuTilde(ptr(&o), Box::new(s))
            }
            other => other,
        }
    }
}
