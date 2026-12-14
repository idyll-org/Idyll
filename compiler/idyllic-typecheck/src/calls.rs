//! What calls what in a recursive group, for [`super::termination`] to see
//! whether every way round ends.
//!
//! A node is something that runs: a definition of the group; a method of an
//! instance, or the making of one; another definition, where it is given a
//! function that names one of the group; or a function that is written inside
//! one of those. Each is gone through once, as it would run, with nothing
//! known of what it is given but what is said below ([`super::trace`]), and
//! each call it makes is an edge, with how what is given compares with what
//! the caller was given. Whether the edges can go round for ever is for
//! [`super::termination`] to say.
//!
//! # What is known
//!
//! `size (Node kids) = 1 + sum (map size kids)` ends by what `map` does with
//! `size`. So a definition outside the group that is given a function is gone
//! through with that function, as a node of its own: `map`, knowing `size`,
//! calls `size` with what is in the list it has. `map (\k -> n + size k) kids`
//! is the same, knowing a function that has `n` in it; and `n` is a parameter
//! of that node, which is given the caller's, so that what becomes of it is
//! followed like anything else.
//!
//! What is known is the *shape* of what is given ([`Walk::shape`]): which
//! functions, written where, and what functions those hold in turn. All that
//! is data is a parameter. A program has so many functions written in it, so
//! there are as many nodes as there are ways to put those inside each other.
//!
//! # Every function is run somewhere
//!
//! A function that names one of the group has its body gone through wherever it
//! may be run: where it is applied; in the node that knows it; or, where
//! nothing is known of what becomes of it, where it goes to that, with nothing
//! known of what it is given ([`Walk::escape`]). Nothing is known of what
//! becomes of a function that is given to one of the group, to what does not
//! unfold or to a variable, is part of what a definition comes to, or is in
//! what a `case` waits on. That is all there is: a function is a value, and
//! there are these things to do with one, and to do nothing. One that is never
//! run never calls.
//!
//! What one of the group gives back is a variable in its caller, and so is what
//! another node does: what there is to run in it has been gone through where it
//! comes from.
//!
//! # Limits
//!
//! Functions put inside each other may be put there for ever: `k h = .. k (\j
//! -> h (S j)) ..`. There are three limits, and none of them says that
//! something ends, or leaves out a call:
//!
//! * a shape has no more than [`LARGEST`] functions, nor [`DEEPEST`] of one
//!   inside each other; and where there are [`BROAD`] nodes of one thing
//!   already, which is far more than is written in most programs, no function
//!   inside itself. One past that is a parameter, as data is, and goes where
//!   nothing is known of it: its body is gone through there. (A group that is
//!   not seen to end then is said to have this in it, [`Counted::Deep`]);
//! * a node applies no more than [`super::trace::MOST_STEPS`] functions as it
//!   goes, and some for each application it has in it, so that one with many is
//!   not short of them. After that, one that is applied is a node, and the call of it an
//!   edge. What it comes to is not known then, and that is all that is lost (and
//!   is said to be so in the same way);
//! * past [`MOST_NODES`] nodes nothing is judged: the group is taken not to
//!   end, and is said to be too large to look at ([`Counted::Many`]).
//!
//! # Instances
//!
//! An instance is a record, and each of its methods a definition: so it has a
//! node for each field, and a method of a known instance is a call of that,
//! given what the instance is given, and then what the method is. `instance
//! Show a => Show (Rose a)`, whose `show (Node x kids)` is `show x ++ show
//! kids`, shows the list by `List`'s instance, given this one for what is in
//! it: which is gone through with it, as `map` is above. One of the group's own
//! that is given something of the group, `m @{mk f}`, is a node that knows it
//! too.
//!
//! The record itself is made of those fields, and one more node does that:
//! what the fields that are no functions compute. It is done where the instance
//! is used, if it has parameters. With none it is done once, before anything
//! uses it, so only its own making can go round: `instance K Int where lo = f
//! 3; f x = x + 1` uses the record to make `lo`, before it is made.
//!
//! # What is not gone through
//!
//! A definition whose type says `! Div` by the arguments it has lambdas for:
//! whatever calls it has `Div` too, so all of a way round that goes through it
//! says so. (With fewer, `m x = let g = m x in \y -> y` at `a -> a -> a ! Div`,
//! what it does before the last has no `Div`, and is gone through.)

use super::core::{Core, Head, Lvl};
use super::termination::{arity, lambdas_of, slots, spine, terminates, Call, Counted, Ends, Summary};
use super::trace::{Fact, Walk};
use super::value::{vvar, Closure, Elim, Env, Value};
use super::{Checker, Ctx, MetaEntry};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// What a node runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum What {
    /// a definition; or a method of an instance, by its field
    Of(usize, Option<usize>),
    /// the making of an instance's record
    Making(usize),
    /// a function written inside something, which is what is known
    Function,
}

/// Something that runs.
struct Node {
    what: What,
    /// the arguments whose shape is known, by where they are
    known: Vec<(usize, Shape)>,
    /// what was known to be so where it was called, of its parameters
    facts: Vec<Fact>,
    /// how many parameters it has: the data in what is known, and then the
    /// arguments that are not
    arity: usize,
    /// how many arguments it takes, those that are known among them
    takes: usize,
    /// whether its type says that it may not end
    says_so: bool,
}

/// A function, or a record of them, with each thing in it that is data a
/// variable: the first at [`HOLE`], and so on.
#[derive(Clone)]
struct Shape {
    value: Rc<Value>,
    data: usize,
}

/// An instance: where it is, how many parameters it has, and its fields.
pub(super) type Record = (Env, usize, Rc<Vec<Rc<Core>>>);

/// The definitions being looked at, and the calls found among them.
pub(super) struct Graph<'a> {
    pub(super) chk: &'a Checker,
    pub(super) ctx: &'a Ctx,
    members: &'a [(usize, Rc<Core>)],
    /// if they are taken out from where they are, every one that is: a call of
    /// one is given all that is around it
    lifted: Option<&'a [(usize, Rc<Core>)]>,
    watched: HashSet<usize>,
    nodes: Vec<Node>,
    calls: HashSet<Call>,
    /// the same as they were found
    found: Vec<Call>,
    counted: Counted,
    /// what uses an instance with no parameters, which is made by now unless
    /// this is done in making it: which node does, and which makes that
    uses: HashSet<(usize, usize)>,
    /// what definitions are, once each has been asked for
    defined: RefCell<HashMap<usize, Option<(Env, Rc<Core>)>>>,
    projected: RefCell<HashMap<usize, Option<(usize, usize)>>>,
    recorded: RefCell<HashMap<usize, Option<Record>>>,
    /// the same of what metavariables were solved with
    solved: RefCell<HashMap<usize, Option<Rc<Core>>>>,
    /// what is at the top level, which names none of the group
    outside: HashSet<*const Value>,
    /// which functions name one of the group, by where they are: they are
    /// kept, so that nothing else comes to be there
    looked: RefCell<HashMap<*const Value, (Rc<Value>, bool)>>,
    /// what a function has in it of what is around it, by where it is written
    used: RefCell<HashMap<*const Core, (Rc<Core>, Rc<Vec<usize>>)>>,
    /// how many of the nodes are the group's own
    own: usize,
    /// whether there were too many to look at
    many: bool,
    /// whether there was a shape too large to be known whole
    deep: std::cell::Cell<bool>,
    /// whether what is asked is if each has a normal form, and not only if
    /// running it ends: see [`Graph::normalises`]
    pub(super) everywhere: bool,
    /// then, the instances of the group that do not unfold
    staying: HashSet<usize>,
    /// the calls with fewer arguments than there are to give
    handed: HashSet<Call>,
}

/// The most nodes there may be that are not the group's own.
const MOST_NODES: usize = 1000;

/// The most functions there are in a shape, and the most of one inside each
/// other; and that where there are [`BROAD`] nodes of one definition already.
const LARGEST: usize = 200;
const DEEPEST: usize = 64;
const BROAD: usize = 24;
const BROADEST: usize = 1;

/// The level of the first of the data in a shape, which its variables are past.
const HOLE: Lvl = 1 << 50;

impl<'a> Graph<'a> {
    pub(super) fn new(chk: &'a Checker, ctx: &'a Ctx, members: &'a [(usize, Rc<Core>)]) -> Graph<'a> {
        // (a name inside a definition may come to be of the group after all, by
        // an argument left out that is found to be)
        let top = members.first().and_then(|(u, _)| chk.rec_defs.iter().rev().find(|d| d.unique == *u)).map_or(0, |d| d.from);
        let outer = ctx.env.outer(ctx.lvl.saturating_sub(top));
        Graph {
            chk,
            ctx,
            members,
            lifted: None,
            watched: members.iter().map(|(u, _)| *u).collect(),
            nodes: Vec::new(),
            calls: HashSet::new(),
            found: Vec::new(),
            counted: Counted::No,
            uses: HashSet::new(),
            defined: RefCell::default(),
            projected: RefCell::default(),
            recorded: RefCell::default(),
            solved: RefCell::default(),
            outside: outer.iter().map(|v| Rc::as_ptr(&v)).chain(chk.globals.values().map(Rc::as_ptr)).collect(),
            looked: RefCell::default(),
            used: RefCell::default(),
            own: 0,
            many: false,
            deep: std::cell::Cell::new(false),
            everywhere: false,
            staying: HashSet::new(),
            handed: HashSet::new(),
        }
    }

    /// The same of definitions taken out from where they are, with all that
    /// are: see [`Checker::all_end`].
    pub(super) fn of_lifted(chk: &'a Checker, ctx: &'a Ctx, members: &'a [(usize, Rc<Core>)], all: &'a [(usize, Rc<Core>)]) -> Graph<'a> {
        Graph { lifted: Some(all), ..Graph::new(chk, ctx, members) }
    }

    /// Every call there is: from the group's own, each definition, or of an
    /// instance each field, and the record, and from what those call.
    fn find(&mut self) {
        for (u, core) in self.members {
            match self.chk.trait_record(core) {
                None => {
                    self.node(What::Of(*u, None), Vec::new(), Vec::new(), 0);
                }
                Some(_) if self.staying.contains(u) => {}
                Some((_, fields)) => {
                    self.node(What::Making(*u), Vec::new(), Vec::new(), 0);
                    for i in 0..fields.len() {
                        self.node(What::Of(*u, Some(i)), Vec::new(), Vec::new(), 0);
                    }
                }
            }
        }
        self.own = self.nodes.len();
        // (more are found as they are gone through)
        let mut at = 0;
        while at < self.nodes.len() && !self.many {
            if !self.nodes[at].says_so {
                self.go_through(at);
            }
            at += 1;
        }
        self.used_in_making();
    }

    pub(super) fn judge(&mut self) -> Ends {
        self.find();
        let sizes: Vec<usize> = self.nodes.iter().map(|n| slots(n.arity)).collect();
        let ends = !self.many && terminates(&self.found, &sizes);
        let says_so = self.nodes.iter().any(|n| n.says_so);
        let making = |c: &Call| matches!(self.nodes[c.1].what, What::Making(_));
        let without = |is: &dyn Fn(&Call) -> bool| terminates(&self.found.iter().filter(|c| !is(c)).cloned().collect::<Vec<Call>>(), &sizes);
        let counted = match ends {
            true => Counted::No,
            false if self.many => Counted::Many,
            false if without(&making) => Counted::Made,
            false if self.deep.get() => Counted::Deep,
            false if without(&|c| self.handed.contains(c)) => Counted::Handed,
            false => self.counted,
        };
        Ends { ends, counted, unknown: false, itself: false, says_so }
    }

    /// Whether making each of them normal ends, with the group unfolding: what
    /// is to unfold in a type is made normal there. That is more than running
    /// it, as a function that is never run stays in what it is given to, and
    /// what is in it is made normal too: `f n = go (\x -> f x) n`, with a `go`
    /// that does nothing with that, ends, and unfolds for ever. But nothing is
    /// ever known of `x`, so a call that looks at it first, the `size k` of
    /// `map (\k -> size k) kids`, stays as it is.
    ///
    /// And where a `case` waits, what is in it is made normal, with nothing known
    /// of what it waits for; but for the `case`s a definition starts with, as it
    /// does not unfold until those choose. So nothing in `size e = 1 + (case e of
    /// A a b -> size a + ..)` is kept from unfolding by `a` being smaller than
    /// `e`. `staying` are the instances that do not unfold.
    pub(super) fn normalises(mut self, staying: &HashSet<usize>) -> bool {
        self.everywhere = true;
        self.staying = staying.clone();
        self.judge().ends
    }

    /// Less is known than there is to know, as there was too much of it.
    pub(super) fn cut_short(&self) {
        self.deep.set(true);
    }

    /// Something is not gone through to its end, so it is not known to have one.
    pub(super) fn gives_up(&mut self) {
        self.many = true;
    }

    /// Which of the group each of them calls, or has something else do.
    pub(super) fn who_calls(&mut self) -> Vec<Vec<usize>> {
        self.find();
        let place: HashMap<usize, usize> = self.members.iter().enumerate().map(|(i, (u, _))| (*u, i)).collect();
        let of = |n: usize| match self.nodes[n].what {
            What::Of(u, _) | What::Making(u) => place.get(&u).copied(),
            What::Function => None,
        };
        let all: Vec<usize> = (0..self.members.len()).collect();
        let mut to: Vec<Vec<usize>> = vec![Vec::new(); self.nodes.len()];
        self.found.iter().for_each(|(f, g, _)| to[*f].push(*g));
        let mut out = vec![Vec::new(); self.members.len()];
        for (n, i) in (0..self.nodes.len()).filter_map(|n| Some((n, of(n)?))) {
            let (mut seen, mut next) = (HashSet::new(), to[n].clone());
            while let Some(m) = next.pop().filter(|_| !self.many) {
                if !seen.insert(m) {
                    continue;
                }
                match of(m) {
                    Some(j) if !out[i].contains(&j) => out[i].push(j),
                    Some(_) => {}
                    None => next.extend(&to[m]),
                }
            }
            if self.many {
                out[i] = all.clone();
            }
            out[i].sort_unstable();
        }
        out
    }

    /// The uses of an instance with no parameters in what making it calls, or
    /// makes, which are calls of the making.
    fn used_in_making(&mut self) {
        let ways: Vec<(usize, usize)> = self.found.iter().map(|(f, g, _)| (*f, *g)).chain(self.uses.iter().copied()).collect();
        let mut makings: Vec<usize> = self.uses.iter().map(|(_, to)| *to).collect();
        makings.sort_unstable();
        makings.dedup();
        let mut calls = Vec::new();
        for making in makings {
            let (mut reached, mut next) = (HashSet::from([making]), vec![making]);
            while let Some(at) = next.pop() {
                next.extend(ways.iter().filter(|(f, _)| *f == at).map(|(_, to)| *to).filter(|to| reached.insert(*to)));
            }
            calls.extend(self.uses.iter().filter(|(from, to)| *to == making && reached.contains(from)).copied());
        }
        calls.sort_unstable();
        calls.into_iter().for_each(|(from, to)| self.call((from, to, Vec::new())));
    }

    fn call(&mut self, call: Call) {
        if self.calls.insert(call.clone()) {
            self.found.push(call);
        }
    }

    // --- what things are ---------------------------------------------------

    /// Where a definition is, and what it is: one of the group's, or one that
    /// unfolds; or one inside another, which is done with but does not.
    pub(super) fn definition(&self, u: usize) -> Option<(Env, Rc<Core>)> {
        if let Some(known) = self.defined.borrow().get(&u) {
            return known.clone();
        }
        let found = match self.members.iter().chain(self.lifted.unwrap_or_default()).find(|(v, _)| *v == u) {
            Some((_, core)) => Some((self.ctx.env.clone(), core.clone())),
            None => match self.chk.transparent.get(&u) {
                Some(f) => Some(f.whole()),
                None => self.chk.inner.get(&u).and_then(|_| self.chk.taken_out(u)),
            },
        };
        self.defined.borrow_mut().insert(u, found.clone());
        found
    }

    /// What a metavariable was solved with: an argument that was left out is
    /// computed as one that was written is.
    pub(super) fn solution(&self, m: usize) -> Option<Rc<Core>> {
        if let Some(known) = self.solved.borrow().get(&m) {
            return known.clone();
        }
        let found = match &self.chk.metas[m] {
            MetaEntry::Solved(v, info) => Some(self.chk.solution(v, info)),
            MetaEntry::Unsolved(_) => None,
        };
        self.solved.borrow_mut().insert(m, found.clone());
        found
    }

    /// Whether the methods of an instance stay as they are in a normal form.
    pub(super) fn stays(&self, u: usize) -> bool {
        self.staying.contains(&u) || self.chk.transparent.get(&u).is_none_or(|f| f.on_case) && !self.watches(u)
    }

    pub(super) fn watches(&self, u: usize) -> bool {
        self.watched.contains(&u)
    }

    /// An instance of a trait: how many parameters it has, and its record's
    /// fields as they are written, with where that is.
    pub(super) fn record(&self, u: usize) -> Option<Record> {
        if let Some(known) = self.recorded.borrow().get(&u) {
            return known.clone();
        }
        let found = self.definition(u).and_then(|(env, core)| {
            let (n, fields) = self.chk.trait_record(&core)?;
            Some((env, n, Rc::new(fields)))
        });
        self.recorded.borrow_mut().insert(u, found.clone());
        found
    }

    /// How many arguments a reference to a definition of the group names before
    /// its own: what is around it, which is the same for all of them here.
    pub(super) fn around(&self, u: usize) -> usize {
        match self.lifted.is_none() && self.watched.contains(&u) {
            true => self.chk.around.get(&u).map_or(0, |(k, _)| *k),
            false => 0,
        }
    }

    /// How many arguments a definition that can be looked at takes before it
    /// computes.
    pub(super) fn waits_for(&self, u: usize) -> Option<usize> {
        Some(self.around(u) + arity(&self.definition(u)?.1))
    }

    /// Which field of a trait's record a definition gives of what it is
    /// given last, if that is what it is, and how many arguments come before:
    /// what a trait's method is.
    pub(super) fn projection(&self, u: usize) -> Option<(usize, usize)> {
        if let Some(known) = self.projected.borrow().get(&u) {
            return *known;
        }
        let found = self.project(u);
        self.projected.borrow_mut().insert(u, found);
        found
    }

    fn project(&self, u: usize) -> Option<(usize, usize)> {
        let (_, core) = self.definition(u)?;
        let (n, body) = lambdas_of(&core);
        let plain = |mut c: &'_ Rc<Core>| {
            while let Core::Runtime(_, inner) = &**c {
                c = inner;
            }
            c.clone()
        };
        let body = plain(body);
        let Core::Case(scrutinee, alts) = &*body else { return None };
        let ([alt], Core::Var(0, _)) = (&alts[..], &*plain(scrutinee)) else { return None };
        let (Head::Con(c), Core::Var(k, _)) = (alt.head, &*plain(&alt.body)) else { return None };
        let info = self.chk.ctors.get(&c).filter(|i| self.chk.traits.contains(&i.data))?;
        Some((alt.vars.len().checked_sub(k + 1)?.checked_sub(alt.vars.len() - info.fields)?, n.checked_sub(1)?))
    }

    /// Whether a value is what something at the top level is.
    pub(super) fn is_outside(&self, v: &Rc<Value>) -> bool {
        self.outside.contains(&Rc::as_ptr(v))
    }

    /// Whether a function names one of the group, which is found by `look` and
    /// remembered.
    pub(super) fn looked_in(&self, v: &Rc<Value>, look: impl FnOnce() -> bool) -> bool {
        if let Some((_, known)) = self.looked.borrow().get(&Rc::as_ptr(v)) {
            return *known;
        }
        let found = look();
        self.looked.borrow_mut().insert(Rc::as_ptr(v), (v.clone(), found));
        found
    }

    /// The type of an instance's `i`th field, by the trait's constructor and
    /// what the instance is for, `n` parameters being variables; and how many
    /// arguments it takes.
    fn method(&self, env: &Env, core: &Rc<Core>, n: usize, i: usize) -> Option<(Rc<Value>, usize)> {
        let (_, mut body) = lambdas_of(core);
        while let Core::Runtime(_, inner) = &**body {
            body = inner;
        }
        let (head, args) = spine(body);
        let Core::Opaque(c, _) = &**head else { return None };
        let base = self.ctx.lvl;
        let env = (base..base + n).fold(env.clone(), |env, l| env.push(vvar(l, "x")));
        let mut ty = self.chk.constants.get(c)?.clone();
        for a in args.iter().take(self.chk.ctors.get(c)?.params + i) {
            let Value::Pi { cod, .. } = &*self.chk.force(ty) else { return None };
            ty = self.chk.apply(cod, self.chk.eval(&env, a));
        }
        let Value::Pi { dom, .. } = &*self.chk.force(ty) else { return None };
        Some((dom.clone(), self.chk.arguments(base + n, dom.clone())))
    }

    // --- nodes -------------------------------------------------------------

    /// The node of something that runs, given what is known: made, if there is
    /// none yet. None if it cannot be looked at, or there are too many.
    fn node(&mut self, what: What, known: Vec<(usize, Shape)>, facts: Vec<Fact>, given: usize) -> Option<usize> {
        // (a function is known by its lambdas alone, and may give another: it is
        // to take all it is `given`)
        let given = if what == What::Function { given } else { 0 };
        let is = |n: &Node| {
            n.what == what
                && n.takes >= given
                && n.facts == facts
                && n.known.len() == known.len()
                && n.known.iter().zip(&known).all(|((i, a), (j, b))| i == j && self.same(&a.value, &b.value))
        };
        if let Some(i) = self.nodes.iter().position(is) {
            return Some(i);
        }
        let base = self.ctx.lvl;
        let (takes, says_so) = match what {
            What::Function => {
                let Value::Lam(_, cl) = &*known.first()?.1.value else { return None };
                ((1 + 1 + arity(&cl.body)).max(given), false)
            }
            What::Making(u) => (self.record(u)?.1, false),
            What::Of(u, field) => {
                let (env, core) = self.definition(u)?;
                let n = arity(&core);
                // (one taken out takes what was around it too)
                let around = match self.lifted.is_some_and(|all| all.iter().any(|(v, _)| *v == u)) {
                    true => self.chk.rec_defs.iter().rev().find(|d| d.unique == u).map_or(0, |d| d.lvl - base),
                    false if self.watched.contains(&u) => 0,
                    false => self.chk.around.get(&u).map_or(0, |(k, _)| *k),
                };
                let own = n - around;
                match field {
                    None => {
                        let says = self.chk.type_of(u, base).is_some_and(|(lvl, ty)| self.chk.declares_div(lvl, ty, own));
                        (n + self.chk.more_arguments(u, own), says)
                    }
                    Some(i) => {
                        let (_, fields) = self.chk.trait_record(&core)?;
                        let lambdas = arity(&fields[i]);
                        match self.method(&env, &core, n, i) {
                            Some((ty, m)) => (n + m.max(lambdas), self.chk.declares_div(base + n, ty, lambdas)),
                            None => (n + lambdas, false),
                        }
                    }
                }
            }
        };
        // (past all the arguments it is taken to have, it is not looked at)
        if known.iter().any(|(at, _)| *at >= takes) {
            return None;
        }
        if self.own > 0 && self.nodes.len() >= self.own + MOST_NODES {
            self.many = true;
            return None;
        }
        let data: usize = known.iter().map(|(_, s)| s.data).sum();
        let arity = data + takes - known.len();
        self.nodes.push(Node { what, known, facts, arity, takes, says_so });
        Some(self.nodes.len() - 1)
    }

    /// Everything a node does.
    fn go_through(&mut self, at: usize) {
        let base = self.ctx.lvl;
        let Node { what, known, facts, arity, takes, .. } = &self.nodes[at];
        let (what, arity, facts) = (*what, *arity, facts.clone());
        let mut next = base;
        let mut values: Vec<Option<Rc<Value>>> = vec![None; *takes];
        for (i, shape) in known {
            values[*i] = Some(self.filled(&shape.value, next));
            next += shape.data;
        }
        let values: Vec<Rc<Value>> = values
            .into_iter()
            .map(|v| {
                v.unwrap_or_else(|| {
                    next += 1;
                    vvar(next - 1, "x")
                })
            })
            .collect();
        let mut walk = Walk::new(self, at, base, arity, facts);
        match what {
            What::Function => walk.run(&values[0], &values[1..]),
            What::Making(u) => {
                let Some((env, n, fields)) = walk.graph.record(u) else { return };
                let env = values[..n].iter().fold(env, |env, v| env.push(v.clone()));
                fields.iter().for_each(|f| walk.make(&env, f));
            }
            What::Of(u, None) => {
                let Some((env, core)) = walk.graph.definition(u) else { return };
                let (n, body) = lambdas_of(&core);
                let env = values[..n].iter().fold(env, |env, v| env.push(v.clone()));
                walk.allow(body);
                walk.compute(&env, body, &values[n..], true);
            }
            What::Of(u, Some(i)) => {
                let Some((env, n, fields)) = walk.graph.record(u) else { return };
                let env = values[..n].iter().fold(env, |env, v| env.push(v.clone()));
                let (k, body) = lambdas_of(&fields[i]);
                let env = values[n..n + k].iter().fold(env, |env, v| env.push(v.clone()));
                walk.allow(body);
                walk.compute(&env, body, &values[n + k..], false);
            }
        }
    }

    // --- shapes ------------------------------------------------------------

    /// What a function has in it of what is around it, under its own variable.
    fn used(&self, body: &Rc<Core>) -> Rc<Vec<usize>> {
        if let Some((_, known)) = self.used.borrow().get(&Rc::as_ptr(body)) {
            return known.clone();
        }
        let found = RefCell::new(std::collections::BTreeSet::new());
        body.transform(0, &|c, d| {
            if let Core::Var(i, _) = &**c {
                found.borrow_mut().extend(i.checked_sub(d + 1));
            }
            None
        });
        let found = Rc::new(found.into_inner().into_iter().collect::<Vec<usize>>());
        self.used.borrow_mut().insert(Rc::as_ptr(body), (body.clone(), found.clone()));
        found
    }

    /// The shape of a function, or of what has one in it. None for data; and
    /// for what is too large for one.
    fn shape(&self, v: &Rc<Value>, s: &mut Shaping) -> Option<Rc<Value>> {
        if self.is_outside(v) {
            return self.has_function(v).then(|| v.clone());
        }
        let v = self.chk.force_named(v.clone());
        match &*v {
            Value::Lam(x, cl) => {
                let used = self.used(&cl.body);
                let env = s.within(Written::Here(cl.body.clone()), |s| {
                    let mut entries = Vec::new();
                    for i in 0..used.last().map_or(0, |i| i + 1) {
                        entries.push(match (used.binary_search(&i), cl.env.get(i)) {
                            (Ok(_), Some(v)) => self.inside(&v, s),
                            _ => Rc::new(Value::Error),
                        });
                    }
                    entries.into_iter().rev().fold(Env::empty(), |env, v| env.push(v))
                })?;
                Some(Rc::new(Value::Lam(x.clone(), Closure { env, body: cl.body.clone() })))
            }
            Value::Opaque(u, x, sp) => {
                let args = arguments(sp).filter(|_| self.has_function(&v))?;
                let args = s.within(Written::Named(*u), |s| args.iter().map(|a| Elim::App(self.inside(a, s))).collect())?;
                Some(Rc::new(Value::Opaque(*u, x.clone(), args)))
            }
            Value::BoxIntro(a) => Some(Rc::new(Value::BoxIntro(self.shape(a, s)?))),
            _ => None,
        }
    }

    /// The same of something in one: what is data is a variable.
    fn inside(&self, v: &Rc<Value>, s: &mut Shaping) -> Rc<Value> {
        if self.is_outside(v) {
            return v.clone();
        }
        if let Some(shape) = self.shape(v, s) {
            return shape;
        }
        let v = self.chk.force_named(v.clone());
        match &*v {
            // (there are only so many of these)
            Value::Lit(idyllic_ast::Lit::Bool(_)) => return v,
            Value::Opaque(u, _, sp) if sp.is_empty() && self.chk.ctors.contains_key(u) => return v,
            _ => {}
        }
        if self.concerned(&v) {
            s.escape.push(v.clone());
        }
        let is = |d: &Rc<Value>| matches!((&**d, &*v), (Value::Rigid(a, _, x), Value::Rigid(b, _, y)) if a == b && x.is_empty() && y.is_empty());
        let at = s.data.iter().position(is).unwrap_or_else(|| {
            s.data.push(v.clone());
            s.data.len() - 1
        });
        vvar(HOLE + at, "x")
    }

    /// Whether a value is a function, or has one in it, whatever it names.
    pub(super) fn has_function(&self, v: &Rc<Value>) -> bool {
        match &*self.chk.force_named(v.clone()) {
            Value::Lam(..) => true,
            Value::Opaque(u, _, sp) => arguments(sp).is_some_and(|args| match self.chk.ctors.contains_key(u) {
                true => args.iter().any(|a| self.has_function(a)),
                false => self.is_function(*u, &args),
            }),
            Value::BoxIntro(a) => self.has_function(a),
            _ => false,
        }
    }

    /// Whether a definition given `args` is a function still, or an instance,
    /// which is a record of them: what it does is all in using it.
    pub(super) fn is_function(&self, u: usize, args: &[Rc<Value>]) -> bool {
        if let Some((field, params)) = self.projection(u) {
            let Some(dictionary) = args.get(params) else { return true };
            let Some((v, _)) = self.instance(dictionary) else { return false };
            return self.record(v).is_some_and(|(_, _, fields)| args.len() - params - 1 < arity(&fields[field]));
        }
        match self.record(u) {
            Some((_, n, _)) => args.len() <= n + self.around(u),
            None => self.waits_for(u).is_some_and(|n| args.len() < n),
        }
    }

    /// An instance and what it is given, if a value is one that is known.
    pub(super) fn instance(&self, v: &Rc<Value>) -> Option<(usize, Vec<Rc<Value>>)> {
        let v = self.chk.force_named(v.clone());
        let Value::Opaque(u, _, sp) = &*v else { return None };
        let args = arguments(sp)?;
        (self.record(*u)?.1 + self.around(*u) == args.len()).then_some((*u, args))
    }

    /// Whether running something in a value may have anything to do with the
    /// group: a function in it names one, or has in it what does; or it is a
    /// call still to be made, of one or with one.
    pub(super) fn concerned(&self, v: &Rc<Value>) -> bool {
        if self.is_outside(v) {
            return false;
        }
        let v = self.chk.force_named(v.clone());
        let waiting = |sp: &[Elim]| {
            sp.iter().any(|e| match e {
                Elim::Case(env, alts) => alts.iter().any(|a| {
                    let env = a.vars.iter().fold(env.clone(), |env, x| env.push(vvar(HOLE, x.clone())));
                    self.live(&env, &a.body)
                }),
                _ => false,
            })
        };
        match &*v {
            Value::Lam(_, cl) => self.looked_in(&v, || self.live(&cl.env.push(vvar(HOLE, "_")), &cl.body)),
            Value::Opaque(u, _, sp) => match arguments(sp) {
                Some(args) if self.chk.ctors.contains_key(u) => args.iter().any(|a| self.concerned(a)),
                // (with all it takes, it is a call that is not made yet)
                Some(args) => self.looked_in(&v, || self.watches(*u) || args.iter().any(|a| self.concerned(a))),
                None => waiting(sp),
            },
            Value::Rigid(_, _, sp) | Value::Stuck(_, sp) | Value::Flex(_, sp) => waiting(sp),
            Value::BoxIntro(a) => self.concerned(a),
            _ => false,
        }
    }

    /// The same of a term, where it is.
    fn live(&self, env: &Env, c: &Rc<Core>) -> bool {
        let found = std::cell::Cell::new(false);
        c.transform(0, &|c, d| {
            if !found.get() {
                found.set(match &**c {
                    Core::Opaque(u, _) => self.watches(*u),
                    Core::Meta(m) => self.solution(*m).is_some_and(|c| self.live(&Env::empty(), &c)),
                    Core::Var(i, _) if *i >= d => env.get(i - d).is_some_and(|v| self.concerned(&v)),
                    _ => false,
                });
            }
            found.get().then(|| c.clone())
        });
        found.get()
    }

    /// Whether two values are the same: functions are where they are written in
    /// one place, and what they have of what is around them is.
    pub(super) fn same(&self, a: &Rc<Value>, b: &Rc<Value>) -> bool {
        if Rc::ptr_eq(a, b) {
            return true;
        }
        let all = |a: &[Elim], b: &[Elim]| {
            a.len() == b.len()
                && a.iter().zip(b).all(|(a, b)| match (a, b) {
                    (Elim::App(a), Elim::App(b)) => self.same(a, b),
                    (Elim::Unbox, Elim::Unbox) => true,
                    _ => false,
                })
        };
        match (&**a, &**b) {
            (Value::Lam(_, f), Value::Lam(_, g)) => {
                let same = |i: &usize| matches!((f.env.get(*i), g.env.get(*i)), (Some(a), Some(b)) if self.same(&a, &b));
                written_alike(&f.body, &g.body) && self.used(&f.body).iter().all(same)
            }
            (Value::Opaque(u, _, x), Value::Opaque(v, _, y)) => u == v && all(x, y),
            (Value::Rigid(u, _, x), Value::Rigid(v, _, y)) => u == v && all(x, y),
            (Value::Prim(p, x), Value::Prim(q, y)) => p == q && x.len() == y.len() && x.iter().zip(y).all(|(a, b)| self.same(a, b)),
            (Value::BoxIntro(a), Value::BoxIntro(b)) => self.same(a, b),
            (Value::Lit(a), Value::Lit(b)) => a == b,
            (Value::LitTy(a), Value::LitTy(b)) => a == b,
            _ => false,
        }
    }

    /// A shape with variables from a level for what is data in it.
    fn filled(&self, v: &Rc<Value>, first: Lvl) -> Rc<Value> {
        if self.is_outside(v) {
            return v.clone();
        }
        match &**v {
            Value::Rigid(l, x, sp) if *l >= HOLE => Rc::new(Value::Rigid(l - HOLE + first, x.clone(), sp.clone())),
            Value::Lam(x, cl) => {
                let entries: Vec<Rc<Value>> = cl.env.iter().map(|v| self.filled(&v, first)).collect();
                let env = entries.into_iter().rev().fold(Env::empty(), |env, v| env.push(v));
                Rc::new(Value::Lam(x.clone(), Closure { env, body: cl.body.clone() }))
            }
            Value::Opaque(u, x, sp) => {
                let each = |e: &Elim| match e {
                    Elim::App(a) => Elim::App(self.filled(a, first)),
                    e => e.clone(),
                };
                Rc::new(Value::Opaque(*u, x.clone(), sp.iter().map(each).collect()))
            }
            Value::BoxIntro(a) => Rc::new(Value::BoxIntro(self.filled(a, first))),
            _ => v.clone(),
        }
    }

    // --- calls -------------------------------------------------------------

    /// The node of something that is given `args`, the first `known_to` of
    /// them to be known if they are functions; `facts` says what is known of
    /// what it is given, where it is called.
    pub(super) fn target(&mut self, what: What, args: &[Rc<Value>], known_to: usize, facts: impl Fn(&[Rc<Value>]) -> Vec<Fact>) -> Option<Target> {
        // (where there are many of it, they are told apart by less)
        let here = |v: Option<&Rc<Value>>| if let Some(Value::Lam(_, cl)) = v.map(|v| &**v) { Some(cl.body.clone()) } else { None };
        let function = here(args.first()).filter(|_| what == What::Function);
        let is = |n: &&Node| {
            let same = || matches!((&function, here(n.known.first().map(|(_, s)| &s.value))), (Some(a), Some(b)) if written_alike(a, &b));
            n.what == what && !n.known.is_empty() && (what != What::Function || same())
        };
        let many = self.nodes.iter().filter(is).count() >= BROAD;
        let deepest = if many { BROADEST } else { DEEPEST };
        let (mut known, mut given, mut escape, mut cut) = (Vec::new(), Vec::new(), Vec::new(), false);
        for (i, a) in args.iter().enumerate() {
            let mut s = Shaping { deepest, left: LARGEST, inside: Vec::new(), data: Vec::new(), escape: Vec::new(), cut: false };
            let shape = if i < known_to { self.shape(a, &mut s) } else { None };
            cut |= s.cut;
            match shape {
                Some(value) => {
                    known.push((i, Shape { value, data: s.data.len() }));
                    given.extend(s.data);
                    escape.extend(s.escape);
                }
                None if self.concerned(a) => escape.push(a.clone()),
                None => {}
            }
        }
        given.extend(args.iter().enumerate().filter(|(i, _)| !known.iter().any(|(j, _)| i == j)).map(|(_, a)| a.clone()));
        if cut {
            self.deep.set(true);
        }
        let facts = if known.is_empty() { Vec::new() } else { facts(&given) };
        let node = self.node(what, known, facts, args.len())?;
        Some(Target { node, given, escape })
    }

    /// An edge, `summary` being of so many of its slots' arguments.
    pub(super) fn edge(&mut self, from: usize, to: usize, summary: Summary, short: bool) {
        if short {
            self.handed.insert((from, to, summary.clone()));
        }
        self.call((from, to, summary));
    }

    pub(super) fn arity(&self, node: usize) -> usize {
        self.nodes[node].arity
    }

    /// The making of an instance of the group with no parameters, used.
    pub(super) fn uses(&mut self, from: usize, u: usize) {
        if let Some(at) = self.nodes.iter().position(|n| n.what == What::Making(u)) {
            self.uses.insert((from, at));
        }
    }

    /// What a call that counts says of how (see [`Counted`]).
    pub(super) fn counts(&mut self, down: bool, at_most: bool) {
        self.counted = match self.counted {
            Counted::No | Counted::Up if !down && at_most => Counted::Around,
            _ if down => Counted::Down,
            Counted::No => Counted::Up,
            said => said,
        };
    }
}

/// A shape being made.
struct Shaping {
    /// the most of one function inside each other, and how many more there may
    /// be in all
    deepest: usize,
    left: usize,
    /// what it is inside of
    inside: Vec<Written>,
    /// what is data in it, so far; and what names one of the group and is not
    /// part of it, so that nothing is known of what becomes of it
    data: Vec<Rc<Value>>,
    escape: Vec<Rc<Value>>,
    /// whether something was one too many
    cut: bool,
}

/// Where a function is written: here; or it is a definition.
enum Written {
    Here(Rc<Core>),
    Named(usize),
}

impl Shaping {
    /// What is in a function, if it is not one too many.
    fn within<T>(&mut self, at: Written, each: impl FnOnce(&mut Shaping) -> T) -> Option<T> {
        let is = |w: &&Written| match (*w, &at) {
            (Written::Here(a), Written::Here(b)) => written_alike(a, b),
            (Written::Named(u), Written::Named(v)) => u == v,
            _ => false,
        };
        if self.left == 0 || self.inside.iter().filter(is).count() >= self.deepest {
            self.cut = true;
            return None;
        }
        self.left -= 1;
        self.inside.push(at);
        let out = each(self);
        self.inside.pop();
        Some(out)
    }
}

pub(super) fn written_alike(a: &Rc<Core>, b: &Rc<Core>) -> bool {
    Rc::ptr_eq(a, b) || a == b
}

/// What a value's head is given, if it is given things and nothing else.
pub(super) fn arguments(sp: &[Elim]) -> Option<Vec<Rc<Value>>> {
    sp.iter().map(|e| if let Elim::App(a) = e { Some(a.clone()) } else { None }).collect()
}

/// What a call gives another node.
pub(super) struct Target {
    pub(super) node: usize,
    /// what its parameters are given
    pub(super) given: Vec<Rc<Value>>,
    /// what goes where nothing is known of it
    pub(super) escape: Vec<Rc<Value>>,
}
