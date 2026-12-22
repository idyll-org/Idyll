//! What the Cut back end would refuse of the Cut the lowering makes, once it
//! has made of it what it runs.
//!
//! The back end copies a `def` generic in a representation for each it is
//! called at (`specialize`), puts a small one where it is called, and a
//! variable for another bound to it (`inline`), and only then looks for a word
//! given to `any` (`any`): a value of `any` is taken for an address. So Cut
//! that is right as it is written may be refused as it is run. In `f RS x =
//! throw x`, for an `f : Rep a -> a -> ..`, the `x : a` is bound again as a
//! string, and given to `any`; the copy of `f` for an `Int` has the same
//! alternative, where nothing gets, with a number there.
//!
//! This follows each `def` as it is for each set of descriptors it is called
//! with, and for what it is given there: a variable is held as whatever was
//! put for it is, whatever its binder says. It says where a word is given to
//! `any`. A `def` that calls itself is never put where it is called, so what
//! it is given is as its parameters say: `#any` is one (see `Lower::kept`).
//!
//! A `def` is generic, so it is to be right at anything, whether the program
//! calls it there or not: each is looked at with every representation
//! variable of it a word, a float, a string and a pointer, and with one a
//! string and the others words, and the other way.
//!
//! For the tests: [`crate::check`] looks at the program as it is written.

use super::*;
use std::collections::{HashMap, HashSet, VecDeque};

/// Where `p` gives a word to `any`, in a copy of a `def` that it calls.
pub fn check(p: &Program) -> Vec<String> {
    let mut c = Copies {
        defs: p.defs.iter().map(|d| (&d.symbol, d)).collect(),
        vals: p.vals.iter().map(|v| (&v.symbol, &v.rep)).collect(),
        fields: p.datas.iter().flat_map(|d| d.ctors.iter().map(|(k, fields)| (d.symbol.child(k), fields.as_slice()))).collect(),
        ops: p.effects.iter().flat_map(|e| e.ops.iter().map(|o| (e.symbol.child(&o.name), o.params.as_slice()))).collect(),
        seen: HashSet::new(),
        todo: VecDeque::new(),
        at: None,
        wrong: Vec::new(),
    };
    for v in &p.vals {
        c.at = Some(v.symbol.clone());
        c.statement(&v.body, &mut Known::default());
    }
    for d in &p.defs {
        let n = d.rep_vars.len();
        let mut at: Vec<Vec<Rep>> = [Rep::I64, Rep::F64, Rep::Str, Rep::Ptr].map(|r| vec![r; n]).to_vec();
        for i in 0..n {
            for (one, others) in [(Rep::Str, Rep::I64), (Rep::I64, Rep::Str)] {
                at.push((0..n).map(|j| if i == j { one.clone() } else { others.clone() }).collect());
            }
        }
        for reps in at {
            let there = Known { reps: d.rep_vars.iter().map(|(a, _)| a.clone()).zip(reps.iter().cloned()).collect(), ..Known::default() };
            c.want(&d.symbol, reps, d.params.iter().map(|b| there.rep(&b.rep)).collect());
        }
    }
    while let Some((symbol, reps, given)) = c.todo.pop_front() {
        let d = c.defs[&symbol];
        c.at = Some(symbol.clone());
        let mut known = Known {
            reps: d.rep_vars.iter().map(|(a, _)| a.clone()).zip(reps.iter().cloned()).collect(),
            descs: d.rep_vars.iter().map(|(_, d)| d.clone()).zip(reps).collect(),
            held: d.params.iter().map(|b| b.name.clone()).zip(given).collect(),
        };
        c.statement(&d.body, &mut known);
    }
    c.wrong
}

/// What is known in a copy: what each representation variable is, and each
/// descriptor, and how what is put for each variable is held.
#[derive(Clone, Default)]
struct Known {
    reps: HashMap<String, Rep>,
    descs: HashMap<String, Rep>,
    held: HashMap<String, Rep>,
}

impl Known {
    fn rep(&self, r: &Rep) -> Rep {
        match r {
            Rep::Var(a) => self.reps.get(a).cloned().unwrap_or_else(|| r.clone()),
            r => r.clone(),
        }
    }

    /// `f`, with each of `held` held as it says as well: put in place, and
    /// what it hid put back once `f` is done.  What is known is not copied
    /// for it, as binders nest as deep as a list literal is long (see
    /// `check::Scope::within`).
    fn within<R>(&mut self, held: Vec<(String, Rep)>, f: impl FnOnce(&mut Known) -> R) -> R {
        let hid: Vec<(String, Option<Rep>)> = held.into_iter().map(|(x, r)| (x.clone(), self.held.insert(x, r))).collect();
        let out = f(self);
        for (x, was) in hid.into_iter().rev() {
            match was {
                Some(r) => _ = self.held.insert(x, r),
                None => _ = self.held.remove(&x),
            }
        }
        out
    }

    /// `f`, with `binders` held as they say as well.
    fn with<R>(&mut self, binders: &[Binder], f: impl FnOnce(&mut Known) -> R) -> R {
        let held = binders.iter().map(|b| (b.name.clone(), self.rep(&b.rep))).collect();
        self.within(held, f)
    }
}

/// A copy of a `def`: what it is of, at which representations, and how each
/// thing it is given is held.
type Copy = (Symbol, Vec<Rep>, Vec<Rep>);

struct Copies<'p> {
    defs: HashMap<&'p Symbol, &'p Def>,
    vals: HashMap<&'p Symbol, &'p Rep>,
    fields: HashMap<Symbol, &'p [Rep]>,
    ops: HashMap<Symbol, &'p [Rep]>,
    seen: HashSet<Copy>,
    todo: VecDeque<Copy>,
    at: Option<Symbol>,
    wrong: Vec<String>,
}

/// Whether a value held so is a word, and not a pointer.
fn word(r: &Rep) -> bool {
    !matches!(r, Rep::Ptr | Rep::Str | Rep::Any | Rep::Var(_))
}

impl Copies<'_> {
    fn want(&mut self, symbol: &Symbol, reps: Vec<Rep>, given: Vec<Rep>) {
        let copy = (symbol.clone(), reps, given);
        if self.seen.insert(copy.clone()) {
            self.todo.push_back(copy);
        }
    }

    /// How `p` is held: `None` for what is computed.
    fn held(&self, p: &Producer, known: &Known) -> Option<Rep> {
        Some(match p {
            Producer::Var(x) => known.held.get(x)?.clone(),
            Producer::Val(s) => self.vals.get(s).map_or(Rep::Ptr, |r| (*r).clone()),
            Producer::Int(_) => Rep::I64,
            Producer::Float(_) => Rep::F64,
            Producer::Str(_) => Rep::Str,
            Producer::Char(_) => Rep::Char,
            Producer::Bool(_) => Rep::Bool,
            Producer::Unit => Rep::Unit,
            Producer::Desc(_) => Rep::Desc,
            Producer::Con(..) | Producer::Tuple(_) | Producer::Array(_) | Producer::Cocase(_) => Rep::Ptr,
            Producer::Mu(..) => return None,
        })
    }

    fn given(&mut self, p: &Producer, to: &Rep, known: &Known, what: &str) {
        if *to != Rep::Any {
            return;
        }
        if let Some(r) = self.held(p, known).filter(word) {
            let at = self.at.as_ref().map_or(String::new(), |s| format!("in {s}: "));
            let said = format!("{at}{what} is `any`, and is given `{r}` in a copy");
            if !self.wrong.contains(&said) {
                self.wrong.push(said);
            }
        }
    }

    fn producer(&mut self, p: &Producer, known: &mut Known) {
        match p {
            Producer::Con(k, args) => {
                if let Some(fields) = self.fields.get(k).copied() {
                    for (i, (a, r)) in args.iter().zip(fields).enumerate() {
                        self.given(a, r, known, &format!("the field {i} of {k}"));
                    }
                }
                args.iter().for_each(|a| self.producer(a, known));
            }
            Producer::Tuple(items) | Producer::Array(items) => items.iter().for_each(|a| self.producer(a, known)),
            Producer::Mu(_, s) => self.statement(s, known),
            Producer::Cocase(methods) => {
                for m in methods {
                    known.with(&m.params, |known| self.statement(&m.body, known));
                }
            }
            _ => {}
        }
    }

    /// `k`, given `p` if that is known.
    fn consumer(&mut self, p: Option<&Producer>, k: &Consumer, known: &mut Known) {
        match k {
            Consumer::Var(_) | Consumer::Halt => {}
            Consumer::MuTilde(x, s) => self.bound(p, x, s, known),
            Consumer::Case(arms) => {
                for a in arms {
                    known.with(&a.fields, |known| self.statement(&a.body, known));
                }
            }
            Consumer::Method(_, args, conts) => {
                args.iter().for_each(|a| self.producer(a, known));
                conts.iter().for_each(|k| self.consumer(None, k, known));
            }
        }
    }

    /// `s`, with `x` bound to `p` if that is known.
    fn bound(&mut self, p: Option<&Producer>, x: &Binder, s: &Statement, known: &mut Known) {
        // (a variable or a literal is put for it)
        let put = match p {
            Some(p @ (Producer::Var(_) | Producer::Int(_) | Producer::Float(_) | Producer::Char(_) | Producer::Bool(_) | Producer::Unit)) => self.held(p, known),
            _ => None,
        };
        let held = put.unwrap_or_else(|| known.rep(&x.rep));
        known.within(vec![(x.name.clone(), held)], |known| self.statement(s, known));
    }

    fn statement(&mut self, s: &Statement, known: &mut Known) {
        match s {
            Statement::At(_, s) => self.statement(s, known),
            Statement::Cut(p, k) => {
                self.producer(p, known);
                self.consumer(Some(p), k, known);
            }
            Statement::Let(x, p, rest) => {
                self.producer(p, known);
                self.bound(Some(p), x, rest, known);
            }
            Statement::Call(f, args, conts) => {
                args.iter().for_each(|a| self.producer(a, known));
                conts.iter().for_each(|k| self.consumer(None, k, known));
                let Some(d) = self.defs.get(f).copied() else { return };
                // (one called at what is not known here is called as it is
                // written, and that is looked at already)
                let mut reps = Vec::new();
                for (_, desc) in &d.rep_vars {
                    let at = d.params.iter().position(|b| b.name == *desc).and_then(|i| args.get(i));
                    let told = match at {
                        Some(Producer::Desc(r)) => known.rep(r),
                        Some(Producer::Var(x)) => known.descs.get(x).cloned().unwrap_or(Rep::Var(x.clone())),
                        _ => return,
                    };
                    reps.push(told);
                }
                let there = Known { reps: d.rep_vars.iter().map(|(a, _)| a.clone()).zip(reps.iter().cloned()).collect(), ..Known::default() };
                let mut given = Vec::new();
                for (a, b) in args.iter().zip(&d.params) {
                    let to = there.rep(&b.rep);
                    self.given(a, &to, known, &format!("`{}` of {f}", b.name));
                    given.push(self.held(a, known).filter(|_| !calls(&d.body, f)).unwrap_or(to));
                }
                if reps.iter().all(|r| !matches!(r, Rep::Var(_))) {
                    self.want(f, reps, given);
                }
            }
            Statement::Prim(_, args, conts) => {
                args.iter().for_each(|a| self.producer(a, known));
                conts.iter().for_each(|k| self.consumer(None, k, known));
            }
            Statement::Perform(op, args, k) => {
                if let Some(params) = self.ops.get(op).copied() {
                    for (i, (a, r)) in args.iter().zip(params).enumerate() {
                        self.given(a, r, known, &format!("the argument {i} of {op}"));
                    }
                }
                args.iter().for_each(|a| self.producer(a, known));
                self.consumer(None, k, known);
            }
            Statement::Handle(h) => {
                for c in &h.clauses {
                    known.with(&c.params, |known| self.statement(&c.body, known));
                }
                known.with(std::slice::from_ref(&h.ret.0), |known| self.statement(&h.ret.2, known));
                self.statement(&h.body, known);
                self.consumer(None, &h.cont, known);
            }
            Statement::Error(_) => {}
        }
    }
}

/// Whether `s` calls `f`.
fn calls(s: &Statement, f: &Symbol) -> bool {
    let in_p = |p: &Producer| calls_in(p, f);
    let in_k = |k: &Consumer| calls_of(k, f);
    match s {
        Statement::Cut(p, k) => in_p(p) || in_k(k),
        Statement::Let(_, p, s) => in_p(p) || calls(s, f),
        Statement::Call(g, args, conts) => g == f || args.iter().any(in_p) || conts.iter().any(in_k),
        Statement::Prim(_, args, conts) => args.iter().any(in_p) || conts.iter().any(in_k),
        Statement::Perform(_, args, k) => args.iter().any(in_p) || in_k(k),
        Statement::Handle(h) => h.clauses.iter().any(|c| calls(&c.body, f)) || calls(&h.ret.2, f) || calls(&h.body, f) || in_k(&h.cont),
        Statement::Error(_) => false,
        Statement::At(_, s) => calls(s, f),
    }
}

fn calls_in(p: &Producer, f: &Symbol) -> bool {
    match p {
        Producer::Con(_, items) | Producer::Tuple(items) | Producer::Array(items) => items.iter().any(|a| calls_in(a, f)),
        Producer::Mu(_, s) => calls(s, f),
        Producer::Cocase(methods) => methods.iter().any(|m| calls(&m.body, f)),
        _ => false,
    }
}

fn calls_of(k: &Consumer, f: &Symbol) -> bool {
    match k {
        Consumer::Var(_) | Consumer::Halt => false,
        Consumer::MuTilde(_, s) => calls(s, f),
        Consumer::Case(arms) => arms.iter().any(|a| calls(&a.body, f)),
        Consumer::Method(_, args, conts) => args.iter().any(|a| calls_in(a, f)) || conts.iter().any(|k| calls_of(k, f)),
    }
}
