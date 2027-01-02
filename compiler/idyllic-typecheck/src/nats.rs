//! Natural numbers in types, as numbers.
//!
//! A type of natural numbers is any data type made like Std's `Nat`: no
//! parameters or indices, one constructor with no fields (zero) and one
//! whose one field is the type itself (successor). Its values are compared
//! in a normal form, [`NatSum`]: a number and a sum of the stuck values in
//! it. So `S n`, `n + 1` and `1 + n` are one type's index, `n + m` and
//! `m + n` are too, and `1000` is a machine integer, compared in one step.
//!
//! Addition is a function whose case tree is seen to be it ([`Checker::
//! nat_role`]): one that takes zero and something to that something, and a
//! successor and something to the successor of the same function of the
//! two, recursing on either argument. Std's `plus` is one, and the `+` of
//! `Add Nat` unfolds to it. Nothing is trusted: a function that does
//! anything else is left to compute as it is written. Only `+` and numbers
//! are normalised; `*` computes as it always has, since equality of sums of
//! products of unknowns is no longer decidable.
//!
//! A case on a sum takes the zero alternative for `0` and the successor one
//! for a sum whose number is not `0`, with one less for its field, so
//! matching still sees zero and successor: `Cons` at `n + 1` matches `S k`
//! with `k = n`. A sum with no number is stuck, as `plus n m` was. Read
//! back, a sum is constructors and calls again, `S (S (plus n m))`, so what
//! a program runs is what it always was.

use super::core::{CaseAlt, Core, Head};
use super::value::{atom_key, Elim, NatSum, Value};
use super::Checker;
use idyllic_ast::Icit;
use std::rc::Rc;

/// How large a number is read back as successors round the zero: a larger
/// one is read back by halves (see [`Checker::halves`]).
const SPELLED: u128 = 64;

/// What a constant is to the natural numbers of a data type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NatRole {
    /// the zero of the data type
    Zero(usize),
    /// its successor
    Succ(usize),
    /// its addition
    Plus(usize),
    None,
}

/// Through notes for whoever runs it, which mean nothing here.
fn bare(mut c: &Rc<Core>) -> &Rc<Core> {
    while let Core::Runtime(_, inner) = &**c {
        c = inner;
    }
    c
}

fn is_var(c: &Rc<Core>, i: usize) -> bool {
    matches!(&**bare(c), Core::Var(j, _) if *j == i)
}

impl Checker {
    /// What `u` is to natural numbers: a type's zero or successor, its
    /// addition, or nothing. Kept once it is known; a definition that may
    /// yet become transparent, or a constructor whose type is not all
    /// declared yet, is not known yet.
    pub(super) fn nat_role(&self, u: usize) -> NatRole {
        if let Some(r) = self.nat_roles.borrow().get(&u) {
            return *r;
        }
        let role = if let Some(info) = self.ctors.get(&u) {
            match self.nat_ctors(info.data) {
                Some(Some((z, s))) => {
                    if u == z {
                        NatRole::Zero(info.data)
                    } else if u == s {
                        NatRole::Succ(info.data)
                    } else {
                        NatRole::None
                    }
                }
                Some(None) => NatRole::None,
                None => return NatRole::None,
            }
        } else if self.transparent.contains_key(&u) {
            self.plus_role(u)
        } else {
            return NatRole::None;
        };
        self.nat_roles.borrow_mut().insert(u, role);
        role
    }

    /// The zero and the successor of `data`, if it is a type of natural
    /// numbers; `Some(None)` if it is not, and `None` if that cannot be
    /// told yet (its constructors are not all declared).
    fn nat_ctors(&self, data: usize) -> Option<Option<(usize, usize)>> {
        let cs = self.datas.get(&data)?;
        if cs.len() != 2 {
            return Some(None);
        }
        let mut zero = None;
        let mut succ = None;
        for c in cs {
            let info = self.ctors.get(c)?;
            let ty = self.constants.get(c)?.clone();
            if info.params != 0 || info.data != data {
                return Some(None);
            }
            let this = |v: &Rc<Value>| matches!(&*self.force(v.clone()), Value::Opaque(d, _, sp) if *d == data && sp.is_empty());
            match (info.fields, &*self.force(ty.clone())) {
                (0, _) if this(&ty) => zero = Some(*c),
                (1, Value::Pi { icit: Icit::Explicit, dom, cod, .. }) if this(dom) => {
                    let result = self.apply(cod, super::value::vvar(usize::MAX / 2, "_"));
                    if !this(&result) {
                        return Some(None);
                    }
                    succ = Some(*c);
                }
                _ => return Some(None),
            }
        }
        Some(zero.zip(succ))
    }

    /// The zero and successor of a type of natural numbers.
    pub(super) fn nat_zero_succ(&self, data: usize) -> Option<(usize, usize)> {
        self.nat_ctors(data).flatten()
    }

    /// Whether a transparent definition is the addition of some type of
    /// natural numbers: two arguments, and a case tree that is, recursing
    /// on the first,
    ///
    /// ```text
    /// plus Z m = m
    /// plus (S n) m = S (plus n m)
    /// ```
    ///
    /// or the same recursing on the second.
    fn plus_role(&self, u: usize) -> NatRole {
        let Some((arity, body, on_case)) = self.transparent.get(&u).map(|f| f.shape()) else { return NatRole::None };
        if arity != 2 || on_case {
            return NatRole::None;
        }
        let Core::Case(scrutinee, alts) = &**bare(body) else { return NatRole::None };
        // the parameter split (the first is `Var 1`), and the other
        let split = match &**bare(scrutinee) {
            Core::Var(i, _) if *i < 2 => *i,
            _ => return NatRole::None,
        };
        let other = 1 - split;
        let [a, b] = alts.as_slice() else { return NatRole::None };
        let ctor = |alt: &CaseAlt| match alt.head {
            Head::Con(c) => Some(c),
            Head::Bool(_) => None,
        };
        let (Some(ca), Some(cb)) = (ctor(a), ctor(b)) else { return NatRole::None };
        let (data, (zero_alt, succ_alt)) = match (self.nat_role(ca), self.nat_role(cb)) {
            (NatRole::Zero(d), NatRole::Succ(e)) if d == e => (d, (a, b)),
            (NatRole::Succ(d), NatRole::Zero(e)) if d == e => (d, (b, a)),
            _ => return NatRole::None,
        };
        // zero and `m`: `m`
        if !zero_alt.vars.is_empty() || !is_var(&zero_alt.body, other) {
            return NatRole::None;
        }
        // the successor of `n` and `m`: the successor of the same of `n` and
        // `m`, under the alternative's one variable, `n`
        if succ_alt.vars.len() != 1 {
            return NatRole::None;
        }
        let Core::App(s, rest) = &**bare(&succ_alt.body) else { return NatRole::None };
        if !matches!(&**bare(s), Core::Opaque(c, _) if Some(*c) == ctor(succ_alt)) {
            return NatRole::None;
        }
        let Core::App(f, y) = &**bare(rest) else { return NatRole::None };
        let Core::App(f, x) = &**bare(f) else { return NatRole::None };
        let Core::Opaque(g, name) = &**bare(f) else { return NatRole::None };
        // (the parameters are one further out, under the variable)
        let (first, second) = if split == 1 { (0, other + 1) } else { (other + 1, 0) };
        if *g != u || !is_var(x, first) || !is_var(y, second) {
            return NatRole::None;
        }
        self.nat_plus.borrow_mut().entry(data).or_insert_with(|| (u, name.clone()));
        NatRole::Plus(data)
    }

    /// The addition of `data`, by its unique and name, if one has been seen.
    fn plus_of(&self, data: usize) -> Option<(usize, String)> {
        if let Some(p) = self.nat_plus.borrow().get(&data) {
            return Some(p.clone());
        }
        let mut candidates: Vec<usize> = self.transparent.keys().copied().collect();
        candidates.sort_unstable();
        candidates.into_iter().find(|u| self.nat_role(*u) == NatRole::Plus(data))?;
        self.nat_plus.borrow().get(&data).cloned()
    }

    /// A value of the natural numbers `data` as a sum: what it is, if it is
    /// one, and otherwise itself as an atom.
    pub(super) fn to_nat(&self, data: usize, v: Rc<Value>) -> NatSum {
        let v = self.force(v);
        match &*v {
            Value::Nat(n) if n.data == data => n.clone(),
            _ => NatSum::atom(data, String::new(), v),
        }
    }

    /// `a + b`. Where both have atoms, an atom may be in both: their keys
    /// are worked out, to find it.
    pub(super) fn nat_add(&self, mut a: NatSum, b: NatSum) -> NatSum {
        a.constant = a.constant.saturating_add(b.constant);
        if b.atoms.is_empty() {
            return a;
        }
        if a.atoms.is_empty() {
            return NatSum { atoms: b.atoms, ..a };
        }
        let mut a = self.keyed(a);
        for (key, x, n) in self.keyed(b).atoms {
            a.add_atom(key, x, n);
        }
        a
    }

    /// The same, each atom's key worked out.
    fn keyed(&self, mut n: NatSum) -> NatSum {
        for (key, a, _) in n.atoms.iter_mut() {
            if key.is_empty() {
                *key = self.nat_key(a);
            }
        }
        n
    }

    /// The sum again, from what its atoms are now: one with a metavariable
    /// solved since it was made may have more in it, or less.
    pub(super) fn renat(&self, n: &NatSum) -> NatSum {
        let mut out = NatSum::number(n.data, n.constant);
        for (_, a, count) in &n.atoms {
            let part = self.keyed(self.to_nat(n.data, a.clone()));
            out.constant = out.constant.saturating_add(part.constant.saturating_mul(*count));
            for (k, b, c) in part.atoms {
                out.add_atom(k, b, c.saturating_mul(*count));
            }
        }
        out
    }

    /// Whether a sum has an atom that is no longer what it was.
    pub(super) fn nat_is_stale(&self, n: &NatSum) -> bool {
        n.atoms.iter().any(|(_, a, _)| !Rc::ptr_eq(&self.force(a.clone()), a))
    }

    /// An atom's key: [`atom_key`], but with what it is applied to forced,
    /// so that two atoms that are the same now have the same key although a
    /// metavariable in one was solved after it was made.
    fn nat_key(&self, v: &Rc<Value>) -> String {
        if !self.step() {
            return String::from("!");
        }
        let spine = |sp: &[Elim]| -> String {
            sp.iter()
                .map(|e| match e {
                    Elim::App(a) => format!(" ({})", self.nat_key(&self.force(a.clone()))),
                    Elim::Unbox => " unbox".to_string(),
                    Elim::Case(_, alts) => format!(" case@{:p}", Rc::as_ptr(alts)),
                    Elim::Proj(d, _) => format!(" .{d}"),
                })
                .collect()
        };
        match &**v {
            Value::Rigid(l, _, sp) => format!("v{l:020}{}", spine(sp)),
            Value::Flex(m, sp) => format!("?{m:020}{}", spine(sp)),
            Value::Opaque(u, _, sp) => format!("c{u:020}{}", spine(sp)),
            Value::Stuck(h, sp) => format!("({}){}", self.nat_key(&self.force(h.clone())), spine(sp)),
            _ => atom_key(v),
        }
    }

    /// A constructor of natural numbers, or their addition, applied to
    /// `sp`: as a sum, or `None` if it is none of those or is applied to
    /// the wrong number of things.
    pub(super) fn nat_of(&self, u: usize, sp: &[Elim], unfold: bool) -> Option<Rc<Value>> {
        let arg = |i: usize| match sp.get(i) {
            Some(Elim::App(a)) => Some(a.clone()),
            _ => None,
        };
        match self.nat_role(u) {
            NatRole::Zero(d) if sp.is_empty() => Some(Rc::new(Value::Nat(NatSum::number(d, 0)))),
            NatRole::Succ(d) if sp.len() == 1 => {
                let mut n = self.to_nat(d, arg(0)?);
                n.constant = n.constant.saturating_add(1);
                Some(n.into_value())
            }
            NatRole::Plus(d) if unfold && sp.len() >= 2 => {
                let sum = self.nat_add(self.to_nat(d, arg(0)?), self.to_nat(d, arg(1)?));
                Some(self.apply_spine(sum.into_value(), &sp[2..]))
            }
            _ => None,
        }
    }

    /// Whether two values of the natural numbers `data` are the same: their
    /// sums are, once what they have in common is taken away from both. A
    /// metavariable that is all one side has left is solved with what the
    /// other has (`?n + 1 =? m + 3` solves `?n := m + 2`). Where each side
    /// has as many atoms left, and no number, they are unified in order,
    /// as the calls of `+` they came from would have been: a sum is the
    /// same whichever way they pair up, so any way they unify is a
    /// solution. Anything else is a mismatch, as it would have been.
    pub(super) fn unify_nat(&mut self, l: super::core::Lvl, data: usize, t: Rc<Value>, u: Rc<Value>) -> bool {
        let a = self.to_nat(data, t);
        let b = self.to_nat(data, u);
        let (mut a, mut b) = (self.renat(&a), self.renat(&b));
        NatSum::cancel(&mut a, &mut b);
        if a.is_zero() && b.is_zero() {
            return true;
        }
        let flex = |n: &NatSum| n.lone_atom().filter(|x| matches!(***x, Value::Flex(..))).cloned();
        if let Some(x) = flex(&a) {
            return self.unify(l, x, b.into_value());
        }
        if let Some(y) = flex(&b) {
            return self.unify(l, a.into_value(), y);
        }
        if !self.steps(a.spells() + b.spells()) {
            return true;
        }
        let (xs, ys) = (a.spelled(), b.spelled());
        if a.constant == b.constant && xs.len() == ys.len() {
            return xs.into_iter().zip(ys).all(|(x, y)| self.unify(l, x, y));
        }
        false
    }

    /// Whether two values of the natural numbers `data` can never be the
    /// same: once what both have is taken away, one is a number alone, and
    /// the other more than it is whatever its atoms are.
    pub(super) fn nats_apart(&self, data: usize, a: Rc<Value>, b: Rc<Value>) -> bool {
        let (a, b) = (self.to_nat(data, a), self.to_nat(data, b));
        let (mut a, mut b) = (self.renat(&a), self.renat(&b));
        NatSum::cancel(&mut a, &mut b);
        (a.atoms.is_empty() && a.constant < b.constant) || (b.atoms.is_empty() && b.constant < a.constant)
    }

    /// A value as a constructor applied to its arguments, if it is one: a
    /// sum whose number is not `0` is the successor of one less, and `0` is
    /// zero. A sum of atoms alone is no constructor yet.
    pub(super) fn ctor_view(&self, v: &Rc<Value>) -> Option<(usize, String, Vec<Elim>)> {
        match &**v {
            Value::Opaque(c, name, sp) if self.ctors.contains_key(c) => Some((*c, name.clone(), sp.clone())),
            Value::Nat(n) => {
                let (zero, succ) = self.nat_zero_succ(n.data)?;
                if n.is_zero() {
                    return Some((zero, self.ctors[&zero].name.clone(), Vec::new()));
                }
                let pred = n.pred()?;
                Some((succ, self.ctors[&succ].name.clone(), vec![Elim::App(pred.into_value())]))
            }
            _ => None,
        }
    }

    /// An integer literal at a type of natural numbers, as its constructors:
    /// `2` is `S (S Z)`. Not a negative one, nor one too big to spell out.
    pub(super) fn nat_literal(&self, lit: &idyllic_ast::Lit, ty: &Rc<Value>) -> Option<Rc<Core>> {
        let idyllic_ast::Lit::Int(k) = lit else { return None };
        let Value::Opaque(data, _, sp) = &*self.force(ty.clone()) else { return None };
        let (zero, succ) = self.nat_zero_succ(*data).filter(|_| sp.is_empty())?;
        let k = u32::try_from(*k).ok().filter(|k| *k <= 1 << 16)?;
        self.nat_core(&NatSum::number(*data, u128::from(k)), &mut |_| None)
            .filter(|_| self.ctors.contains_key(&zero) && self.ctors.contains_key(&succ))
    }

    /// A sum read back: `S (S (plus n m))`, given how to read back an atom
    /// (quoting and pattern unification's renaming differ only there).
    pub(super) fn nat_core(&self, n: &NatSum, atom: &mut dyn FnMut(&Rc<Value>) -> Option<Rc<Core>>) -> Option<Rc<Core>> {
        let Some((zero, succ)) = self.nat_zero_succ(n.data) else { return Some(Rc::new(Core::Error)) };
        let con = |c: usize| Rc::new(Core::Opaque(c, self.ctors[&c].name.clone()));
        if !self.steps(n.spells()) {
            return Some(Rc::new(Core::Error));
        }
        let atoms = n.spelled();
        let mut sum: Option<Rc<Core>> = None;
        if atoms.len() > 1 && self.plus_of(n.data).is_none() {
            return Some(Rc::new(Core::Error));
        }
        for a in atoms.iter().rev() {
            let a = atom(a)?;
            sum = Some(match sum {
                None => a,
                Some(rest) => {
                    let (plus, name) = self.plus_of(n.data).expect("looked for above");
                    let f = Rc::new(Core::App(Rc::new(Core::Opaque(plus, name)), a));
                    Rc::new(Core::App(f, rest))
                }
            });
        }
        // a large number by halves, each bound once: as many terms as it has
        // bits, and not one for each successor
        if let (true, Some(plus)) = (n.constant > SPELLED, self.plus_of(n.data)) {
            let number = self.halves(n.constant, &con(zero), &con(succ), &plus);
            return Some(match sum {
                None => number,
                Some(rest) => Rc::new(Core::App(Rc::new(Core::App(Rc::new(Core::Opaque(plus.0, plus.1)), number)), rest)),
            });
        }
        if !self.steps(n.constant) {
            return Some(Rc::new(Core::Error));
        }
        let mut out = sum.unwrap_or_else(|| con(zero));
        for _ in 0..n.constant {
            out = Rc::new(Core::App(con(succ), out));
        }
        Some(out)
    }

    /// `k` read back by halves: `let h = .. in S (plus h h)` for an odd one,
    /// `.. in plus h h` for an even one, `h` being half of it, read back the
    /// same way, down to successors round the zero. (Bound by a `let`, and
    /// not the one term twice: what walks a term would walk it twice, and
    /// so on down, once for each successor after all.)
    fn halves(&self, k: u128, zero: &Rc<Core>, succ: &Rc<Core>, (plus, name): &(usize, String)) -> Rc<Core> {
        if k <= SPELLED {
            return (0..k).fold(zero.clone(), |out, _| Rc::new(Core::App(succ.clone(), out)));
        }
        let h = self.halves(k / 2, zero, succ, &(*plus, name.clone()));
        let var = || Rc::new(Core::Var(0, "h".into()));
        let f = Rc::new(Core::App(Rc::new(Core::Opaque(*plus, name.clone())), var()));
        let doubled = Rc::new(Core::App(f, var()));
        let body = match k % 2 {
            0 => doubled,
            _ => Rc::new(Core::App(succ.clone(), doubled)),
        };
        Rc::new(Core::Let("h".into(), h, body))
    }
}
