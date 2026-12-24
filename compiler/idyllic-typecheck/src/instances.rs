//! Whether an instance ends.
//!
//! An instance is a recursive definition: a record of its methods, which
//! call one another, and themselves, by taking the record apart again. As
//! one definition it is never seen to end, `instance Show a => Show (List a)`
//! no more than `magic n = magic n`, as the instance a method is taken from
//! gets no smaller. So where a group with an instance in it is not seen to
//! end as it is, it is looked at again with each method of each instance a
//! definition of its own ([`Checker::end_by_method`]): `show {List a} @{d} xs`
//! is a call of that `show`, given `xs`, and the size-change test (see
//! [`super::termination`]) is the same as ever.
//!
//! What that alone does not see is a call made by something else, given the
//! instance: `show kids` in `instance Show a => Show (Rose a)`, for `kids :
//! List (Rose a)`, gives this instance to the one for lists; so do `join
//! (map show kids)` and `debug (toList m)`. Which arguments the instance's
//! methods are called with there is not looked for, as looking takes time
//! exponential in the program, or a limit that refuses ordinary ones. It is
//! told from the type of what is called ([`Walk::given_to`]): `map : {a b :
//! Type} -> (a -> b) -> List a -> List b` has `a`s only from the list it is
//! given, whatever it does, and so calls its function with nothing but what
//! `kids` is made of. If that is all pieces a split took out of one of the
//! method's parameters, the method is taken to be called with something
//! smaller than it; if the parameter itself is in it, with something no
//! larger. In the rest nothing is known, which is refused if there is a way
//! round by it ([`Within`]):
//! - what is called is no function of any type: `grow : (N -> Void) -> N ->
//!   Void` may call what it is given with an `N` of its own;
//! - what it is given makes a value of a type that an instance of the group
//!   is for, `show [Node l r]`, or may ([`Methods::makes`]): it is no
//!   smaller than what was split;
//! - what the function given gives, it may be given back: `iterate : (a ->
//!   a) -> a -> a`.
//!
//! What stays on trust: which of several pieces goes where, of `compare xs
//! ys` that the first argument of each `compare` made there comes of `xs`,
//! not `ys`; that natives do as their types say; and what `@derive` writes,
//! and an instance with `@terminating`, which are not reported, though what
//! goes through them is looked at.

use super::core::{Core, Head, Lvl};
use super::termination::{Ends, Place, Rel, Walk};
use super::value::{vvar, Elim, VTy, Value};
use super::{Checker, Ctx, Types};
use idyllic_ast::Icit;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// What of a parameter something may be made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Within {
    /// nothing
    Not,
    /// what a split took out of it
    Pieces,
    /// that, or all of it, and nothing larger
    Whole,
}

/// The same of each of a definition's parameters; or `None`, where it may
/// be made of anything.
pub(super) type Made = Option<Rc<[Within]>>;

fn join(a: Made, b: Made) -> Made {
    let (a, b) = (a?, b?);
    Some(a.iter().zip(b.iter()).map(|(x, y)| *x.max(y)).collect())
}

/// A field of an instance that is no function, as what reads it finds it.
#[derive(Clone, Copy, Debug)]
enum Field {
    /// an instance of the group: a superclass's
    Instance(usize),
    /// nothing that has to do with the group
    Apart,
    /// a method, or something else with an instance of the group in it
    Method,
}

/// A group with instances in it, each method a definition of its own.
pub(super) struct Methods<'a> {
    chk: &'a Checker,
    /// each instance's fields, by its unique: which definition each is, and
    /// how it is read
    fields: HashMap<usize, Vec<(usize, Field)>>,
    /// of each definition, how many parameters it has for its instance's
    dicts: Vec<usize>,
    /// of each, whether it is a field that is no function: made when the
    /// instance is
    value: Vec<bool>,
    /// of each, which of its parameters may have in them a value of a type
    /// the instances are for
    holds: Vec<Vec<bool>>,
    /// the data types those are
    own: HashSet<usize>,
    /// which data types may have a value of one of those in them, as found
    reach: RefCell<HashMap<usize, bool>>,
    /// each data type's constructors
    ctors: HashMap<usize, Vec<usize>>,
    /// the constants' types, as read back
    typed: RefCell<HashMap<usize, Rc<Core>>>,
    /// what is around the group
    types: Types,
    /// each term's variables, and whether it makes something not in them
    scanned: RefCell<HashMap<*const Core, Rc<Scan>>>,
}

/// A term's free variables, by index, ascending; and whether a value of a
/// type the instances are for may be made in it.
struct Scan {
    vars: Vec<usize>,
    makes: bool,
}

/// `c`, without the notes on it.
fn bare(mut c: &Core) -> &Core {
    while let Core::Runtime(_, inner) = c {
        c = inner;
    }
    c
}

/// What is applied, and to what.
fn spine(c: &Core) -> (&Core, Vec<&Core>) {
    let mut args = Vec::new();
    let mut head = bare(c);
    while let Core::App(f, a) = head {
        args.push(&**a);
        head = bare(f);
    }
    args.reverse();
    (head, args)
}

/// A field of a record read, or what it is given.
struct Reading<'c> {
    record: &'c Core,
    field: usize,
    /// what the field is given
    args: Vec<&'c Core>,
    /// if it is read by a name of its own, a method's or a superclass's,
    /// how many arguments that has first: the trait's, and the record
    named: Option<usize>,
}

/// What is around a term of what the function it is, or the instance, is
/// called with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Around {
    #[default]
    Unknown,
    /// a function's arguments, in order
    Function(Rc<[Made]>),
    /// an instance's: each argument of each of its methods
    Instance(Made),
}

impl Around {
    /// What the first argument of the function a term is is made of, and
    /// what is around what it gives.
    pub(super) fn applied(&self) -> (Made, Around) {
        match self {
            Around::Function(given) => match given.split_first() {
                Some((first, rest)) => (first.clone(), Around::Function(rest.into())),
                None => (None, Around::Unknown),
            },
            _ => (None, Around::Unknown),
        }
    }
}

/// What a parameter of what is called is, by its type.
enum Takes<'t> {
    /// a type
    Type,
    /// a function: its parameters' types, each with how many variables are
    /// around it, and what it gives
    Function(Vec<(&'t Rc<Core>, usize)>, (&'t Rc<Core>, usize)),
    /// an instance of a trait
    Instance(usize),
    Value,
}

impl Checker {
    /// What a `case` that reads one field of a record reads, the field, and
    /// the record's constructor.
    fn read<'c>(&self, c: &'c Core) -> Option<(&'c Core, usize, usize)> {
        let Core::Case(record, alts) = c else { return None };
        let [alt] = &***alts else { return None };
        let (Head::Con(ctor), Core::Var(k, _)) = (alt.head, bare(&alt.body)) else { return None };
        // (its variables are the type's parameters, and then the fields)
        let field = alt.vars.len().checked_sub(k + 1)?.checked_sub(self.ctors.get(&ctor)?.params)?;
        Some((record, field, ctor))
    }

    /// What an instance's type says it is of, `Show (List a)`; `None` if it
    /// is no instance's.
    pub(super) fn instance_said(&self, mut lvl: Lvl, ty: &VTy) -> Option<Rc<Core>> {
        let mut ty = self.force(ty.clone());
        while let Value::Pi { name, icit: Icit::Auto | Icit::Implicit, cod, .. } = &*ty.clone() {
            ty = self.force(self.apply(cod, vvar(lvl, name.clone())));
            lvl += 1;
        }
        matches!(&*ty, Value::Opaque(t, ..) if self.traits.contains(t)).then(|| self.quote(lvl, ty))
    }

    /// How many arguments something of type `ty` takes, by its type.
    fn arrows(&self, mut lvl: Lvl, mut ty: VTy) -> usize {
        let from = lvl;
        while let Value::Pi { cod, .. } = &*self.force(self.split_comp(ty).0) {
            ty = self.apply(cod, vvar(lvl, "_"));
            lvl += 1;
        }
        lvl - from
    }

    /// A field of the instance `of` under its `n` parameters, given
    /// arguments until it has the `most` its type says it takes: how many
    /// it is under, and what they are of. `show = render` is a function of
    /// what it shows as `show x = render x` is, and calls `render` with it.
    ///
    /// One left to the trait's default is that, given the instance: what it
    /// does with it is in it, and not told by its type, though a `case` at
    /// its head waits.
    fn expanded(&self, ctx: &Ctx, n: usize, field: &Rc<Core>, most: usize, of: usize) -> (usize, Rc<Core>) {
        let (m, inner) = under_lambdas(field);
        let (head, args) = applied(inner);
        let default = match &**head {
            Core::Opaque(u, _) if self.transparent.contains_key(u) => {
                args.iter().any(|a| matches!(&**applied(a).0, Core::Opaque(v, _) if *v == of))
            }
            _ => false,
        };
        if m >= most && !default {
            return (m, inner.clone());
        }
        let most = most.max(m);
        let env = (0..n + m).fold(ctx.env.clone(), |env, i| env.push(vvar(ctx.lvl + i, "_")));
        let lvl = ctx.lvl + n;
        let whole = self.judging(|| {
            self.sharing(|| {
                self.consing(|| {
                    let of = (m..most).fold(self.eval(&env, inner), |f, i| self.apply_spine(f, &[Elim::App(vvar(lvl + i, "_"))]));
                    let of = match &*self.force(of.clone()) {
                        Value::Opaque(u, _, sp) if default => self.unfold_stuck(*u, sp).unwrap_or(of),
                        _ => of,
                    };
                    self.quote(lvl + most, of)
                })
            })
        });
        (most, whole)
    }

    /// Whether every loop of calls in a group ends, each instance in it
    /// taken for its methods (see the module docs): `None` if it has no
    /// instance. `within` is what each is defined in, where that is not
    /// `ctx`, with what is around it from `ctx` on its first parameters.
    pub(super) fn end_by_method(&self, ctx: &Ctx, group: &[(usize, &Rc<Core>, usize)], within: &HashMap<usize, &Ctx>) -> Option<Ends> {
        let mut fields = HashMap::new();
        // each definition's parameters, what is under them, and whether
        // it is taken at its word
        let mut parts: Vec<(usize, Rc<Core>, bool)> = Vec::new();
        let (mut dicts, mut value, mut holds) = (Vec::new(), Vec::new(), Vec::new());
        let mut places = HashMap::new();
        // (an instance: the type it is of, and its fields)
        let mut found = HashMap::new();
        for &(u, body, arity) in group {
            let (n, inner) = super::termination::lambdas(body, arity);
            let (head, args) = applied(inner);
            let Core::Opaque(c, _) = &**head else { continue };
            let Some(info) = self.ctors.get(c).filter(|i| self.traits.contains(&i.data)) else { continue };
            if args.len() == info.params + info.fields {
                found.insert(u, (n, *c, args[info.params..].to_vec()));
            }
        }
        if found.is_empty() {
            return None;
        }
        let mut ctors: HashMap<usize, Vec<usize>> = HashMap::new();
        for (c, info) in self.ctors.iter() {
            ctors.entry(info.data).or_default().push(*c);
        }
        let mut by = Methods {
            chk: self,
            fields: HashMap::new(),
            dicts: Vec::new(),
            value: Vec::new(),
            holds: Vec::new(),
            own: HashSet::new(),
            reach: RefCell::default(),
            ctors,
            typed: RefCell::default(),
            types: ctx.types.clone(),
            scanned: RefCell::default(),
        };
        // the types the instances are for, which what a parameter holds is
        // told by
        let mut heads = HashMap::new();
        for (u, (n, ..)) in &found {
            let mut ty = self.constants.get(u)?.clone();
            for l in 0..*n {
                let Value::Pi { cod, .. } = &*self.force(ty.clone()) else { break };
                ty = self.apply(cod, vvar(ctx.lvl + l, "_"));
            }
            let of = self.force(ty);
            if let Value::Opaque(_, _, sp) = &*of {
                for e in sp {
                    if let Elim::App(a) = e {
                        if let Value::Opaque(t, ..) = &*self.force(a.clone()) {
                            by.own.insert(*t);
                        }
                    }
                }
                heads.insert(*u, sp.clone());
            }
        }
        for &(u, body, arity) in group {
            let Some((n, ctor, given)) = found.get(&u) else {
                let (n, inner) = super::termination::lambdas(body, arity);
                places.insert(u, Place::Definition(parts.len()));
                parts.push((n, inner.clone(), self.terminating.contains(&u)));
                dicts.push(0);
                value.push(false);
                let mut held: Vec<bool> = Vec::new();
                let mut lvl = ctx.lvl;
                if let Some(inside) = within.get(&u) {
                    held.extend((ctx.lvl..inside.lvl).map(|l| inside.types.get(l).is_none_or(|(_, ty)| by.held(inside.lvl, ty.clone()))));
                    lvl = inside.lvl;
                }
                by.parameters(lvl, self.constants.get(&u).cloned(), n, &mut held);
                holds.push(held);
                continue;
            };
            // the trait's fields' types, at this instance
            let mut lvl = ctx.lvl + n;
            let mut ty = self.constants.get(ctor).cloned();
            for e in heads.get(&u).into_iter().flatten() {
                ty = ty.and_then(|ty| match (&*self.force(ty), e) {
                    (Value::Pi { cod, .. }, Elim::App(a)) => Some(self.apply(cod, a.clone())),
                    _ => None,
                });
            }
            let mut of = Vec::new();
            for field in given {
                let mut held = vec![false; *n];
                let pi = ty.take().map(|ty| self.force(ty));
                let dom = match pi.as_deref() {
                    Some(Value::Pi { dom, cod, .. }) => {
                        lvl += 1;
                        ty = Some(self.apply(cod, vvar(lvl - 1, "_")));
                        Some(dom.clone())
                    }
                    _ => None,
                };
                let (m, inner) = self.expanded(ctx, *n, field, dom.as_ref().map_or(0, |ty| self.arrows(lvl, ty.clone())), u);
                by.parameters(lvl, dom, n + m, &mut held);
                let read = match &**applied(&inner).0 {
                    _ if m > 0 => Field::Method,
                    Core::Opaque(v, _) if found.contains_key(v) => Field::Instance(*v),
                    _ if !names(&inner, &|v| group.iter().any(|(w, ..)| *w == v)) => Field::Apart,
                    _ => Field::Method,
                };
                of.push((parts.len(), read));
                parts.push((n + m, inner, false));
                dicts.push(*n);
                value.push(m == 0);
                holds.push(held);
            }
            places.insert(u, Place::Instance);
            fields.insert(u, of);
        }
        (by.fields, by.dicts, by.value, by.holds) = (fields, dicts, value, holds);
        let r = self.judge(ctx.lvl, &parts, &places, Some(&by));
        if std::env::var("IEDBG").is_ok() && !r.ends { // DBG
            eprintln!("== own {:?} dicts {:?} value {:?} holds {:?} fields {:?}", by.own, by.dicts, by.value, by.holds, by.fields); // DBG
            for (i, (n, b, _)) in parts.iter().enumerate() { eprintln!("  part {i} arity {n}: {:?}", b); } // DBG
        } // DBG
        Some(r)
    }
}

/// [`spine`], of a term that is kept.
fn applied(c: &Rc<Core>) -> (&Rc<Core>, Vec<&Rc<Core>>) {
    let mut args = Vec::new();
    let mut head = c;
    loop {
        match &**head {
            Core::Runtime(_, inner) => head = inner,
            Core::App(f, a) => {
                args.push(a);
                head = f;
            }
            _ => break,
        }
    }
    args.reverse();
    (head, args)
}

/// How many lambdas a term starts with, and what is under them.
fn under_lambdas(mut c: &Rc<Core>) -> (usize, &Rc<Core>) {
    let mut n = 0;
    loop {
        match &**c {
            Core::Runtime(_, inner) => c = inner,
            Core::Lam(_, body) => {
                n += 1;
                c = body;
            }
            _ => return (n, c),
        }
    }
}

/// The levels of the variables a type under `depth` of them names.
fn variables(ty: &Rc<Core>, depth: usize) -> HashSet<usize> {
    fn go(c: &Core, depth: usize, under: usize, found: &mut HashSet<usize>) {
        match c {
            Core::Var(i, _) => found.extend(i.checked_sub(under).and_then(|i| depth.checked_sub(i + 1))),
            Core::Pi { dom, cod, .. } => {
                go(dom, depth, under, found);
                go(cod, depth, under + 1, found);
            }
            Core::Lam(_, b) => go(b, depth, under + 1, found),
            _ => c.each_child(&mut |k| go(k, depth, under, found)),
        }
    }
    let mut found = HashSet::new();
    go(ty, depth, 0, &mut found);
    found
}

/// Whether a term names a constant that is `which`.
fn names(c: &Rc<Core>, which: &dyn Fn(usize) -> bool) -> bool {
    let mut any = false;
    c.each_node(&mut |c| any |= matches!(&**c, Core::Opaque(u, _) if which(*u)));
    any
}

impl Methods<'_> {
    /// Whether a value of type `ty` may have one of a type the instances
    /// are for in it, or give one. A type's, a proof's of a trait or a
    /// literal's has none, and nor has one of a type that is a variable:
    /// what is done with that is the same whatever it is.
    fn held(&self, lvl: Lvl, ty: VTy) -> bool {
        let (ty, _) = self.chk.split_comp(ty);
        match &*self.chk.force(ty) {
            Value::Pi { cod, .. } => self.held(lvl + 1, self.chk.apply(cod, vvar(lvl, "_"))),
            Value::Opaque(t, ..) if self.chk.traits.contains(t) => false,
            Value::Type(_) | Value::LitTy(_) | Value::Rigid(..) | Value::Row(_) => false,
            ty => self.mentioned(&self.chk.quote_shared(lvl, Rc::new(ty.clone()))),
        }
    }

    /// Whether each of the first `n` parameters of a definition of type
    /// `ty`, less those `held` has, may (see [`Methods::held`]).
    fn parameters(&self, mut lvl: Lvl, mut ty: Option<VTy>, n: usize, held: &mut Vec<bool>) {
        while held.len() < n {
            let Some(at) = ty.take() else { break };
            let (at, _) = self.chk.split_comp(at);
            let Value::Pi { dom, cod, .. } = &*self.chk.force(at) else { break };
            held.push(self.held(lvl, dom.clone()));
            ty = Some(self.chk.apply(cod, vvar(lvl, "_")));
            lvl += 1;
        }
    }

    /// Whether a type names one of the types the instances are for, or one
    /// that may have a value of it inside.
    fn mentioned(&self, ty: &Rc<Core>) -> bool {
        names(ty, &|u| self.reaches(u))
    }

    /// The field of a record a term is, or is of what that is given.
    fn reading<'c>(&self, c: &'c Core) -> Option<Reading<'c>> {
        let (head, args) = spine(c);
        match head {
            Core::Case(..) => self.chk.read(head).map(|(record, field, _)| Reading { record, field, args, named: None }),
            Core::Opaque(u, _) => {
                let (before, body, _) = self.chk.transparent.get(u)?.shape();
                let (of, field, _) = self.chk.read(bare(body))?;
                if !matches!(bare(of), Core::Var(0, _)) || args.len() < before {
                    return None;
                }
                Some(Reading { record: args[before - 1], field, args: args[before..].to_vec(), named: Some(before) })
            }
            _ => None,
        }
    }

    fn reaches(&self, u: usize) -> bool {
        if self.own.contains(&u) {
            return true;
        }
        let Some(ctors) = self.ctors.get(&u).filter(|_| !self.chk.traits.contains(&u)) else { return false };
        if let Some(&known) = self.reach.borrow().get(&u) {
            return known;
        }
        // (not by way of itself)
        self.reach.borrow_mut().insert(u, false);
        let found = ctors.iter().any(|c| self.type_of(*c).is_none_or(|ty| self.mentioned(&ty)));
        self.reach.borrow_mut().insert(u, found);
        found
    }

    /// The type of a constant.
    fn type_of(&self, u: usize) -> Option<Rc<Core>> {
        if let Some(known) = self.typed.borrow().get(&u) {
            return Some(known.clone());
        }
        let ty = self.chk.quote_shared(self.types.len(), self.chk.constants.get(&u)?.clone());
        self.typed.borrow_mut().insert(u, ty.clone());
        Some(ty)
    }

    /// Whether something of type `ty` may make a value of a type the
    /// instances are for, to give it or to call what it is given with: it
    /// is in the type where one goes out. The first `params` variables from
    /// `from` are such a type too.
    fn makes(&self, ty: &Rc<Core>, out: bool, depth: usize, own: std::ops::Range<usize>) -> bool {
        match &**ty {
            Core::Runtime(_, ty) | Core::Comp(ty, _) | Core::BoxTy(_, ty) => self.makes(ty, out, depth, own),
            Core::Pi { dom, cod, .. } => self.makes(dom, !out, depth, own.clone()) || self.makes(cod, out, depth + 1, own),
            _ if !out => false,
            Core::Var(i, _) => depth.checked_sub(i + 1).is_some_and(|l| own.contains(&l)),
            _ => {
                let (head, args) = applied(ty);
                match &**head {
                    // (a trait is what its methods are, and is given here to
                    // use them)
                    Core::Opaque(t, _) if self.chk.traits.contains(t) => self.trait_makes(*t) && args.iter().any(|a| self.mentioned(a)),
                    Core::Var(..) if args.is_empty() => false,
                    _ => names(ty, &|u| self.reaches(u)) || args.iter().any(|a| self.makes(a, true, depth, own.clone())),
                }
            }
        }
    }

    /// Whether a method of the trait `t` gives a value of the type it is
    /// for.
    fn trait_makes(&self, t: usize) -> bool {
        if let Some(&known) = self.reach.borrow().get(&t) {
            return known;
        }
        self.reach.borrow_mut().insert(t, false);
        let made = self.ctors.get(&t).into_iter().flatten().any(|c| {
            let (Some(info), Some(ty)) = (self.chk.ctors.get(c), self.type_of(*c)) else { return true };
            let mut ty = ty;
            let mut depth = 0;
            while let Core::Pi { dom, cod, .. } = &*ty.clone() {
                let superclass = matches!(&**applied(dom).0, Core::Opaque(s, _) if self.chk.traits.contains(s) && self.trait_makes(*s));
                if depth >= info.params && (superclass || self.makes(dom, true, depth, 0..info.params)) {
                    return true;
                }
                depth += 1;
                ty = cod.clone();
            }
            false
        });
        self.reach.borrow_mut().insert(t, made);
        made
    }

    /// Whether the constant `u` may make such a value (see
    /// [`Methods::makes`]): a constructor of one of the types, or something
    /// whose type says so.
    fn constant_makes(&self, u: usize) -> bool {
        if let Some(info) = self.chk.ctors.get(&u) {
            return self.own.contains(&info.data);
        }
        // (a type is no value)
        if self.ctors.contains_key(&u) {
            return false;
        }
        self.type_of(u).is_none_or(|ty| self.makes(&ty, true, 0, 0..0))
    }

    /// What a parameter of type `ty`, with `depth` variables around it, is.
    fn takes<'t>(&self, mut ty: &'t Rc<Core>, mut depth: usize) -> Takes<'t> {
        while let Core::Runtime(_, inner) | Core::BoxTy(_, inner) | Core::Comp(inner, _) = &**ty {
            ty = inner;
        }
        let mut doms = Vec::new();
        while let Core::Pi { dom, cod, .. } = &**ty {
            doms.push((dom, depth));
            depth += 1;
            ty = cod;
            while let Core::Runtime(_, inner) | Core::BoxTy(_, inner) | Core::Comp(inner, _) = &**ty {
                ty = inner;
            }
        }
        match &**applied(ty).0 {
            Core::Type(_) => Takes::Type,
            _ if !doms.is_empty() => Takes::Function(doms, (ty, depth)),
            Core::Opaque(t, _) if self.chk.traits.contains(t) => Takes::Instance(*t),
            _ => Takes::Value,
        }
    }

    /// Whether the instance `u` is for a type that one of the group is for,
    /// or that has such in it.
    fn instance_for(&self, u: usize) -> Option<bool> {
        let mut ty = self.type_of(u)?;
        while let Core::Pi { cod, .. } = &*ty.clone() {
            ty = cod.clone();
        }
        Some(applied(&ty).1.iter().any(|a| self.mentioned(a)))
    }

    /// Whether a type given as an argument is, or has in it, one an
    /// instance of the group is for.
    fn names_own(&self, c: &Core) -> bool {
        match c {
            Core::Opaque(u, _) => self.reaches(*u),
            _ => {
                let mut any = false;
                c.each_child(&mut |k| any = any || self.names_own(k));
                any
            }
        }
    }

    fn scan(&self, c: &Core) -> Rc<Scan> {
        if let Some(known) = self.scanned.borrow().get(&(c as *const Core)) {
            return known.clone();
        }
        let mut vars = Vec::new();
        let mut makes = false;
        let mut add = |c: &Core, under: usize| {
            let s = self.scan(c);
            vars.extend(s.vars.iter().filter_map(|v| v.checked_sub(under)));
            makes |= s.makes;
        };
        match c {
            Core::Var(i, _) => vars.push(*i),
            Core::Opaque(u, _) => makes = self.constant_makes(*u),
            Core::Runtime(_, inner) => add(inner, 0),
            Core::Lam(_, b) => add(b, 1),
            Core::Let(_, e, b) => {
                add(e, 0);
                add(b, 1);
            }
            // (a type is no value)
            Core::Pi { .. } => {}
            Core::Case(s, alts) => {
                add(s, 0);
                alts.iter().for_each(|a| add(&a.body, a.vars.len()));
            }
            _ => c.each_child(&mut |k| add(k, 0)),
        }
        vars.sort_unstable();
        vars.dedup();
        let scan = Rc::new(Scan { vars, makes });
        self.scanned.borrow_mut().insert(c, scan.clone());
        scan
    }
}

/// How many `case`s and `let`s an argument is looked through for what it is
/// made of, before it is only what is in it.
const LOOKED_THROUGH: usize = 32;

impl Walk<'_> {
    /// What the parameters of the definition walked are made of: each, of
    /// itself.
    pub(super) fn parameters_made(n: usize) -> Vec<Made> {
        (0..n).map(|p| Some((0..n).map(|q| if p == q { Within::Whole } else { Within::Not }).collect())).collect()
    }

    fn nothing(&self) -> Made {
        Some(vec![Within::Not; self.arities[self.from]].into())
    }

    /// What the fields a split of `scrutinee` binds are made of.
    pub(super) fn fields_made(&self, scrutinee: &Core, lvl: Lvl) -> Made {
        let by = self.by?;
        match self.origin_of(bare(scrutinee), lvl) {
            Some((p, _)) => {
                let mut made = vec![Within::Not; self.arities[self.from]];
                made[p] = Within::Pieces;
                Some(made.into())
            }
            None => self.made_of(by, scrutinee, lvl),
        }
    }

    /// What a `let`'s variable is made of.
    pub(super) fn let_made(&mut self, e: &Core, lvl: Lvl) -> Made {
        let by = self.by?;
        self.argument_made(by, e, lvl, &mut { LOOKED_THROUGH })
    }

    /// What a term is made of: all that is in it, unless a value of a type
    /// the instances are for may be made in it.
    fn made_of(&self, by: &Methods, c: &Core, lvl: Lvl) -> Made {
        let scan = by.scan(c);
        if scan.makes {
            return None;
        }
        scan.vars.iter().try_fold(self.nothing()?, |made, i| {
            let l = lvl - i - 1;
            match l.checked_sub(self.base) {
                Some(at) => join(Some(made), self.made.get(at).cloned().flatten()),
                None => by.types.get(l).filter(|(_, ty)| !by.makes(&self.chk.quote_shared(l, ty.clone()), true, 0, 0..0)).map(|_| made),
            }
        })
    }

    /// The same of an argument, which `case`s may choose: what one of what a
    /// parameter is gives (`kids t`, unfolded) is a piece of it, though the
    /// parameter is in it.
    fn argument_made(&mut self, by: &Methods, c: &Core, lvl: Lvl, fuel: &mut usize) -> Made {
        let c = bare(c);
        if *fuel > 0 {
            *fuel -= 1;
            if let Core::Case(scrutinee, alts) = c {
                let fields = self.fields_made(scrutinee, lvl);
                return alts.iter().try_fold(self.nothing()?, |made, alt| {
                    let n = self.made.len();
                    self.made.extend(std::iter::repeat_n(fields.clone(), alt.vars.len()));
                    let one = self.argument_made(by, &alt.body, lvl + alt.vars.len(), fuel);
                    self.made.truncate(n);
                    join(Some(made), one)
                });
            }
        }
        match self.origin_of(c, lvl) {
            Some((p, rel)) if !matches!(c, Core::Var(..)) => {
                let mut made = vec![Within::Not; self.arities[self.from]];
                made[p] = if rel == Rel::Smaller { Within::Pieces } else { Within::Whole };
                Some(made.into())
            }
            _ => self.made_of(by, c, lvl),
        }
    }

    /// What whatever is called may call each of the arguments it is given
    /// with, if that is a function or an instance: told by its type (see the
    /// module docs), and by what is made of the others.
    pub(super) fn given_to(&mut self, head: &Core, args: &[&Core], lvl: Lvl) -> Vec<Around> {
        self.parametric(head, args, lvl).map_or_else(|| vec![Around::Unknown; args.len()], |(given, _)| given)
    }

    /// The same, and what the instance a method is called of is called with;
    /// `None` where the type says nothing.
    fn parametric(&mut self, head: &Core, args: &[&Core], lvl: Lvl) -> Option<(Vec<Around>, Around)> {
        let by = self.by?;
        // the type, with how many variables are around it, and which of
        // those stand for a type an instance of the group is for
        let mut own: HashSet<usize> = HashSet::new();
        let (mut ty, mut depth, params) = match bare(head) {
            Core::Opaque(u, _) if self.chk.ctors.contains_key(u) => return None,
            Core::Opaque(u, _) if self.index.contains_key(u) && !by.fields.contains_key(u) => return None,
            Core::Opaque(u, _) => (by.type_of(*u)?, 0, 0),
            c => {
                let (record, field, ctor) = self.chk.read(c)?;
                let info = self.chk.ctors.get(&ctor)?;
                if let Core::Opaque(v, _) = spine(record).0 {
                    if by.instance_for(*v)? {
                        own.extend(0..info.params);
                    }
                }
                let mut ty = by.type_of(ctor)?;
                for _ in 0..info.params + field {
                    let Core::Pi { cod, .. } = &*ty.clone() else { return None };
                    ty = cod.clone();
                }
                let Core::Pi { dom, .. } = &*ty.clone() else { return None };
                (dom.clone(), info.params + field, info.params)
            }
        };
        if by.makes(&ty, true, depth, 0..0) {
            return None;
        }
        let first = depth;
        let mut takes = Vec::new();
        while let Core::Pi { dom, cod, .. } = &*ty.clone() {
            takes.push((dom.clone(), depth));
            depth += 1;
            ty = cod.clone();
        }
        let gives_instance = matches!(&**applied(&ty).0, Core::Opaque(t, _) if self.chk.traits.contains(t));
        let kinds: Vec<Takes> = takes.iter().map(|(dom, depth)| by.takes(dom, *depth)).collect();
        for (i, k) in kinds.iter().enumerate() {
            if matches!(k, Takes::Type) && args.get(i).is_none_or(|a| by.names_own(a)) {
                own.insert(first + i);
            }
        }
        // the types it may have from what it is given
        let mut back: HashSet<usize> = own.iter().copied().filter(|v| *v < params).collect();
        for ((dom, depth), k) in takes.iter().zip(&kinds) {
            match k {
                Takes::Function(_, (cod, depth)) => back.extend(variables(cod, *depth).intersection(&own)),
                Takes::Instance(t) if by.trait_makes(*t) => back.extend(variables(dom, *depth).intersection(&own)),
                _ => {}
            }
        }
        // what is made of each of its values, those it is still to be given
        // by what is around here
        let around = std::mem::take(&mut self.around);
        let mut values: Vec<(HashSet<usize>, Made)> = Vec::new();
        for (i, ((dom, depth), k)) in takes.iter().zip(&kinds).enumerate() {
            if !matches!(k, Takes::Value) {
                continue;
            }
            let made = match (args.get(i), &around) {
                (Some(a), _) => self.argument_made(by, a, lvl, &mut { LOOKED_THROUGH }),
                (None, Around::Function(given)) => given.get(i - args.len()).cloned().flatten(),
                _ => None,
            };
            values.push((variables(dom, *depth), made));
        }
        let nothing = self.nothing();
        let all = match &around {
            Around::Instance(made) if gives_instance => made.clone(),
            _ => args.iter().skip(takes.len()).fold(values.iter().fold(nothing.clone(), |all, (_, m)| join(all, m.clone())), |all, a| {
                join(all, self.argument_made(by, a, lvl, &mut { LOOKED_THROUGH }))
            }),
        };
        self.around = around;
        let from = |of: HashSet<usize>| match of.intersection(&back).next() {
            Some(_) => None,
            None if gives_instance => all.clone(),
            None => values.iter().filter(|(vars, _)| !vars.is_disjoint(&of)).fold(nothing.clone(), |made, (_, m)| join(made, m.clone())),
        };
        let mut given: Vec<Around> = takes
            .iter()
            .zip(&kinds)
            .map(|((dom, depth), k)| match k {
                Takes::Function(doms, _) => Around::Function(doms.iter().map(|(ty, depth)| from(variables(ty, *depth))).collect()),
                Takes::Instance(_) => Around::Instance(from(variables(dom, *depth))),
                _ => Around::Unknown,
            })
            .collect();
        given.resize(args.len(), Around::Unknown);
        Some((given, Around::Instance(all)))
    }

    /// Which parameter of the one walked the `j`th of the definition `to` is
    /// given something of, and how that relates to it, where what it is
    /// given is made of `made`. If more than one parameter is in that, the
    /// one in the same place, among those that may have such a value.
    fn claim(&self, by: &Methods, made: &Made, to: usize, j: usize) -> Option<(usize, Rel)> {
        let made = made.as_ref()?;
        let (from, to) = (&by.holds[self.from], &by.holds[to]);
        if !to.get(j).copied()? {
            return None;
        }
        let holds = |p: &usize| from.get(*p).copied().unwrap_or(true);
        let among: Vec<usize> = (0..made.len()).filter(holds).collect();
        let place = to[..j].iter().filter(|h| **h).count();
        let given: Vec<usize> = among.iter().copied().filter(|&p| made[p] != Within::Not).collect();
        let p = match (among.get(place), &given[..]) {
            (Some(p), _) if given.contains(p) => *p,
            (_, [p]) => *p,
            _ => return None,
        };
        // (all of another may be what it is given)
        if given.iter().any(|&q| q != p && made[q] == Within::Whole) {
            return None;
        }
        Some((p, if made[p] == Within::Pieces { Rel::Smaller } else { Rel::Same }))
    }

    /// What an argument is made of, if it is a variable what called this
    /// bound, or something in one: a value of the type it is, whatever is
    /// chosen.
    fn taken(&mut self, c: &Core, lvl: Lvl, fuel: &mut usize) -> Made {
        match bare(c) {
            Core::Var(i, _) => {
                let at = (lvl - i - 1).checked_sub(self.base)?;
                self.made.get(at).cloned().flatten().filter(|m| m.iter().any(|w| *w != Within::Not))
            }
            Core::Case(scrutinee, alts) if *fuel > 0 && !alts.is_empty() => {
                *fuel -= 1;
                let fields = self.fields_made(scrutinee, lvl);
                alts.iter().try_fold(self.nothing()?, |made, alt| {
                    let n = self.made.len();
                    self.made.extend(std::iter::repeat_n(fields.clone(), alt.vars.len()));
                    let one = self.taken(&alt.body, lvl + alt.vars.len(), fuel);
                    self.made.truncate(n);
                    join(Some(made), one)
                })
            }
            _ => None,
        }
    }

    /// A call of the definition `to`, with what is known of the instance's
    /// own arguments and `args`, the rest given it by what is around here.
    fn method_call(&mut self, by: &Methods, to: usize, dicts: &[&Core], args: &[&Core], lvl: Lvl) {
        let m = self.arities[to];
        let own = by.dicts[to];
        let mut all: Vec<Option<&Core>> = (0..own).map(|j| dicts.get(j).copied()).collect();
        all.extend(args.iter().map(|a| Some(*a)));
        let mut summary = self.summary(m, &all, lvl);
        for j in own..m {
            if summary[j].is_some() {
                continue;
            }
            let made = match all.get(j) {
                Some(Some(a)) => self.taken(a, lvl, &mut { LOOKED_THROUGH }),
                _ => match &self.around {
                    Around::Function(given) => given.get(j - all.len()).cloned().flatten(),
                    Around::Instance(made) => made.clone(),
                    Around::Unknown => None,
                },
            };
            summary[j] = self.claim(by, &made, to, j);
        }
        self.calls.insert((self.from, to, summary));
    }

    /// What a call in a definition's arguments is, of those that are not
    /// seen to get smaller but are bound by what called this.
    pub(super) fn claim_arguments(&mut self, to: usize, args: &[&Core], lvl: Lvl, summary: &mut [Option<(usize, Rel)>]) {
        let Some(by) = self.by else { return };
        for (j, a) in args.iter().enumerate().take(self.arities[to]) {
            if summary[j].is_none() {
                let made = self.taken(a, lvl, &mut { LOOKED_THROUGH });
                summary[j] = self.claim(by, &made, to, j);
            }
        }
    }

    /// The instance a term is: one of the group (`Some`), given what; or one
    /// that has nothing to do with it, read off one of the group.
    fn instance_at<'c>(&self, by: &Methods, c: &'c Core) -> Option<(Option<usize>, Vec<&'c Core>)> {
        let (head, args) = spine(c);
        if let Core::Opaque(u, _) = head {
            if by.fields.contains_key(u) {
                return Some((Some(*u), args));
            }
        }
        let reading = by.reading(c).filter(|r| r.args.is_empty())?;
        let Some(u) = self.instance_at(by, reading.record)?.0 else { return Some((None, Vec::new())) };
        match by.fields[&u].get(reading.field)?.1 {
            Field::Instance(v) => Some((Some(v), Vec::new())),
            Field::Apart => Some((None, Vec::new())),
            Field::Method => None,
        }
    }

    /// An instance of the group given to something, or put somewhere: a
    /// call of each of its methods, with what is around here.
    fn instance_given(&mut self, by: &Methods, u: usize, dicts: &[&Core], lvl: Lvl, seen: &mut Vec<usize>) {
        if seen.contains(&u) {
            return;
        }
        seen.push(u);
        for &(to, field) in &by.fields[&u] {
            // (what is made of an instance is made of all of it)
            match field {
                _ if by.value[self.from] => self.method_call(by, to, dicts, &[], lvl),
                Field::Method => self.method_call(by, to, dicts, &[], lvl),
                Field::Instance(v) => self.instance_given(by, v, &[], lvl, seen),
                Field::Apart => {}
            }
        }
    }

    /// A term that is an instance of the group, or a method of one, with or
    /// without what it is given: its calls, and whether it is one.
    pub(super) fn instance_term(&mut self, c: &Core, lvl: Lvl) -> bool {
        let Some(by) = self.by else { return false };
        let (head, args) = spine(c);
        if let Core::Opaque(u, _) = head {
            if by.fields.contains_key(u) {
                self.instance_given(by, *u, &args, lvl, &mut Vec::new());
                self.arguments(head, &args, lvl);
                return true;
            }
        }
        let Some(r) = by.reading(c) else { return false };
        let of = self.instance_at(by, r.record);
        if of.is_none() && r.named.is_some() {
            // (a function as any other, the record one of what it is given)
            return false;
        }
        // what each argument is called with, and what the instance is
        let unknown = || (vec![Around::Unknown; args.len()], Around::Unknown);
        let (given, whole) = self.parametric(head, &args, lvl).unwrap_or_else(unknown);
        let (given, whole) = match r.named {
            Some(before) => (given[before..].to_vec(), given[before - 1].clone()),
            None => (given, whole),
        };
        if let Some((Some(u), dicts)) = &of {
            match by.fields[u].get(r.field).copied() {
                Some((_, Field::Instance(v))) => self.instance_given(by, v, &[], lvl, &mut Vec::new()),
                Some((to, Field::Method)) => self.method_call(by, to, dicts, &r.args, lvl),
                _ => {}
            }
        }
        let around = std::mem::replace(&mut self.around, whole);
        match &of {
            // (what an instance of the group is made of)
            Some((_, dicts)) => self.arguments(spine(r.record).0, dicts, lvl),
            None => self.term_at(None, r.record, lvl),
        }
        self.around = around;
        self.each_argument(&r.args, given, lvl);
        true
    }

    /// The calls in what `head` is given.
    fn arguments(&mut self, head: &Core, args: &[&Core], lvl: Lvl) {
        let given = self.given_to(head, args, lvl);
        self.each_argument(args, given, lvl);
    }

    fn each_argument(&mut self, args: &[&Core], given: Vec<Around>, lvl: Lvl) {
        for (a, given) in args.iter().zip(given) {
            let around = std::mem::replace(&mut self.around, given);
            self.term_at(None, a, lvl);
            self.around = around;
        }
    }
}
