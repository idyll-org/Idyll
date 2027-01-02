//! The semantic domain: values, spines and closures.
//!
//! This module is deliberately data-only.  Evaluating or comparing a value
//! means consulting the metacontext (a solved meta has to be expanded before
//! you can look at the value's head), so `eval`, `quote` and `unify` are
//! methods on the [`super::Checker`] and live in [`super::eval`] and
//! [`super::unify`].
//!
//! Stuck computations are kept in *head-spine* form — a head that cannot
//! compute ([`Value::Rigid`], [`Value::Flex`], [`Value::Opaque`]) and the
//! eliminations waiting on it — because pattern unification needs to look at
//! a meta's whole argument list at once.

use super::core::{CaseAlt, CoMethod, Core, Level, Lvl, MetaVar};
use idyllic_ast::{Icit, Lit};
use idyllic_builtins::{Builtin, Prim};
use crate::grade::Grade;
use std::collections::BTreeMap;
use std::ops::{Add, Mul};
use std::rc::Rc;

/// One elimination waiting on a stuck head.
#[derive(Clone, Debug)]
pub enum Elim {
    /// Applied to an argument.
    App(Rc<Value>),
    /// Unboxed (`let [x] = head in ..`).
    Unbox,
    /// Scrutinised by a `case` that cannot choose yet: the alternatives, and
    /// the environment they were found in.
    Case(Env, Rc<Vec<CaseAlt>>),
    /// Observed by a destructor, by the unique of its name (and the name):
    /// a codata value that is not a `cocase` yet.
    Proj(usize, String),
}

/// Eliminations of a stuck head, in order: `f a b` has spine `[App a, App b]`.
/// Spines are short, so appending at the end is fine.
pub type Spine = Vec<Elim>;

/// A type is just a value.
pub type VTy = Rc<Value>;

/// Values for the variables in scope, innermost first, so a Core de Bruijn
/// index is a direct offset into the list.  Persistent: extending one
/// environment shares its tail with every other environment built from it,
/// which is what makes closures cheap.
#[derive(Clone, Debug, Default)]
pub struct Env(Option<Rc<EnvNode>>);

#[derive(Debug)]
struct EnvNode {
    head: Slot,
    tail: Env,
    /// how many values the environment holds, this one among them
    len: usize,
    /// an environment further out, to skip to: chosen as Myers's
    /// "applicative random-access stack" does, so that reaching any of
    /// them takes a logarithmic number of steps
    jump: Env,
}

/// What an environment holds for a variable: its value, or a term whose
/// value it is, worked out when it is asked for (see [`Env::push_later`]
/// and [`Env::push_delayed`]).
///
/// A `Later` slot is shared by every environment and every clone of the
/// [`super::Checker`] that holds it, and it keeps the value it worked out
/// once and for all: the value is that of the metavariable solutions there
/// were when it was first asked for.  That is the same value an eager
/// evaluation would have given only while solutions are never taken back.
#[derive(Debug)]
enum Slot {
    Now(Rc<Value>),
    Later { env: Env, body: Rc<Core>, value: std::cell::OnceCell<Rc<Value>> },
    /// A `let`'s value in elaboration, worked out when it is asked for and
    /// kept by the checker that asked, under `id` (`Checker::delayed`): a
    /// copy of the checker that a trial throws away takes what it worked
    /// out with it.
    Delayed { id: usize, env: Env, body: Rc<Core> },
}

/// The ids of [`Slot::Delayed`]s: never the same twice in a process, so
/// that one made in a trial that is thrown away is never another's.
static DELAYED_IDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl Slot {
    fn value(&self, chk: &super::Checker) -> Rc<Value> {
        match self {
            Slot::Now(v) => v.clone(),
            Slot::Later { env, body, value } => value.get().cloned().unwrap_or_else(|| {
                let v = chk.later_value(env, body);
                // (what is made do with once the work is spent is not kept,
                // as it is for good: see `work`)
                match chk.spent() {
                    true => v,
                    false => value.get_or_init(|| v).clone(),
                }
            }),
            Slot::Delayed { id, env, body } => chk.delayed_value(*id, env, body),
        }
    }
}

/// What an environment holds for a variable: see [`Env::held`].
pub(super) enum Held<'a> {
    Value(&'a Rc<Value>),
    Term(&'a Env, &'a Rc<Core>),
}

impl Env {
    pub fn empty() -> Self {
        Env(None)
    }

    pub fn push(&self, v: Rc<Value>) -> Env {
        self.cons(Slot::Now(v))
    }

    fn cons(&self, head: Slot) -> Env {
        let jump = match &self.0 {
            Some(t) => match &t.jump.0 {
                Some(j) if t.len - j.len == j.len - j.jump.len() => j.jump.clone(),
                _ => self.clone(),
            },
            None => Env(None),
        };
        Env(Some(Rc::new(EnvNode { head, tail: self.clone(), len: self.len() + 1, jump })))
    }

    /// What this was when it held `len` values (`len` at most its length).
    fn at_len(&self, len: usize) -> &Env {
        let mut cur = self;
        while let Some(n) = &cur.0 {
            if n.len <= len {
                break;
            }
            cur = if n.jump.len() >= len { &n.jump } else { &n.tail };
        }
        cur
    }

    /// This, with the value of `body` (a term in this environment) pushed:
    /// evaluated only if, and when, something asks for it.
    ///
    /// For the [`crate::typer::Typer`] only, and only for a `let`'s value
    /// (see [`super::Ctx::grow_later`]).  It is safe there because the Typer
    /// never takes a metavariable solution back: it solves fresh metas for
    /// good and never snapshots the checker, so whenever a slot is forced it
    /// sees at least the solutions an eager evaluation would have seen, and
    /// whoever reads the value `force`s it anyway.  Elaboration is not like
    /// that: it tries things on a clone of the checker and restores the
    /// clone when they fail (`auto.rs`, `overloads.rs`), and a slot forced
    /// under a solution that is then taken back would keep a value made
    /// from it.  Do not use this there.
    ///
    /// (The slot is never asked for its own value while it works it out: a
    /// `let` is not recursive, so `body`'s environment is this one without
    /// the slot, and [`std::cell::OnceCell::get_or_init`] is not re-entered.)
    pub fn push_later(&self, body: Rc<Core>) -> Env {
        self.cons(Slot::Later { env: self.clone(), body, value: std::cell::OnceCell::new() })
    }

    /// [`Env::push_later`] for elaboration: the value of `body` (a term in
    /// this environment), worked out only if, and when, something asks for
    /// it, and kept by the [`super::Checker`] that asked
    /// ([`super::Checker::delayed_value`]), not by the slot. A trial works
    /// on a copy of the checker and the copy is thrown away if the trial
    /// fails (`auto.rs`, `overloads.rs`): what the slot was worked out to
    /// under the trial's metavariable solutions goes with it. Outside a
    /// trial, solutions only accumulate, and what is defined only grows,
    /// so a value worked out later is what an eager one would have been, as
    /// `force` sees it.
    ///
    /// A `let` the elaborator goes under (`Ctx::define_delayed`): its value
    /// is wanted only if a type mentions it, and a value of a call that
    /// computes nothing yet (`h20 x`, a sum of `2^20` stuck `+`s) costs as
    /// much as it spells out.
    pub fn push_delayed(&self, body: Rc<Core>) -> Env {
        let id = DELAYED_IDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.cons(Slot::Delayed { id, env: self.clone(), body })
    }

    /// The term of the slot `idx` out, if it is a [`Env::push_delayed`]
    /// one: a term of the environment without it.
    pub fn delayed_at(&self, idx: usize) -> Option<Rc<Core>> {
        let len = self.len().checked_sub(idx)?;
        match &self.at_len(len).0.as_ref()?.head {
            Slot::Delayed { body, .. } => Some(body.clone()),
            _ => None,
        }
    }

    /// Whether the slot `idx` out is a `let`'s still to be worked out (a
    /// [`Env::push_later`] or an [`Env::push_delayed`] one): no variable
    /// bound, which is all that it is asked for when it is asked this.
    pub fn is_lazy(&self, idx: usize) -> bool {
        let Some(len) = self.len().checked_sub(idx) else { return false };
        matches!(self.at_len(len).0.as_ref().map(|n| &n.head), Some(Slot::Later { .. } | Slot::Delayed { .. }))
    }

    /// What it holds for the variable `idx`, whether worked out or not.
    pub(super) fn held(&self, idx: usize) -> Option<Held<'_>> {
        let len = self.len().checked_sub(idx)?;
        Some(match &self.at_len(len).0.as_ref()?.head {
            Slot::Now(v) => Held::Value(v),
            Slot::Later { env, body, .. } | Slot::Delayed { env, body, .. } => Held::Term(env, body),
        })
    }

    /// Whether the variable `idx` is one of `other`'s, where this grew out
    /// of it.
    pub(super) fn shares(&self, other: &Env, idx: usize) -> bool {
        let Some(len) = self.len().checked_sub(idx) else { return false };
        len <= other.len() && self.at_len(len).addr() == other.at_len(len).addr()
    }

    /// The values, innermost first.
    pub fn iter<'a>(&'a self, chk: &'a super::Checker) -> impl Iterator<Item = Rc<Value>> + 'a {
        std::iter::successors(self.0.as_deref(), |n| n.tail.0.as_deref()).map(move |n| n.head.value(chk))
    }

    /// How many values it holds: the level of whatever is pushed next.
    pub fn len(&self) -> usize {
        self.0.as_ref().map_or(0, |n| n.len)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    /// Where it is kept: the same for two environments only if they are
    /// the same one, while it lasts.
    pub fn addr(&self) -> *const () {
        self.0.as_ref().map_or(std::ptr::null(), |n| Rc::as_ptr(n) as *const ())
    }

    /// The environment without its `n` innermost values: what it was `n`
    /// pushes ago.
    pub fn outer(&self, n: usize) -> Env {
        self.at_len(self.len().saturating_sub(n)).clone()
    }

    pub fn get(&self, idx: usize, chk: &super::Checker) -> Option<Rc<Value>> {
        let len = self.len().checked_sub(idx)?;
        self.at_len(len).0.as_ref().map(|n| n.head.value(chk))
    }
}

/// A suspended term together with the environment it was found in.  First
/// order (rather than a Rust closure) so values stay printable and so
/// pattern unification's renaming can go under binders.
#[derive(Clone, Debug)]
pub struct Closure {
    pub env: Env,
    pub body: Rc<Core>,
}

#[derive(Clone, Debug)]
pub enum Value {
    /// A universe, `Type n`.
    Type(Level),
    LitTy(Builtin),
    Lit(Lit),
    /// `(x : (grade, in_type) dom) -> cod`; `cod` is a closure awaiting the
    /// argument.
    Pi { name: String, icit: Icit, grade: Rc<Value>, in_type: Rc<Value>, dom: VTy, cod: Closure },
    Lam(String, Closure),
    /// The graded modality `a [r]`: grade, then type.
    BoxTy(Rc<Value>, VTy),
    /// A function that may be called at most once, because it holds what
    /// may be used at most once: a value of a linear type, a continuation
    /// resumed at most once, or a function graded so (`linear.rs`). Never
    /// written; inferred for a lambda, a partial application or a
    /// `handle`, and itself linear.
    Once(VTy),
    /// A promoted value `[v]`.
    BoxIntro(Rc<Value>),
    /// Stuck on an *unsolved* metavariable.  Becomes reducible the moment
    /// that meta is solved, which is why every value must be forced before
    /// its head is inspected.
    Flex(MetaVar, Spine),
    /// Stuck on a bound variable (a de Bruijn level), and therefore stuck for
    /// good.
    Rigid(Lvl, String, Spine),
    /// Stuck on a recursive definition, identified by its binder's unique.
    /// Recursive definitions never unfold (that is what keeps unification
    /// terminating), so they behave as constants.
    Opaque(usize, String, Spine),
    /// A primitive operation waiting for arguments, or saturated but stuck
    /// because some argument is not a literal (`n + 1`).  Like `Flex`, it can
    /// become reducible later — when a meta among its arguments is solved —
    /// so forcing retries the reduction.
    Prim(Prim, Vec<Rc<Value>>),
    /// A saturated primitive that is stuck (`n < 2`, with `n` a variable),
    /// and eliminations waiting on it: a `case` on it, above all.  Like
    /// `Prim`, it computes once its arguments are known.
    Stuck(Rc<Value>, Spine),
    /// A grade in normal form.  Never a lone variable: that is just the
    /// variable (see [`Poly::into_value`]).
    Grade(Poly),
    /// `lo..hi` whose ends are not both constants, so it cannot be a
    /// coefficient yet.  Opaque to grade arithmetic.
    GradeRange(Rc<Value>, Rc<Value>),
    /// A natural number in normal form: a number and a sum of stuck values
    /// (see [`NatSum`]). Never a lone stuck value, which is just that value.
    Nat(NatSum),
    /// `b ! e`, with `e` not empty (an empty one is just `b`).
    Comp(VTy, Rc<Value>),
    /// An effect row in normal form (see [`Row`]).  Never a lone variable,
    /// which is just that variable, as with grades.
    Row(Row),
    /// A `cocase`, and the environment its methods were found in: what each
    /// destructor gives is worked out when one observes it.
    Cocase(Env, Rc<Vec<CoMethod>>),
    /// A `handle`, and the environment it was found in.  It cannot compute
    /// here: a handled computation runs only at run time.  (A computation
    /// with effects never gets into a type; this is what one that handles
    /// its own is, if it is evaluated for all that.)
    Handle(Env, Rc<Core>),
    /// The result of an ill-typed subterm.  Absorbing during unification,
    /// which stops one type error from cascading.
    Error,
}

/// An effect row in normal form: a set of effects (`Div`, `Log`,
/// `State Int`) and a set of row variables standing for more.  Rows are sets,
/// so `{Log, Log}` is `{Log}` and order does not matter: each part is kept
/// sorted by a printed key, and two rows are the same when their keys are.
/// A key is made with every solved metavariable in it expanded (see
/// `Checker::effect_key`), and so can go stale; whoever compares rows makes
/// them afresh (`Checker::row_parts`).
#[derive(Clone, Debug, Default)]
pub struct Row {
    pub labels: Vec<(String, Rc<Value>)>,
    pub tails: Vec<(String, Rc<Value>)>,
}

impl Row {
    pub fn is_empty(&self) -> bool {
        self.labels.is_empty() && self.tails.is_empty()
    }

    /// Add an effect or a row variable under its key, keeping the set sorted
    /// and without duplicates.
    pub fn insert(&mut self, key: String, v: Rc<Value>, tail: bool) {
        let part = if tail { &mut self.tails } else { &mut self.labels };
        if let Err(at) = part.binary_search_by(|(k, _)| k.cmp(&key)) {
            part.insert(at, (key, v));
        }
    }

    pub fn into_value(self) -> Rc<Value> {
        if self.labels.is_empty() && self.tails.len() == 1 {
            return self.tails.into_iter().next().expect("one").1;
        }
        Rc::new(Value::Row(self))
    }
}

pub fn empty_row() -> Rc<Value> {
    Rc::new(Value::Row(Row::default()))
}

pub fn vvar(l: Lvl, name: impl Into<String>) -> Rc<Value> {
    Rc::new(Value::Rigid(l, name.into(), Vec::new()))
}

pub fn vmeta(m: MetaVar) -> Rc<Value> {
    Rc::new(Value::Flex(m, Vec::new()))
}

// ---------------------------------------------------------------------------
// Natural numbers
// ---------------------------------------------------------------------------

/// A value of a type of natural numbers in normal form: a number, and a sum
/// of *atoms*, the stuck values of the type (variables, metas, calls that
/// cannot compute), each counted as many times as it is added. `S (S n)`,
/// `n + 2` and `1 + S n` are all the atom `n` and the number `2`; `3` is
/// the number alone, a machine integer and not three `S`s.
///
/// A type of natural numbers is any data type made like Std's `Nat`: no
/// parameters or indices, a constructor with no fields and one whose one
/// field is the type itself (see `Checker::nat_role`). Its addition is any
/// function that is seen to be it, by its case tree. Two sums are the same
/// when their numbers are and each atom is added as often in each, so `+`
/// is commutative and associative in a type, and a number in a type is
/// compared in one step. That is all: `*` still computes as it is written.
///
/// Atoms are keyed by a printed form (`Checker::nat_key`), worked out when
/// two sums with atoms are added, where an atom may be in both, and when
/// sums are compared; until then a key is empty, as most sums are one atom
/// and a number (`S n`), and are never added to another. Atoms are kept in
/// the order they came in, which is the order a sum is read back in. A key
/// can go stale when a metavariable in the atom is solved: `Checker::force`
/// and `Checker::unify` make the sum afresh.
#[derive(Clone, Debug)]
pub struct NatSum {
    /// the data type it is of
    pub data: usize,
    pub constant: u128,
    /// each atom's key (empty, if not worked out yet), the atom, and how
    /// many times it is added (never 0)
    pub atoms: Vec<(String, Rc<Value>, u128)>,
}

impl NatSum {
    pub fn number(data: usize, constant: u128) -> NatSum {
        NatSum { data, constant, atoms: Vec::new() }
    }

    /// A stuck value, standing for itself, under its key.
    pub fn atom(data: usize, key: String, v: Rc<Value>) -> NatSum {
        NatSum { data, constant: 0, atoms: vec![(key, v, 1)] }
    }

    pub fn is_zero(&self) -> bool {
        self.constant == 0 && self.atoms.is_empty()
    }

    /// `n` times an atom, added.
    pub fn add_atom(&mut self, key: String, v: Rc<Value>, n: u128) {
        if n == 0 {
            return;
        }
        match self.atoms.iter_mut().find(|(k, ..)| *k == key) {
            Some(slot) => slot.2 += n,
            None => self.atoms.push((key, v, n)),
        }
    }

    /// How many times an atom is added: 0 if it is not.
    pub fn count(&self, key: &str) -> u128 {
        self.atoms.iter().find(|(k, ..)| k == key).map_or(0, |(.., n)| *n)
    }

    /// The atom it is, if it is one atom added once and nothing else.
    pub fn lone_atom(&self) -> Option<&Rc<Value>> {
        match self.atoms.as_slice() {
            [(_, a, 1)] if self.constant == 0 => Some(a),
            _ => None,
        }
    }

    /// How many atoms [`NatSum::spelled`] gives.
    pub fn spells(&self) -> u128 {
        self.atoms.iter().fold(0, |sum: u128, (.., n)| sum.saturating_add(*n).min(1 << 64))
    }

    /// The atoms, each as many times as it is added, in order.
    pub fn spelled(&self) -> Vec<Rc<Value>> {
        self.atoms.iter().flat_map(|(_, a, n)| std::iter::repeat_n(a.clone(), *n as usize)).collect()
    }

    /// One less, if its number is not 0: what it is the successor of.
    pub fn pred(&self) -> Option<NatSum> {
        let constant = self.constant.checked_sub(1)?;
        Some(NatSum { constant, ..self.clone() })
    }

    /// Take away from both what they have in common: the smaller number, and
    /// of each atom, as many as the one with fewer has. What is left of the
    /// two is equal exactly when they were.
    pub fn cancel(a: &mut NatSum, b: &mut NatSum) {
        let c = a.constant.min(b.constant);
        a.constant -= c;
        b.constant -= c;
        for (key, _, n) in a.atoms.iter_mut() {
            if let Some(slot) = b.atoms.iter_mut().find(|(k, ..)| k == key) {
                let common = (*n).min(slot.2);
                *n -= common;
                slot.2 -= common;
            }
        }
        a.atoms.retain(|(.., n)| *n > 0);
        b.atoms.retain(|(.., n)| *n > 0);
    }

    /// As a value: a lone atom is that atom, so that a variable looks the
    /// same whether or not it has been through any arithmetic.
    pub fn into_value(self) -> Rc<Value> {
        if let Some(a) = self.lone_atom() {
            return a.clone();
        }
        Rc::new(Value::Nat(self))
    }
}

// ---------------------------------------------------------------------------
// Symbolic grades
// ---------------------------------------------------------------------------

/// A grade in normal form: a polynomial over *atoms* — the stuck values of
/// type `Grade`, which is to say grade variables and unsolved metas — with
/// constant [`Grade`]s for coefficients.  `2 * r + 0..1` is the monomial `r`
/// with coefficient `2`, plus the constant monomial with coefficient `0..1`.
///
/// Grades form a commutative semiring, so every grade expression has such a
/// form, and two expressions that the semiring laws identify get the *same*
/// one: `r + r` and `2 * r`, `r * s` and `s * r`.  That is the whole of the
/// checker's reasoning about grade variables; where Granule hands its
/// constraints to an SMT solver, this compares normal forms.
///
/// Monomials are keyed by a printed form of their atoms (values have no
/// equality of their own).  Keys are computed when an atom goes in, so a
/// polynomial mentioning a meta that has since been solved is stale:
/// `Checker::force` rebuilds it.
#[derive(Clone, Debug, Default)]
pub struct Poly {
    /// monomial (its atoms' keys, sorted) to the atoms and the coefficient;
    /// no coefficient is zero
    terms: BTreeMap<Vec<String>, (Vec<Rc<Value>>, Grade)>,
}

impl Poly {
    pub fn zero() -> Poly {
        Poly::default()
    }

    pub fn constant(g: Grade) -> Poly {
        let mut p = Poly::zero();
        p.add_term(Vec::new(), Vec::new(), g);
        p
    }

    /// A stuck value, standing for itself.
    pub fn atom(v: Rc<Value>) -> Poly {
        let mut p = Poly::zero();
        p.add_term(vec![atom_key(&v)], vec![v], Grade::ONE);
        p
    }

    fn add_term(&mut self, key: Vec<String>, atoms: Vec<Rc<Value>>, g: Grade) {
        if g.is_zero() {
            return;
        }
        let slot = self.terms.entry(key).or_insert((atoms, Grade::ZERO));
        slot.1 = slot.1 + g;
    }

    pub fn is_zero(&self) -> bool {
        self.terms.is_empty()
    }

    /// The grade this is, if it mentions no atoms.
    pub fn as_constant(&self) -> Option<Grade> {
        match self.terms.len() {
            0 => Some(Grade::ZERO),
            1 => self.terms.get(&Vec::new()).map(|(_, g)| *g),
            _ => None,
        }
    }

    /// Each monomial's atoms and coefficient, constant term first.
    pub fn terms(&self) -> impl Iterator<Item = (&[Rc<Value>], Grade)> {
        self.terms.values().map(|(atoms, g)| (atoms.as_slice(), *g))
    }

    pub fn monomials(&self) -> impl Iterator<Item = &Vec<String>> {
        self.terms.keys()
    }

    /// A monomial's coefficient; zero if it does not occur.
    pub fn coefficient(&self, monomial: &[String]) -> Grade {
        self.terms.get(monomial).map_or(Grade::ZERO, |(_, g)| *g)
    }

    /// An upper bound of both, monomial by monomial (one that is missing has
    /// coefficient zero).  Not the least one there could be — that would need
    /// to know how the atoms compare — but what fits it fits by the same
    /// monomial-wise test the checker uses everywhere else.
    pub fn join(mut self, other: Poly) -> Poly {
        let mine: Vec<Vec<String>> = self.terms.keys().cloned().collect();
        for key in mine {
            if !other.terms.contains_key(&key) {
                let slot = self.terms.get_mut(&key).expect("just listed");
                slot.1 = slot.1.join(Grade::ZERO);
            }
        }
        for (key, (atoms, g)) in other.terms {
            match self.terms.get_mut(&key) {
                Some(slot) => slot.1 = slot.1.join(g),
                None => {
                    self.terms.insert(key, (atoms, g.join(Grade::ZERO)));
                }
            }
        }
        self
    }

    /// As a value.  A polynomial that is just one atom *is* that atom, so
    /// that a grade variable looks the same whether or not it has been
    /// through any arithmetic.
    pub fn into_value(self) -> Rc<Value> {
        if self.terms.len() == 1 {
            if let Some((atoms, g)) = self.terms.values().next() {
                if atoms.len() == 1 && *g == Grade::ONE {
                    return atoms[0].clone();
                }
            }
        }
        Rc::new(Value::Grade(self))
    }
}

impl Add for Poly {
    type Output = Poly;

    fn add(mut self, other: Poly) -> Poly {
        for (key, (atoms, g)) in other.terms {
            self.add_term(key, atoms, g);
        }
        self
    }
}

impl Mul for &Poly {
    type Output = Poly;

    fn mul(self, other: &Poly) -> Poly {
        let mut out = Poly::zero();
        for (k1, (a1, g1)) in &self.terms {
            for (k2, (a2, g2)) in &other.terms {
                let mut pairs: Vec<(String, Rc<Value>)> = k1
                    .iter()
                    .chain(k2)
                    .cloned()
                    .zip(a1.iter().chain(a2).cloned())
                    .collect();
                pairs.sort_by(|x, y| x.0.cmp(&y.0));
                let (key, atoms) = pairs.into_iter().unzip();
                out.add_term(key, atoms, *g1 * *g2);
            }
        }
        out
    }
}

/// A printed form of a stuck value, equal for two values only if they are
/// the same.  It is sound but incomplete — values under binders are keyed by
/// address — which is fine for what reaches it: variables and metas applied
/// to variables.
pub fn atom_key(v: &Value) -> String {
    let spine = |sp: &Spine| {
        sp.iter()
            .map(|e| match e {
                Elim::App(a) => format!(" ({})", atom_key(a)),
                Elim::Unbox => " unbox".to_string(),
                // (two stuck cases are the same atom only if they are the
                // same alternatives: good enough for a grade, which is the
                // only thing keyed)
                Elim::Case(_, alts) => format!(" case@{:p}", Rc::as_ptr(alts)),
                Elim::Proj(d, _) => format!(" .{d}"),
            })
            .collect::<String>()
    };
    match v {
        Value::Rigid(l, _, sp) => format!("v{l:020}{}", spine(sp)),
        Value::Flex(m, sp) => format!("?{m:020}{}", spine(sp)),
        Value::Opaque(u, _, sp) => format!("c{u:020}{}", spine(sp)),
        Value::Stuck(h, sp) => format!("({}){}", atom_key(h), spine(sp)),
        Value::Type(n) => format!("Type {n}"),
        Value::LitTy(b) => b.name().into(),
        Value::Lit(l) => l.to_string(),
        Value::Error => "!".into(),
        Value::BoxIntro(e) => format!("[{}]", atom_key(e)),
        Value::BoxTy(g, a) => format!("{} [{}]", atom_key(a), atom_key(g)),
        Value::Once(a) => format!("once({})", atom_key(a)),
        Value::GradeRange(lo, hi) => format!("({}..{})", atom_key(lo), atom_key(hi)),
        Value::Grade(p) => {
            let terms: Vec<String> = p.terms.iter().map(|(k, (_, g))| format!("{g}*{}", k.join("*"))).collect();
            format!("({})", terms.join("+"))
        }
        Value::Prim(p, args) => {
            let args: Vec<String> = args.iter().map(|a| format!(" ({})", atom_key(a))).collect();
            format!("{}{}", p.name(), args.concat())
        }
        Value::Nat(n) => {
            let atoms: Vec<String> = n.atoms.iter().map(|(_, a, c)| format!("{c}*{}", atom_key(a))).collect();
            format!("(nat {} + {})", n.constant, atoms.join("+"))
        }
        Value::Comp(t, e) => format!("({} ! {})", atom_key(t), atom_key(e)),
        Value::Row(r) => {
            let keys: Vec<&str> = r.labels.iter().chain(&r.tails).map(|(k, _)| k.as_str()).collect();
            format!("{{{}}}", keys.join(","))
        }
        Value::Pi { .. } | Value::Lam(..) | Value::Handle(..) | Value::Cocase(..) => format!("@{:p}", v as *const Value),
    }
}
