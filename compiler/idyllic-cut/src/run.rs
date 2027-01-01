//! A program of Cut run here, each value knowing how it is held, and each
//! place that takes one saying so too: the part of [`crate::check`] that
//! only running a program tells.
//!
//! A closure's `apply(x; k)` does not say what the closure takes, and an
//! array's elements, a data type's own parameter and a descriptor worked
//! out as the program runs are not in the text at all.  So this runs it as
//! `docs/CUT.md` says it means, and holds every binder, field and operation
//! to what it is declared: a value that is an `i64` where a `str` is said
//! to be stops the run, naming both.  It is for tests, over every program
//! the corpora have: it is slow, and does few of the runtime's operations.

use super::*;
use idyllic_builtins::num::{self, Answer as Gave, NumOp, NumTy, Number};
use idyllic_builtins::{Width, hash, strings};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// What became of a program.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// it ended: its answer, if it has one
    Done(Option<String>),
    /// it exited, with this status
    Exited(i64),
    /// it stopped itself: a division by zero, an `error`
    Stopped(String),
    /// it ran for as long as it was given
    Unfinished,
    /// it uses something of the runtime's that is not here
    Unsupported(String),
    /// something was given where it does not fit
    Wrong(String),
}

/// `p` run, for `fuel` steps at most: what it printed, and how it ended.
///
/// On a stack of its own: a list, or what is still to do, is as deep as it is
/// long, and is let go of one inside the other.
pub fn run(p: &Program, fuel: usize) -> (String, Outcome) {
    std::thread::scope(|s| {
        let run = std::thread::Builder::new().stack_size(1 << 30).spawn_scoped(s, || run_here(p, fuel)).expect("a thread starts");
        run.join().unwrap_or_else(|why| std::panic::resume_unwind(why))
    })
}

fn run_here(p: &Program, fuel: usize) -> (String, Outcome) {
    let mut m = Machine {
        defs: p.defs.iter().map(|d| (&d.symbol, d)).collect(),
        fields: p.datas.iter().flat_map(|d| d.ctors.iter().map(|(k, f)| (d.symbol.child(k), f.as_slice()))).collect(),
        ops: p.effects.iter().flat_map(|e| e.ops.iter().map(|o| (e.symbol.child(&o.name), o))).collect(),
        natives: p.natives.iter().map(|(s, r)| (s, r.as_str())).collect(),
        roles: p.roles.iter().map(|(r, s)| (r.as_str(), s)).collect(),
        vals: HashMap::new(),
        out: String::new(),
        handlers: Vec::new(),
        fuel,
    };
    let end = m.program(p);
    let outcome = match end {
        Ok(v) => Outcome::Done(v.and_then(|v| match v {
            V::Str(s) => Some(s.to_string()),
            _ => None,
        })),
        Err(o) => o,
    };
    (m.out, outcome)
}

/// A value, which says how it is held.
#[derive(Clone)]
enum V<'p> {
    Num(Number),
    /// a big integer, held as a `ptr`: the runtimes' grows without limit,
    /// this one as far as an `i128` goes, and a run that goes past stops,
    /// saying so (see `lower::nats`)
    Big(i128),
    Bool(bool),
    Char(char),
    Unit,
    Str(Rc<str>),
    Desc(Rep),
    Con(Symbol, Rc<Vec<V<'p>>>),
    Tuple(Rc<Vec<V<'p>>>),
    Array(Rc<Vec<V<'p>>>),
    Cell(Rc<RefCell<Vec<V<'p>>>>),
    Object(&'p [Method], Env<'p>),
    /// a resumption: what it goes on with, and the handlers it was under
    Resume(Rc<(K<'p>, Vec<Handler<'p>>)>),
    /// a value in a compact region, and the region
    Compact(Rc<(V<'p>, Rc<RefCell<Region<'p>>>)>),
}

/// What a compact region holds, as far as sizing it goes: every value put
/// in (which keeps each node alive, so an address counted is never reused),
/// the nodes counted, by address, and the slots of Glade's heap they take.
#[derive(Default)]
struct Region<'p> {
    roots: Vec<V<'p>>,
    seen: std::collections::HashSet<usize>,
    slots: usize,
}

/// Slots an object of `len` fields takes on Glade (see `cut_rt::compact`).
fn object_slots(uniform: bool, len: usize) -> usize {
    let header = if uniform || len <= 8 { 2 } else { 2 + (len - 8).div_ceil(16) };
    header + len
}

impl<'p> V<'p> {
    /// `self` put in `region`: refused if it can reach what changes or
    /// runs, and otherwise each node it adds counted once.
    fn compact_into(&self, region: &RefCell<Region<'p>>) -> Result<(), String> {
        let mut r = region.borrow_mut();
        let mut new = std::collections::HashSet::new();
        let mut slots = 0;
        let mut stack = vec![self.clone()];
        while let Some(v) = stack.pop() {
            let mut first = |p: usize| !r.seen.contains(&p) && new.insert(p);
            match &v {
                V::Con(_, fs) | V::Tuple(fs) => {
                    if first(Rc::as_ptr(fs) as usize) {
                        slots += object_slots(false, fs.len());
                        stack.extend(fs.iter().cloned());
                    }
                }
                V::Array(xs) => {
                    if first(Rc::as_ptr(xs) as usize) {
                        slots += object_slots(true, xs.len());
                        stack.extend(xs.iter().cloned());
                    }
                }
                V::Compact(c) => {
                    if first(Rc::as_ptr(c) as *const () as usize) {
                        slots += object_slots(false, 1);
                        stack.push(c.0.clone());
                    }
                }
                V::Cell(_) => return Err(refused("a Ref")),
                V::Object(..) | V::Resume(_) => return Err(refused("a function")),
                // (a big integer as small as this one's is held in a word)
                V::Num(_) | V::Big(_) | V::Bool(_) | V::Char(_) | V::Unit | V::Str(_) | V::Desc(_) => {}
            }
        }
        r.seen.extend(new);
        r.slots += slots;
        r.roots.push(self.clone());
        Ok(())
    }
}

/// Why a value cannot go in a compact region, as the runtimes say it.
fn refused(what: &str) -> String {
    format!("compact: cannot compact {what}; a compact region holds only immutable data")
}

/// What takes a value.
#[derive(Clone)]
enum K<'p> {
    End,
    Then(&'p Consumer, Env<'p>),
    /// the end of a handled body: the innermost handler's `return`
    Handled,
}

#[derive(Clone)]
struct Handler<'p> {
    h: &'p Handle,
    env: Env<'p>,
    k: K<'p>,
}

/// The variables in scope: values, continuations, and the representation
/// each representation variable is.
#[derive(Clone)]
enum Bound<'p> {
    V(V<'p>),
    K(K<'p>),
    Rep(Rep),
}

struct Link<'p>(&'p str, Bound<'p>, Env<'p>);

type Env<'p> = Option<Rc<Link<'p>>>;

fn bound<'a, 'p>(env: &'a Env<'p>, x: &str) -> Option<&'a Bound<'p>> {
    let mut at = env;
    while let Some(l) = at {
        match &l.1 {
            Bound::Rep(_) => {}
            b if l.0 == x => return Some(b),
            _ => {}
        }
        at = &l.2;
    }
    None
}

/// What the representation variable `a` is.
fn bound_rep<'a>(env: &'a Env<'_>, a: &str) -> Option<&'a Rep> {
    let mut at = env;
    while let Some(l) = at {
        match &l.1 {
            Bound::Rep(r) if l.0 == a => return Some(r),
            _ => at = &l.2,
        }
    }
    None
}

fn push<'p>(env: &Env<'p>, x: &'p str, b: Bound<'p>) -> Env<'p> {
    Some(Rc::new(Link(x, b, env.clone())))
}

struct Machine<'p> {
    defs: HashMap<&'p Symbol, &'p Def>,
    fields: HashMap<Symbol, &'p [Rep]>,
    ops: HashMap<Symbol, &'p OpDecl>,
    natives: HashMap<&'p Symbol, &'p str>,
    roles: HashMap<&'p str, &'p Symbol>,
    vals: HashMap<&'p Symbol, V<'p>>,
    out: String,
    handlers: Vec<Handler<'p>>,
    fuel: usize,
}

type Res<T> = Result<T, Outcome>;

fn wrong<T>(what: String) -> Res<T> {
    Err(Outcome::Wrong(what))
}

impl V<'_> {
    fn held(&self) -> Rep {
        match self {
            V::Num(Number::Int(_)) => Rep::I64,
            V::Num(Number::Word(w, _)) => Rep::Word(*w),
            V::Num(Number::Float(_)) => Rep::F64,
            V::Num(Number::Float32(_)) => Rep::F32,
            V::Bool(_) => Rep::Bool,
            V::Char(_) => Rep::Char,
            V::Unit => Rep::Unit,
            V::Str(_) => Rep::Str,
            V::Desc(_) => Rep::Desc,
            _ => Rep::Ptr,
        }
    }

    /// Whether a value may be where `r` is said to be: the same, or a
    /// pointer or a string for `any`, or `()` for what is erased, or whatever
    /// `any` is for `()`, which nothing looks at.
    fn fits(&self, r: &Rep) -> bool {
        match (self.held(), r) {
            (Rep::Unit, _) | (Rep::Ptr | Rep::Str | Rep::Desc, Rep::Unit) => true,
            (Rep::Ptr | Rep::Str, Rep::Any) => true,
            (h, r) => h == *r,
        }
    }
}

impl<'p> Machine<'p> {
    fn program(&mut self, p: &'p Program) -> Res<Option<V<'p>>> {
        for v in &p.vals {
            let got = self.go(&v.body, None)?;
            if !got.fits(&v.rep) {
                return wrong(format!("{} is `{}`, and was given `{}`", v.symbol, v.rep, got.held()));
            }
            self.vals.insert(&v.symbol, got);
        }
        let Some(d) = p.entry.as_ref().and_then(|e| self.defs.get(e).copied()) else { return Ok(None) };
        let env = push(&None, &d.conts[0], Bound::K(K::End));
        let got = self.go(&d.body, env)?;
        if p.answer == Answer::Str && !matches!(got, V::Str(_)) {
            return wrong(format!("the answer is `str`, and was given `{}`", got.held()));
        }
        Ok((p.answer == Answer::Str).then_some(got))
    }

    /// What `r` is here: a representation variable as its descriptor says.
    fn rep(&self, r: &Rep, env: &Env<'p>) -> Res<Rep> {
        match r {
            Rep::Var(a) => bound_rep(env, a).cloned().ok_or_else(|| Outcome::Wrong(format!("'{a} is not bound"))),
            r => Ok(r.clone()),
        }
    }

    fn bind(&self, env: &Env<'p>, b: &'p Binder, v: V<'p>, what: &dyn Fn() -> String) -> Res<Env<'p>> {
        let r = self.rep(&b.rep, env)?;
        if !v.fits(&r) {
            return wrong(format!("`{}` of {} is `{}`{}, and is given `{}`", b.name, what(), b.rep, if r == b.rep { String::new() } else { format!(" (`{r}`)") }, v.held()));
        }
        Ok(push(env, &b.name, Bound::V(v)))
    }

    fn value(&mut self, p: &'p Producer, env: &Env<'p>) -> Res<V<'p>> {
        Ok(match p {
            Producer::Var(x) => match bound(env, x) {
                Some(Bound::V(v)) => v.clone(),
                _ => return wrong(format!("`{x}` is not bound")),
            },
            Producer::Val(s) => match self.vals.get(s) {
                Some(v) => v.clone(),
                None if self.fields.contains_key(s) => V::Con(s.clone(), Rc::new(Vec::new())),
                None => return wrong(format!("{s} is read before it is computed")),
            },
            Producer::Int(n) => V::Num(Number::Int(*n)),
            Producer::Float(x) => V::Num(Number::Float(*x)),
            Producer::Str(s) => V::Str(s.as_str().into()),
            Producer::Char(c) => V::Char(*c),
            Producer::Bool(b) => V::Bool(*b),
            Producer::Unit => V::Unit,
            Producer::Desc(r) => V::Desc(self.rep(r, env)?),
            Producer::Con(k, args) => {
                let args = args.iter().map(|a| self.value(a, env)).collect::<Res<Vec<_>>>()?;
                let Some(fields) = self.fields.get(k).copied() else { return wrong(format!("{k} is no constructor")) };
                if fields.len() != args.len() {
                    return wrong(format!("{k} takes {}, and is given {}", fields.len(), args.len()));
                }
                for (v, r) in args.iter().zip(fields) {
                    if !matches!(r, Rep::Var(_)) && !v.fits(r) {
                        return wrong(format!("a field of {k} is `{r}`, and is given `{}`", v.held()));
                    }
                }
                V::Con(k.clone(), Rc::new(args))
            }
            Producer::Tuple(args) => V::Tuple(Rc::new(args.iter().map(|a| self.value(a, env)).collect::<Res<_>>()?)),
            Producer::Array(args) => V::Array(Rc::new(args.iter().map(|a| self.value(a, env)).collect::<Res<_>>()?)),
            Producer::Mu(..) => return wrong("a computation is where a value is wanted".into()),
            Producer::Cocase(methods) => V::Object(methods, env.clone()),
        })
    }

    fn cont(&self, c: &'p Consumer, env: &Env<'p>) -> Res<K<'p>> {
        match c {
            Consumer::Var(k) => match bound(env, k) {
                Some(Bound::K(k)) => Ok(k.clone()),
                _ => wrong(format!("the continuation `{k}` is not bound")),
            },
            Consumer::Halt => Ok(K::End),
            c => Ok(K::Then(c, env.clone())),
        }
    }

    /// Run `s` to its end.
    fn go(&mut self, s: &'p Statement, env: Env<'p>) -> Res<V<'p>> {
        let mut next = Ok((s, env));
        loop {
            let (s, env) = match next? {
                (s, env) if self.fuel > 0 => (s, env),
                _ => return Err(Outcome::Unfinished),
            };
            self.fuel -= 1;
            let step = self.statement(s, env)?;
            next = match step {
                Step::At(s, env) => Ok((s, env)),
                Step::Give(mut v, mut k) => loop {
                    match self.give(v, k)? {
                        Step::At(s, env) => break Ok((s, env)),
                        Step::Give(v2, k2) => (v, k) = (v2, k2),
                        Step::End(v) => return Ok(v),
                    }
                },
                Step::End(v) => return Ok(v),
            };
        }
    }

    /// `k` given `v`.
    fn give(&mut self, v: V<'p>, k: K<'p>) -> Res<Step<'p>> {
        let (c, env) = match k {
            K::End => return Ok(Step::End(v)),
            K::Handled => {
                let Some(f) = self.handlers.pop() else { return wrong("a handler's end outside it".into()) };
                let (x, j, s) = &f.h.ret;
                let env = self.bind(&f.env, x, v, &|| "what is returned".into())?;
                return Ok(Step::At(s, push(&env, j, Bound::K(f.k))));
            }
            K::Then(c, env) => (c, env),
        };
        match c {
            Consumer::Var(_) | Consumer::Halt => Ok(Step::Give(v, self.cont(c, &env)?)),
            Consumer::MuTilde(x, s) => Ok(Step::At(s, self.bind(&env, x, v, &|| "a binding".into())?)),
            Consumer::Case(arms) => {
                let (ctor, fields) = match &v {
                    V::Con(k, fields) => (Some(k), fields),
                    V::Tuple(fields) => (None, fields),
                    v => return wrong(format!("a `{}` is matched on", v.held())),
                };
                let Some(arm) = arms.iter().find(|a| a.ctor.as_ref() == ctor) else {
                    return wrong(format!("no arm of the case matches{}", ctor.map_or(String::new(), |k| format!(" {k}"))));
                };
                if arm.fields.len() != fields.len() {
                    return wrong("an arm binds another number of fields".into());
                }
                let mut env = env;
                for (b, v) in arm.fields.iter().zip(fields.iter()) {
                    env = self.bind(&env, b, v.clone(), &|| ctor.map_or("a tuple".into(), |k| k.to_string()))?;
                }
                Ok(Step::At(&arm.body, env))
            }
            Consumer::Method(m, args, conts) => {
                let args = args.iter().map(|a| self.value(a, &env)).collect::<Res<Vec<_>>>()?;
                let Some(k) = conts.first() else { return wrong(format!("`{m}` is called with no continuation")) };
                let k = self.cont(k, &env)?;
                self.call(v, m, args, k)
            }
        }
    }

    fn call(&mut self, f: V<'p>, m: &str, mut args: Vec<V<'p>>, k: K<'p>) -> Res<Step<'p>> {
        match f {
            V::Object(methods, env) => {
                let Some(method) = methods.iter().find(|o| o.name == *m) else { return wrong(format!("an object has no `{m}`")) };
                if method.params.len() != args.len() {
                    return wrong(format!("a function takes {} at once, and is given {}", method.params.len(), args.len()));
                }
                let mut env = env;
                for (b, v) in method.params.iter().zip(args) {
                    env = self.bind(&env, b, v, &|| "a function".into())?;
                }
                for j in &method.conts {
                    env = push(&env, j, Bound::K(k.clone()));
                }
                Ok(Step::At(&method.body, env))
            }
            V::Resume(r) => {
                let (Some(v), true) = (args.pop(), args.is_empty()) else { return wrong("a resumption takes one value".into()) };
                let (then, handlers) = &*r;
                let mut handlers = handlers.clone();
                if let Some(h) = handlers.first_mut() {
                    h.k = k;
                }
                self.handlers.extend(handlers);
                Ok(Step::Give(v, then.clone()))
            }
            v => wrong(format!("a `{}` is called", v.held())),
        }
    }

    fn statement(&mut self, s: &'p Statement, env: Env<'p>) -> Res<Step<'p>> {
        match s {
            Statement::At(_, s) => self.statement(s, env),
            Statement::Cut(Producer::Mu(k, s), c) => {
                let to = self.cont(c, &env)?;
                Ok(Step::At(s, push(&env, k, Bound::K(to))))
            }
            Statement::Cut(p, c) => Ok(Step::Give(self.value(p, &env)?, self.cont(c, &env)?)),
            Statement::Let(x, p, s) => {
                let v = self.value(p, &env)?;
                Ok(Step::At(s, self.bind(&env, x, v, &|| "a `let`".into())?))
            }
            Statement::Call(f, args, conts) => {
                let Some(d) = self.defs.get(f).copied() else { return wrong(format!("{f} is not a definition")) };
                let args = args.iter().map(|a| self.value(a, &env)).collect::<Res<Vec<_>>>()?;
                if args.len() != d.params.len() {
                    return wrong(format!("{f} takes {}, and is given {}", d.params.len(), args.len()));
                }
                let mut inner: Env = None;
                for (a, desc) in &d.rep_vars {
                    let at = d.params.iter().position(|b| b.name == *desc);
                    let r = match at.map(|i| &args[i]) {
                        Some(V::Desc(r)) => r.clone(),
                        // (a type erased by whoever calls it, which took it
                        // for any value: there is then none of it)
                        Some(V::Unit) => Rep::Unit,
                        _ => return wrong(format!("{f} is given no descriptor for '{a}")),
                    };
                    inner = push(&inner, a, Bound::Rep(r));
                }
                for (b, v) in d.params.iter().zip(args) {
                    inner = self.bind(&inner, b, v, &|| f.to_string())?;
                }
                for (j, k) in d.conts.iter().zip(conts) {
                    inner = push(&inner, j, Bound::K(self.cont(k, &env)?));
                }
                Ok(Step::At(&d.body, inner))
            }
            Statement::Prim(op, args, conts) => {
                let args = args.iter().map(|a| self.value(a, &env)).collect::<Res<Vec<_>>>()?;
                if op == "if" {
                    let [V::Bool(b)] = args.as_slice() else { return wrong("`if` is given no `bool`".into()) };
                    return Ok(Step::Give(V::Unit, self.cont(&conts[usize::from(*b)], &env)?));
                }
                let v = self.prim(op, args)?;
                // (a test given where to go either way)
                if let (V::Bool(b), [no, yes]) = (&v, conts.as_slice()) {
                    return Ok(Step::Give(V::Unit, self.cont(if *b { yes } else { no }, &env)?));
                }
                let Some(k) = conts.first() else { return wrong(format!("`{op}` has no continuation")) };
                Ok(Step::Give(v, self.cont(k, &env)?))
            }
            Statement::Perform(op, args, k) => {
                let args = args.iter().map(|a| self.value(a, &env)).collect::<Res<Vec<_>>>()?;
                let k = self.cont(k, &env)?;
                self.perform(op, args, k)
            }
            Statement::Handle(h) => {
                let k = self.cont(&h.cont, &env)?;
                self.handlers.push(Handler { h, env: env.clone(), k });
                Ok(Step::At(&h.body, push(&env, &h.body_cont, Bound::K(K::Handled))))
            }
            Statement::Error(why) => Err(Outcome::Stopped(why.clone())),
        }
    }

    fn perform(&mut self, op: &'p Symbol, args: Vec<V<'p>>, k: K<'p>) -> Res<Step<'p>> {
        let Some(o) = self.ops.get(op).copied() else { return wrong(format!("{op} is no operation")) };
        if o.params.len() != args.len() {
            return wrong(format!("{op} takes {}, and is given {}", o.params.len(), args.len()));
        }
        for (v, r) in args.iter().zip(&o.params) {
            if !v.fits(r) {
                return wrong(format!("an argument of {op} is `{r}`, and is given `{}`", v.held()));
            }
        }
        let at = self.handlers.iter().rposition(|f| f.h.clauses.iter().any(|c| c.op == *op));
        let Some(at) = at else { return Ok(Step::Give(self.native(op, args)?, k)) };
        let under = self.handlers.split_off(at);
        let (h, env, out) = (under[0].h, under[0].env.clone(), under[0].k.clone());
        let c = h.clauses.iter().find(|c| c.op == *op).expect("found above");
        if c.params.len() != args.len() {
            return wrong(format!("{op} is given {}, and its clause takes {}", args.len(), c.params.len()));
        }
        let mut env = env;
        for (b, v) in c.params.iter().zip(args) {
            env = self.bind(&env, b, v, &|| op.to_string())?;
        }
        env = push(&env, &c.resumption, Bound::V(V::Resume(Rc::new((k, under)))));
        Ok(Step::At(&c.body, push(&env, &c.cont, Bound::K(out))))
    }

    /// An operation nothing in the program handles, as the runtime does it.
    fn native(&mut self, op: &Symbol, args: Vec<V<'p>>) -> Res<V<'p>> {
        let does = self.natives.get(op).copied();
        match (does, args.as_slice()) {
            (Some("Console.writeOutput"), [V::Str(s)]) => {
                self.out.push_str(s);
                Ok(V::Unit)
            }
            (Some("Console.writeError"), [V::Str(_)]) => Ok(V::Unit),
            (Some("Process.exit"), [V::Num(Number::Int(n))]) => Err(Outcome::Exited(*n)),
            (Some(r), _) => Err(Outcome::Unsupported(r.into())),
            (None, _) => Err(Outcome::Stopped(format!("nothing handles {op}"))),
        }
    }

    fn prim(&mut self, op: &str, args: Vec<V<'p>>) -> Res<V<'p>> {
        use V::*;
        let given = || args.iter().map(|a| a.held().to_string()).collect::<Vec<_>>().join(", ");
        let bad = || Outcome::Wrong(format!("`{op}` is given {}", given()));
        let int = |n: i64| Num(Number::Int(n));
        let numbers: Option<Vec<Number>> = args
            .iter()
            .map(|a| match a {
                Num(n) => Some(*n),
                _ => None,
            })
            .collect();
        let of = |n: &Number| match n {
            Number::Int(_) => NumTy::Int,
            Number::Word(w, _) => NumTy::Word(*w),
            Number::Float(_) => NumTy::Float,
            Number::Float32(_) => NumTy::Float32,
        };
        let number = |o: NumOp, ty: NumTy, args: &[Number]| match num::apply(o, ty, args) {
            Ok(Gave::Num(n)) => Ok(Num(n)),
            Ok(Gave::Bool(b)) => Ok(Bool(b)),
            Ok(Gave::Text(t)) => Ok(Str(t.into())),
            Err(why) => Err(Outcome::Stopped(why)),
        };
        // a big integer, beside another or an `Int`
        let big = |v: &V<'p>| match v {
            Big(n) => Some(*n),
            Num(Number::Int(n)) => Some(i128::from(*n)),
            _ => None,
        };
        if op == "toBig" {
            return match args.as_slice() {
                [Num(Number::Int(n))] => Ok(Big(i128::from(*n))),
                _ => Err(bad()),
            };
        }
        if let (true, [a, b]) = (args.iter().any(|a| matches!(a, Big(_))), args.as_slice()) {
            let (Some(a), Some(b)) = (big(a), big(b)) else { return Err(bad()) };
            let past = || Outcome::Unsupported(format!("`{op}` of big integers past an i128"));
            let zero = |what: &str| Outcome::Stopped(format!("{what} by zero"));
            return match op {
                "add" => a.checked_add(b).map(Big).ok_or_else(past),
                "sub" => a.checked_sub(b).map(Big).ok_or_else(past),
                "mul" => a.checked_mul(b).map(Big).ok_or_else(past),
                "div" if b == 0 => Err(zero("division")),
                "mod" if b == 0 => Err(zero("modulo")),
                "div" => a.checked_div(b).map(Big).ok_or_else(past),
                "mod" => a.checked_rem(b).map(Big).ok_or_else(past),
                "eq" => Ok(Bool(a == b)),
                "lt" => Ok(Bool(a < b)),
                _ => Err(bad()),
            };
        }
        match (op, args.as_slice()) {
            ("toInt", [Big(n)]) => return Ok(int(*n as i64)),
            ("display", [Big(n)]) => return Ok(Str(n.to_string().into())),
            _ => {}
        }
        // (an `Int`'s arithmetic is the machine's, which `num` leaves to
        // whoever has it)
        if let Some([Number::Int(a), Number::Int(b)]) = numbers.as_deref() {
            let (a, b) = (*a, *b);
            let zero = || Outcome::Stopped("division by zero".into());
            let got = match op {
                "add" => Some(int(a.wrapping_add(b))),
                "sub" => Some(int(a.wrapping_sub(b))),
                "mul" => Some(int(a.wrapping_mul(b))),
                "div" => Some(int(if b == 0 { return Err(zero()) } else { a.wrapping_div(b) })),
                "mod" => Some(int(if b == 0 { return Err(zero()) } else { a.wrapping_rem(b) })),
                "eq" => Some(Bool(a == b)),
                "lt" => Some(Bool(a < b)),
                // (the prelude's `intNe`, `intLe` and `intGe`, which the
                // lowering makes these, `int_comparison`)
                "ne" => Some(Bool(a != b)),
                "le" => Some(Bool(a <= b)),
                "ge" => Some(Bool(a >= b)),
                _ => None,
            };
            if let Some(v) = got {
                return Ok(v);
            }
        }
        let arithmetic = match op {
            "add" | "addF" => Some(NumOp::Add),
            "sub" | "subF" => Some(NumOp::Sub),
            "mul" | "mulF" => Some(NumOp::Mul),
            "div" | "divF" => Some(NumOp::Div),
            "mod" => Some(NumOp::Mod),
            "ltF" | "lt" => Some(NumOp::Lt),
            "eq" => Some(NumOp::Eq),
            "display" => Some(NumOp::Show),
            "toInt" => Some(NumOp::ToInt),
            "toFloat" => Some(NumOp::ToFloat),
            "toFloat32" => Some(NumOp::ToFloat32),
            "floor" => Some(NumOp::Floor),
            "bitAnd" => Some(NumOp::BitAnd),
            "bitOr" => Some(NumOp::BitOr),
            "bitXor" => Some(NumOp::BitXor),
            "bitNot" => Some(NumOp::BitNot),
            "shl" => Some(NumOp::Shl),
            "shr" => Some(NumOp::Shr),
            "ushr" => Some(NumOp::Ushr),
            "popCount" => Some(NumOp::PopCount),
            "hash" => Some(NumOp::Hash),
            _ => None,
        };
        if let (Some(o), Some(ns)) = (arithmetic, &numbers) {
            // (both of one kind, but for a shift's amount)
            let same = ns.len() < 2 || of(&ns[0]) == of(&ns[1]) || matches!(o, NumOp::Shl | NumOp::Shr | NumOp::Ushr);
            return if ns.is_empty() || !same { Err(bad()) } else { number(o, of(&ns[0]), ns) };
        }
        if let (Some(w), Some([n])) = (op.strip_prefix("to").and_then(width), numbers.as_deref()) {
            return number(NumOp::FromInt, NumTy::Word(w), &[*n]);
        }
        let text = |s: String| Ok(Str(s.into()));
        let at = |xs: &[V<'p>], i: i64| usize::try_from(i).ok().and_then(|i| xs.get(i).cloned());
        let outside = |i: i64, n: usize| Outcome::Stopped(format!("{op}: index {i} out of bounds (len {n})"));
        match (op, args.as_slice()) {
            ("eq", [Bool(a), Bool(b)]) => Ok(Bool(a == b)),
            ("eq", [Char(a), Char(b)]) => Ok(Bool(a == b)),
            ("lt", [Char(a), Char(b)]) => Ok(Bool(a < b)),
            ("eq", [Str(a), Str(b)]) => Ok(Bool(a == b)),
            // (a pointer and a string are held alike)
            ("eq", [Desc(a), Desc(b)]) => {
                let pointer = |r: &Rep| matches!(r, Rep::Ptr | Rep::Str | Rep::Any);
                Ok(Bool(a == b || pointer(a) && pointer(b)))
            }
            ("display", [Str(s)]) => Ok(Str(s.clone())),
            ("hash", [Str(s)]) => Ok(int(hash::string(s))),
            ("hash", [Char(c)]) => Ok(int(hash::char(*c))),
            ("hash", [Bool(b)]) => Ok(int(hash::bool(*b))),
            ("charCode", [Char(c)]) => Ok(int(i64::from(u32::from(*c)))),
            ("charFromCode", [Num(Number::Int(n))]) => strings::from_code(*n).map(Char).ok_or_else(|| Outcome::Stopped(format!("{n} is not a Unicode scalar value"))),
            ("concatStrings", [Array(xs)]) => {
                let each = xs.iter().map(|x| match x {
                    Str(s) => Ok(s.to_string()),
                    x => wrong(format!("`{op}` is given a `{}` among them", x.held())),
                });
                text(each.collect::<Res<String>>()?)
            }
            ("charsToString", [Array(xs)]) => {
                let each = xs.iter().map(|x| match x {
                    Char(c) => Ok(*c),
                    x => wrong(format!("`{op}` is given a `{}` among them", x.held())),
                });
                text(each.collect::<Res<String>>()?)
            }
            ("stringByteLength", [Str(s)]) => Ok(int(s.len() as i64)),
            ("stringSlice", [Str(s), Num(Number::Int(a)), Num(Number::Int(b))]) => text(strings::slice(s, *a, *b)),
            ("stringCompare", [Str(a), Str(b)]) => Ok(int(strings::compare(a, b))),
            ("stringIndexOf", [Str(a), Str(b), Num(Number::Int(i))]) => Ok(int(strings::index_of(a, b, *i))),
            ("stringByteAt", [Str(s), Num(Number::Int(i))]) => match strings::byte_at(s, *i) {
                Some(b) => Ok(Num(Number::Word(Width::U8, b as u64))),
                None => Err(outside(*i, s.len())),
            },
            ("stringToChars", [Str(s)]) => Ok(Array(Rc::new(s.chars().map(Char).collect()))),
            ("stringToBytes", [Str(s)]) => Ok(Array(Rc::new(s.bytes().map(|b| Num(Number::Word(Width::U8, b.into()))).collect()))),
            ("bytesToString" | "bytesToHex", [Array(xs)]) => {
                let each = xs.iter().map(|x| match x {
                    Num(Number::Word(Width::U8, b)) => Ok(*b as u8),
                    x => wrong(format!("`{op}` is given a `{}` among them", x.held())),
                });
                let bytes = each.collect::<Res<Vec<u8>>>()?;
                text(if op == "bytesToHex" { strings::to_hex(&bytes) } else { String::from_utf8_lossy(&bytes).into() })
            }
            ("bytesFromHex", [Str(s)]) => {
                let bytes = strings::from_hex(s);
                let role = if bytes.is_some() { "some" } else { "none" };
                let Some(k) = self.roles.get(role) else { return wrong(format!("no `{role}` is declared")) };
                let bytes = bytes.map(|bs| Array(Rc::new(bs.into_iter().map(|b| Num(Number::Word(Width::U8, b.into()))).collect())));
                Ok(Con((*k).clone(), Rc::new(bytes.into_iter().collect())))
            }
            ("arrayLen", [Array(xs)]) => Ok(int(xs.len() as i64)),
            ("arrayGet", [Array(xs), Num(Number::Int(i))]) => at(xs, *i).ok_or_else(|| outside(*i, xs.len())),
            ("arrayGetOr", [d, Array(xs), Num(Number::Int(i))]) => Ok(at(xs, *i).unwrap_or_else(|| d.clone())),
            ("arraySet", [Array(xs), Num(Number::Int(i)), x]) => {
                let mut ys = (**xs).clone();
                let Some(y) = usize::try_from(*i).ok().and_then(|i| ys.get_mut(i)) else { return Err(outside(*i, xs.len())) };
                *y = x.clone();
                Ok(Array(Rc::new(ys)))
            }
            ("arrayPush", [Array(xs), x]) => Ok(Array(Rc::new(xs.iter().cloned().chain([x.clone()]).collect()))),
            // an empty array stops the program, as it does the interpreter and Glade
            ("arrayPop", [Array(xs)]) if xs.is_empty() => Err(Outcome::Stopped("arrayPop: empty array".into())),
            ("arrayPop", [Array(xs)]) => Ok(Array(Rc::new(xs[..xs.len() - 1].to_vec()))),
            ("arraySlice", [Array(xs), Num(Number::Int(a)), Num(Number::Int(b))]) => {
                let n = xs.len() as i64;
                let (a, b) = ((*a).clamp(0, n), (*b).clamp(0, n));
                Ok(Array(Rc::new(if a < b { xs[a as usize..b as usize].to_vec() } else { Vec::new() })))
            }
            ("arrayConcat", [Array(xs), Array(ys)]) => Ok(Array(Rc::new(xs.iter().chain(ys.iter()).cloned().collect()))),
            ("newRef", [x]) => Ok(Cell(Rc::new(RefCell::new(vec![x.clone()])))),
            ("getRef", [Cell(c)]) => Ok(c.borrow()[0].clone()),
            ("setRef", [Cell(c), x]) => {
                c.borrow_mut()[0] = x.clone();
                Ok(Unit)
            }
            ("stNewArray", [Num(Number::Int(n)), x]) => Ok(Cell(Rc::new(RefCell::new(vec![x.clone(); usize::try_from(*n).unwrap_or(0)])))),
            ("stArrayLen", [Cell(c)]) => Ok(int(c.borrow().len() as i64)),
            ("stGetArray", [Cell(c), Num(Number::Int(i))]) => at(&c.borrow(), *i).ok_or_else(|| outside(*i, c.borrow().len())),
            ("stSetArray", [Cell(c), Num(Number::Int(i)), x]) => {
                let n = c.borrow().len();
                match usize::try_from(*i).ok().filter(|i| *i < n) {
                    Some(i) => c.borrow_mut()[i] = x.clone(),
                    None => return Err(outside(*i, n)),
                }
                Ok(Unit)
            }
            ("compact" | "compactAdd", _) => {
                let (region, x) = match (op, args.as_slice()) {
                    ("compact", [x]) => (Rc::new(RefCell::new(Region::default())), x),
                    ("compactAdd", [V::Compact(c), x]) => (c.1.clone(), x),
                    _ => return Err(bad()),
                };
                x.compact_into(&region).map_err(Outcome::Stopped)?;
                Ok(V::Compact(Rc::new((x.clone(), region))))
            }
            ("getCompact", [V::Compact(c)]) => Ok(c.0.clone()),
            ("compactSize", [V::Compact(c)]) => Ok(int((c.1.borrow().slots * 8) as i64)),
            ("stFreeze", [Cell(c)]) => Ok(Array(Rc::new(c.borrow().clone()))),
            ("stThaw", [Array(xs)]) => Ok(Cell(Rc::new(RefCell::new((**xs).clone())))),
            // threads, channels and transactions take `()` where they take
            // nothing, as the runtimes' prims do; this machine runs none
            (
                "threadSpawn" | "threadAwait" | "threadYield" | "threadCancel" | "threadCancelled" | "threadDefer" | "threadTake" | "channelNew" | "channelSend"
                | "channelReceive" | "stmNew" | "stmRead" | "stmWrite" | "stmBegin" | "stmCommit" | "stmWait" | "stmNest"
                | "stmMerge" | "stmRollback",
                _,
            ) => Err(Outcome::Unsupported(format!("`{op}`: threads run only on Glade and Silo"))),
            _ if args.iter().any(|a| matches!(a, Unit)) || arithmetic.is_some() => Err(bad()),
            _ => Err(Outcome::Unsupported(format!("`{op}` of {}", given()))),
        }
    }
}

/// The width of the sized integer named so: `UInt32`.
fn width(name: &str) -> Option<Width> {
    NumTy::all().find(|t| t.name() == name).and_then(|t| match t {
        NumTy::Word(w) => Some(w),
        _ => None,
    })
}

enum Step<'p> {
    At(&'p Statement, Env<'p>),
    Give(V<'p>, K<'p>),
    End(V<'p>),
}
