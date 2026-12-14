//! A definition with its `case`s moved to where it starts.
//!
//! A definition unfolds in a type once the `case`s it starts with can choose,
//! so `count (S Z) = S (count Z)` is there to be seen, and `count n` stays as it
//! is. One whose `case` is inside something, `size e = 1 + (case e of A a b ->
//! size a + ..)`, starts with none: it would unfold whatever `e` is, and leave
//! the `case` waiting with `size a` in it, which unfolds too, and so on for ever.
//! With its `case` first, `size e = case e of A a b -> 1 + (size a + ..)`, it is
//! the same function, as everything here is strict, and waits for `e`
//! ([`super::Checker::check_termination`]).
//!
//! Only what names one of the group is moved: a `case` with none of it inside may
//! wait where it is. And nothing is moved out from under a lambda, which is not
//! run where it is written.

use super::core::{CaseAlt, Core};
use super::termination::names;
use std::cell::Cell;
use std::rc::Rc;

/// The most alternatives that something is put into. `(case a of ..) + (case b
/// of ..)` has the second in each of the first's, so there may be a great many.
const MOST_PUT: usize = 400;

/// A definition of the group with the `case`s in it first; none if that is too
/// large.
pub(super) fn cases_first(core: &Rc<Core>, members: &[(usize, Rc<Core>)]) -> Option<Rc<Core>> {
    Moving { members, left: Cell::new(MOST_PUT) }.under_lambdas(core)
}

struct Moving<'a> {
    members: &'a [(usize, Rc<Core>)],
    left: Cell<usize>,
}

impl Moving<'_> {
    fn under_lambdas(&self, c: &Rc<Core>) -> Option<Rc<Core>> {
        match &**c {
            Core::Lam(x, body) => Some(Rc::new(Core::Lam(x.clone(), self.under_lambdas(body)?))),
            Core::Runtime(note, inner) if matches!(**inner, Core::Lam(..)) => Some(Rc::new(Core::Runtime(note.clone(), self.under_lambdas(inner)?))),
            _ => self.first(c),
        }
    }

    fn first(&self, c: &Rc<Core>) -> Option<Rc<Core>> {
        match &**c {
            Core::Runtime(note, e) => {
                let e = self.first(e)?;
                Some(if self.moves(&e) { e } else { Rc::new(Core::Runtime(note.clone(), e)) })
            }
            Core::Case(on, alts) => {
                let on = self.first(on)?;
                let alts = alts.iter().map(|a| Some(CaseAlt { body: self.first(&a.body)?, ..a.clone() })).collect::<Option<Vec<CaseAlt>>>()?;
                self.put(&on, 0, &|on, by| {
                    let alts = alts.iter().map(|a| CaseAlt { body: raised(&a.body, by, a.vars.len()), ..a.clone() }).collect();
                    Some(Rc::new(Core::Case(on.clone(), Rc::new(alts))))
                })
            }
            Core::Let(x, e, body) => {
                let (e, body) = (self.first(e)?, self.first(body)?);
                self.put(&e, 0, &|e, by| Some(Rc::new(Core::Let(x.clone(), e.clone(), raised(&body, by, 1)))))
            }
            Core::App(f, a) => {
                let (f, a) = (self.first(f)?, self.first(a)?);
                self.put(&f, 0, &|f, by| self.put(&raised(&a, by, 0), 0, &|a, more| Some(Rc::new(Core::App(raised(f, more, 0), a.clone())))))
            }
            Core::BoxIntro(e) => self.put(&self.first(e)?, 0, &|e, _| Some(Rc::new(Core::BoxIntro(e.clone())))),
            Core::Unbox(e) => self.put(&self.first(e)?, 0, &|e, _| Some(Rc::new(Core::Unbox(e.clone())))),
            _ => Some(c.clone()),
        }
    }

    /// What `around` makes of something: put into each alternative, if that is a
    /// `case` to move; it is told how many variables more it is under there.
    fn put(&self, c: &Rc<Core>, by: usize, around: &dyn Fn(&Rc<Core>, usize) -> Option<Rc<Core>>) -> Option<Rc<Core>> {
        match self.moves(c) {
            true => self.put_in(c, by, around),
            false => around(c, by),
        }
    }

    fn put_in(&self, c: &Rc<Core>, by: usize, around: &dyn Fn(&Rc<Core>, usize) -> Option<Rc<Core>>) -> Option<Rc<Core>> {
        match &**c {
            Core::Runtime(_, e) => self.put(e, by, around),
            Core::Let(x, e, body) => Some(Rc::new(Core::Let(x.clone(), e.clone(), self.put(body, by + 1, around)?))),
            Core::Case(on, alts) => {
                self.left.set(self.left.get().checked_sub(alts.len())?);
                let alts = alts.iter().map(|a| Some(CaseAlt { body: self.put(&a.body, by + a.vars.len(), around)?, ..a.clone() }));
                Some(Rc::new(Core::Case(on.clone(), Rc::new(alts.collect::<Option<Vec<CaseAlt>>>()?))))
            }
            _ => around(c, by),
        }
    }

    /// Whether something starts with a `case`, and names one of the group.
    fn moves(&self, c: &Rc<Core>) -> bool {
        starts_with_case(c) && names(c, self.members)
    }
}

/// Whether a term is a `case`, or what it names first and then one.
pub(super) fn starts_with_case(c: &Rc<Core>) -> bool {
    match &**c {
        Core::Runtime(_, inner) => starts_with_case(inner),
        Core::Let(_, _, body) => starts_with_case(body),
        Core::Case(..) => true,
        _ => false,
    }
}

/// A term under `by` more variables, put after the `own` first.
fn raised(c: &Rc<Core>, by: usize, own: usize) -> Rc<Core> {
    match by {
        0 => c.clone(),
        _ => c.transform(own, &|c, d| match &**c {
            Core::Var(i, x) if *i >= d => Some(Rc::new(Core::Var(i + by, x.clone()))),
            _ => None,
        }),
    }
}
