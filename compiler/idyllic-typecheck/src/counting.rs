//! Recursive functions on natural numbers that need not count.
//!
//! A function that recurses down a natural number takes as many steps as the
//! number is large, if it is run as written: Std's `plus` counts `n + m` out
//! one successor at a time. But some case trees say, by their shape, what
//! the function comes to in one step, and those are worked out in one step,
//! both when a program runs (where a natural number is held as the number it
//! counts: see `idyllic_cut::lower::nats`) and when checking works out a term
//! in a type ([`Checker::unfold`](super::Checker)). Nothing is trusted: a
//! function of any other shape computes as it is written.
//!
//! - **Down one argument.** `f` takes its argument `n` apart, and of the
//!   successor of `n` makes the same of `n` with something added, the same
//!   each time: `S` some number of times (`plus (S n) m = S (plus n m)`,
//!   `double`), another of its arguments by an addition (`times (S n) m =
//!   plus m (times n m)`), a number of an `Int` (`toInt (S n) = 1 + toInt
//!   n`), or the successor inside a box (`copied`). Then `f n xs` is `f 0
//!   xs` with `n` times that added.
//! - **Down two at once.** `f` takes both of its two arguments apart, and of
//!   two successors makes the same of the two numbers they follow, with `S`
//!   put round it some number of times: `equal`, `lessThan`, `compare`,
//!   `minus`, `max`, `min`. Then `f a b` is `f (a - k) (b - k)`, where `k` is
//!   the smaller of the two, with that many `S`s put round it; and one of
//!   those is `0`, so it takes no step more.

use super::core::{CaseAlt, Core, Head};
use idyllic_ast::Lit;
use std::rc::Rc;

/// What is added, each successor, by a function that recurses down one of
/// its arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// the successor, this many times
    Succ(u64),
    /// another of its arguments, by its place among them
    Plus(usize),
    /// this `Int`, the function answering an `Int`
    Int(i64),
    /// the successor, this many times, inside a box
    Boxed(u64),
}

/// A function that need not count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fast {
    /// recursing down the argument at `split`, adding `step` each time
    Down { split: usize, step: Step },
    /// recursing down both of its two arguments at once, putting `wrap`
    /// successors round what the two smaller ones give
    Both { wrap: u64 },
}

/// What is asked of whoever looks at a definition: what its constructors
/// and functions are.
pub struct Asked<'a> {
    /// of a constructor, whether it is a type of natural numbers' zero
    /// (`Some(false)`) or successor (`Some(true)`), and the type
    pub nat: &'a dyn Fn(usize) -> Option<(usize, bool)>,
    /// whether a definition is an addition of natural numbers
    pub plus: &'a dyn Fn(usize) -> bool,
    /// whether the variable of this index, in the context of the
    /// successor's alternative (`Var 0` its field), is `Int`'s `+`
    pub int_add: &'a dyn Fn(usize) -> bool,
}

/// Through notes for whoever runs a term, which mean nothing here.
fn bare(mut c: &Rc<Core>) -> &Rc<Core> {
    while let Core::Runtime(_, inner) = &**c {
        c = inner;
    }
    c
}

fn is_var(c: &Rc<Core>, i: usize) -> bool {
    matches!(&**bare(c), Core::Var(j, _) if *j == i)
}

/// What the definition `u`, whose case tree under its `arity` parameters is
/// `body`, is, if it need not count.
pub fn recognise(u: usize, arity: usize, body: &Rc<Core>, asked: &Asked<'_>) -> Option<Fast> {
    if arity == 0 {
        return None;
    }
    down(u, arity, body, asked).or_else(|| both(u, arity, body, asked))
}

/// Whether the definition `u`, of the same, is the addition of a type of
/// natural numbers: `plus Z m = m; plus (S n) m = S (plus n m)`, or the
/// same down its second argument.
pub fn is_addition(u: usize, arity: usize, body: &Rc<Core>, asked: &Asked<'_>) -> bool {
    if arity != 2 {
        return false;
    }
    let Some((split, _, zero, _)) = split(body, arity, 0, asked) else { return false };
    is_var(&zero.body, split) && down(u, arity, body, asked) == Some(Fast::Down { split, step: Step::Succ(1) })
}

/// `case` on a parameter: which one (by its place), the type, and the
/// zero's alternative and the successor's.
fn split<'c>(c: &'c Rc<Core>, arity: usize, under: usize, asked: &Asked<'_>) -> Option<(usize, usize, &'c CaseAlt, &'c CaseAlt)> {
    let Core::Case(scrutinee, alts) = &**bare(c) else { return None };
    let Core::Var(i, _) = &**bare(scrutinee) else { return None };
    // (a parameter, `under` variables further out)
    let i = i.checked_sub(under).filter(|i| *i < arity)?;
    let [a, b] = alts.as_slice() else { return None };
    let of = |alt: &CaseAlt| match alt.head {
        Head::Con(c) => (asked.nat)(c),
        Head::Bool(_) => None,
    };
    let (z, s, data) = match (of(a)?, of(b)?) {
        ((d, false), (e, true)) if d == e => (a, b, d),
        ((d, true), (e, false)) if d == e => (b, a, d),
        _ => return None,
    };
    (z.vars.is_empty() && s.vars.len() == 1).then_some((arity - 1 - i, data, z, s))
}

/// Whether `c` is `u` given its `arity` arguments, each the parameter in its
/// place (`under` variables further out) but for those `given` says.
fn recursion(c: &Rc<Core>, u: usize, arity: usize, under: usize, given: &[(usize, usize)]) -> bool {
    let mut args = Vec::new();
    let mut at = bare(c);
    while let Core::App(f, x) = &**at {
        args.push(x);
        at = bare(f);
    }
    args.reverse();
    matches!(&**at, Core::Opaque(g, _) if *g == u)
        && args.len() == arity
        && args.iter().enumerate().all(|(p, a)| match given.iter().find(|(q, _)| *q == p) {
            Some((_, i)) => is_var(a, *i),
            None => is_var(a, arity - 1 - p + under),
        })
}

/// A successor of the type `data` round `c` some number of times: how many,
/// and what is inside.
fn succs<'c>(c: &'c Rc<Core>, data: usize, asked: &Asked<'_>) -> (u64, &'c Rc<Core>) {
    let mut n = 0;
    let mut at = bare(c);
    while let Core::App(f, x) = &**at {
        if !matches!(&**bare(f), Core::Opaque(s, _) if (asked.nat)(*s) == Some((data, true))) {
            break;
        }
        n += 1;
        at = bare(x);
    }
    (n, at)
}

fn down(u: usize, arity: usize, body: &Rc<Core>, asked: &Asked<'_>) -> Option<Fast> {
    let (split, data, _, s) = split(body, arity, 0, asked)?;
    // (under the successor's field, `n`, which is `Var 0`)
    let rec = |c: &Rc<Core>| recursion(c, u, arity, 1, &[(split, 0)]);
    let b = &s.body;
    let (n, inner) = succs(b, data, asked);
    if rec(inner) {
        return Some(Fast::Down { split, step: Step::Succ(n) });
    }
    match &**bare(b) {
        // `let [k] = f n .. in [S (S .. k)]`
        Core::Let(_, e, rest) => {
            let Core::Unbox(e) = &**bare(e) else { return None };
            let Core::BoxIntro(made) = &**bare(rest) else { return None };
            let (n, inner) = succs(made, data, asked);
            (rec(e) && is_var(inner, 0)).then_some(Fast::Down { split, step: Step::Boxed(n) })
        }
        Core::App(f, y) => {
            let Core::App(g, x) = &**bare(f) else { return None };
            match &**bare(g) {
                // `plus m (f n ..)`, or `plus (f n ..) m`, `m` another of its
                // arguments
                Core::Opaque(p, _) if (asked.plus)(*p) => {
                    let other = if rec(y) {
                        x
                    } else if rec(x) {
                        y
                    } else {
                        return None;
                    };
                    let Core::Var(i, _) = &**bare(other) else { return None };
                    let j = i.checked_sub(1).filter(|i| *i < arity).map(|i| arity - 1 - i)?;
                    (j != split).then_some(Fast::Down { split, step: Step::Plus(j) })
                }
                // `1 + f n ..`, in `Int`s
                Core::Var(i, _) if (asked.int_add)(*i) => {
                    let (lit, other) = match (&**bare(x), &**bare(y)) {
                        (Core::Lit(Lit::Int(c)), _) => (*c, y),
                        (_, Core::Lit(Lit::Int(c))) => (*c, x),
                        _ => return None,
                    };
                    rec(other).then_some(Fast::Down { split, step: Step::Int(lit) })
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn both(u: usize, arity: usize, body: &Rc<Core>, asked: &Asked<'_>) -> Option<Fast> {
    if arity != 2 {
        return None;
    }
    let (first, data, _, s) = split(body, 2, 0, asked)?;
    let (second, other, _, t) = split(&s.body, 2, 1, asked)?;
    if first == second || data != other {
        return None;
    }
    // (under both fields: the first's, then the second's)
    let (wrap, inner) = succs(&t.body, data, asked);
    recursion(inner, u, 2, 2, &[(first, 1), (second, 0)]).then_some(Fast::Both { wrap })
}
