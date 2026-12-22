//! What functions are given and give back: the part of checking the Cut the
//! lowering makes that [`crate::check`] cannot do by looking at one place.
//!
//! A function is a `ptr` in Cut, and nothing at `<g | apply(x; k)>` says what
//! the object in `g` takes. So this works out which objects may reach `g`:
//! through variables, calls, continuations, constructors' fields, arrays, and
//! what an operation is performed with to the clauses that handle it. Then
//! whatever is given must be held as one of them takes it, and whatever is
//! wanted back as one of them gives it.
//!
//! It is told apart by nothing: a generic function's `f` has every function
//! that is given to it anywhere. So of a program where each is right one
//! fits, and it is only where none does that something is wrong. And
//! how a value at a representation variable is held is whatever its
//! descriptor may be, found the same way. Not all it may be is: an `Of b` is
//! a `str` nowhere `b` is always `True`. But a word that it may be is never
//! one where every function there takes `any`.

use super::check::goes;
use super::*;
use std::collections::{HashMap, HashSet};

/// Somewhere a value may be.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Place {
    /// a variable
    Var(String),
    /// given to a continuation
    Cont(String),
    /// a field of every value of this constructor
    Field(Symbol, usize),
    /// in a tuple, or in any array or cell
    Tuple(usize),
    Stored,
    /// an argument of an operation, and what it gives
    Op(Symbol, usize),
    Gives(Symbol),
    Val(Symbol),
    /// somewhere of its own: what is written in place, what a call gives
    Here(usize),
}

/// What may be there.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Thing {
    /// an object, by where it is written
    Object(usize),
    /// the resumption of a clause of this operation, under this handler
    Resume(Symbol, usize),
    Desc(Rep),
    /// for a continuation: something held so, or that it is not known how
    Held(Option<Rep>),
}

/// `<recv | name(args; k)>`.
struct Site {
    at: String,
    name: String,
    recv: usize,
    args: Vec<(usize, Option<Rep>)>,
    /// where what it gives goes, and how it is wanted, if a variable takes it
    gives: usize,
    wants: Option<Binder>,
}

struct Flow<'p> {
    defs: HashMap<&'p Symbol, &'p Def>,
    ops: HashMap<Symbol, Rep>,
    ids: HashMap<Place, usize>,
    has: Vec<HashSet<Thing>>,
    /// where what is somewhere goes on to, and whether how it is held does too
    to: Vec<Vec<(usize, bool)>>,
    work: Vec<(usize, Thing)>,
    /// how each variable holds its value, by every binder of the name
    held: HashMap<&'p str, Rep>,
    objects: Vec<&'p [Method]>,
    sites: Vec<Site>,
    /// the calls of what may be somewhere
    calls: HashMap<usize, Vec<usize>>,
    /// where what each handler gives goes
    handles: Vec<usize>,
    /// the descriptor each representation variable is told by
    descs: HashMap<&'p str, &'p str>,
    at: String,
    halt: Option<usize>,
    /// statements read already: one shared by several branches is written out
    /// in each
    read: HashSet<*const Statement>,
}

/// What is wrong with `p`.
pub fn check(p: &Program) -> Vec<String> {
    let mut f = Flow {
        defs: p.defs.iter().map(|d| (&d.symbol, d)).collect(),
        ops: p.effects.iter().flat_map(|e| e.ops.iter().map(|o| (e.symbol.child(&o.name), o.result.clone()))).collect(),
        ids: HashMap::new(),
        has: Vec::new(),
        to: Vec::new(),
        work: Vec::new(),
        held: HashMap::new(),
        objects: Vec::new(),
        sites: Vec::new(),
        calls: HashMap::new(),
        handles: Vec::new(),
        descs: p.defs.iter().flat_map(|d| d.rep_vars.iter().map(|(a, d)| (a.as_str(), d.as_str()))).collect(),
        at: String::new(),
        halt: None,
        read: HashSet::new(),
    };
    for d in &p.defs {
        f.at = d.symbol.to_string();
        f.binds(&d.params);
        f.statement(&d.body);
    }
    for v in &p.vals {
        f.at = v.symbol.to_string();
        f.halt = Some(f.place(Place::Val(v.symbol.clone())));
        f.statement(&v.body);
    }
    f.settle();
    f.wrong()
}

impl<'p> Flow<'p> {
    fn place(&mut self, p: Place) -> usize {
        let next = self.has.len();
        let id = *self.ids.entry(p).or_insert(next);
        if id == next {
            self.has.push(HashSet::new());
            self.to.push(Vec::new());
        }
        id
    }

    fn here(&mut self) -> usize {
        let n = self.has.len();
        self.place(Place::Here(n))
    }

    fn binds(&mut self, bs: &'p [Binder]) {
        self.held.extend(bs.iter().map(|b| (b.name.as_str(), b.rep.clone())));
    }

    fn put(&mut self, at: usize, t: Thing) {
        if self.has[at].insert(t.clone()) {
            self.work.push((at, t));
        }
    }

    fn goes_to(&mut self, from: usize, to: usize, held: bool) {
        if self.to[from].contains(&(to, held)) {
            return;
        }
        self.to[from].push((to, held));
        for t in self.has[from].clone() {
            if held || !matches!(t, Thing::Held(_)) {
                self.put(to, t);
            }
        }
    }

    /// Where the value `p` makes is, and how it is held.
    fn producer(&mut self, p: &'p Producer) -> (usize, Option<Rep>) {
        let at = match p {
            Producer::Var(x) => return (self.place(Place::Var(x.clone())), self.held.get(x.as_str()).cloned()),
            Producer::Val(s) => return (self.place(Place::Val(s.clone())), None),
            _ => self.here(),
        };
        let rep = match p {
            Producer::Int(_) => Rep::I64,
            Producer::Float(_) => Rep::F64,
            Producer::Str(_) => Rep::Str,
            Producer::Char(_) => Rep::Char,
            Producer::Bool(_) => Rep::Bool,
            Producer::Unit => Rep::Unit,
            Producer::Desc(r) => {
                self.put(at, Thing::Desc(r.clone()));
                Rep::Desc
            }
            Producer::Con(c, args) => {
                self.each(args, |i| Place::Field(c.clone(), i));
                Rep::Ptr
            }
            Producer::Tuple(args) => {
                self.each(args, Place::Tuple);
                Rep::Ptr
            }
            Producer::Array(args) => {
                self.each(args, |_| Place::Stored);
                Rep::Ptr
            }
            Producer::Cocase(methods) => {
                self.objects.push(methods);
                self.put(at, Thing::Object(self.objects.len() - 1));
                for m in methods {
                    self.binds(&m.params);
                    self.statement(&m.body);
                }
                Rep::Ptr
            }
            Producer::Var(_) | Producer::Val(_) | Producer::Mu(..) => return (at, None),
        };
        (at, Some(rep))
    }

    fn each(&mut self, args: &'p [Producer], to: impl Fn(usize) -> Place) {
        for (i, a) in args.iter().enumerate() {
            let (from, _) = self.producer(a);
            let to = self.place(to(i));
            self.goes_to(from, to, false);
        }
    }

    /// What is at `from`, held as `held` (or, if `gives`, as what is there
    /// says), given to `k`: and the variable that takes it, if one does.
    fn give(&mut self, from: usize, held: Option<Rep>, gives: bool, k: &'p Consumer) -> Option<Binder> {
        match k {
            Consumer::Var(k) => {
                let to = self.place(Place::Cont(k.clone()));
                self.goes_to(from, to, gives);
                if !gives {
                    self.put(to, Thing::Held(held));
                }
            }
            Consumer::Halt => {
                if let Some(to) = self.halt {
                    self.goes_to(from, to, false);
                }
            }
            Consumer::MuTilde(x, s) => {
                self.held.insert(&x.name, x.rep.clone());
                let to = self.place(Place::Var(x.name.clone()));
                self.goes_to(from, to, false);
                self.statement(s);
                return Some(x.clone());
            }
            Consumer::Case(arms) => {
                for arm in arms {
                    self.binds(&arm.fields);
                    for (i, b) in arm.fields.iter().enumerate() {
                        let field = match &arm.ctor {
                            Some(c) => Place::Field(c.clone(), i),
                            None => Place::Tuple(i),
                        };
                        let (field, to) = (self.place(field), self.place(Place::Var(b.name.clone())));
                        self.goes_to(field, to, false);
                    }
                    self.statement(&arm.body);
                }
            }
            Consumer::Method(name, args, conts) => {
                let args = args.iter().map(|a| self.producer(a)).collect();
                let gives = self.here();
                let wants = conts.first().and_then(|k| self.give(gives, None, true, k));
                self.sites.push(Site { at: self.at.clone(), name: name.clone(), recv: from, args, gives, wants });
                let site = self.sites.len() - 1;
                self.calls.entry(from).or_default().push(site);
                for t in self.has[from].clone() {
                    self.called(site, &t);
                }
            }
        }
        None
    }

    fn statement(&mut self, s: &'p Statement) {
        if !self.read.insert(s) {
            return;
        }
        match s {
            Statement::At(_, s) => self.statement(s),
            Statement::Cut(Producer::Mu(k, body), c) => {
                self.statement(body);
                let from = self.place(Place::Cont(k.clone()));
                self.give(from, None, true, c);
            }
            Statement::Cut(p, c) => {
                let (from, held) = self.producer(p);
                self.give(from, held, false, c);
            }
            Statement::Let(x, p, s) => {
                let (from, _) = self.producer(p);
                self.held.insert(&x.name, x.rep.clone());
                let to = self.place(Place::Var(x.name.clone()));
                self.goes_to(from, to, false);
                self.statement(s);
            }
            Statement::Call(f, args, conts) => {
                let args: Vec<_> = args.iter().map(|a| self.producer(a).0).collect();
                let Some(d) = self.defs.get(f).copied() else { return };
                for (from, b) in args.into_iter().zip(&d.params) {
                    let to = self.place(Place::Var(b.name.clone()));
                    self.goes_to(from, to, false);
                }
                for (j, k) in d.conts.iter().zip(conts) {
                    let from = self.place(Place::Cont(j.clone()));
                    self.give(from, None, true, k);
                }
            }
            Statement::Prim(op, args, conts) => {
                let reads = matches!(op.as_str(), "arrayGet" | "arrayGetOr" | "getRef" | "stGetArray" | "arrayPop" | "getCompact");
                let stored = self.place(Place::Stored);
                for a in args {
                    let (from, _) = self.producer(a);
                    self.goes_to(from, stored, false);
                }
                let from = if reads { stored } else { self.here() };
                for k in conts {
                    self.give(from, None, false, k);
                }
            }
            Statement::Perform(op, args, k) => {
                self.each(args, |i| Place::Op(op.clone(), i));
                let from = self.place(Place::Gives(op.clone()));
                let held = self.ops.get(op).cloned();
                self.give(from, held, false, k);
            }
            Statement::Handle(h) => {
                let gives = self.here();
                self.handles.push(gives);
                let handle = self.handles.len() - 1;
                for c in &h.clauses {
                    self.binds(&c.params);
                    for (i, b) in c.params.iter().enumerate() {
                        let (from, to) = (self.place(Place::Op(c.op.clone(), i)), self.place(Place::Var(b.name.clone())));
                        self.goes_to(from, to, false);
                    }
                    let r = self.place(Place::Var(c.resumption.clone()));
                    self.held.insert(&c.resumption, Rep::Ptr);
                    self.put(r, Thing::Resume(c.op.clone(), handle));
                    let k = self.place(Place::Cont(c.cont.clone()));
                    self.goes_to(k, gives, true);
                    self.statement(&c.body);
                }
                let (x, k, s) = &h.ret;
                self.held.insert(&x.name, x.rep.clone());
                let (from, to) = (self.place(Place::Cont(h.body_cont.clone())), self.place(Place::Var(x.name.clone())));
                self.goes_to(from, to, false);
                let k = self.place(Place::Cont(k.clone()));
                self.goes_to(k, gives, true);
                self.statement(s);
                self.statement(&h.body);
                self.give(gives, None, true, &h.cont);
            }
            Statement::Error(_) => {}
        }
    }

    /// The call `site`, of `t`.
    fn called(&mut self, site: usize, t: &Thing) {
        let args: Vec<usize> = self.sites[site].args.iter().map(|a| a.0).collect();
        let gives = self.sites[site].gives;
        match t {
            Thing::Object(o) => {
                let Some(m) = self.objects[*o].iter().find(|m| m.name == self.sites[site].name) else { return };
                for (from, b) in args.into_iter().zip(&m.params) {
                    let to = self.place(Place::Var(b.name.clone()));
                    self.goes_to(from, to, false);
                }
                if let Some(k) = m.conts.first() {
                    let k = self.place(Place::Cont(k.clone()));
                    self.goes_to(k, gives, true);
                }
            }
            Thing::Resume(op, handle) => {
                let to = self.place(Place::Gives(op.clone()));
                args.into_iter().for_each(|from| self.goes_to(from, to, false));
                self.goes_to(self.handles[*handle], gives, true);
            }
            _ => {}
        }
    }

    fn settle(&mut self) {
        while let Some((at, t)) = self.work.pop() {
            for (to, held) in self.to[at].clone() {
                if held || !matches!(t, Thing::Held(_)) {
                    self.put(to, t.clone());
                }
            }
            for site in self.calls.get(&at).cloned().unwrap_or_default() {
                self.called(site, &t);
            }
        }
    }

    /// Every way `r` may be: what the descriptor of a variable may say.
    /// `None` if it is not known.
    fn ways(&self, r: &Rep, deep: usize) -> Option<Vec<Rep>> {
        let Rep::Var(a) = r else { return Some(vec![r.clone()]) };
        let at = self.ids.get(&Place::Var(self.descs.get(a.as_str())?.to_string()))?;
        let mut out = Vec::new();
        for t in &self.has[*at] {
            if let Thing::Desc(r) = t {
                let more = if deep > 8 { None } else { self.ways(r, deep + 1) };
                out.extend(more?);
            }
        }
        (!out.is_empty()).then_some(out)
    }

    fn wrong(&self) -> Vec<String> {
        let mut out = Vec::new();
        for s in &self.sites {
            let objects: Vec<&Method> = self.has[s.recv]
                .iter()
                .filter_map(|t| match t {
                    Thing::Object(o) => self.objects[*o].iter().find(|m| m.name == s.name),
                    _ => None,
                })
                .collect();
            // (a resumption takes what its operation gives)
            let resumed = self.has[s.recv].iter().filter_map(|t| match t {
                Thing::Resume(op, _) => self.ops.get(op),
                _ => None,
            });
            let resumed: Vec<&Rep> = resumed.collect();
            if objects.is_empty() && resumed.is_empty() {
                continue;
            }
            for (i, (_, held)) in s.args.iter().enumerate() {
                let Some(given) = held.as_ref().and_then(|r| self.ways(r, 0)) else { continue };
                // (one that takes a box is nowhere but where its clause
                // resumes, or a part of that, as it is no function that
                // whatever else may be there is one like: so it is held to
                // by itself)
                if i == 0 && resumed.contains(&&Rep::Any) && unfit(&given, &[Rep::Any], |g, t| goes(g, t)) {
                    out.push(format!("in {}: a resumption is given {}, and takes `any`", s.at, listed(&given)));
                    continue;
                }
                let takes = objects.iter().filter_map(|m| m.params.get(i)).map(|b| &b.rep).chain(resumed.iter().copied().filter(|_| i == 0));
                let takes: Vec<Option<Vec<Rep>>> = takes.map(|r| self.ways(r, 0)).collect();
                if takes.iter().any(Option::is_none) {
                    continue;
                }
                let takes: Vec<Rep> = takes.into_iter().flatten().flatten().collect();
                if unfit(&given, &takes, |g, t| goes(g, t)) {
                    out.push(format!("in {}: a function is given {}, and takes {}", s.at, listed(&given), listed(&takes)));
                }
            }
            let Some(wanted) = s.wants.as_ref().and_then(|b| self.ways(&b.rep, 0)) else { continue };
            let gives: Vec<Option<Vec<Rep>>> = self.has[s.gives]
                .iter()
                .filter_map(|t| match t {
                    Thing::Held(r) => Some(r.as_ref().and_then(|r| self.ways(r, 0))),
                    _ => None,
                })
                .collect();
            if gives.is_empty() || gives.iter().any(Option::is_none) {
                continue;
            }
            let gives: Vec<Rep> = gives.into_iter().flatten().flatten().collect();
            if unfit(&wanted, &gives, |w, g| goes(g, w)) {
                out.push(format!("in {}: what a function gives is wanted as {}, and it gives {}", s.at, listed(&wanted), listed(&gives)));
            }
        }
        out.sort();
        out.dedup();
        out
    }
}

/// Whether something that may be held each of `ways` cannot be what every
/// function there, which has it as one of `theirs`, says: none fits, or it
/// may be a word and each has it as `any`.
fn unfit(ways: &[Rep], theirs: &[Rep], fits: impl Fn(&Rep, &Rep) -> bool) -> bool {
    let of_any = theirs.iter().all(|t| *t == Rep::Any);
    let fit = |w: &Rep| theirs.iter().any(|t| fits(w, t));
    !ways.iter().any(fit) || of_any && !ways.iter().all(fit)
}

fn listed(reps: &[Rep]) -> String {
    let mut each: Vec<String> = reps.iter().map(|r| format!("`{r}`")).collect();
    each.sort();
    each.dedup();
    each.join(" or ")
}
