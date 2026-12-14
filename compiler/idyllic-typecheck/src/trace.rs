//! What something does when it runs, for [`super::calls`]: each call it makes,
//! and how what is given compares with what it was given itself.
//!
//! It is gone through as a program goes through it, which is strict: what is
//! given to a function, what a `let` names and what a `case` looks at are
//! computed where they are written, used or not, so `f n = let u = f n in 3`
//! calls `f`. Functions are applied as they come, with the values of what they
//! have in them, so that a call made through a local definition is seen with
//! what it is given. A `case` on what is known takes its alternative; on what
//! is not, each is gone through, knowing what it was a `case` of, and, of a
//! test, what the test said.
//!
//! What a value is, where it is a function, is why there are values here. What
//! is data may be anything: what comes of a call is a variable of which nothing
//! is known.
//!
//! What may call one of the group is a function that names one
//! ([`Graph::concerned`]), and everything that is done with one is here, so that
//! none is passed over:
//!
//! * it is applied: its body is gone through ([`Walk::give`]), here, or, after
//!   [`MOST_STEPS`] of them, as a node;
//! * it is given to something: that is called ([`Walk::reach`]), and is a node
//!   that knows it, or it goes where nothing is known of it;
//! * it goes where nothing is known of it ([`Walk::escape`]): its body is gone
//!   through, given anything. One inside itself is a node, given anything. (So a
//!   value is to have been computed, with every function it comes to in it; one
//!   that is a call still to be made is made here);
//! * it is put in something, or is what something comes to: that is a value with
//!   it in it, of which the same is to be said;
//! * nothing is done with it.

use super::calls::{arguments, written_alike, Graph, What};
use super::core::{CaseAlt, Core, Head, Lvl};
use super::heads::starts_with_case;
use super::termination::{arity, lambdas_of, place, slot, slots, Rel, Slot, Summary};
use super::value::{vvar, Elim, Env, Value};
use idyllic_ast::Lit;
use idyllic_builtins::Prim;
use std::rc::Rc;

/// The most functions a node applies as it goes, and how many more for each
/// application written in it; after that each is a node.
pub(super) const MOST_STEPS: usize = 400;
const STEPS_EACH: usize = 16;

/// The most tests inside each other that are looked in for what they say.
const MOST_TESTS: usize = 8;

/// The level of the first of the variables that stand for what a call gives
/// back, past any there is.
const GIVEN_BACK: Lvl = 1 << 40;

/// A variable (or, of what a node knows, a parameter), a number, or anything
/// else, in a comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Atom {
    Var(Lvl),
    Lit(i64),
    Other,
}

/// What a test says: `lo < hi`, or `lo <= hi`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Fact {
    lo: Atom,
    hi: Atom,
    strict: bool,
}

/// Where a variable came from: which parameter, and how it relates to it.
type Origin = Option<(usize, Rel)>;

/// Going through a node.
pub(super) struct Walk<'a, 'b> {
    pub(super) graph: &'a mut Graph<'b>,
    from: usize,
    /// the level of the node's first parameter
    base: Lvl,
    /// for each variable from `base` on: which parameter it came out of, and
    /// whether it is smaller than it
    origin: Vec<Origin>,
    /// those that are functions in something smaller, whose every result is:
    /// the `k` of `Get k`, by which `k s` is smaller than `Get k` too
    branches: Vec<Lvl>,
    /// the splits around here: the constructor, the levels its arguments were
    /// bound at, and where the variable split came from.  That constructor
    /// applied to those variables is the variable again, so `ack (S m) n` passes
    /// `ack`'s own first argument back.
    splits: Vec<(usize, Vec<Lvl>, Origin)>,
    /// what the tests around here say
    facts: Vec<Fact>,
    /// the functions being gone through of which nothing is known, each inside
    /// the one before
    escaping: Vec<Rc<Core>>,
    /// the values of which nothing is known that have been gone through here
    /// already, under no test that is not around here too
    escaped: Vec<Rc<Value>>,
    /// in what stays in a normal form, the level of the first variable there:
    /// nothing is ever known of it, nor of any after it
    kept: Option<Lvl>,
    /// whether what is gone through next is where a definition starts, the
    /// `case`s of which are to choose before it unfolds in a type
    starts: bool,
    /// how many functions may be applied here, and how many have been
    most: usize,
    steps: usize,
    given_back: usize,
}

impl<'a, 'b> Walk<'a, 'b> {
    pub(super) fn new(graph: &'a mut Graph<'b>, from: usize, base: Lvl, arity: usize, facts: Vec<Fact>) -> Walk<'a, 'b> {
        let at = |a: Atom| if let Atom::Var(p) = a { Atom::Var(base + p) } else { a };
        Walk {
            graph,
            from,
            base,
            origin: (0..arity).map(|p| Some((p, Rel::Same))).collect(),
            branches: Vec::new(),
            splits: Vec::new(),
            facts: facts.into_iter().map(|f| Fact { lo: at(f.lo), hi: at(f.hi), strict: f.strict }).collect(),
            escaping: Vec::new(),
            escaped: Vec::new(),
            kept: None,
            starts: false,
            most: MOST_STEPS,
            steps: 0,
            given_back: 0,
        }
    }

    fn lvl(&self) -> Lvl {
        self.base + self.origin.len()
    }

    /// More functions may be applied in what more is written in.
    pub(super) fn allow(&mut self, body: &Rc<Core>) {
        let written = std::cell::Cell::new(0);
        body.transform(0, &|c, _| {
            written.set(written.get() + matches!(&**c, Core::App(..)) as usize);
            None
        });
        self.most = MOST_STEPS + STEPS_EACH * written.get();
    }

    /// A body, and what is given to what that comes to; `starts` if it is a
    /// definition's.
    pub(super) fn compute(&mut self, env: &Env, body: &Rc<Core>, more: &[Rc<Value>], starts: bool) {
        let starts = starts && starts_with_case(body);
        self.starts = starts;
        let v = self.term(env, body);
        self.starts = starts;
        let v = self.give(v, more.to_vec());
        // (what a function in an alternative does with more is not where the
        // definition starts)
        self.starts = starts && more.is_empty();
        self.escape(&v);
        self.starts = false;
    }

    /// A function, given these.
    pub(super) fn run(&mut self, f: &Rc<Value>, args: &[Rc<Value>]) {
        let Value::Lam(_, cl) = &**f else { return };
        self.allow(&cl.body);
        self.compute(&cl.env.push(args[0].clone()), &cl.body, &args[1..], false);
    }

    /// Part of a record, which is made.
    pub(super) fn make(&mut self, env: &Env, field: &Rc<Core>) {
        self.term(env, field);
    }

    /// What a call gives back.
    fn anything(&mut self) -> Rc<Value> {
        self.given_back += 1;
        vvar(GIVEN_BACK + self.given_back, "x")
    }

    // --- terms ---------------------------------------------------------------

    /// What a term comes to, having gone through what computing it does.
    fn term(&mut self, env: &Env, c: &Rc<Core>) -> Rc<Value> {
        let chk = self.graph.chk;
        let starts = std::mem::take(&mut self.starts);
        match &**c {
            Core::Runtime(_, inner) => {
                self.starts = starts;
                self.term(env, inner)
            }
            Core::Opaque(u, x) => self.reach(*u, x, Vec::new(), None),
            Core::Meta(m) => match self.graph.solution(*m) {
                Some(c) => self.term(&Env::empty(), &c),
                None => chk.eval(env, c),
            },
            Core::App(..) => {
                let (mut head, mut given) = (c, Vec::new());
                loop {
                    match &**head {
                        Core::App(f, a) => {
                            given.push(a);
                            head = f;
                        }
                        Core::Runtime(_, inner) => head = inner,
                        _ => break,
                    }
                }
                given.reverse();
                let args: Vec<Rc<Value>> = given.into_iter().map(|a| self.term(env, a)).collect();
                match &**head {
                    Core::Opaque(u, x) => self.reach(*u, x, args, None),
                    _ => {
                        let f = self.term(env, head);
                        self.give(f, args)
                    }
                }
            }
            Core::Let(_, e, body) => {
                let v = self.term(env, e);
                self.starts = starts;
                self.term(&env.push(v), body)
            }
            Core::Case(scrutinee, alts) => {
                let v = self.term(env, scrutinee);
                self.case(v, env, alts, starts)
            }
            Core::BoxIntro(a) => Rc::new(Value::BoxIntro(self.term(env, a))),
            Core::Unbox(a) => {
                let v = self.term(env, a);
                chk.vunbox(chk.force_named(v))
            }
            // a handler's clauses are run by what is handled, and what it gives
            // back goes to one of them
            Core::Handle(body, ret, ops) => {
                for part in std::iter::once(body).chain([ret]).chain(ops.iter().map(|op| &op.body)) {
                    let v = self.term(env, part);
                    self.escape(&v);
                }
                self.anything()
            }
            // (a type with a call in it is one to be computed, by the checker)
            Core::Pi { grade, in_type, dom, cod, name, .. } => {
                for part in [grade, in_type, dom] {
                    self.term(env, part);
                }
                let x = vvar(self.lvl(), name.clone());
                self.under(1, None, |w| {
                    w.term(&env.push(x), cod);
                });
                chk.eval(env, c)
            }
            Core::BoxTy(a, b) | Core::Comp(a, b) | Core::GradeAdd(a, b) | Core::GradeMul(a, b) | Core::GradeRange(a, b) => {
                self.term(env, a);
                self.term(env, b);
                chk.eval(env, c)
            }
            Core::Row(labels, tails) => {
                for part in labels.iter().chain(tails) {
                    self.term(env, part);
                }
                chk.eval(env, c)
            }
            Core::Type(_) | Core::LitTy(_) | Core::Lit(_) | Core::Prim(_) | Core::Var(..) | Core::Lam(..) | Core::GradeLit(_) | Core::Error => {
                chk.eval(env, c)
            }
        }
    }

    fn case(&mut self, v: Rc<Value>, env: &Env, alts: &Rc<Vec<CaseAlt>>, starts: bool) -> Rc<Value> {
        let chk = self.graph.chk;
        let v = self.head(v);
        if let Some((alt, fields)) = chk.choose(&v, alts) {
            let env = fields.into_iter().fold(env.clone(), |env, f| env.push(f));
            self.starts = starts;
            return self.term(&env, &alt.body);
        }
        // (what is looked in, and cannot be, may be taken apart there)
        self.escape(&v);
        let mut concerned = false;
        for alt in alts.iter() {
            concerned |= self.alternative(&v, env, alt, starts, |w, env| {
                w.starts = starts;
                let r = w.term(env, &alt.body);
                w.graph.concerned(&r)
            });
        }
        // (what comes of it is of no more use than what comes of a call, if it
        // is data)
        let waits = chk.apply_spine(v, &[Elim::Case(env.clone(), alts.clone())]);
        if !concerned && self.graph.concerned(&waits) {
            return self.anything();
        }
        waits
    }

    /// Something in an alternative of a `case` on `v`, of which nothing is
    /// known: what comes out of a split is smaller than what went in; and a
    /// branch of a test knows what the test said. In a normal form that is so
    /// only of one that a definition `starts` with: any other is there, waiting,
    /// with nothing known of what it has.
    fn alternative<T>(&mut self, v: &Rc<Value>, env: &Env, alt: &CaseAlt, starts: bool, each: impl FnOnce(&mut Self, &Env) -> T) -> T {
        let lvl = self.lvl();
        let n = alt.vars.len();
        if self.graph.everywhere && !starts {
            let env = alt.vars.iter().enumerate().fold(env.clone(), |env, (i, x)| env.push(vvar(lvl + i, x.clone())));
            let kept = self.kept;
            self.kept = kept.or(Some(lvl));
            let out = self.under(n, None, |w| each(w, &env));
            self.kept = kept;
            return out;
        }
        let whole = self.origin_of(v);
        let env = alt.vars.iter().enumerate().fold(env.clone(), |env, (i, x)| env.push(vvar(lvl + i, x.clone())));
        let before = self.facts.len();
        if let Head::Bool(b) = alt.head {
            let says = pick(self.condition(v, MOST_TESTS), b);
            self.facts.extend(says);
        }
        let branches = self.branches.len();
        if let Head::Con(c) = alt.head {
            self.splits.push((c, (lvl..lvl + n).collect(), whole));
            let found = self.branches_of(c, n, lvl);
            self.branches.extend(found);
        }
        let out = self.under(n, whole.map(|(p, _)| (p, Rel::Smaller)), |w| each(w, &env));
        if let Head::Con(_) = alt.head {
            self.splits.pop();
        }
        self.branches.truncate(branches);
        self.facts.truncate(before);
        out
    }

    /// Which of the `n` variables a constructor's split binds, from `lvl`, are
    /// functions each of whose results is part of what was split, as a smaller
    /// tree is: a node with so many branches. Not if what it gives is of a type
    /// that goes by what it takes, which may be one that the split's is in, as
    /// `(a : Type) -> a` may; nor if it has effects, by which something else
    /// says what it gives.
    fn branches_of(&self, c: usize, n: usize, lvl: Lvl) -> Vec<Lvl> {
        let chk = self.graph.chk;
        let (Some(info), Some(ty)) = (chk.ctors.get(&c), chk.constants.get(&c)) else { return Vec::new() };
        let (mut ty, mut out) = (ty.clone(), Vec::new());
        let before = (info.params + info.fields).saturating_sub(n);
        for i in 0..info.params + info.fields {
            let Value::Pi { dom, cod, .. } = &*chk.force(ty) else { break };
            if i >= before && self.is_branch(dom, lvl + n) {
                out.push(lvl + i - before);
            }
            let x = if i >= before { lvl + i - before } else { GIVEN_BACK };
            ty = chk.apply(cod, vvar(x, "x"));
        }
        out
    }

    fn is_branch(&self, ty: &Rc<Value>, lvl: Lvl) -> bool {
        let chk = self.graph.chk;
        let (mut ty, mut end) = (chk.force(ty.clone()), lvl);
        while let Value::Pi { cod, .. } = &*ty {
            end += 1;
            let next = chk.force(chk.apply(cod, vvar(end - 1, "x")));
            ty = next;
        }
        if end == lvl || matches!(&*ty, Value::Comp(..)) {
            return false;
        }
        let depends = std::cell::Cell::new(false);
        chk.quote(end, ty).transform(0, &|c, d| {
            depends.set(depends.get() || matches!(&**c, Core::Var(i, _) if *i >= d && i - d < end - lvl));
            None
        });
        !depends.get()
    }

    fn under<T>(&mut self, n: usize, origin: Origin, each: impl FnOnce(&mut Self) -> T) -> T {
        let (before, escaped) = (self.origin.len(), self.escaped.len());
        self.origin.extend(std::iter::repeat_n(origin, n));
        let out = each(self);
        self.origin.truncate(before);
        self.escaped.truncate(escaped);
        out
    }

    // --- functions -----------------------------------------------------------

    /// A value as it is: a definition that is given something of the group is
    /// left as it is, since unfolding it is running it.
    fn head(&self, v: Rc<Value>) -> Rc<Value> {
        let v = self.graph.chk.force_named(v);
        match &*v {
            Value::Opaque(..) if !self.graph.concerned(&v) => self.graph.chk.force(v),
            _ => v,
        }
    }

    /// What a function comes to, given these.
    fn give(&mut self, mut f: Rc<Value>, mut args: Vec<Rc<Value>>) -> Rc<Value> {
        let chk = self.graph.chk;
        let mut starts = std::mem::take(&mut self.starts);
        while !args.is_empty() {
            f = self.head(f);
            if !self.graph.concerned(&f) && !args.iter().any(|a| self.graph.concerned(a)) {
                // (what has nothing to do with the group, a library's, is not
                // gone through; and a number that is still to be computed, as
                // `fib 30`, is not, as any would do)
                let prim = matches!(&*f, Value::Prim(..));
                for a in args {
                    let a = if prim && self.is_call(&a) { self.anything() } else { a };
                    f = chk.vapp(chk.force_named(f), a);
                }
                return f;
            }
            match &*f {
                Value::Lam(_, cl) => {
                    self.steps += 1;
                    if self.spent(1) {
                        args.insert(0, f.clone());
                        self.call(What::Function, &args, args.len());
                        return self.anything();
                    }
                    let env = cl.env.push(args.remove(0));
                    f = self.term(&env, &cl.body);
                    starts = false;
                }
                Value::Opaque(u, x, sp) if arguments(sp).is_some() => return self.reach(*u, x, args, arguments(sp)),
                _ if waiting(&f).is_some() => return self.each_way(&f, &args, starts),
                // a variable, or what came of a call: nothing is known of it
                _ => {
                    args.iter().for_each(|a| self.escape(a));
                    return self.anything();
                }
            }
        }
        f
    }

    /// Whether a value is a call still to be made.
    fn is_call(&self, v: &Rc<Value>) -> bool {
        matches!(&*self.graph.chk.force_named(v.clone()), Value::Opaque(u, ..) if !self.graph.chk.ctors.contains_key(u))
    }

    /// A `case` that waits, its alternatives being functions, given these: each
    /// of them is.
    fn each_way(&mut self, f: &Rc<Value>, args: &[Rc<Value>], starts: bool) -> Rc<Value> {
        let chk = self.graph.chk;
        let Some((v, env, alts, rest)) = waiting(f) else { return self.anything() };
        let mut concerned = false;
        for alt in alts.iter() {
            concerned |= self.alternative(&v, &env, alt, starts, |w, env| {
                let starts = starts && rest.is_empty() && starts_with_case(&alt.body);
                let g = w.way(env, &alt.body, &rest, starts);
                w.starts = starts;
                let r = w.give(g, args.to_vec());
                w.graph.concerned(&r)
            });
        }
        match concerned {
            true => args.iter().fold(f.clone(), |f, a| chk.vapp(f, a.clone())),
            false => self.anything(),
        }
    }

    /// What an alternative comes to, with what is done with that. It is gone
    /// through as it was where the `case` is, and not only made a value of:
    /// `mk Z (\q -> f q)` is a call still to be made, and what `mk` makes of its
    /// function is in what that gives.
    fn way(&mut self, env: &Env, body: &Rc<Core>, rest: &[Elim], starts: bool) -> Rc<Value> {
        let chk = self.graph.chk;
        self.starts = starts;
        let mut v = self.term(env, body);
        for e in rest {
            v = match e {
                Elim::App(a) => self.give(v, vec![a.clone()]),
                e => chk.apply_spine(chk.force_named(v), std::slice::from_ref(e)),
            };
        }
        v
    }

    /// What a definition comes to, given `before`, if that was done before, and
    /// now `args`: called, if that is all it waits for.
    fn reach(&mut self, u: usize, x: &str, args: Vec<Rc<Value>>, before: Option<Vec<Rc<Value>>>) -> Rc<Value> {
        let chk = self.graph.chk;
        let had = before.as_ref().map(Vec::len);
        let mut all = before.unwrap_or_default();
        all.extend(args);
        let value = |all: Vec<Rc<Value>>| Rc::new(Value::Opaque(u, x.to_string(), all.into_iter().map(Elim::App).collect()));
        if chk.ctors.contains_key(&u) {
            return value(all);
        }
        // (one of another package's that is not recursive: what it is)
        if let Some(f) = chk.globals.get(&u).filter(|_| !chk.transparent.contains_key(&u)) {
            return self.give(f.clone(), all);
        }
        let watched = self.graph.watches(u);
        if !watched && !all.iter().any(|a| self.graph.concerned(a)) {
            let head = chk.eval(&Env::empty(), &Core::Opaque(u, x.to_string()));
            return all.into_iter().fold(head, |f, a| chk.vapp(chk.force_named(f), a));
        }
        if let Some((field, params)) = self.graph.projection(u) {
            if all.len() <= params {
                return value(all);
            }
            return self.method(field, params, all, &value);
        }
        if let Some((_, n, _)) = self.graph.record(u) {
            let n = n + self.graph.around(u);
            // (an instance's record is made when it is given all it takes)
            if all.len() == n && had != Some(n) {
                match watched && n == self.graph.around(u) {
                    true => self.graph.uses(self.from, u),
                    false => self.making(u, &all),
                }
            }
            return value(all);
        }
        if self.graph.is_function(u, &all) {
            return value(all);
        }
        if watched {
            let around = self.graph.around(u).min(all.len());
            self.call(What::Of(u, None), &all[around..], 0);
            return self.anything();
        }
        // one that computes, given this, does what it does
        if !self.spent(0) {
            let sp: Vec<Elim> = all.iter().cloned().map(Elim::App).collect();
            if let Some((env, body, n)) = chk.unfolds(u, &sp, !self.graph.everywhere) {
                self.steps += 1;
                let v = self.term(&env, &body);
                return self.give(v, all.split_off(n));
            }
        }
        self.call(What::Of(u, None), &all, all.len());
        self.anything()
    }

    /// The making of an instance, given what it takes.
    fn making(&mut self, u: usize, all: &[Rc<Value>]) {
        let args = &all[self.graph.around(u).min(all.len())..];
        self.call(What::Making(u), args, args.len());
    }

    /// The `field`th method of the instance `all` has after `params` others,
    /// given the rest.
    fn method(&mut self, field: usize, params: usize, mut all: Vec<Rc<Value>>, value: &dyn Fn(Vec<Rc<Value>>) -> Rc<Value>) -> Rc<Value> {
        let chk = self.graph.chk;
        let dictionary = self.head(all[params].clone());
        // (one written out)
        if let Value::Opaque(c, _, sp) = &*dictionary {
            if let (Some(info), Some(fields)) = (chk.ctors.get(c), arguments(sp)) {
                let Some(f) = fields.get(info.params + field) else { return Rc::new(Value::Error) };
                return self.give(f.clone(), all.split_off(params + 1));
            }
        }
        let (Some((v, given)), rest) = (self.graph.instance(&dictionary), all[params + 1..].to_vec()) else {
            // (nothing is known of which)
            self.escape(&dictionary);
            all[params + 1..].iter().for_each(|a| self.escape(a));
            return self.anything();
        };
        let Some((env, _, fields)) = self.graph.record(v) else { return self.anything() };
        let waits_for = arity(&fields[field]);
        // one that is another function, or a superclass, is that: what there was
        // to compute is computed when the instance is made
        if waits_for == 0 {
            let env = given[self.graph.around(v).min(given.len())..].iter().fold(env.clone(), |env, v| env.push(v.clone()));
            let is = chk.eval(&env, &fields[field]);
            if self.graph.has_function(&is) {
                return self.give(is, rest);
            }
        }
        if rest.len() < waits_for {
            return value(all);
        }
        // one that computes, given this, does what it does
        if !self.graph.watches(v) && !self.spent(0) {
            let env = given.iter().chain(&rest[..waits_for]).fold(env, |env, v| env.push(v.clone()));
            let body = lambdas_of(&fields[field]).1;
            if if self.graph.everywhere { chk.decides(&env, body) } else { chk.begins(&env, body) } {
                self.steps += 1;
                let r = self.term(&env, body);
                return self.give(r, rest[waits_for..].to_vec());
            }
        }
        self.call_method(v, field, &given, &rest);
        self.anything()
    }

    fn call_method(&mut self, v: usize, field: usize, given: &[Rc<Value>], rest: &[Rc<Value>]) {
        let given = &given[self.graph.around(v).min(given.len())..];
        let all: Vec<Rc<Value>> = given.iter().chain(rest).cloned().collect();
        let known_to = match self.graph.watches(v) {
            // (one of the group is its own, unless what it is given is)
            true if given.iter().any(|a| self.graph.concerned(a)) => given.len(),
            true => 0,
            false => all.len(),
        };
        self.call(What::Of(v, Some(field)), &all, known_to);
    }

    /// Whether all the functions there may be were applied here, and so many more.
    fn spent(&self, more: usize) -> bool {
        let spent = self.steps >= self.most + more;
        if spent {
            self.graph.cut_short();
        }
        spent
    }

    /// A call of something, given `args`, the first `known_to` of which it is to
    /// know, if they are functions.
    fn call(&mut self, what: What, args: &[Rc<Value>], known_to: usize) {
        // (a method of an instance that does not unfold stays as it is)
        if self.graph.everywhere && matches!(what, What::Of(u, Some(_)) | What::Making(u) if self.graph.stays(u)) {
            return args.iter().for_each(|a| self.escape(a));
        }
        if self.kept.is_some_and(|first| self.waits(what, args, first)) {
            return args.iter().for_each(|a| self.escape(a));
        }
        if self.graph.everywhere && self.kept.is_none() {
            self.kept = Some(self.lvl());
            args.iter().for_each(|a| self.escape(a));
            self.kept = None;
        }
        let facts = self.facts.clone();
        match self.graph.target(what, args, known_to, |given| facts_of(&facts, given)) {
            Some(to) => {
                let arity = self.graph.arity(to.node);
                let summary = self.summary(arity, &to.given);
                self.graph.edge(self.from, to.node, summary, to.given.len() < arity);
                // (past what it takes, nothing is known of what it is given)
                to.given.iter().skip(arity).chain(&to.escape).for_each(|a| self.escape(a));
            }
            // what it is cannot be looked at
            None => args.iter().for_each(|a| self.escape(a)),
        }
    }

    /// A value of which nothing is known of what becomes: whatever a function in
    /// it does, given anything.
    fn escape(&mut self, v: &Rc<Value>) {
        let chk = self.graph.chk;
        let starts = std::mem::take(&mut self.starts);
        let v = chk.force_named(v.clone());
        if self.kept.is_some() {
            return self.keep(&v);
        }
        if !self.graph.concerned(&v) || self.escaped.iter().any(|o| self.graph.same(o, &v)) {
            return;
        }
        self.escaped.push(v.clone());
        match &*v {
            Value::Lam(x, cl) => {
                self.steps += 1;
                if self.spent(1) || self.escaping.iter().any(|o| written_alike(o, &cl.body)) {
                    return self.call(What::Function, std::slice::from_ref(&v), 1);
                }
                self.escaping.push(cl.body.clone());
                let arg = vvar(self.lvl(), x.clone());
                self.under(1, None, |w| {
                    let r = w.term(&cl.env.push(arg), &cl.body);
                    w.escape(&r);
                });
                self.escaping.pop();
            }
            Value::BoxIntro(a) => self.escape(a),
            Value::Opaque(u, _, sp) => match arguments(sp) {
                None => self.escape_each_way(&v, starts),
                Some(args) if chk.ctors.contains_key(u) => args.iter().for_each(|a| self.escape(a)),
                Some(args) => self.escape_definition(*u, &args),
            },
            _ => self.escape_each_way(&v, starts),
        }
    }

    /// The same in a normal form, where a function is there to be seen and is
    /// not given anything: what is in it is gone through all the same, as that
    /// is made normal too.
    fn keep(&mut self, v: &Rc<Value>) {
        if !self.graph.concerned(v) {
            return;
        }
        match &**v {
            Value::Lam(x, cl) => {
                self.steps += 1;
                if self.spent(1) || self.escaping.iter().any(|o| written_alike(o, &cl.body)) {
                    return self.graph.gives_up();
                }
                self.escaping.push(cl.body.clone());
                let arg = vvar(self.lvl(), x.clone());
                self.under(1, None, |w| {
                    let r = w.term(&cl.env.push(arg), &cl.body);
                    w.escape(&r);
                });
                self.escaping.pop();
            }
            Value::BoxIntro(a) => self.escape(a),
            // (a definition that waits for more than it has stays as it is)
            Value::Opaque(_, _, sp) if arguments(sp).is_some() => arguments(sp).into_iter().flatten().for_each(|a| self.escape(&a)),
            _ => self.escape_each_way(v, false),
        }
    }

    /// Whether a call stays as it is in a normal form, whatever the variables
    /// around that come to be: what it looks at first is one of those that are
    /// bound in it, from `first` on.
    fn waits(&self, what: What, args: &[Rc<Value>], first: Lvl) -> bool {
        let (env, body, n) = match what {
            What::Of(u, None) => match self.graph.definition(u) {
                Some((env, core)) => (env, lambdas_of(&core).1.clone(), arity(&core)),
                None => return true,
            },
            // (a method is a function in a record, which is there as soon as it is
            // given all it takes)
            What::Of(u, Some(i)) => return self.graph.record(u).is_none_or(|(_, n, fields)| args.len() < n + arity(&fields[i])),
            What::Making(_) | What::Function => return false,
        };
        if args.len() < n {
            return true;
        }
        self.waits_on(&args[..n].iter().fold(env, |env, a| env.push(a.clone())), &body, first)
    }

    fn waits_on(&self, env: &Env, c: &Rc<Core>, first: Lvl) -> bool {
        let chk = self.graph.chk;
        match &**c {
            Core::Runtime(_, inner) => self.waits_on(env, inner, first),
            Core::Let(_, e, body) => self.waits_on(&env.push(chk.eval(env, e)), body, first),
            Core::Case(scrutinee, alts) => {
                let v = self.head(chk.eval(env, scrutinee));
                match chk.choose(&v, alts) {
                    Some((alt, fields)) => self.waits_on(&fields.into_iter().fold(env.clone(), |e, f| e.push(f)), &alt.body, first),
                    None => matches!(&*v, Value::Rigid(l, ..) if *l >= first && *l < GIVEN_BACK),
                }
            }
            _ => false,
        }
    }

    fn escape_each_way(&mut self, v: &Rc<Value>, starts: bool) {
        let Some((v, env, alts, rest)) = waiting(v) else { return };
        for alt in alts.iter() {
            self.alternative(&v, &env, alt, starts, |w, env| {
                let starts = starts && rest.is_empty() && starts_with_case(&alt.body);
                let r = w.way(env, &alt.body, &rest, starts);
                w.starts = starts;
                w.escape(&r);
            });
        }
    }

    /// The same of a definition that waits for more than `args`.
    fn escape_definition(&mut self, u: usize, args: &[Rc<Value>]) {
        if let Some((field, params)) = self.graph.projection(u) {
            match args.get(params).and_then(|d| self.graph.instance(d)) {
                Some((v, given)) => self.call_method(v, field, &given, &args[params + 1..]),
                None => args.iter().for_each(|a| self.escape(a)),
            }
        } else if let Some((_, n, fields)) = self.graph.record(u) {
            if args.len() < n + self.graph.around(u) {
                self.making(u, args);
            }
            // (any method of it, with anything)
            (0..fields.len()).for_each(|i| self.call_method(u, i, args, &[]));
        } else {
            let (around, known_to) = match self.graph.watches(u) {
                true => (self.graph.around(u).min(args.len()), 0),
                false => (0, args.len()),
            };
            self.call(What::Of(u, None), &args[around..], known_to);
        }
    }

    // --- sizes ---------------------------------------------------------------

    /// Where a value came from. (A box is as large as what is in it.)
    fn origin_of(&self, v: &Rc<Value>) -> Origin {
        let chk = self.graph.chk;
        match &*self.head(v.clone()) {
            Value::Rigid(l, _, sp) if sp.iter().all(|e| matches!(e, Elim::Unbox)) => *self.origin.get(l.checked_sub(self.base)?)?,
            Value::Rigid(l, _, sp) if self.branches.contains(l) && sp.iter().all(|e| matches!(e, Elim::App(_))) => {
                self.origin.get(l.checked_sub(self.base)?)?.filter(|(_, r)| *r == Rel::Smaller)
            }
            Value::BoxIntro(a) => self.origin_of(a),
            // a split variable, put back together
            Value::Opaque(u, _, sp) => {
                let args = arguments(sp)?;
                // (its type's parameters are no part of it, and are written
                // where it is put back together: the `a` of `x :: xs`)
                let params = chk.ctors.get(u)?.params;
                let is = |a: &Rc<Value>, l: &Lvl| matches!(&*self.head(a.clone()), Value::Rigid(k, _, sp) if k == l && sp.is_empty());
                self.splits.iter().rev().find_map(|(c, vars, origin)| {
                    let same = c == u && args.len() == vars.len() && args.iter().zip(vars).skip(params).all(|(a, l)| is(a, l));
                    same.then_some(*origin).flatten()
                })
            }
            _ => None,
        }
    }

    /// The parameter a value is, as it is.
    fn param(&self, v: &Rc<Value>) -> Option<usize> {
        self.origin_of(v).filter(|(_, r)| *r == Rel::Same).map(|(p, _)| p)
    }

    /// A parameter plus or minus a number: which, and by how much.
    fn stepped(&self, v: &Rc<Value>) -> Option<(usize, i64)> {
        let v = self.head(v.clone());
        let Value::Prim(p, args) = &*v else { return None };
        let [a, b] = &args[..] else { return None };
        let number = |v: &Rc<Value>| match &*self.head(v.clone()) {
            Value::Lit(Lit::Int(k)) if *k >= 1 => Some(*k),
            _ => None,
        };
        match p {
            Prim::IntSub => Some((self.param(a)?, -number(b)?)),
            Prim::IntAdd => match (self.param(a), number(b), number(a), self.param(b)) {
                (Some(p), Some(k), ..) | (.., Some(k), Some(p)) => Some((p, k)),
                _ => None,
            },
            _ => None,
        }
    }

    fn fact_param(&self, a: Atom) -> Option<usize> {
        let Atom::Var(l) = a else { return None };
        match self.origin.get(l.checked_sub(self.base)?) {
            Some(Some((p, Rel::Same))) => Some(*p),
            _ => None,
        }
    }

    fn atom(&self, v: &Rc<Value>) -> Atom {
        match &*self.head(v.clone()) {
            Value::Rigid(l, _, sp) if sp.is_empty() => Atom::Var(*l),
            Value::Lit(Lit::Int(n)) => Atom::Lit(*n),
            _ => Atom::Other,
        }
    }

    /// What a test says where it is true, and where it is false: `a < b`, or
    /// else `b <= a`; and of a `case` on another test, what each says where it
    /// can be so: `not t`, `s && t`, `s || t`.
    fn condition(&self, v: &Rc<Value>, depth: usize) -> (Vec<Fact>, Vec<Fact>) {
        let chk = self.graph.chk;
        let v = self.head(v.clone());
        // (one by a definition, `both s t`: what that comes to)
        let v = match &*v {
            Value::Opaque(u, _, sp) if arguments(sp).is_some() && !self.graph.concerned(&v) => chk.unfold_stuck(*u, sp).unwrap_or(v),
            _ => v,
        };
        if depth == 0 {
            return (Vec::new(), Vec::new());
        }
        if let Value::Prim(Prim::IntLt, args) = &*v {
            if let [a, b] = &args[..] {
                let (a, b) = (self.atom(a), self.atom(b));
                return (vec![Fact { lo: a, hi: b, strict: true }], vec![Fact { lo: b, hi: a, strict: false }]);
            }
        }
        let nothing = (Vec::new(), Vec::new());
        let Some((test, env, alts, rest)) = waiting(&v) else { return nothing };
        let gives = |b: bool| alts.iter().find(|a| a.head == Head::Bool(b)).map(|a| self.head(chk.eval(&env, &a.body)));
        let (Some(t), Some(f), true) = (gives(true), gives(false), rest.is_empty()) else { return nothing };
        let (yes, no) = self.condition(&test, depth - 1);
        let is = |v: &Rc<Value>, b: bool| matches!(&**v, Value::Lit(Lit::Bool(c)) if *c == b);
        // (it is `b` by one way alone, if the other never is)
        let when = |b: bool| match (is(&f, !b), is(&t, !b)) {
            (true, _) => [yes.clone(), pick(self.condition(&t, depth - 1), b)].concat(),
            (_, true) => [no.clone(), pick(self.condition(&f, depth - 1), b)].concat(),
            _ => Vec::new(),
        };
        (when(true), when(false))
    }

    /// Whether a test around here says `p` is above something, and far enough
    /// above the smallest there is for `k` less not to be past it: one less is
    /// not, of what is above anything.
    fn below(&self, p: usize, k: i64) -> bool {
        self.facts.iter().filter(|f| self.fact_param(f.hi) == Some(p)).any(|f| match f.lo {
            Atom::Lit(n) => n.saturating_add(f.strict.into()).checked_sub(k).is_some(),
            _ => f.strict && k == 1,
        })
    }

    /// Whether one says it is below something, and `k` more is not past the
    /// largest: one more is not, of what is below anything.
    fn above(&self, p: usize, k: i64) -> bool {
        self.facts.iter().filter(|f| self.fact_param(f.lo) == Some(p)).any(|f| match f.hi {
            Atom::Lit(n) => n.saturating_sub(f.strict.into()).checked_add(k).is_some(),
            _ => f.strict && k == 1,
        })
    }

    /// The summary of a call of what has `m` parameters with `args`.
    fn summary(&mut self, m: usize, args: &[Rc<Value>]) -> Summary {
        let n = self.graph.arity(self.from);
        let origins: Vec<Origin> = (0..m).map(|j| args.get(j).and_then(|a| self.origin_of(a))).collect();
        let params: Vec<Option<usize>> = origins.iter().map(|o| o.filter(|(_, r)| *r == Rel::Same).map(|(p, _)| p)).collect();
        let steps: Vec<Option<(usize, i64)>> = (0..m).map(|j| args.get(j).and_then(|a| self.stepped(a))).collect();
        for &(p, k) in steps.iter().flatten() {
            if !(if k < 0 { self.below(p, -k) } else { self.above(p, k) }) {
                let at_most = self.facts.iter().any(|f| self.fact_param(f.lo) == Some(p));
                self.graph.counts(k < 0, at_most);
            }
        }
        let each = |c: usize| match slot(c, m) {
            Slot::Param(j) => origins[j],
            Slot::Down(j) => match (params[j], steps[j]) {
                (Some(p), _) => Some((place(Slot::Down(p), n), Rel::Same)),
                (_, Some((p, k))) if k < 0 && self.below(p, -k) => Some((place(Slot::Down(p), n), Rel::Smaller)),
                _ => None,
            },
            Slot::Up(j) => match (params[j], steps[j]) {
                (Some(p), _) => Some((place(Slot::Up(p), n), Rel::Same)),
                (_, Some((p, k))) if k > 0 && self.above(p, k) => Some((place(Slot::Up(p), n), Rel::Smaller)),
                _ => None,
            },
        };
        (0..slots(m)).map(each).map(|s| s.filter(|(_, rel)| *rel != Rel::Unknown)).collect()
    }
}

fn pick(both: (Vec<Fact>, Vec<Fact>), b: bool) -> Vec<Fact> {
    if b { both.0 } else { both.1 }
}

/// What tests say of what a call is given, by where each is in that.
fn facts_of(facts: &[Fact], given: &[Rc<Value>]) -> Vec<Fact> {
    let at = |a: Atom| match a {
        Atom::Var(l) => {
            let is = |v: &Rc<Value>| matches!(&**v, Value::Rigid(k, _, sp) if *k == l && sp.is_empty());
            given.iter().position(is).map_or(Atom::Other, Atom::Var)
        }
        a => a,
    };
    let mut out: Vec<Fact> = Vec::new();
    for f in facts {
        let f = Fact { lo: at(f.lo), hi: at(f.hi), strict: f.strict };
        let says = [f.lo, f.hi].iter().any(|a| matches!(a, Atom::Var(_)));
        if says && !out.contains(&f) {
            out.push(f);
        }
    }
    out
}

/// A `case` that waits: on what, its alternatives and where they are, and what
/// is done with what it comes to.
#[allow(clippy::type_complexity)]
fn waiting(v: &Rc<Value>) -> Option<(Rc<Value>, Env, Rc<Vec<CaseAlt>>, Vec<Elim>)> {
    let sp = match &**v {
        Value::Opaque(_, _, sp) | Value::Rigid(_, _, sp) | Value::Stuck(_, sp) | Value::Flex(_, sp) => sp,
        _ => return None,
    };
    // (the last: what is before it is what it waits on)
    let i = sp.iter().rposition(|e| matches!(e, Elim::Case(..)))?;
    let Elim::Case(env, alts) = &sp[i] else { return None };
    let before = sp[..i].to_vec();
    let on = match &**v {
        Value::Opaque(u, x, _) => Value::Opaque(*u, x.clone(), before),
        Value::Rigid(l, x, _) => Value::Rigid(*l, x.clone(), before),
        Value::Flex(m, _) => Value::Flex(*m, before),
        Value::Stuck(h, _) if before.is_empty() => return Some((h.clone(), env.clone(), alts.clone(), sp[i + 1..].to_vec())),
        Value::Stuck(h, _) => Value::Stuck(h.clone(), before),
        _ => return None,
    };
    Some((Rc::new(on), env.clone(), alts.clone(), sp[i + 1..].to_vec()))
}
