//! Compact regions (`Std.Compact`): what a region may hold.
//!
//! A compact region is memory the collector never looks inside, so nothing
//! in it may change or point back out: no `Ref`, no mutable array, no
//! thread, channel or `TVar`, and no function. Every runtime refuses one as
//! it copies a value in, but not every runtime can see all of it: on Silo a
//! function that captures nothing is a word, as a constructor with no
//! fields is, and nothing at run time tells the two apart. The type does.
//!
//! So a type parameter is checked where it is given, as one that may be
//! linear is (see [`linear`](super::linear)): one of a function type whose
//! result is a `Compact` holding values of it -- `compact`, `compactAdd`'s
//! second, and so `Std.Compact.make`, and whatever else answers a
//! `Compact` of what it is given -- is to be a type a region may hold,
//! which is checked once what it is is known. A type still unknown then, a
//! variable, is taken to be one: it is checked where it is known, at the
//! call of the function it is a parameter of.

use super::value::{vvar, Closure, Elim, VTy, Value};
use super::{Checker, Lvl};
use crate::grade::Grade;
use idyllic_ast::Icit;
use idyllic_builtins::Native;

impl Checker {
    /// Whether a function type, after its implicit type parameter `name`
    /// bound at `lvl` (its body `cod`), answers a `Compact` that holds
    /// values of that type.
    pub(super) fn compacts(&self, lvl: Lvl, name: &str, cod: &Closure) -> bool {
        let mut ty = self.apply(cod, vvar(lvl, name.to_string()));
        let mut l = lvl + 1;
        loop {
            let forced = self.split_comp(self.force(ty.clone())).0;
            let Value::Pi { name, cod, .. } = &*forced else {
                return self.compact_of(&forced, lvl);
            };
            ty = self.apply(cod, vvar(l, name.clone()));
            l += 1;
        }
    }

    /// Of a function type whose parameter at `lvl` (its body `cod`) makes
    /// types, and is given `given`: what it answers a `Compact` of, with
    /// `given` in place, that a region may not hold, if anything. The level
    /// it is at, it, and what it could hold.
    pub(super) fn compacted_instance(&mut self, lvl: Lvl, cod: &Closure, given: &VTy) -> Option<(Lvl, VTy, &'static str)> {
        let mut ty = self.apply(cod, given.clone());
        let mut l = lvl + 1;
        loop {
            let forced = self.split_comp(self.force(ty.clone())).0;
            let Value::Pi { name, cod, .. } = &*forced else {
                let mut held = Vec::new();
                self.compacts_held(&forced, &mut held);
                return held.into_iter().find_map(|x| self.uncompactable(&x).map(|what| (l, x, what)));
            };
            ty = self.apply(cod, vvar(l, name.clone()));
            l += 1;
        }
    }

    /// What each `Compact` that `ty` is, or holds, is of.
    fn compacts_held(&self, ty: &VTy, out: &mut Vec<VTy>) {
        match &*self.force(ty.clone()) {
            Value::Opaque(u, _, spine) => {
                let compact = self.natives.get(u).is_some_and(|n| n.native == Native::Compact);
                for e in spine {
                    if let Elim::App(x) = e {
                        match compact {
                            true => out.push(x.clone()),
                            false => self.compacts_held(x, out),
                        }
                    }
                }
            }
            Value::BoxTy(_, inner) | Value::Comp(inner, _) => self.compacts_held(inner, out),
            _ => {}
        }
    }

    /// Whether `ty` is, or holds, a `Compact` of something that mentions
    /// the type variable at `a`.
    fn compact_of(&self, ty: &VTy, a: Lvl) -> bool {
        match &*self.force(ty.clone()) {
            Value::Opaque(u, _, spine) => {
                let args = || spine.iter().filter_map(|e| if let Elim::App(x) = e { Some(x) } else { None });
                if self.natives.get(u).is_some_and(|n| n.native == Native::Compact) {
                    return args().any(|x| self.mentions_var(x, a));
                }
                args().any(|x| self.compact_of(x, a))
            }
            Value::BoxTy(_, inner) | Value::Comp(inner, _) => self.compact_of(inner, a),
            _ => false,
        }
    }

    /// Whether the type variable at `a` is in `ty`, as a data type's or a
    /// native type's argument, in a box, or itself.
    fn mentions_var(&self, ty: &VTy, a: Lvl) -> bool {
        match &*self.force(ty.clone()) {
            Value::Rigid(l, _, spine) => *l == a || spine.iter().any(|e| matches!(e, Elim::App(x) if self.mentions_var(x, a))),
            Value::Opaque(_, _, spine) => spine.iter().any(|e| matches!(e, Elim::App(x) if self.mentions_var(x, a))),
            Value::BoxTy(_, inner) | Value::Comp(inner, _) => self.mentions_var(inner, a),
            _ => false,
        }
    }

    /// What a value of type `ty` could hold that a compact region may not,
    /// if anything: looking through boxes, arrays and the fields of data
    /// types, with their arguments in place. A type not known, a variable,
    /// is taken to be fine; a `Compact` is, having been checked when it was
    /// made.
    pub(super) fn uncompactable(&mut self, ty: &VTy) -> Option<&'static str> {
        self.uncompactable_in(ty, &mut Vec::new())
    }

    /// The same, `seen` being the data types being looked through, so that
    /// a recursive one is looked into once (its arguments are still looked
    /// at, each time).
    fn uncompactable_in(&mut self, ty: &VTy, seen: &mut Vec<usize>) -> Option<&'static str> {
        let forced = self.force(ty.clone());
        match &*forced {
            Value::Pi { .. } | Value::Once(_) => Some("a function"),
            Value::BoxTy(_, inner) | Value::Comp(inner, _) => {
                let inner = inner.clone();
                self.uncompactable_in(&inner, seen)
            }
            Value::Opaque(u, _, spine) => {
                let (u, args): (usize, Vec<VTy>) = (*u, spine.iter().filter_map(|e| if let Elim::App(x) = e { Some(x.clone()) } else { None }).collect());
                if let Some(n) = self.natives.get(&u) {
                    return match n.native {
                        Native::Ref => Some("a Ref"),
                        Native::MArray => Some("a mutable array"),
                        Native::Task => Some("a thread"),
                        Native::Channel => Some("a channel"),
                        Native::TVar => Some("a TVar"),
                        Native::Thunk => Some("a thunk"),
                        Native::Compact => None,
                        _ => args.iter().find_map(|x| self.uncompactable_in(x, seen)),
                    };
                }
                if !self.datas.contains_key(&u) {
                    return None;
                }
                if seen.contains(&u) {
                    return args.iter().find_map(|x| self.uncompactable_in(x, seen));
                }
                seen.push(u);
                let found = self.fields_of(u, &args).into_iter().find_map(|f| self.uncompactable_in(&f, seen));
                seen.pop();
                found
            }
            _ => None,
        }
    }

    /// The types of the fields of data type `u`'s constructors, its
    /// arguments `args` in place of its parameters: those that are there at
    /// run time, at a grade other than `0`.
    ///
    /// A constructor's type binds what its result type is applied to, in
    /// order or not (`Cons : {a : Type} -> a -> List a -> List a`, or an
    /// index, `VCons : {n : Nat} -> .. -> Vec (S n) a`): each binder that
    /// result is applied to as it is, at some place, is given the argument
    /// at that place; any other is a variable, and so unknown.
    fn fields_of(&mut self, u: usize, args: &[VTy]) -> Vec<VTy> {
        let ctors = self.datas.get(&u).cloned().unwrap_or_default();
        let mut fields = Vec::new();
        for c in ctors {
            let Some(ty) = self.constants.get(&c).cloned() else { continue };
            // which binder each argument of its result is, if one
            let mut given: Vec<Option<VTy>> = Vec::new();
            {
                let (mut t, mut l) = (ty.clone(), 0);
                loop {
                    let forced = self.force(t.clone());
                    let Value::Pi { name, cod, .. } = &*forced else {
                        if let Value::Opaque(_, _, spine) = &*forced {
                            for (at, e) in spine.iter().filter(|e| matches!(e, Elim::App(_))).enumerate() {
                                let Elim::App(x) = e else { continue };
                                if let Value::Rigid(b, _, s) = &*self.force(x.clone()) {
                                    if s.is_empty() && *b < l && at < args.len() {
                                        if given.len() <= *b {
                                            given.resize(*b + 1, None);
                                        }
                                        given[*b] = Some(args[at].clone());
                                    }
                                }
                            }
                        }
                        break;
                    };
                    t = self.apply(cod, vvar(l, name.clone()));
                    l += 1;
                }
            }
            let (mut t, mut l) = (ty, 0);
            loop {
                let forced = self.force(t.clone());
                let Value::Pi { name, icit, grade, dom, cod, .. } = &*forced else { break };
                let erased = self.constant(grade).is_some_and(|g| g == Grade::ZERO);
                if *icit == Icit::Explicit && !erased {
                    fields.push(dom.clone());
                }
                let arg = given.get(l).cloned().flatten().unwrap_or_else(|| vvar(l, name.clone()));
                t = self.apply(cod, arg);
                l += 1;
            }
        }
        fields
    }
}

/// The kind of value a check on a type parameter wants of the type given
/// for it (see [`linear::LinearWant`](super::linear::LinearWant)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Want {
    /// no linear type: the function may share a value of it
    Unshared,
    /// a type a compact region may hold: the function compacts one
    Compactable,
}
