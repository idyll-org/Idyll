//! A recursive definition inside another is known by what is around it.
//!
//! Core has a recursive definition as a constant, which says nothing of the
//! variables it is defined under. One at the top level has none; but in
//!
//! ```text
//! k : (t : [] Nat) -> Nat -> Sigma t
//! k t n = go n
//!   where
//!     go : Nat -> Sigma t
//!     go Z = Sigma t Refl
//!     go (S m) = go m
//! ```
//!
//! `go` is another function for each `t`, and with one constant for them all
//! `k Z n` and `k (S Z) n` would be the same `go n`: a pair with `Z` first and
//! `S Z` first, from which `Z = S Z`, and `Void`.
//!
//! So a reference to one is applied to the variables around it, `go t n n`,
//! as if they were its first parameters ([`Checker::declare_recursive`]).
//! That is a term as any other: evaluated where `t` is `Z` it is of `Z`, and
//! two are the same where what they are applied to is. Once its group is
//! checked it is known which of them it goes by, itself or by the types,
//! definitions and other recursions it uses; the others are `()` in a
//! reference from there on, so that it is the same whatever they are
//! ([`Checker::known_by`]).
//!
//! It is the types that need this. What runs, and the termination check,
//! find what is around a definition where it is, and are given terms without
//! it ([`Checker::without_around`]); and an error shows a definition as it is
//! written, unless what is around it is all that two types differ in
//! ([`Checker::show_as_written`]).

use super::core::{Core, Lvl, MetaVar};
use super::value::{Elim, VTy};
use super::{BinderInfo, Checker, Ctx, MetaEntry, TypeErrorKind};
use idyllic_ast::Lit;
use idyllic_builtins::Builtin;
use idyllic_hir as hir;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

/// What a reference to a definition is applied to first: the slots around
/// it, `None` for one it does not go by.
pub(super) type Around = Rc<[Option<Lvl>]>;

/// A recursive definition inside another definition or a type.
#[derive(Clone)]
pub(super) struct Inner {
    /// where it is defined, and where the slots start there that are not of
    /// the top level
    ctx: Ctx,
    from: Lvl,
    /// the slots around it that a reference to it is applied to
    around: Rc<[Lvl]>,
    /// its type, in `ctx`
    ty: VTy,
}

/// What a term goes by: the variables of the context it is in, through that
/// context's definitions, and the constants.
struct GoesBy<'a> {
    chk: &'a Checker,
    ctx: &'a Ctx,
    from: Lvl,
    /// recursive definitions whose references are not looked into for what
    /// is around them
    own: &'a [usize],
    vars: BTreeSet<Lvl>,
    constants: BTreeMap<usize, String>,
    /// whether something in it is still to be found
    unknown: bool,
    seen: HashSet<Lvl>,
    /// what each metavariable stands for, once worked out
    metas: HashMap<MetaVar, Option<(Rc<Core>, Option<Lvl>)>>,
}

impl Checker {
    /// Declare `x`, of a recursive group inside another definition or a
    /// type, the constant `unique` of type `ty`: a reference to it is
    /// applied to what is around it. (With nothing but computations' values
    /// around it, there is one of it: it unfolds as one at the top level
    /// does, and what has such a one in it is not seen by the types.)
    pub(super) fn declare_inner(&mut self, ctx: &Ctx, x: &hir::Ident, unique: usize, ty: VTy) -> Ctx {
        let known = |l: &Lvl| *l >= self.local_from;
        let around: Rc<[Lvl]> = match ctx.bound_levels().filter(known).any(|l| ctx.binders[l].info == BinderInfo::Bound) {
            true => ctx.bound_levels().filter(known).collect(),
            false => Rc::new([]),
        };
        self.constants.insert(unique, ty.clone());
        if !around.is_empty() {
            self.around.insert(unique, around.len());
        }
        self.inner.insert(unique, Rc::new(Inner { ctx: ctx.clone(), from: self.local_from, around: around.clone(), ty: ty.clone() }));
        ctx.declare_opaque(x, unique, ty, around.iter().map(|l| Some(*l)).collect())
    }

    /// `ctx`, where a recursive group inside another definition has just
    /// been checked, its `members` each with what it is: a reference from
    /// here on is applied only to what they go by.
    pub(super) fn known_by(&self, ctx: &Ctx, group: &[(&hir::Ident, usize)], members: &[(usize, Rc<Core>)]) -> Ctx {
        let Some(first) = group.first().and_then(|(_, u)| self.inner.get(u)) else { return ctx.clone() };
        if first.around.is_empty() {
            return ctx.clone();
        }
        let own: Vec<usize> = group.iter().map(|(_, u)| *u).collect();
        let mut by = GoesBy::new(self, first, &own);
        for (u, core) in members {
            by.term(core);
            if let Some(inner) = self.inner.get(u) {
                by.term(&self.quote(inner.ctx.lvl, inner.ty.clone()));
            }
        }
        if by.unknown {
            return ctx.clone();
        }
        let around: Around = first.around.iter().map(|l| by.vars.contains(l).then_some(*l)).collect();
        let mut ctx = ctx.clone();
        for (x, unique) in group {
            if let Some(ty) = self.constants.get(unique) {
                ctx = ctx.declare_opaque(x, *unique, ty.clone(), around.clone());
            }
        }
        ctx
    }

    /// The type of the constant `u` applied to `sp`, before what is written
    /// after what is around it; and that.
    pub(super) fn constant_at<'s>(&self, u: usize, sp: &'s [Elim]) -> Option<(VTy, &'s [Elim])> {
        // (another package's)
        if let Some(family) = self.families.get(&u) {
            let (given, rest) = sp.split_at_checked(self.around.get(&u).copied().unwrap_or(0))?;
            return Some((self.apply_spine(family.clone(), given), rest));
        }
        let Some(inner) = self.inner.get(&u).filter(|i| !i.around.is_empty()) else {
            return Some((self.constants.get(&u)?.clone(), sp));
        };
        let (given, rest) = sp.split_at_checked(inner.around.len())?;
        let mut given = inner.around.iter().zip(given).peekable();
        let first = inner.around[0];
        let mut env = inner.ctx.env.outer(inner.ctx.lvl - first);
        for l in first..inner.ctx.lvl {
            env = env.push(match given.next_if(|(at, _)| **at == l) {
                Some((_, Elim::App(a))) => a.clone(),
                Some(_) => return None,
                None => inner.ctx.value(self, l),
            });
        }
        Some((self.substitute(inner.ctx.lvl, &env, inner.ty.clone()), rest))
    }

    /// The type of the recursive definition `u`, inside another, for another
    /// package, as a function of what is around it: if it gives a type, or an
    /// effect, whose universe is asked of its type.
    pub(super) fn family(&self, ctx: &Ctx, u: usize) -> Option<Rc<Core>> {
        let inner = self.inner.get(&u)?;
        let (lvl, around) = (inner.ctx.lvl, &inner.around);
        let ty = self.quote(lvl, inner.ty.clone());
        let mut gives = &ty;
        while let Core::Pi { cod, .. } = &**gives {
            gives = cod;
        }
        if !matches!(&**gives, Core::Type(_) | Core::LitTy(Builtin::Effect) | Core::BoxTy(..)) {
            return None;
        }
        let given = ty.transform(0, &|c, d| {
            let Core::Var(i, x) = &**c else { return None };
            let l = (lvl + d).checked_sub(i + 1).filter(|_| *i >= d)?;
            Some(Rc::new(match around.iter().position(|a| *a == l) {
                Some(at) => Core::Var(d + around.len() - 1 - at, x.clone()),
                // (what is not around it is at the top level)
                None => ctx.binders.get(l).filter(|_| l < inner.from).and_then(|b| b.key).map_or(Core::Error, |u| Core::Opaque(u, x.clone())),
            }))
        });
        Some(around.iter().fold(given, |c, l| Rc::new(Core::Lam(inner.ctx.slot_name(*l).clone(), c))))
    }

    /// The constants the recursive definition `u`, inside another or a type,
    /// goes by, with their names; `None` if it is no such one of this
    /// package's.
    pub(super) fn names_in(&self, u: usize) -> Option<Vec<(usize, String)>> {
        let inner = self.inner.get(&u)?;
        let core = &self.rec_defs.iter().rev().find(|d| d.unique == u)?.core;
        let mut by = GoesBy::new(self, inner, &[]);
        by.term(core);
        Some(by.constants.into_iter().collect())
    }

    /// What one of a recursive group is, `core`, as the termination check
    /// looks at it: a call of one of the group given only what is written
    /// after it, which is what its parameters are.
    pub(super) fn by_own_arguments(&self, group: &[(usize, Rc<Core>)], core: &Rc<Core>) -> Rc<Core> {
        if group.iter().any(|(u, _)| self.around.contains_key(u)) {
            // (a call may be in what a metavariable was solved with)
            self.without_around_of(&self.zonk(core), &|u| group.iter().any(|(v, _)| *v == u))
        } else {
            core.clone()
        }
    }

    /// A term as it runs: with no reference to a recursive definition
    /// applied to what is around it.
    pub(super) fn without_around(&self, c: &Rc<Core>) -> Rc<Core> {
        match self.names_around(c) {
            true => self.around_as(c, &|_| true, &|_| false),
            false => c.clone(),
        }
    }

    /// The same, of the references to those definitions that `of` says.
    pub(super) fn without_around_of(&self, c: &Rc<Core>, of: &dyn Fn(usize) -> bool) -> Rc<Core> {
        self.around_as(c, of, &|_| false)
    }

    /// `c`, which has been made [`Checker::without_around`], with each
    /// reference to a recursive definition inside another given something for
    /// what is around it, as where it was checked.
    pub(super) fn with_around(&self, c: &Rc<Core>) -> Rc<Core> {
        if !self.names_around(c) {
            return c.clone();
        }
        c.transform(0, &|c, _| {
            let Core::Opaque(u, _) = &**c else { return None };
            let unit = Rc::new(Core::Lit(Lit::Unit));
            Some((0..*self.around.get(u)?).fold(c.clone(), |f, _| Rc::new(Core::App(f, unit.clone()))))
        })
    }

    /// Whether a term has such a reference in it.
    fn names_around(&self, c: &Rc<Core>) -> bool {
        let mut found = matches!(&**c, Core::Opaque(u, _) if self.around.contains_key(u));
        c.each_child(&mut |c| found = found || self.names_around(c));
        found
    }

    /// A term with the references to those definitions that `of` says applied
    /// only to those of what is around it that `keep` keeps.
    fn around_as(&self, c: &Rc<Core>, of: &dyn Fn(usize) -> bool, keep: &dyn Fn(&Core) -> bool) -> Rc<Core> {
        c.transform(0, &|c, _| {
            let Core::App(..) = &**c else { return None };
            let mut args = Vec::new();
            let mut head = c;
            while let Core::App(f, a) = &**head {
                args.push(a);
                head = f;
            }
            let Core::Opaque(u, _) = &**head else { return None };
            let around = *self.around.get(u).filter(|_| of(*u))?;
            args.reverse();
            let kept = args.iter().enumerate().filter(|(i, a)| *i >= around || keep(a));
            Some(kept.fold(head.clone(), |f, (_, a)| Rc::new(Core::App(f, self.around_as(a, of, keep)))))
        })
    }

    /// An error's types as they are written: a recursive definition inside
    /// another without what is around it. Where two of them would be shown
    /// the same for that, what it goes by is shown.
    pub(super) fn show_as_written(&self, kind: &mut TypeErrorKind) {
        let mut before = Vec::new();
        kind.each_type(&mut |c| before.push(c.clone()));
        let mut shown: Vec<Rc<Core>> = before.iter().map(|c| self.without_around(c)).collect();
        let same = |cs: &[Rc<Core>]| cs.iter().enumerate().any(|(i, a)| cs[..i].iter().any(|b| a == b));
        if same(&shown) && !same(&before) {
            shown = before.iter().map(|c| self.around_as(c, &|_| true, &|a| !matches!(a, Core::Lit(Lit::Unit)))).collect();
        }
        let mut shown = shown.into_iter();
        kind.each_type(&mut |c| *c = shown.next().expect("as many as before"));
    }
}

impl<'a> GoesBy<'a> {
    /// Nothing yet, of terms where `at` is defined.
    fn new(chk: &'a Checker, at: &'a Inner, own: &'a [usize]) -> GoesBy<'a> {
        GoesBy { chk, ctx: &at.ctx, from: at.from, own, vars: BTreeSet::new(), constants: BTreeMap::new(), unknown: false, seen: HashSet::new(), metas: HashMap::new() }
    }

    /// `c`, a term of the context.
    fn term(&mut self, c: &Rc<Core>) {
        self.go(c, self.ctx.lvl);
    }

    /// The slot at `l`: itself, if it is a variable, and what it is by, if
    /// it is a definition.
    fn slot(&mut self, l: Lvl) {
        if l < self.from || l >= self.ctx.lvl || !self.seen.insert(l) {
            return;
        }
        let b = &self.ctx.binders[l];
        if b.info.unknown() {
            self.vars.insert(l);
        } else if let Some(def) = &b.def {
            self.go(def, l);
        } else {
            self.term(&self.chk.quote_shared(self.ctx.lvl, self.ctx.value(self.chk, l)));
        }
    }

    /// `c`, under `lvl` variables. (Its notes are for what runs, and say
    /// nothing of what it is.)
    fn go(&mut self, c: &Rc<Core>, lvl: Lvl) {
        match &**c {
            Core::Var(i, _) => self.slot(lvl - i - 1),
            Core::Opaque(u, name) => {
                self.constants.entry(*u).or_insert_with(|| name.clone());
            }
            Core::Meta(_) | Core::App(..) => self.application(c, lvl),
            Core::Runtime(_, inner) => self.go(inner, lvl),
            Core::Pi { grade, in_type, dom, cod, .. } => {
                [grade, in_type, dom].into_iter().for_each(|c| self.go(c, lvl));
                self.go(cod, lvl + 1);
            }
            Core::Lam(_, b) => self.go(b, lvl + 1),
            Core::Let(_, e, b) => {
                self.go(e, lvl);
                self.go(b, lvl + 1);
            }
            Core::Case(s, alts) => {
                self.go(s, lvl);
                alts.iter().for_each(|a| self.go(&a.body, lvl + a.vars.len()));
            }
            // (nothing else binds)
            _ => c.each_child(&mut |c| self.go(c, lvl)),
        }
    }

    /// What is applied, and to what: a metavariable, which is given every
    /// variable in scope, by what its solution makes of them; and not what
    /// is around a definition of this group.
    fn application(&mut self, c: &Rc<Core>, lvl: Lvl) {
        let mut args = Vec::new();
        let mut head = c.unplaced();
        while let Core::App(f, a) = &**head {
            args.push(a);
            head = f.unplaced();
        }
        args.reverse();
        match &**head {
            Core::Meta(m) => {
                let Some((solution, at)) = self.solution(*m) else { return };
                let mut term = solution;
                let mut args = args.into_iter().peekable();
                while let (Core::Lam(_, body), Some(Core::Var(j, x))) = (&*term.clone(), args.peek().map(|a| &***a)) {
                    term = body.instantiate(*j, x);
                    args.next();
                }
                self.go(&term, at.unwrap_or(lvl));
                args.for_each(|a| self.go(a, lvl));
            }
            Core::Opaque(u, _) if self.own.contains(u) => {
                let around = self.chk.around.get(u).copied().unwrap_or(0);
                args.iter().skip(around).for_each(|a| self.go(a, lvl));
            }
            _ => {
                self.go(head, lvl);
                args.iter().for_each(|a| self.go(a, lvl));
            }
        }
    }

    /// What a metavariable was solved with, a closed term; or the term that
    /// was put off which it stands for, and how many variables that is under.
    fn solution(&mut self, m: MetaVar) -> Option<(Rc<Core>, Option<Lvl>)> {
        if let Some(known) = self.metas.get(&m) {
            return known.clone();
        }
        let solution = match &self.chk.metas[m] {
            _ if self.chk.chosen.contains_key(&m) => self.chk.chosen.get(&m).map(|(term, at)| (term.clone(), Some(*at))),
            MetaEntry::Solved(v, info) if !self.chk.placeholders.contains(&m) => Some((self.chk.solution(v, info), None)),
            _ => None,
        };
        self.unknown |= solution.is_none();
        self.metas.insert(m, solution.clone());
        solution
    }
}
