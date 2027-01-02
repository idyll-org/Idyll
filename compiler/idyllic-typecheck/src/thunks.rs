//! Thunks put in and taken out where the types say (`Std.Thunk`), as Idris
//! does with `Lazy`: a term of type `a` where a `Thunk a` is wanted is put
//! off, `delay (\_ -> e)`, and a term of type `Thunk a` where an `a` is
//! wanted, or applied as the function it holds, is forced, `force e`.
//! Writing either by hand still works, and a term of type `Thunk a` where
//! one is wanted is left alone.
//!
//! Only where the two types differ by the thunk: a type still to be worked
//! out is solved as it always was, and nothing else is converted. What is
//! put off is pure, as `delay`'s function is, and is shared, as `delay`'s
//! function may be called more than once: so what it uses is charged
//! without limit, and nothing linear can be put off.

use super::core::{CaseAlt, CoMethod, Core, Note, OpClause};
use super::value::{Elim, VTy, Value};
use super::{Checker, Ctx, Usage};
use idyllic_hir::NodeId;
use crate::grade::Grade;
use crate::Poly;
use idyllic_builtins::{Builtin, Native};
use std::rc::Rc;

impl Checker {
    /// What a `Thunk a` holds, `a`, if `ty` is one.
    pub(super) fn thunk_of(&mut self, ty: &VTy) -> Option<VTy> {
        match &*self.force(ty.clone()) {
            Value::Opaque(u, _, spine) if self.natives.get(u).is_some_and(|n| n.native == Native::Thunk) => match spine.as_slice() {
                [Elim::App(a)] => Some(a.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    /// `c`, of type `actual`, put off or forced where `expected` differs
    /// from it by a thunk; with the type it then has, and what it uses.
    /// Anything else as it is.
    pub(super) fn thunked(&mut self, ctx: &Ctx, nid: NodeId, c: Rc<Core>, actual: VTy, expected: &VTy, usage: Usage) -> (Rc<Core>, VTy, Usage) {
        let known = |this: &mut Self, ty: &VTy| !matches!(&*this.force(ty.clone()), Value::Flex(..) | Value::Error);
        if !known(self, &actual) || !known(self, expected) {
            return (c, actual, usage);
        }
        match (self.thunk_of(expected), self.thunk_of(&actual)) {
            // (put off, it is run as often as the thunk is forced, which is
            // once, but may be shared: what it uses is charged as an
            // unrestricted parameter's argument is)
            (Some(_), None) if self.effects_of(&usage).is_none() => {
                let Value::Opaque(u, name, _) = &*self.force(expected.clone()) else { return (c, actual, usage) };
                let (u, name) = (*u, name.clone());
                match self.delayed(ctx, c.clone(), &actual) {
                    Some(d) => {
                        self.thunked.insert(nid, true);
                        let mut usage = usage.scale(&Poly::constant(Grade::ANY));
                        usage.take_effects();
                        (d, Rc::new(Value::Opaque(u, name, vec![Elim::App(actual)].into())), usage)
                    }
                    None => (c, actual, usage),
                }
            }
            (None, Some(a)) => match self.forced(ctx, c.clone(), &a) {
                Some(f) => {
                    self.thunked.insert(nid, false);
                    (f, a, usage)
                }
                None => (c, actual, usage),
            },
            _ => (c, actual, usage),
        }
    }

    /// `delay {a} (\_ -> c)`: `c`, of type `a` in `ctx`, put off.
    pub(super) fn delayed(&mut self, ctx: &Ctx, c: Rc<Core>, a: &VTy) -> Option<Rc<Core>> {
        let delay = self.native_unique(Native::ThunkDelay)?;
        let unit = Rc::new(Value::LitTy(Builtin::Unit));
        let none = Poly::constant(Grade::ZERO).into_value();
        let body = shift(&c, 1, 0);
        let lam = self.lam(ctx, "_".into(), &none, &unit, body);
        let ty = self.quote(ctx.lvl, a.clone());
        let head = Rc::new(Core::Opaque(delay, "delay".into()));
        let typed = Rc::new(Core::App(head, Rc::new(Core::Runtime(Note::Erased, ty))));
        Some(Rc::new(Core::App(typed, lam)))
    }

    /// `force {a} c`: `c`, of type `Thunk a` in `ctx`, forced.
    pub(super) fn forced(&mut self, ctx: &Ctx, c: Rc<Core>, a: &VTy) -> Option<Rc<Core>> {
        let force = self.native_unique(Native::ThunkForce)?;
        let ty = self.quote(ctx.lvl, a.clone());
        let head = Rc::new(Core::Opaque(force, "force".into()));
        let typed = Rc::new(Core::App(head, Rc::new(Core::Runtime(Note::Erased, ty))));
        Some(Rc::new(Core::App(typed, c)))
    }
}

/// `c` moved under `by` more binders: each variable bound outside the
/// innermost `cutoff` of them is `by` further away.
pub(super) fn shift(c: &Rc<Core>, by: usize, cutoff: usize) -> Rc<Core> {
    let s = |c: &Rc<Core>| shift(c, by, cutoff);
    let under = |c: &Rc<Core>, n: usize| shift(c, by, cutoff + n);
    Rc::new(match &**c {
        Core::Var(i, name) if *i >= cutoff => Core::Var(i + by, name.clone()),
        Core::Type(_)
        | Core::LitTy(_)
        | Core::Lit(_)
        | Core::Prim(_)
        | Core::Var(..)
        | Core::Opaque(..)
        | Core::Meta(_)
        | Core::GradeLit(_)
        | Core::Error => return c.clone(),
        Core::Pi { name, icit, grade, in_type, dom, cod } => Core::Pi {
            name: name.clone(),
            icit: *icit,
            grade: s(grade),
            in_type: s(in_type),
            dom: s(dom),
            cod: under(cod, 1),
        },
        Core::Lam(x, body) => Core::Lam(x.clone(), under(body, 1)),
        Core::App(f, a) => Core::App(s(f), s(a)),
        Core::BoxTy(g, a) => Core::BoxTy(s(g), s(a)),
        Core::BoxIntro(a) => Core::BoxIntro(s(a)),
        Core::Unbox(a) => Core::Unbox(s(a)),
        Core::Once(a) => Core::Once(s(a)),
        Core::Let(x, e, body) => Core::Let(x.clone(), s(e), under(body, 1)),
        Core::GradeAdd(a, b) => Core::GradeAdd(s(a), s(b)),
        Core::GradeMul(a, b) => Core::GradeMul(s(a), s(b)),
        Core::GradeRange(a, b) => Core::GradeRange(s(a), s(b)),
        Core::Case(e, alts) => Core::Case(
            s(e),
            Rc::new(
                alts.iter()
                    .map(|alt| CaseAlt { head: alt.head, name: alt.name.clone(), vars: alt.vars.clone(), body: under(&alt.body, alt.vars.len()) })
                    .collect(),
            ),
        ),
        Core::Runtime(note, a) => Core::Runtime(shift_note(note, by, cutoff), s(a)),
        Core::Comp(a, e) => Core::Comp(s(a), s(e)),
        Core::Row(labels, tails) => Core::Row(labels.iter().map(s).collect(), tails.iter().map(s).collect()),
        Core::Handle(body, ret, ops) => Core::Handle(
            s(body),
            s(ret),
            Rc::new(ops.iter().map(|op| OpClause { op: op.op, name: op.name.clone(), erased: op.erased, body: s(&op.body) }).collect()),
        ),
        Core::Cocase(ms) => Core::Cocase(Rc::new(ms.iter().map(|m| CoMethod { dtor: m.dtor, name: m.name.clone(), body: s(&m.body) }).collect())),
        Core::Proj(e, d, name) => Core::Proj(s(e), *d, name.clone()),
    })
}

/// A note moved as the term it is on is (see [`shift`]): what it says of
/// a type is in the term's context.
fn shift_note(note: &Note, by: usize, cutoff: usize) -> Note {
    match note {
        Note::Binds { grade, ty } => Note::Binds { grade: *grade, ty: ty.as_ref().map(|t| shift(t, by, cutoff)) },
        Note::Has(t) => Note::Has(shift(t, by, cutoff)),
        Note::Erased | Note::Forced | Note::Goal(_) | Note::At(_) => note.clone(),
    }
}
