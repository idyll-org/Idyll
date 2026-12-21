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

use super::core::{CaseAlt, Core, Level, Lvl, MetaVar};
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
///
/// Each node also points further out, by Myers's jumps ("An applicative
/// random-access stack", 1983): to one a node's tail points to as well, or
/// past it, the jumps lengthening as a skew binary number's digits do. So a
/// variable far out is found in time in the logarithm of how far, and not
/// in how far: a definition's body names the program's top-level
/// definitions, and Std's, thousands of variables out, and walking to each
/// took time in the square of how many a program has.
#[derive(Clone, Debug, Default)]
pub struct Env(Option<Rc<EnvNode>>);

struct EnvNode {
    head: Rc<Value>,
    tail: Env,
    /// how many values the environment this is the head of holds
    len: usize,
    /// one further out, `tail` or past it (see [`Env::push`])
    jump: Env,
}

impl std::fmt::Debug for EnvNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnvNode").field("head", &self.head).field("tail", &self.tail).finish()
    }
}

impl Env {
    pub fn empty() -> Self {
        Env(None)
    }

    pub fn push(&self, v: Rc<Value>) -> Env {
        // a jump as long as the two the tail's makes, where those two are as
        // long as each other, and otherwise to the tail
        let jump = match self.0.as_deref() {
            Some(t) => match t.jump.0.as_deref() {
                Some(j) if t.len - j.len == j.len - j.jump.len() => j.jump.clone(),
                _ => self.clone(),
            },
            None => Env(None),
        };
        Env(Some(Rc::new(EnvNode { head: v, tail: self.clone(), len: self.len() + 1, jump })))
    }

    /// The values, innermost first.
    pub fn iter(&self) -> impl Iterator<Item = Rc<Value>> + '_ {
        std::iter::successors(self.0.as_deref(), |n| n.tail.0.as_deref()).map(|n| n.head.clone())
    }

    /// How many values it holds: the level of whatever is pushed next.
    pub fn len(&self) -> usize {
        self.0.as_ref().map_or(0, |n| n.len)
    }

    #[cfg(test)]
    fn iter_nodes(&self) -> impl Iterator<Item = &EnvNode> {
        std::iter::successors(self.0.as_deref(), |n| n.tail.0.as_deref())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    /// The innermost value, and the environment without it.
    pub fn split(&self) -> Option<(Rc<Value>, Env)> {
        self.0.as_ref().map(|n| (n.head.clone(), n.tail.clone()))
    }

    /// Where it is kept: the same for two environments only if they are
    /// the same one, while it lasts.
    pub fn addr(&self) -> *const () {
        self.0.as_ref().map_or(std::ptr::null(), |n| Rc::as_ptr(n) as *const ())
    }

    /// The environment that holds `len` values of which this is made, by
    /// jumps where they do not go past it.
    fn holding(&self, len: usize) -> &Env {
        let mut cur = self;
        while let Some(n) = cur.0.as_deref() {
            if n.len <= len {
                break;
            }
            cur = if n.jump.len() >= len { &n.jump } else { &n.tail };
        }
        cur
    }

    /// The environment without its `n` innermost values: what it was `n`
    /// pushes ago.
    pub fn outer(&self, n: usize) -> Env {
        self.holding(self.len().saturating_sub(n)).clone()
    }

    pub fn get(&self, idx: usize) -> Option<Rc<Value>> {
        let len = self.len().checked_sub(idx)?;
        self.holding(len).0.as_ref().filter(|n| n.len == len).map(|n| n.head.clone())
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
    /// `b ! e`, with `e` not empty (an empty one is just `b`).
    Comp(VTy, Rc<Value>),
    /// An effect row in normal form (see [`Row`]).  Never a lone variable,
    /// which is just that variable, as with grades.
    Row(Row),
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
        Value::GradeRange(lo, hi) => format!("({}..{})", atom_key(lo), atom_key(hi)),
        Value::Grade(p) => {
            let terms: Vec<String> = p.terms.iter().map(|(k, (_, g))| format!("{g}*{}", k.join("*"))).collect();
            format!("({})", terms.join("+"))
        }
        Value::Prim(p, args) => {
            let args: Vec<String> = args.iter().map(|a| format!(" ({})", atom_key(a))).collect();
            format!("{}{}", p.name(), args.concat())
        }
        Value::Comp(t, e) => format!("({} ! {})", atom_key(t), atom_key(e)),
        Value::Row(r) => {
            let keys: Vec<&str> = r.labels.iter().chain(&r.tails).map(|(k, _)| k.as_str()).collect();
            format!("{{{}}}", keys.join(","))
        }
        Value::Pi { .. } | Value::Lam(..) | Value::Handle(..) => format!("@{:p}", v as *const Value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_environment_finds_what_is_far_out_as_a_list_would() {
        let mut env = Env::empty();
        let mut kept = Vec::new();
        for i in 0..3000 {
            env = env.push(vvar(i, "x"));
            if i % 97 == 0 {
                kept.push(env.clone());
            }
        }
        let level = |v: Option<Rc<Value>>| match v.as_deref() {
            Some(Value::Rigid(l, _, _)) => Some(*l),
            _ => None,
        };
        for e in kept.iter().chain([&env]) {
            let n = e.len();
            assert_eq!(n, e.iter().count());
            for idx in (0..n).step_by(13).chain([n - 1, n]) {
                assert_eq!(level(e.get(idx)), n.checked_sub(idx + 1), "{idx} in {n}");
                let outer = e.outer(idx);
                assert_eq!(outer.len(), n - idx);
                // (the very one that was pushed, and not a copy)
                assert_eq!(outer.addr(), e.iter_nodes().nth(idx).map_or(std::ptr::null(), |n| n as *const EnvNode as *const ()));
            }
        }
    }
}
