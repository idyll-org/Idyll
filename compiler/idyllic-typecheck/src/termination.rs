//! Termination checking, and what it buys: recursive definitions that
//! compute in types.
//!
//! A recursive definition is an opaque constant while its group is being
//! checked, as it always used to be.  Once the group is checked, its
//! elaborated case trees are examined, as Agda does, with the size-change
//! principle of Lee, Jones & Ben-Amram: each recursive call is summarised
//! by how its arguments relate to the caller's parameters — *smaller* (a
//! variable some split took out of the parameter), *the same*, or *unknown*
//! — and a group terminates if every way round a loop of calls, composed
//! with itself until nothing new appears, makes some parameter smaller.
//! That covers structural recursion on any argument, mutual recursion, and
//! lexicographic orders like Ackermann's.
//!
//! A recursion on an `Int` has no constructor to take apart, so it is seen
//! to end by a measure instead, where a test bounds it: each `Int` parameter
//! `n` has two, each a parameter of its own to the size-change test (see
//! [`Slot`]). Counting down, `f (n - 1)` under a test that `n` is above
//! something (`if n <= 0 then .. else`, `| n > 0`), makes `n` smaller; counting
//! up, `f (i + 1)` under a test that `i` is below something (`if i < n then`,
//! whatever `n` is), is as much nearer the largest `Int` there is.
//! So long, that is, as it is not counted past the largest `Int`, after which
//! comes the smallest: where `i < n`, `i + 1` never is, but where `i <= n` it
//! may be, and `i + 2` either way, if nothing says how large `i` is. And so
//! down. Up and down are measures apart: a loop that counts down and then up
//! again does not end. `f 0 = ..; f n = f (n - 1)` is not seen to end, as it
//! does not for a negative `n`.
//!
//! What calls what is found by [`super::calls`], which goes through what each
//! definition does as it would run ([`super::trace`]): so a call made through
//! a local definition is seen with what it is given, and one whose result is
//! thrown away is seen too, as a program computes that. An instance is a
//! recursive definition as any is, each of its methods apart; what `@derive`
//! writes is vouched for, as what a program marks `@terminating` is (a derived
//! method gives a `Bool` or a `String`, and is never unfolded, so nothing is
//! proved by one).
//!
//! The composed calls could be as many as there are summaries, so few are
//! kept ([`terminates`]). What an argument is says which of the caller's
//! parameters it came from, and there is one at most, so a summary is a
//! source for each of the callee's parameters, and one composes with another
//! in a step for each. Only a parameter that can go round a loop of calls
//! smaller than it came counts. And of two ways from one definition to
//! another, one that says less of every parameter is the only one looked at:
//! whatever ends with it does with the other.
//!
//! A group that terminates becomes **transparent**: its members unfold when
//! applied to enough arguments, so `S n + m` computes to `S (n + m)` inside a
//! type.  They unfold only when that makes progress — when the case tree
//! can choose its way down to a right-hand side.  A call whose case tree is
//! stuck on a variable stays a call, `n + m`, rather than becoming the
//! stuck `case` it would unfold to, which conversion checking could not see
//! the end of.  So what it unfolds to is to have an end, with what is waiting
//! in it: if it has none as it is written, `size e = 1 + (case e of ..)`, it
//! has its `case`s put first ([`super::heads`]), and if there is none then
//! either, it stays a constant (`Checker::unfolding`).
//!
//! A group that does not terminate stays opaque, and nothing is reported:
//! it still runs, it just cannot compute in a type.  (Divergence as an
//! effect, phase 2 of the roadmap, is what will give that a name.)  Only
//! top-level groups are made transparent: one nested under a binder is
//! identified by its binding site, so its instances could not be told apart.

use super::core::{CaseAlt, Core, Head, Lvl};
use super::calls::Graph;
use super::heads::cases_first;
use super::value::{Elim, Env, Spine, Value};
use super::{BinderInfo, Checker, Ctx};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// A recursive definition that may unfold.
#[derive(Clone)]
pub(super) struct Unfold {
    /// the environment it was defined in
    env: Env,
    /// how many arguments it takes before it can compute
    arity: usize,
    /// its body under those arguments' lambdas: the case tree
    body: Rc<Core>,
    /// only where a `case` waits on it: an instance, which a projection of
    /// one of its fields looks into (`Elem (List Int)` is `Int`), but which
    /// a type otherwise shows by its name
    pub(super) on_case: bool,
}

impl Unfold {
    /// The whole of it, as it was written, and the environment that is in.
    pub(super) fn whole(&self) -> (Env, Rc<Core>) {
        (self.env.clone(), (0..self.arity).fold(self.body.clone(), |c, _| Rc::new(Core::Lam("x".into(), c))))
    }

    /// One another package compiled: its case tree is closed, so it needs no
    /// environment.
    pub(super) fn closed(arity: usize, body: Rc<Core>, on_case: bool) -> Unfold {
        Unfold { env: Env::empty(), arity, body, on_case }
    }

    /// The case tree, under its parameters, closed for another package to
    /// unfold: as it was written, `solutions` in the place of its
    /// metavariables and constants in the place of the top-level definitions
    /// there.  Not what it computes to: it unfolds itself now, and one that
    /// is no `case` at its head, `f x = 1 + (case x of N a b -> f a; ..)`,
    /// would do so for ever.
    pub(super) fn export(&self, chk: &Checker, ctx: &Ctx, solutions: &[Option<Rc<Core>>]) -> (usize, Rc<Core>) {
        let top = self.env.len();
        (self.arity, chk.close_at(ctx, top + self.arity, top, &self.body.zonked(solutions)))
    }
}

/// How a call's argument relates to one of the caller's parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Rel {
    Unknown,
    Same,
    Smaller,
}

impl Rel {
    /// Through a call and then another.
    fn then(self, next: Rel) -> Rel {
        match (self, next) {
            (Rel::Unknown, _) | (_, Rel::Unknown) => Rel::Unknown,
            (Rel::Same, Rel::Same) => Rel::Same,
            _ => Rel::Smaller,
        }
    }
}

/// A call's summary: for each of the callee's parameters, the caller's
/// parameter its argument came from, and how it relates to it. Each
/// "parameter" is a [`Slot`].
pub(super) type Summary = Vec<Option<(usize, Rel)>>;

/// A call: from which member of the group, to which, and its summary.
pub(super) type Call = (usize, usize, Summary);

/// What the size-change test compares, of what has `n` parameters: the
/// parameters themselves, and with measures (see the module docs) each one
/// counted down, and each counted up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slot {
    Param(usize),
    Down(usize),
    Up(usize),
}

/// The most arguments a definition is taken to have.
const MOST_ARGUMENTS: usize = 24;

/// How many slots there are for `n` parameters.
pub(super) fn slots(n: usize) -> usize {
    3 * n
}

pub(super) fn slot(i: usize, n: usize) -> Slot {
    match i / n {
        0 => Slot::Param(i),
        1 => Slot::Down(i - n),
        _ => Slot::Up(i - 2 * n),
    }
}

/// Which slot `s` is, of `n` parameters.
pub(super) fn place(s: Slot, n: usize) -> usize {
    match s {
        Slot::Param(p) => p,
        Slot::Down(p) => n + p,
        Slot::Up(p) => 2 * n + p,
    }
}

/// How a recursive group's termination came out: whether it ends, and if
/// not, how one of its calls counts with nothing to stop it.
pub(super) struct Ends {
    pub(super) ends: bool,
    pub(super) counted: Counted,
    /// whether there is something in it still to be found, which may yet
    /// be a call
    pub(super) unknown: bool,
    /// whether what it comes to has any of it in it
    pub(super) itself: bool,
    /// whether some of it says that it may not end
    pub(super) says_so: bool,
}

/// Whether a call of a group that is not seen to end counts an `Int` with no
/// test to stop it, and which way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counted {
    No,
    /// `f 0 = ..; f n = f (n - 1)`
    Down,
    /// `f n = f (n + 1)`
    Up,
    /// either, where the call is in a definition local to another of the
    /// loop, so that a test in that is not known where the call is
    Apart,
    /// nothing is counted: an instance is used in making it
    Made,
    /// nor here: it is given to what cannot be looked at, and so may be
    /// called with anything
    Handed,
    /// functions are put inside each other more than are followed
    Deep,
    /// there is more to look at than is looked at
    Many,
    /// `f n = if n <= m then f (n + 1) else 0`: there is a test, which lets it
    /// go past the largest `Int` to the smallest
    Around,
}

/// One call and then another.
fn compose(first: &Summary, then: &Summary) -> Summary {
    then.iter()
        .map(|from| {
            let (middle, r2) = (*from)?;
            let (source, r1) = first[middle]?;
            Some((source, r1.then(r2)))
        })
        .collect()
}

impl Checker {
    /// After a recursive group has been checked: whether every loop of calls
    /// in it makes something smaller.  If so, and it is not inside a
    /// function, its members unfold from now on.
    pub(super) fn check_termination(&mut self, ctx: &Ctx, members: &[(usize, Rc<Core>)]) -> Ends {
        let ended = self.ends(ctx, members);
        // only a group with no enclosing variables (see the module docs); a
        // definition with effects is not one, since it is not a parameter.
        // And only what is all there: what is still to be found in it might
        // be a call of it
        let within = members.iter().any(|(u, _)| self.around.contains_key(u));
        let plain = ended.ends && !ended.unknown && !ended.says_so;
        let top = !within && !ctx.binders.iter().any(|b| b.info == BinderInfo::Bound);
        let unfolding = if plain && top { self.unfolding(ctx, members, ended.itself) } else { None };
        for (u, core) in unfolding.unwrap_or_default() {
            let (arity, body) = lambdas_of(&core);
            self.transparent.insert(u, Unfold { env: ctx.env.clone(), arity, body: body.clone(), on_case: false });
        }
        ended
    }

    /// What those of a group that ends unfold to from now on: what they are, if
    /// that has an end written out, whatever they are given; or that with its
    /// `case`s first ([`super::heads`]). An instance that has itself in its
    /// fields, or what is in a group with it, is only looked into by a `case`,
    /// as `unfold_instances` has it: `itself` is whether there is one.
    fn unfolding(&self, ctx: &Ctx, members: &[(usize, Rc<Core>)], itself: bool) -> Option<Vec<(usize, Rc<Core>)>> {
        let stays = |u: &usize, core: &Rc<Core>| itself && (self.hints.contains(u) || self.trait_record(core).is_some());
        let staying: HashSet<usize> = members.iter().filter(|(u, c)| stays(u, c)).map(|(u, _)| *u).collect();
        let unfold = |all: Vec<(usize, Rc<Core>)>| all.into_iter().filter(|(u, _)| !staying.contains(u)).collect();
        if Graph::new(self, ctx, members).normalises(&staying) {
            return Some(unfold(members.to_vec()));
        }
        let first = |(u, c): &(usize, Rc<Core>)| Some((*u, if staying.contains(u) { c.clone() } else { cases_first(c, members)? }));
        let moved: Vec<(usize, Rc<Core>)> = members.iter().map(first).collect::<Option<_>>()?;
        Graph::new(self, ctx, &moved).normalises(&staying).then(|| unfold(moved))
    }

    /// Whether every loop of calls among `members`, defined in `ctx`, makes
    /// something smaller.
    pub(super) fn ends(&self, ctx: &Ctx, members: &[(usize, Rc<Core>)]) -> Ends {
                let normal: Vec<Rc<Core>> = members.iter().map(|(_, c)| self.quote(ctx.lvl, self.eval(&ctx.env, c))).collect();
        let unknown = normal.iter().any(|c| super::elab::unknown_in(c));
        let itself = normal.iter().any(|c| names(c, members));
        Ends { unknown, itself, ..Graph::new(self, ctx, members).judge() }
    }

    /// The type of a definition, and the level it is in; `lvl` for one that is
    /// closed.
    pub(super) fn type_of(&self, u: usize, lvl: Lvl) -> Option<(Lvl, Rc<Value>)> {
        match self.around.get(&u) {
            Some((_, ty)) => Some((self.rec_defs.iter().rev().find(|d| d.unique == u)?.lvl, ty.clone())),
            None => Some((lvl, self.constants.get(&u)?.clone())),
        }
    }

    /// How many arguments a recursive definition takes after the `n` it has
    /// lambdas for, by its type: up to one with effects, which are had before
    /// the rest are given. `f n = g` with a local `g : Nat -> Int` takes two:
    /// a call that gives `f` both gives `g` the second.
    pub(super) fn more_arguments(&self, u: usize, n: usize) -> usize {
        self.type_of(u, 0).map_or(0, |(lvl, ty)| self.arguments(lvl, ty).saturating_sub(n))
    }

    /// How many arguments a type takes, up to one with effects.
    pub(super) fn arguments(&self, lvl: Lvl, mut ty: Rc<Value>) -> usize {
        let mut n = 0;
        while n < MOST_ARGUMENTS {
            let forced = self.force(ty);
            let Value::Pi { cod, .. } = &*forced else { break };
            ty = self.apply(cod, super::value::vvar(lvl + n, "x"));
            n += 1;
        }
        n
    }

    /// The same of definitions taken out from where they are, `lifted`: each
    /// a function of everything around it, and given that in every call.
    pub(super) fn all_end(&self, ctx: &Ctx, group: &[(usize, Rc<Core>)], lifted: &[(usize, Rc<Core>)]) -> Ends {
        Graph::of_lifted(self, ctx, group, lifted).judge()
    }

    /// Which of those each of them calls, or has something else call.
    pub(super) fn who_calls(&self, ctx: &Ctx, lifted: &[(usize, Rc<Core>)]) -> Vec<Vec<usize>> {
        Graph::of_lifted(self, ctx, lifted, lifted).who_calls()
    }

    /// What an instance is: under how many lambdas, for its parameters, it is
    /// a trait's record, and that record's fields as they are written.
    pub(super) fn trait_record(&self, core: &Rc<Core>) -> Option<(usize, Vec<Rc<Core>>)> {
        let (n, mut body) = lambdas_of(core);
        while let Core::Runtime(_, inner) = &**body {
            body = inner;
        }
        let (head, args) = spine(body);
        let Core::Opaque(c, _) = &**head else { return None };
        let info = self.ctors.get(c).filter(|i| self.traits.contains(&i.data) && args.len() == i.params + i.fields)?;
        Some((n, args[info.params..].iter().map(|a| (*a).clone()).collect()))
    }

    /// The instances of a recursive group checked at the top level that do
    /// not unfold already (one that refers to itself, through a default
    /// method, does not terminate as a definition): each unfolds where a
    /// `case` reads a type or a superclass off it, so that a field of a
    /// known instance computes in a type (see [`Unfold::on_case`]).
    pub(super) fn unfold_instances(&mut self, ctx: &Ctx, members: &[(usize, Rc<Core>)]) {
        if ctx.binders.iter().any(|b| b.info == BinderInfo::Bound) {
            return;
        }
        for (u, core) in members {
            if (self.hints.contains(u) || self.trait_record(core).is_some()) && !self.transparent.contains_key(u) {
                let (arity, body) = lambdas_of(core);
                self.transparent.insert(*u, Unfold { env: ctx.env.clone(), arity, body: body.clone(), on_case: true });
            }
        }
    }

    /// A transparent definition applied to `sp`, if its case tree can choose
    /// a right-hand side.
    pub(super) fn unfold(&self, u: usize, sp: &Spine) -> Option<Rc<Value>> {
        let f = self.transparent.get(&u)?;
        if sp.len() < f.arity || (f.on_case && !matches!(sp.get(f.arity), Some(Elim::Case(..)))) {
            return None;
        }
        let mut env = f.env.clone();
        for elim in &sp[..f.arity] {
            let Elim::App(a) = elim else { return None };
            env = env.push(a.clone());
        }
        let v = self.eval_tree(&env, &f.body)?;
        Some(self.apply_spine(v, &sp[f.arity..]))
    }

    /// The same, but what it unfolds to as it is written: the environment
    /// its body is in, with its parameters, the body, and how many it has. If
    /// `begun` is enough, its case tree need only choose where it starts.
    pub(super) fn unfolds(&self, u: usize, sp: &Spine, begun: bool) -> Option<(Env, Rc<Core>, usize)> {
        let f = self.transparent.get(&u).filter(|f| !f.on_case && sp.len() >= f.arity)?;
        let mut env = f.env.clone();
        for elim in &sp[..f.arity] {
            let Elim::App(a) = elim else { return None };
            env = env.push(a.clone());
        }
        (if begun { self.begins(&env, &f.body) } else { self.decides(&env, &f.body) }).then(|| (env, f.body.clone(), f.arity))
    }

    /// A transparent definition applied to `sp`, unfolded even where its
    /// case tree cannot choose, its `case`s left waiting: `Elem c @{d}` at a
    /// dictionary `d` the context binds is `case d of Container _ e .. -> e`,
    /// a type a variable's field holds, which the typer reads a
    /// representation off.
    pub(super) fn unfold_stuck(&self, u: usize, sp: &Spine) -> Option<Rc<Value>> {
        let f = self.transparent.get(&u)?;
        if sp.len() < f.arity {
            return None;
        }
        let mut env = f.env.clone();
        for elim in &sp[..f.arity] {
            let Elim::App(a) = elim else { return None };
            env = env.push(a.clone());
        }
        let v = self.eval(&env, &f.body);
        Some(self.force(self.apply_spine(v, &sp[f.arity..])))
    }

    /// An instance a `case` waits on, unfolded (see [`Unfold::on_case`]):
    /// when the case reads a field a type may compute with, a type or a
    /// superclass (a method stays a call of the instance's).
    pub(super) fn opened(&self, v: &Rc<Value>, alts: &[CaseAlt]) -> Option<Rc<Value>> {
        let Value::Opaque(u, _, sp) = &**v else { return None };
        let [alt] = alts else { return None };
        let Head::Con(ctor) = alt.head else { return None };
        let mut body = &alt.body;
        while let Core::Runtime(_, inner) = &**body {
            body = inner;
        }
        let Core::Var(k, _) = &**body else { return None };
        let field = alt.vars.len().checked_sub(k + 1)?;
        if !self.ctors.get(&ctor).is_some_and(|c| c.opens.get(field) == Some(&true)) {
            return None;
        }
        let f = self.transparent.get(u).filter(|f| f.on_case && sp.len() >= f.arity)?;
        if self.opening.borrow().contains(u) {
            return None;
        }
        let mut env = f.env.clone();
        for elim in &sp[..f.arity] {
            let Elim::App(a) = elim else { return None };
            env = env.push(a.clone());
        }
        self.opening.borrow_mut().push(*u);
        let record = self.eval_tree(&env, &f.body);
        self.opening.borrow_mut().retain(|o| o != u);
        Some(self.force(self.apply_spine(record?, &sp[f.arity..])))
    }

    /// Whether a case tree chooses where it starts, if it starts with a `case`.
    pub(super) fn begins(&self, env: &Env, c: &Core) -> bool {
        match c {
            Core::Runtime(_, inner) => self.begins(env, inner),
            Core::Let(_, e, body) => self.begins(&env.push(self.eval(env, e)), body),
            Core::Case(scrutinee, alts) => self.choose(&self.force(self.eval(env, scrutinee)), alts).is_some(),
            _ => true,
        }
    }

    /// Whether a case tree chooses its way down to a right-hand side.
    pub(super) fn decides(&self, env: &Env, c: &Core) -> bool {
        match c {
            Core::Runtime(_, inner) => self.decides(env, inner),
            Core::Let(_, e, body) => self.decides(&env.push(self.eval(env, e)), body),
            Core::Case(scrutinee, alts) => {
                let v = self.force(self.eval(env, scrutinee));
                self.choose(&v, alts).is_some_and(|(alt, fields)| self.decides(&fields.into_iter().fold(env.clone(), |e, f| e.push(f)), &alt.body))
            }
            _ => true,
        }
    }

    /// Evaluate a case tree, or give up where it cannot choose.
    fn eval_tree(&self, env: &Env, c: &Core) -> Option<Rc<Value>> {
        match c {
            Core::Runtime(_, inner) => self.eval_tree(env, inner),
            Core::Let(_, e, body) => self.eval_tree(&env.push(self.eval(env, e)), body),
            Core::Case(scrutinee, alts) => {
                let v = self.force(self.eval(env, scrutinee));
                // (an instance a field is read off: what it is)
                let v = match self.choose(&v, alts) {
                    None => self.opened(&v, alts).unwrap_or(v),
                    Some(_) => v,
                };
                let (alt, fields) = self.choose(&v, alts)?;
                let inner = fields.into_iter().fold(env.clone(), |e, f| e.push(f));
                self.eval_tree(&inner, &alt.body)
            }
            _ => Some(self.eval(env, c)),
        }
    }

    /// The alternative for a value, and the values its variables stand for.
    pub(super) fn choose<'a>(&self, v: &Value, alts: &'a [CaseAlt]) -> Option<(&'a CaseAlt, Vec<Rc<Value>>)> {
        match v {
            Value::Lit(idyllic_ast::Lit::Bool(b)) => {
                alts.iter().find(|a| a.head == super::core::Head::Bool(*b)).map(|a| (a, Vec::new()))
            }
            Value::Opaque(u, _, sp) => {
                let alt = alts.iter().find(|a| a.head == super::core::Head::Con(*u))?;
                // the constructor's arguments, all of them
                let args: Option<Vec<Rc<Value>>> = sp[sp.len().checked_sub(alt.vars.len())?..]
                    .iter()
                    .map(|e| match e {
                        Elim::App(f) => Some(f.clone()),
                        _ => None,
                    })
                    .collect();
                Some((alt, args?))
            }
            _ => None,
        }
    }
}

/// Whether a term names one of these definitions.
pub(super) fn names(c: &Rc<Core>, members: &[(usize, Rc<Core>)]) -> bool {
    let found = std::cell::Cell::new(false);
    c.transform(0, &|c, _| {
        found.set(found.get() || matches!(&**c, Core::Opaque(u, _) if members.iter().any(|(v, _)| u == v)));
        found.get().then(|| c.clone())
    });
    found.get()
}

/// How many arguments a recursive definition takes before its case tree.
pub(super) fn arity(core: &Rc<Core>) -> usize {
    lambdas_of(core).0
}

/// How many lambdas an elaborated term starts with, looking through the
/// notes elaboration leaves on them, and what is under them.
pub(super) fn lambdas_of(mut c: &Rc<Core>) -> (usize, &Rc<Core>) {
    let mut n = 0;
    loop {
        match &**c {
            Core::Lam(_, body) => {
                n += 1;
                c = body;
            }
            Core::Runtime(_, inner) if matches!(**inner, Core::Lam(..)) => c = inner,
            _ => return (n, c),
        }
    }
}

/// A term's head and what it is applied to.
pub(super) fn spine(c: &Rc<Core>) -> (&Rc<Core>, Vec<&Rc<Core>>) {
    let (mut head, mut args) = (c, Vec::new());
    while let Core::App(f, a) = &**head {
        args.push(a);
        head = f;
    }
    args.reverse();
    (head, args)
}

/// The size-change test: close the calls under composition, and look at every
/// way from a definition to itself.  Gone round and round, each must make some
/// parameter smaller. `sizes` are how many slots each definition has.
///
/// A way round for ever that ends is one some parameter goes round for ever,
/// smaller again and again: so it comes to stay among slots each of which it
/// can reach from each, one of them smaller. The others, and what goes between
/// two such lots of slots, say nothing and are left out. Of two ways between
/// the same definitions, one that says less of every slot is kept alone: what
/// comes before and after does as well by the other.
pub(super) fn terminates(calls: &[Call], sizes: &[usize]) -> bool {
    // the slots of all of them, and which go round smaller
    let starts: Vec<usize> = sizes.iter().scan(0, |at, n| Some(std::mem::replace(at, *at + n))).collect();
    let links = || {
        calls.iter().flat_map(|(f, g, m)| {
            m.iter().enumerate().filter_map(|(k, from)| from.map(|(i, rel)| (starts[*f] + i, starts[*g] + k, rel)))
        })
    };
    let mut next = vec![Vec::new(); sizes.iter().sum()];
    links().for_each(|(i, k, _)| next[i].push(k));
    let mut lot = vec![0; next.len()];
    for (c, members) in super::positivity::strongly_connected(&next).into_iter().enumerate() {
        members.into_iter().for_each(|i| lot[i] = c);
    }
    let shrinks: HashSet<usize> = links().filter(|(i, k, rel)| lot[*i] == lot[*k] && *rel == Rel::Smaller).map(|(i, ..)| lot[i]).collect();
    // each definition's slots that count, numbered again
    let kept: Vec<Vec<usize>> =
        starts.iter().zip(sizes).map(|(at, n)| (0..*n).filter(|i| shrinks.contains(&lot[at + i])).collect()).collect();
    let calls: HashSet<Call> = calls
        .iter()
        .map(|(f, g, m)| {
            let narrow = |k: &usize| {
                let (i, rel) = m[*k]?;
                let to = kept[*f].binary_search(&i).ok()?;
                (lot[starts[*f] + i] == lot[starts[*g] + k]).then_some((to, rel))
            };
            (*f, *g, kept[*g].iter().map(narrow).collect())
        })
        .collect();

    // (`a` says no more than `b`)
    let says_less = |a: &Summary, b: &Summary| {
        a.iter().zip(b).all(|(x, y)| match (x, y) {
            (None, _) => true,
            (Some((i, r)), Some((j, s))) => i == j && r <= s,
            _ => false,
        })
    };
    let mut ways: HashMap<(usize, usize), Vec<Rc<Summary>>> = HashMap::new();
    let mut fresh: Vec<(usize, usize, Rc<Summary>)> = Vec::new();
    let mut found = |f: usize, g: usize, m: Summary, fresh: &mut Vec<(usize, usize, Rc<Summary>)>| {
        let known = ways.entry((f, g)).or_default();
        if known.iter().any(|k| says_less(k, &m)) {
            return true;
        }
        if f == g && !shrinks_round(&m) {
            return false;
        }
        known.retain(|k| !says_less(&m, k));
        let m = Rc::new(m);
        known.push(m.clone());
        fresh.push((f, g, m));
        true
    };
    for (f, g, m) in &calls {
        if !found(*f, *g, m.clone(), &mut fresh) {
            return false;
        }
    }
    while let Some((f, g, m)) = fresh.pop() {
        // (dropped since, for one that says less: nothing else has it)
        if Rc::strong_count(&m) == 1 {
            continue;
        }
        for (_, h, then) in calls.iter().filter(|(g2, ..)| *g2 == g) {
            if !found(f, *h, compose(&m, then), &mut fresh) {
                return false;
            }
        }
    }
    true
}

/// Whether some slot, gone round a way from a definition to itself again and
/// again, comes back to itself smaller.
fn shrinks_round(m: &Summary) -> bool {
    (0..m.len()).any(|start| {
        let (mut at, mut smaller) = (start, false);
        for _ in 0..m.len() {
            let Some((from, rel)) = m[at] else { return false };
            smaller |= rel == Rel::Smaller;
            at = from;
            if at == start {
                return smaller;
            }
        }
        false
    })
}
