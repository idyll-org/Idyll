//! The bidirectional elaborator proper: `infer`, `check`, and binding groups.
//!
//! Everything self-describing lives in `infer`; everything that wants to be
//! told its type (a lambda, a grade literal) is handled specially in `check`;
//! and the two meet in `check`'s fallback, which infers and then unifies.
//!
//! Both modes return the term's [`Usage`] alongside its Core.  The rules are
//! Granule's, read bottom-up:
//!
//! * a variable uses itself once;
//! * subterms' usages add;
//! * `f e` with `f : (x : [r] a) -> b` uses what `e` uses `r` times over;
//! * `[e] : a [r]` uses what `e` uses `r` times over (promotion);
//! * `let [x] = e in body` gives `x` the box's grade;
//! * leaving a binder, the variable's count must fit its grade.
//!
//! A type former is a term like any other, so it has a usage too, and
//! `(x : (s, r) a) -> b` holds `b` to using `x` `r` times.  But a term is
//! never charged for its *types*: signatures, annotations and grades are
//! elaborated for their meaning and their usage dropped.

use super::core::{self, lit_builtin, CoMethod, Core, Level, Lvl, MetaVar, Note};
use super::handlers::{RowWant, Wanted};
use super::value::{vvar, Closure, Elim, Poly, VTy, Value};
use super::positivity::{DataShape, Field, Part};
use super::matching::mentions;
use super::literals;
use super::{BinderInfo, Checker, CtorInfo, Ctx, GoalInfo, HoleInfo, MetaEntry, MetaOrigin, MetaTy, RecDef, TypeErrorKind, Usage};
use idyllic_ast::{Icit, Lit};
use idyllic_builtins::{Builtin, Prim};
use crate::grade::Grade;
use idyllic_hir::{self as hir, NodeId, TermKind};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// What a binding group still owes once its scope has been checked: the
/// usage of each right-hand side, to be charged as often as the binding was
/// actually used.
#[derive(Clone)]
pub(super) enum Pending {
    NonRec { unique: Option<usize>, rhs: Usage },
    Rec { uniques: Vec<Option<usize>>, rhs: Usage },
}

/// A transparent definition, to be re-bound around the elaborated body so the
/// Core stays closed over the context it started in.
pub(super) type LetWrap = Option<(String, Rc<Core>)>;

/// An elaborated grade: as written back, and as a value.
type ElabGrade = (Rc<Core>, Rc<Value>);

fn grade_ty() -> VTy {
    Rc::new(Value::LitTy(Builtin::Grade))
}

fn constant_grade(g: Grade) -> ElabGrade {
    (Core::grade(g), Poly::constant(g).into_value())
}

/// `a + b` or `a * b`, with the operator resolved to the primitive, or to
/// the prelude's trait's method that is the operator (so not to a user's
/// own `+`): `methods` are the traits' methods.  The other primitives mean
/// nothing on grades.
fn arithmetic<'t>(t: &'t hir::Term, methods: &std::collections::HashMap<usize, (usize, usize, usize)>) -> Option<(Prim, &'t hir::Term, &'t hir::Term)> {
    let TermKind::App(f, b) = &t.kind else { return None };
    let TermKind::App(op, a) = &f.kind else { return None };
    let TermKind::Var(op) = &op.kind else { return None };
    let u = op.unique?;
    let prim = match Prim::from_unique(u) {
        Some(p) => p,
        None if methods.contains_key(&u) && op.text == "+" => Prim::IntAdd,
        None if methods.contains_key(&u) && op.text == "*" => Prim::IntMul,
        None => return None,
    };
    match prim {
        p @ (Prim::IntAdd | Prim::IntMul) => Some((p, a, b)),
        Prim::IntSub | Prim::IntDiv | Prim::IntMod | Prim::IntLt | Prim::IntEq | Prim::StrAppend => None,
    }
}

impl Checker {
    /// Create a fresh metavariable, already applied to the bound variables of
    /// the context, and return the Core term standing for it.
    /// The meta's type is `ty` where that is known: see [`MetaTy`].
    pub(super) fn fresh_meta_with(&mut self, ctx: &Ctx, node: NodeId, origin: MetaOrigin, ty: Option<VTy>) -> Rc<Core> {
        let ty = ty.map(|ty| MetaTy { types: ctx.types(), spine: ctx.bound_levels().collect(), ty });
        let m = self.new_meta(node, origin, ty, ctx.bound_levels().collect());
        ctx.bound_var_cores().fold(Rc::new(Core::Meta(m)), |acc, v| Rc::new(Core::App(acc, v)))
    }

    pub(super) fn fresh_meta(&mut self, ctx: &Ctx, node: NodeId, desc: impl Into<String>) -> Rc<Core> {
        self.fresh_meta_with(ctx, node, MetaOrigin::Inferred(desc.into()), None)
    }

    /// Declare a constant: a data type, a constructor or a recursive
    /// definition.
    pub(super) fn declare_constant(&mut self, ctx: &Ctx, x: &hir::Ident, ty: VTy) -> Ctx {
        if let Some(u) = x.unique {
            self.constants.insert(u, ty.clone());
        }
        ctx.declare_opaque(x, x.unique.unwrap_or(usize::MAX), ty, Rc::new([]))
    }

    /// Declare `x`, of a recursive group, about to be checked: the context
    /// with it in scope, and the unique of the constant it is there.
    ///
    /// That is its own, unless the `let` it is of was checked before, as a
    /// catch-all equation's is once for each constructor it is left with
    /// (`f A = 3; f b = go 2 where ..`). Each time is under other variables,
    /// so each is another definition, with a unique of its own: everything
    /// kept of a definition is kept by that, what it is, how it unfolds,
    /// whether it ends. (What is said of the name is said of all of them.)
    ///
    /// One inside another definition is known by what is around it too (see
    /// [`super::around`]).
    fn declare_recursive(&mut self, ctx: &Ctx, x: &hir::Ident, ty: VTy) -> (Ctx, Option<usize>) {
        let Some(u) = x.unique.filter(|_| self.lets > 0) else {
            return (self.declare_constant(ctx, x, ty), x.unique);
        };
        if !self.constants.contains_key(&u) {
            return (self.declare_inner(ctx, x, u, ty), Some(u));
        }
        let copy = self.next_unique;
        self.next_unique += 1;
        if self.terminating.contains(&u) {
            self.terminating.insert(copy);
        }
        (self.declare_inner(ctx, x, copy, ty), Some(copy))
    }

    /// Elaborate an explicit `_`: a meta for its value, remembered so it can
    /// be reported once unification has had a chance to fill it in.
    /// A goal, `?name`, wanted to be a `ty`: noted, with the variables of the
    /// definition it is in, to be reported; in its place a term that is no
    /// value, which stops the program if it is reached.
    fn elab_goal(&mut self, ctx: &Ctx, node: NodeId, name: &str, ty: VTy) -> Rc<Core> {
        let from = self.local_from.min(ctx.lvl);
        let context = ctx.types
            .iter()
            .skip(from)
            .zip(ctx.binders.iter().skip(from))
            .enumerate()
            .filter(|(_, ((name, _), _))| !name.starts_with('#') && name != "_")
            .map(|(i, ((name, ty), b))| (name.clone(), ty.clone(), b.grade.clone(), from + i))
            .collect();
        self.goals.push(GoalInfo { node, name: name.to_string(), lvl: ctx.lvl, ty, context });
        Rc::new(Core::Runtime(Note::Goal(name.to_string()), Rc::new(Core::Error)))
    }

    fn elab_hole(&mut self, ctx: &Ctx, node: NodeId, ty: VTy) -> Rc<Core> {
        let c = self.fresh_meta_with(ctx, node, MetaOrigin::Hole, Some(ty.clone()));
        let value = self.eval(&ctx.env, &c);
        self.holes.push(HoleInfo { lvl: ctx.lvl, node, value, ty });
        c
    }

    /// Check a term *as the type of something*: a signature, an annotation.
    /// Its usage is dropped — the something is not charged for its type.
    /// And computing it must have no effects: only total code runs in types.
    pub(super) fn check_type(&mut self, ctx: &Ctx, t: &hir::Term) -> (Rc<Core>, VTy) {
        let (core, value, _level, usage) = self.infer_type(ctx, t);
        // a type that is not one is not used, so it causes nothing further
        if !self.pure(ctx, t.id, &usage) {
            return (Rc::new(Core::Error), Rc::new(Value::Error));
        }
        (core, value)
    }

    /// Where checking is before a signature is checked: see
    /// [`Self::generalise`].
    pub(super) fn before_sig(&self) -> BeforeSig {
        BeforeSig { postponed: self.postponed.len(), metas: self.metas.len() }
    }

    /// A signature, `sig` checked as `core`: what it leaves open is bound in
    /// front of it, as Agda and Idris generalise.
    ///
    /// The renamer binds each variable a signature mentions and does not
    /// bind in front of it, `{x : _} ->`, with a type left to unification.
    /// If the signature does not say what that is, it is any type: `sym :
    /// Eq x y -> Eq y x`, with `Eq : {a : Type} -> a -> a -> Type`, is `{a :
    /// Type} -> {x : a} -> {y : a} -> Eq x y -> Eq y x`. So is a type it
    /// leaves open anywhere else, the one of `Nil`'s elements in `PL Nil`.
    /// And so is whatever is left open inside the type of such a variable,
    /// the `n` of `{v : Vec n a}` in `Q v -> Int`, a grade or a row of
    /// effects: those after the types, each once what its own type mentions
    /// is. Nothing else changes: a signature with nothing open is as it was.
    ///
    /// A signature means what it says, whatever its body does. `f : P x ->
    /// Int` is `{a : Type} -> {x : a} -> P x -> Int` even if the body would
    /// only do for an `Int`, and then it is the body that is wrong, not
    /// asked what the type should have been. And as the types are bound in
    /// front, `f {Int} {3}` gives the type first.
    ///
    /// Nor does anything in one that is generalised wait to be found out
    /// later. A metavariable left in it would be one thing for every use,
    /// where its type need not be: the `y` of `W : {a : Type} -> {y : G a}
    /// -> a -> Type`, in `P x -> W x`, is a `G a` for the `a` just bound,
    /// and one use at `Int` would say what it is at `Void`. So whatever else
    /// checking the signature left open is reported here, as something it is
    /// to say: `{y : G a} -> P x -> W {(a)} {(y)} x`. (But for a row of
    /// effects, which is none, as that of an arrow with no row is.) With
    /// nothing bound, what is left open is a function of every variable its
    /// type mentions, and the definition's to settle.
    ///
    /// Each type is bound in the universe what it is given for wants, the
    /// least of them if there are several: `a : Type 1` for a `P1 : {a :
    /// Type 1} -> a -> Type`, and `Type` if nothing says.
    ///
    /// What is open is the signature's to bind only if nothing else can have
    /// a say in it. So it is left alone if something from before the
    /// signature, in the same definition, has come to depend on it: inside
    /// `\x -> let g : Eq x y -> Int ..`, the type of `x` is the lambda's, and
    /// `y`'s is the same.
    pub(super) fn generalise(&mut self, ctx: &Ctx, sig: &hir::Term, core: Rc<Core>, before: BeforeSig) -> Signature {
        let unchanged = |c: &Self, core: Rc<Core>| {
            let value = c.eval(&ctx.env, &core);
            Signature { core, value, bound: 0 }
        };
        if self.lets == 0 {
            // a name in a type is chosen before the type is computed with
            self.settle_since(before, false);
        }
        let (types, values, _) = self.to_bind(ctx, sig, &core, before);
        if types.is_empty() && values.is_empty() {
            return unchanged(self, core);
        }
        // what it put off is the signature's to say too
        self.settle_since(before, true);
        let (mut open, mut values, outside) = self.to_bind(ctx, sig, &core, before);
        let types = open.len();
        // the types first, then what is of them
        let mut doms: Vec<Rc<Core>> = open.iter().map(|&m| Rc::new(Core::Type(self.universe_wanted(m, before.metas).unwrap_or(0)))).collect();
        loop {
            let left = values.len();
            values.retain(|&m| match self.open_type(m, ctx.lvl, &open, before.metas, &outside) {
                Some(dom) => {
                    open.push(m);
                    doms.push(dom);
                    false
                }
                None => true,
            });
            if values.len() == left {
                break;
            }
        }
        if open.is_empty() {
            return unchanged(self, core);
        }
        let value = self.eval(&ctx.env, &core);
        let shown = self.quote(ctx.lvl, value.clone());
        let mut names = fresh_names(&shown, types);
        for m in &open[types..] {
            let own = match &self.metas[*m] {
                MetaEntry::Unsolved(info) | MetaEntry::Solved(_, info) => match &info.origin {
                    MetaOrigin::Inferred(desc) => desc.strip_prefix(IMPLICIT).map(str::to_string),
                    MetaOrigin::Hole => None,
                },
            };
            names.push(next_name(&shown, own, &names));
        }
        // each a constant of its own, the same as no other, until it is made
        // a variable: to anything else that has one in it, that is all it is
        let keys: Vec<usize> = open.iter().map(|_| self.fresh_key()).collect();
        for ((&m, name), &key) in open.iter().zip(&names).zip(&keys) {
            let own = Rc::new(Core::Opaque(key, name.clone()));
            let own = (0..self.applied_to(m, &shown)).fold(own, |body, _| Rc::new(Core::Lam("_".into(), body)));
            let own = self.eval(&Default::default(), &own);
            self.fill(m, own);
        }
        // what it does not say, wherever that is
        let mut unsaid = Vec::new();
        for m in before.metas..self.metas.len() {
            if matches!(self.metas[m], MetaEntry::Unsolved(_)) && !outside.contains(&m) && !self.worked_out(m) && !self.close_row(m) {
                unsaid.push(m);
            }
        }
        self.report_unsaid(unsaid, true);
        // the signature with every solution in it (read back, which is
        // what expands them), each of those constants its new variable, and
        // everything else bound outside it moved out past them
        let k = open.len();
        let body = self.quote(ctx.lvl, value).transform(0, &|c, d| match &**c {
            Core::Opaque(u, _) => keys.iter().position(|key| key == u).map(|i| Rc::new(Core::Var(d + k - 1 - i, names[i].clone()))),
            Core::Var(i, x) if *i >= d => Some(Rc::new(Core::Var(i + k, x.clone()))),
            _ => None,
        });
        let core = names.iter().zip(&doms).rev().fold(body, |cod, (a, dom)| {
            Rc::new(Core::Pi {
                name: a.clone(),
                icit: Icit::Implicit,
                grade: Core::grade(Grade::ZERO),
                in_type: Core::grade(Grade::DEFAULT_IN_TYPE),
                dom: dom.clone(),
                cod,
            })
        });
        let value = self.eval(&ctx.env, &core);
        Signature { core, value, bound: k }
    }

    /// Of what checking a signature left open: the types to bind, the other
    /// things in its variables' types, to bind where they can be, and what
    /// is not its own, something from before it having come to depend on it.
    fn to_bind(&self, ctx: &Ctx, sig: &hir::Term, core: &Rc<Core>, before: BeforeSig) -> (Vec<MetaVar>, Vec<MetaVar>, Vec<MetaVar>) {
        let value = self.eval(&ctx.env, core);
        let in_types = self.open_in_omitted(ctx.lvl, sig, value.clone());
        // (in the order they are met: those first, then the rest)
        let mut met = in_types.clone();
        self.open_metas(ctx.lvl, value, &mut met);
        if met.is_empty() {
            return Default::default();
        }
        let outside = self.outside(before.metas);
        met.retain(|m| *m >= before.metas && !outside.contains(m) && !self.worked_out(*m));
        // (a `_` is not a type left out, but one to be told)
        let (types, values): (Vec<MetaVar>, Vec<MetaVar>) = met.into_iter().partition(|&m| self.is_type_meta(m));
        let types = types.into_iter().filter(|m| in_types.contains(m) || !self.is_hole(*m)).collect();
        let values = values.into_iter().filter(|m| in_types.contains(m)).collect();
        (types, values, outside)
    }

    /// What checking a signature put off settled, as far as it can be, or
    /// with `last` for good: a name with several meanings, a search, a
    /// number, and the questions unification could not answer. What was
    /// waiting `before` it waits on.
    fn settle_since(&mut self, before: BeforeSig, last: bool) {
        let (deferred, mine) = std::mem::take(&mut self.deferred).into_iter().partition(|d| d.meta < before.metas);
        self.deferred = mine;
        let (autos, mine) = std::mem::take(&mut self.deferred_autos).into_iter().partition(|d| d.meta < before.metas);
        self.deferred_autos = mine;
        let (literals, mine) = std::mem::take(&mut self.deferred_literals).into_iter().partition(|d| d.meta < before.metas);
        self.deferred_literals = mine;
        let mine = self.postponed.split_off(before.postponed.min(self.postponed.len()));
        let postponed = std::mem::replace(&mut self.postponed, mine);
        let put = |c: &mut Self, d: Vec<super::overloads::Deferred>, a: Vec<super::auto::DeferredAuto>, l: Vec<literals::DeferredLiteral>, p: Vec<super::Postponed>| {
            c.deferred.splice(0..0, d);
            c.deferred_autos.splice(0..0, a);
            c.deferred_literals.splice(0..0, l);
            c.postponed.splice(0..0, p);
        };
        self.autos_waiting.forget();
        self.literals_waiting.forget();
        self.settle_deferred();
        self.retry_postponed(last);
        put(self, deferred, autos, literals, postponed);
        self.autos_waiting.forget();
        self.literals_waiting.forget();
    }

    /// Whether `m` is a grade being worked out from a definition's uses, or
    /// a join of such.
    fn worked_out(&self, m: MetaVar) -> bool {
        self.inferred.contains_key(&m) || self.join_index(m).is_some()
    }

    /// How many variables the metavariable `m` is applied to: those of the
    /// context it was made in, or as it is in `sig` if that is not known.
    fn applied_to(&self, m: MetaVar, sig: &Rc<Core>) -> usize {
        if let MetaEntry::Unsolved(super::MetaInfo { ty: Some(mt), .. }) = &self.metas[m] {
            return mt.spine.len();
        }
        applications(sig, 0).into_iter().find(|(n, _)| *n == m).map_or(0, |(_, args)| args.len())
    }

    /// Solve `m` with `value`, if nothing has yet.
    fn fill(&mut self, m: MetaVar, value: Rc<Value>) {
        if let MetaEntry::Unsolved(info) = &self.metas[m] {
            self.set_solved(m, value, info.clone());
        }
    }

    /// Each of `unsaid` reported where it was left out, as something the
    /// signature (or a field, or a kind, where nothing can be bound, if not
    /// `binds`) does not say; and then it is an error, which nothing else is
    /// said of.
    pub(super) fn report_unsaid(&mut self, unsaid: Vec<MetaVar>, binds: bool) {
        let errors: Vec<(NodeId, TypeErrorKind)> = unsaid
            .iter()
            .filter_map(|&m| {
                let MetaEntry::Unsolved(info) = &self.metas[m] else { return None };
                let what = match &info.origin {
                    MetaOrigin::Hole => None,
                    MetaOrigin::Inferred(desc) => Some(desc.clone()),
                };
                // (its type, if that can be written)
                let ty = info.ty.as_ref().map(|mt| self.quote(mt.types.len(), mt.ty.clone())).filter(writable);
                Some((info.node, TypeErrorKind::SignatureLeavesOut { what, ty, binds }))
            })
            .collect();
        for (node, kind) in errors {
            self.error(node, kind);
        }
        let holes = std::mem::take(&mut self.holes);
        self.holes = holes.into_iter().filter(|h| !matches!(&*self.force(h.value.clone()), Value::Flex(m, _) if unsaid.contains(m))).collect();
        for m in unsaid {
            self.fill(m, Rc::new(Value::Error));
        }
    }

    /// What is still open of the types of the renamer's binders at the front
    /// of the signature `sig`, whose type is `v`.
    fn open_in_omitted(&self, mut lvl: Lvl, sig: &hir::Term, mut v: VTy) -> Vec<MetaVar> {
        let (mut t, mut found) = (sig, Vec::new());
        while let TermKind::Pi(Some(_), Icit::Implicit, None, dom, cod) = &t.kind {
            if !matches!(dom.kind, TermKind::Omitted) {
                break;
            }
            let forced = self.force(v);
            let Value::Pi { name, dom, cod: rest, .. } = &*forced else { break };
            self.open_metas(lvl, dom.clone(), &mut found);
            v = self.apply(rest, vvar(lvl, name.clone()));
            lvl += 1;
            t = cod;
        }
        found
    }

    /// Add to `met` the metavariables `v` (in a context of `lvl`) is or has
    /// in it, and those in their types, in the order they are met.
    fn open_metas(&self, lvl: Lvl, v: Rc<Value>, met: &mut Vec<MetaVar>) {
        for (m, _) in applications(&self.quote(lvl, v), lvl) {
            if met.contains(&m) {
                continue;
            }
            met.push(m);
            if let MetaEntry::Unsolved(super::MetaInfo { ty: Some(mt), .. }) = &self.metas[m] {
                self.open_metas(mt.types.len(), mt.ty.clone(), met);
            }
        }
    }

    /// The metavariables that something older than `since` depends on: the
    /// ones its solutions have in them (read back far from every level there
    /// is: a solution may mention a variable, and only its metavariables
    /// matter), and theirs. Only those of the same definition, every other
    /// being closed.
    fn outside(&self, since: usize) -> Vec<MetaVar> {
        let mut met = Vec::new();
        for e in self.metas.range(self.closed..since) {
            if let MetaEntry::Solved(v, _) = e {
                self.open_metas(FAR, v.clone(), &mut met);
            }
        }
        met
    }

    /// Whether `m` is a `_` the program wrote.
    fn is_hole(&self, m: MetaVar) -> bool {
        match &self.metas[m] {
            MetaEntry::Unsolved(info) | MetaEntry::Solved(_, info) => matches!(info.origin, MetaOrigin::Hole),
        }
    }

    /// Whether what is still to be found, `m`, is a type.
    fn is_type_meta(&self, m: MetaVar) -> bool {
        match &self.metas[m] {
            MetaEntry::Unsolved(info) => match &info.ty {
                Some(mt) => matches!(*self.force(mt.ty.clone()), Value::Type(_)),
                // (what is made with no type to say is one, nearly always)
                None => matches!(&info.origin, MetaOrigin::Inferred(desc) if TYPES.iter().any(|t| desc.starts_with(t))),
            },
            MetaEntry::Solved(..) => false,
        }
    }

    /// The type of `m`, which is no type, where it is to be bound: after
    /// `bound`, in a context of `lvl`. `None` if it mentions something that
    /// is not there.
    fn open_type(&self, m: MetaVar, lvl: Lvl, bound: &[MetaVar], since: usize, outside: &[MetaVar]) -> Option<Rc<Core>> {
        let MetaEntry::Unsolved(info) = &self.metas[m] else { return None };
        let ty = info.ty.as_ref()?.ty.clone();
        let missing = std::cell::Cell::new(false);
        let k = bound.len();
        let here = self.quote(FAR, ty).transform(0, &|c, d| match (meta_head(c), &**c) {
            (Some(n), _) => match bound.iter().position(|b| *b == n) {
                Some(i) => Some(Rc::new(Core::Var(d + k - 1 - i, "a".into()))),
                // (what is not the signature's is as it is)
                None if n < since || outside.contains(&n) => None,
                None => {
                    missing.set(true);
                    Some(c.clone())
                }
            },
            (None, Core::Var(i, x)) if *i >= d => {
                let at = FAR + d - i - 1;
                if at >= lvl {
                    missing.set(true);
                    return Some(c.clone());
                }
                Some(Rc::new(Core::Var(d + lvl + k - 1 - at, x.clone())))
            }
            _ => None,
        });
        if missing.get() {
            return None;
        }
        // (a family of types in the universe it is wanted in, as a type is)
        Some(match self.universe_wanted(m, since) {
            Some(level) => ending_in(&here, level),
            None => here,
        })
    }

    /// The universe a type still to be found, `m`, or the types a family of
    /// them gives, is wanted in: the least of those that what was found
    /// since `since` with it in takes one in. So `a` is in `Type` if `Int ->
    /// a` is to be. `None` if nothing says.
    fn universe_wanted(&self, m: MetaVar, since: usize) -> Option<Level> {
        let wants = |(i, e): (usize, &MetaEntry)| {
            let info = match e {
                MetaEntry::Unsolved(info) if i == m => info,
                MetaEntry::Solved(v, info) if i >= since && raises(&self.quote(FAR, v.clone()), m) => info,
                _ => return None,
            };
            let mt = info.ty.as_ref()?;
            match *self.telescope_end(mt.types.len(), mt.ty.clone()).1 {
                Value::Type(level) => Some(level),
                _ => None,
            }
        };
        self.metas.iter().enumerate().filter_map(wants).min()
    }

    /// Two types that did not unify, `a` and `b`: where one has a
    /// metavariable still to be found, what the other has there is kept to
    /// the variables it may mention, if its own type allows. In `QQ x -> QQ
    /// y`, with `QQ : {n : Nat} -> {i : Fin n} -> T i -> Type`, the type of
    /// `y` is a `T i` for an `n : Nat` and an `i : Fin n` still to be found,
    /// made where `y` is there to be mentioned, which its type may not.
    /// Unification lets go of such a variable itself only where the
    /// metavariable's type mentions none at all, as `Nat` does and `Fin n`
    /// does not; here it is enough that what the type mentions is kept.
    /// Whether anything changed, and they are worth asking about again.
    fn narrow(&mut self, lvl: Lvl, a: &VTy, b: &VTy) -> bool {
        match (&*self.force(a.clone()), &*self.force(b.clone())) {
            (Value::Opaque(u, _, sa), Value::Opaque(v, _, sb)) if u == v && sa.len() == sb.len() => {
                let mut changed = false;
                for pair in sa.iter().zip(sb) {
                    if let (Elim::App(x), Elim::App(y)) = pair {
                        changed |= self.narrow(lvl, x, y);
                    }
                }
                changed
            }
            (Value::Pi { name, dom: d1, cod: c1, .. }, Value::Pi { dom: d2, cod: c2, .. }) => {
                let changed = self.narrow(lvl, d1, d2);
                let (c1, c2) = (self.apply(c1, vvar(lvl, name.clone())), self.apply(c2, vvar(lvl, name.clone())));
                self.narrow(lvl + 1, &c1, &c2) || changed
            }
            (Value::Flex(_, spine), _) if self.narrow_for(lvl, spine, b) => true,
            (_, Value::Flex(_, spine)) => self.narrow_for(lvl, spine, a),
            _ => false,
        }
    }

    /// The metavariables of `v` kept to the variables of `spine`, what one
    /// it is to be the same as is applied to.
    fn narrow_for(&mut self, lvl: Lvl, spine: &[Elim], v: &VTy) -> bool {
        let mut kept = Vec::new();
        for e in spine {
            let Elim::App(v) = e else { return false };
            let Value::Rigid(l, _, args) = &*self.force(v.clone()) else { return false };
            if !args.is_empty() {
                return false;
            }
            kept.push(*l);
        }
        self.narrow_in(lvl, v, &kept)
    }

    /// Each metavariable in `v` made not to be applied to any variable but
    /// those of the levels `kept`, and those bound in `v` itself.
    fn narrow_in(&mut self, lvl: Lvl, v: &VTy, kept: &[Lvl]) -> bool {
        let found = applications(&self.quote(lvl, v.clone()), lvl);
        found.into_iter().fold(false, |changed, (m, args)| {
            let keep: Option<Vec<bool>> = args.iter().map(|a| a.map(|l| l >= lvl || kept.contains(&l))).collect();
            keep.is_some_and(|keep| self.narrow_to(m, &keep)) || changed
        })
    }

    /// `m` made not to depend on those of its arguments that `keep` does
    /// not, if its type, and those of the variables it keeps, mention none
    /// of them.
    fn narrow_to(&mut self, m: MetaVar, keep: &[bool]) -> bool {
        let MetaEntry::Unsolved(super::MetaInfo { ty: Some(mt), .. }) = &self.metas[m] else { return false };
        let mt = mt.clone();
        let Some(keep) = keep.get(..mt.spine.len()) else { return false };
        if keep.iter().all(|k| *k) {
            return false;
        }
        let kept: Vec<Lvl> = mt.spine.iter().zip(keep).filter(|(_, k)| **k).map(|(l, _)| *l).collect();
        // (what its type is of first, the `n` of `Fin n`)
        self.narrow_in(mt.types.len(), &mt.ty, &kept);
        // (matching may have said the type of a variable is of one bound
        // after it: the `x : a` of `f (RL r) x` a `List t`, with `RL`'s `t`)
        let lvl = mt.types.len();
        let within = |ty: &VTy| !mentions_level(&self.quote(lvl, ty.clone()), lvl, &|i| !kept.contains(&i));
        if !within(&mt.ty) || !kept.iter().all(|l| within(&mt.types[*l].1)) {
            return false;
        }
        self.prune_to(m, keep);
        true
    }

    /// What an error about `types`, each read so many binders into a context
    /// of `lvl`, is told of a variable a signature was generalised over that
    /// is in them: where it came from, and what to write if it was to be
    /// something in particular.
    fn told(told: &[(Lvl, String)], lvl: Lvl, types: &[(Rc<Core>, usize)]) -> Vec<String> {
        let shown = |at: Lvl| types.iter().any(|(t, d)| mentions_level(t, lvl + d, &|i| i == at));
        told.iter().filter(|(at, _)| shown(*at)).map(|(_, note)| note.clone()).collect()
    }

    /// The variables of `ctx` a signature was generalised over, each with
    /// what an error that shows it is to say.
    fn generalised_in(&self, ctx: &Ctx) -> Vec<(Lvl, String)> {
        if self.generalised.is_empty() {
            return Vec::new();
        }
        let of = |(l, b): (Lvl, &super::Binder)| Some((l, self.generalised.get(&b.key?)?.clone()));
        ctx.binders.iter().enumerate().filter_map(of).collect()
    }

    /// Report an error whose types are read in `ctx`, with what there is to
    /// say of those in it that a signature left open.
    pub(super) fn error_in(&mut self, ctx: &Ctx, node: NodeId, kind: TypeErrorKind) {
        let told = self.generalised_in(ctx);
        self.error_told(&told, ctx.lvl, node, kind);
    }

    fn error_told(&mut self, told: &[(Lvl, String)], lvl: Lvl, node: NodeId, kind: TypeErrorKind) {
        // (where two types differ, or what one that will not do is)
        let notes = match &kind {
            TypeErrorKind::Mismatch { expected, actual } => {
                let mut apart = Vec::new();
                differences(expected, actual, &mut apart);
                Self::told(told, lvl, &apart)
            }
            TypeErrorKind::NotAFunction(ty) => Self::told(told, lvl, &[(head_of(ty).clone(), 0)]),
            TypeErrorKind::NoInstance { wanted, .. } => Self::told(told, lvl, &[(wanted.clone(), 0)]),
            _ => Vec::new(),
        };
        self.error(node, kind);
        self.errors.last_mut().expect("just made").notes.extend(notes);
    }

    // -----------------------------------------------------------------------
    // Effects
    // -----------------------------------------------------------------------

    /// The effects a usage records, as one row; `None` if there are none.
    pub(super) fn effects_of(&self, usage: &Usage) -> Option<Rc<Value>> {
        if usage.is_unknown() {
            return None;
        }
        let row = self.row(usage.effects.iter().cloned());
        match &*row {
            Value::Row(r) if r.is_empty() => None,
            _ => Some(row),
        }
    }

    /// Report a type (or anything else that is never run) whose
    /// computation has effects.
    pub(super) fn pure(&mut self, ctx: &Ctx, node: NodeId, usage: &Usage) -> bool {
        let Some(effects) = self.effects_of(usage) else { return true };
        // (they may be told by what is bound inside the type: `(n : Nat) ->
        // Eq (f n) n`, with nothing known of `f`)
        let effects = self.quote(ctx.lvl.max(1 << 30), effects);
        self.error(node, TypeErrorKind::ImpureType(effects));
        false
    }

    /// Where a lambda ends: its body's effects are what calling it does, and
    /// must be among those its type allows.  They are taken out of the usage:
    /// making a function has no effects.
    pub(super) fn close_effects(&mut self, ctx: &Ctx, node: NodeId, usage: &mut Usage, allowed: Rc<Value>) {
        self.held_in(ctx, node, usage);
        let effects = self.row(usage.take_effects().into_iter());
        if !usage.is_unknown() {
            self.one_of_each(ctx, node, &effects);
        }
        if usage.is_unknown() || self.effects_fit(ctx.lvl, effects.clone(), allowed.clone()) {
            return;
        }
        let (effects, allowed) = (self.shown_row(effects), self.shown_row(allowed));
        let (effects, allowed) = (self.quote(ctx.lvl, effects), self.quote(ctx.lvl, allowed));
        self.error(node, TypeErrorKind::EffectNotAllowed { effects, allowed });
    }

    /// Leaving `part` of what is at `node`, checked in `ctx`, for the context
    /// it is in, of `outer` variables: what it does is said where those bound
    /// in it (a constructor's arguments, a handler's clause's) are not there,
    /// so it may be told by none of them. An `Exn t` with such a `t`, kept as
    /// it is, would be read as whatever is bound in `t`'s place next, and
    /// what is thrown be taken for one of that.
    ///
    /// What is still to be found there may not come to depend on them, where
    /// that can be said now ([`Self::narrow_in`]); where it can't, it is looked
    /// at again once the definition is closed ([`Wanted::Left`]).
    pub(super) fn leave_effects(&mut self, ctx: &Ctx, outer: Lvl, node: NodeId, part: &'static str, usage: &mut Usage) {
        if usage.is_unknown() || usage.effects.is_empty() || ctx.lvl == outer {
            return;
        }
        // (not `take_effects`: it still calls what it does)
        let effects = self.row(std::mem::take(&mut usage.effects).into_iter());
        // (read back far from every level there is: what is still to be found
        // may be applied to a part of what an inner match bound)
        let core = self.quote(FAR, effects.clone());
        let inside = |l: Lvl| (outer..FAR).contains(&l);
        if !mentions_level(&core, FAR, &inside) && !unknown_in(&core) {
            usage.add_effect(effects);
            return;
        }
        let kept: Vec<Lvl> = ctx.bound_levels().filter(|l| *l < outer).collect();
        self.narrow_in(FAR, &effects, &kept);
        let (left, sound) = self.check_left(node, part, &effects, outer);
        if !sound {
            usage.add_effect(Rc::new(Value::Error));
        }
        let core = self.quote(FAR, left.clone());
        let mut open = mentions_level(&core, FAR, &inside);
        // (a search is made with all there is in `ctx`, applied to none of it)
        core.each_node(&mut |c| open |= matches!(&**c, Core::Meta(m) if self.placeholders.contains(m)));
        if open {
            let wanted = Wanted::Left { part, effects: left.clone(), outer };
            self.row_wants.push(RowWant { ctx: ctx.clone(), node, wanted });
        }
        usage.add_effect(left);
    }

    /// What of `effects` is told by nothing bound in the `part` they are
    /// left from, and whether that is all of them; the rest is reported.
    pub(super) fn check_left(&mut self, node: NodeId, part: &'static str, effects: &Rc<Value>, outer: Lvl) -> (Rc<Value>, bool) {
        let parts = self.row_parts(effects);
        let (lost, left): (Vec<_>, Vec<_>) =
            parts.labels.into_iter().chain(parts.tails).map(|(_, v)| v).partition(|v| told_by(&self.quote(FAR, v.clone()), outer));
        let sound = lost.is_empty();
        if !sound {
            let lost = self.row(lost.into_iter());
            self.error(node, TypeErrorKind::EffectEscapes { part, effects: self.quote(FAR, lost) });
        }
        (self.row(left.into_iter()), sound)
    }

    /// A row has one effect of each head: two with the same head (`State
    /// ?s` and `State Int`) are the same effect, their parameters made one.
    /// Two that cannot be (`State String` and `State Int`) are reported, as
    /// an operation is told apart by its name and not by its effect's
    /// parameters, so whichever handler is nearer would answer both.
    pub(super) fn one_of_each(&mut self, ctx: &Ctx, node: NodeId, row: &Rc<Value>) {
        if self.row_has_error(row) {
            return;
        }
        let labels: Vec<Rc<Value>> = self.row_parts(row).labels.into_iter().map(|(_, v)| v).collect();
        for (i, x) in labels.iter().enumerate() {
            let Some(h) = self.effect_head(x) else { continue };
            for y in &labels[i + 1..] {
                if self.effect_head(y) == Some(h) && !self.unify(ctx.lvl, x.clone(), y.clone()) {
                    let effect = match &*self.force(x.clone()) {
                        Value::Opaque(_, name, _) | Value::Rigid(_, name, _) => name.to_string(),
                        _ => "effect".to_string(),
                    };
                    let (first, second) = (self.quote(ctx.lvl, x.clone()), self.quote(ctx.lvl, y.clone()));
                    self.error(node, TypeErrorKind::EffectTwice { effect, first, second });
                    return;
                }
            }
        }
    }

    /// `effects ⊆ allowed`.  A row variable of `allowed` that is still a
    /// metavariable takes whatever is missing, which is how the row of a
    /// function passed to an effect-polymorphic one is learned; and it stays
    /// open for more (`?e := {Log | ?t}`), so that what else is passed may
    /// add to it: `compose logged addAsk` is at `{Ask, Log}`.
    pub(super) fn effects_fit(&mut self, l: Lvl, effects: Rc<Value>, allowed: Rc<Value>) -> bool {
        // a row with an error in it has been reported already
        if self.row_has_error(&effects) || self.row_has_error(&allowed) {
            return true;
        }
        let (e, a) = (self.row_parts(&effects), self.row_parts(&allowed));
        // an effect with parameters is the allowed one of the same head,
        // if there is just one (`Throw String` is the `Throw ?e` allowed):
        // a row has one of each
        let mut paired = false;
        for (k, v) in &e.labels {
            if a.labels.iter().any(|(k2, _)| k2 == k) {
                continue;
            }
            let Some(head) = self.effect_head(v) else { continue };
            let same: Vec<Rc<Value>> =
                a.labels.iter().filter(|(_, w)| self.effect_head(w) == Some(head)).map(|(_, w)| w.clone()).collect();
            if let [w] = same.as_slice() {
                if self.unify(l, v.clone(), w.clone()) {
                    paired = true;
                }
            }
        }
        let (e, a) = if paired { (self.row_parts(&effects), self.row_parts(&allowed)) } else { (e, a) };
        let missing: Vec<Rc<Value>> = e
            .labels
            .iter()
            .filter(|(k, _)| !a.labels.iter().any(|(k2, _)| k2 == k))
            .chain(e.tails.iter().filter(|(k, _)| !a.tails.iter().any(|(k2, _)| k2 == k)))
            .map(|(_, v)| v.clone())
            .collect();
        if missing.is_empty() {
            return true;
        }
        let mut flex: Vec<Rc<Value>> =
            a.tails.iter().filter(|(_, v)| matches!(**v, Value::Flex(..))).map(|(_, v)| v.clone()).collect();
        // several row variables of `allowed` still to be found are made one,
        // which is enough to take what is missing
        if flex.len() > 1 {
            let first = flex[0].clone();
            if !flex[1..].iter().all(|x| self.unify(l, x.clone(), first.clone())) {
                return false;
            }
            flex.truncate(1);
        }
        match (flex.as_slice(), missing.as_slice()) {
            ([tail], _) => {
                let tail = tail.clone();
                let open = self.sibling(&tail);
                let rest = self.row(missing.into_iter().chain(open));
                self.unify(l, tail, rest)
            }
            // What is missing is row variables still to be found, such as
            // what resuming a handler does, used inside a function (and the
            // tails that what they were solved with left open): each may be
            // what is allowed here, and no more.
            ([], _) if missing.iter().all(|m| matches!(**m, Value::Flex(..))) => {
                missing.into_iter().all(|m| self.unify(l, m, allowed.clone()))
            }
            _ => false,
        }
    }

    /// Whether a row has nothing in it: no effects, and no variable.
    pub(super) fn row_is_empty(&self, row: &Rc<Value>) -> bool {
        let parts = self.row_parts(row);
        parts.labels.is_empty() && parts.tails.is_empty()
    }

    /// A row as a message shows it: without the row variables made only to
    /// keep it open for more, which nothing has filled.
    pub(super) fn row_has_error(&self, row: &Rc<Value>) -> bool {
        let parts = self.row_parts(row);
        parts.labels.iter().chain(&parts.tails).any(|(_, v)| matches!(**v, Value::Error))
    }

    pub(super) fn shown_row(&self, row: Rc<Value>) -> Rc<Value> {
        let parts = self.row_parts(&row);
        let kept = parts.labels.into_iter().chain(parts.tails).map(|(_, v)| v).filter(|v| match &**v {
            Value::Flex(m, _) => !self.opened.iter().any(|(o, _)| o == m),
            _ => true,
        });
        self.row(kept)
    }

    /// A row, checked to be one, of either kind.
    fn check_row(&mut self, ctx: &Ctx, t: &hir::Term) -> Rc<Core> {
        self.row_part(ctx, t).0
    }

    /// An effect, a row variable or a row, in a row: whether it may hold
    /// operations resumed more than once.  One whose kind is not known yet
    /// (a row variable a signature binds for you) is taken to be `Effect`,
    /// resumed at most once, which is the default.
    fn row_part(&mut self, ctx: &Ctx, t: &hir::Term) -> (Rc<Core>, bool) {
        let effect = Rc::new(Value::LitTy(Builtin::Effect));
        let (c, ty, _) = self.infer(ctx, t);
        if matches!(*self.force(ty.clone()), Value::Flex(..)) {
            self.unify(ctx.lvl, ty, effect);
            return (c, false);
        }
        match self.row_kind(&ty) {
            Some(many) => (c, many),
            None if matches!(*self.force(ty.clone()), Value::Error) => (c, false),
            None => {
                let actual = self.quote(ctx.lvl, ty);
                self.error_in(ctx, t.id, TypeErrorKind::Mismatch { expected: Rc::new(Core::LitTy(Builtin::Effect)), actual });
                (Rc::new(Core::Error), false)
            }
        }
    }

    /// Whether a function type's codomain mentions its argument.
    pub(super) fn depends(&self, l: Lvl, cod: &Closure) -> bool {
        let body = self.apply(cod, vvar(l, "_"));
        super::matching::mentions(&self.quote(l + 1, body), 0)
    }

    /// Elaborate a term that has to be a type, and say which universe it is
    /// in.  A type whose universe is not known yet (a hole, a variable whose
    /// type is a meta) is taken to be in `Type`.  Unlike [`Self::check_type`]
    /// this keeps the usage, for the places where a type is the subject
    /// rather than a description of one: the domain and codomain of a
    /// function type being formed.
    fn infer_type(&mut self, ctx: &Ctx, t: &hir::Term) -> (Rc<Core>, VTy, Level, Usage) {
        // `()` is the unit value, and where a type is wanted, its type
        if let TermKind::Lit(Lit::Unit) = t.kind {
            let unit = Builtin::Unit;
            self.record(t.id, Rc::new(Core::Type(0)));
            return (Rc::new(Core::LitTy(unit)), Rc::new(Value::LitTy(unit)), 0, Usage::none());
        }
        let (core, ty, mut usage) = self.infer(ctx, t);
        let (core, ty) = self.insert(ctx, t.id, core, ty, &mut usage);
        let ty = self.force(ty);
        let level = match &*ty {
            Value::Type(n) => Some(*n),
            Value::Error => Some(0),
            Value::Flex(..) => self.unify(ctx.lvl, ty.clone(), Rc::new(Value::Type(0))).then_some(0),
            _ => None,
        };
        let Some(level) = level else {
            let expected = Rc::new(Core::Type(0));
            let actual = self.quote(ctx.lvl, ty);
            self.error_in(ctx, t.id, TypeErrorKind::Mismatch { expected, actual });
            return (Rc::new(Core::Error), Rc::new(Value::Error), 0, Usage::unknown());
        };
        let value = self.eval(&ctx.env, &core);
        (core, value, level, usage)
    }

    /// Check a term as a grade.  Grades are erased, so likewise.
    fn check_grade(&mut self, ctx: &Ctx, t: &hir::Term) -> ElabGrade {
        let (core, _erased) = self.check(ctx, t, grade_ty());
        let value = self.eval(&ctx.env, &core);
        (core, value)
    }

    /// The two grades of a binder, with the defaults for what is not written.
    fn binder_grades(
        &mut self,
        ctx: &Ctx,
        ann: Option<&hir::GradeAnn>,
        default: Grade,
    ) -> (ElabGrade, ElabGrade) {
        let subject = match ann {
            Some(ann) => self.check_grade(ctx, &ann.subject),
            None => constant_grade(default),
        };
        let in_type = match ann.and_then(|ann| ann.in_type.as_deref()) {
            Some(r) => self.check_grade(ctx, r),
            None => constant_grade(Grade::DEFAULT_IN_TYPE),
        };
        (subject, in_type)
    }

    /// The grade, if it is known outright (not a variable, not still a meta).
    pub(super) fn constant(&self, grade: &Rc<Value>) -> Option<Grade> {
        self.to_poly(grade.clone()).as_constant()
    }

    /// A lambda, noting for the backend how often `x` may be used.
    /// `\name -> body`, where the binder has type `dom` in `ctx` and is used
    /// `grade` times: both noted for the lowering.
    pub(super) fn lam(&self, ctx: &Ctx, name: String, grade: &Rc<Value>, dom: &Rc<Value>, body: Rc<Core>) -> Rc<Core> {
        let lam = Rc::new(Core::Lam(name, body));
        let ty = Some(self.quote(ctx.lvl, dom.clone()));
        Rc::new(Core::Runtime(Note::Binds { grade: self.constant(grade), ty }, lam))
    }

    /// `core`, at where `node` was written, if this is a program built to be
    /// debugged (see [`Note::At`]) and `core` is somewhere a step stops: a
    /// value computed at run time, of type `ty` in `lvl`, and not a function
    /// (a function's body is placed itself) or a type.
    pub(super) fn placed(&self, lvl: Lvl, node: NodeId, core: Rc<Core>, ty: &VTy) -> Rc<Core> {
        let Some(place) = self.places.as_ref().and_then(|p| p.place(node)) else { return core };
        if !self.steps_at(&core) || self.makes_type(lvl, ty) {
            return core;
        }
        at(place, core)
    }

    /// [`Self::placed`], for a call.
    fn placed_as_call(&self, lvl: Lvl, node: NodeId, core: Rc<Core>, ty: &VTy) -> Rc<Core> {
        let Some(place) = self.places.as_ref().and_then(|p| p.place(node)) else { return core };
        if !self.steps_at(&core) || self.makes_type(lvl, ty) {
            return core;
        }
        at(Rc::new(super::core::Place { call: true, ..(*place).clone() }), core)
    }

    /// The same, at where `node` was written, for the body of a function:
    /// under its leading lambdas, of what calling it with all of them gives.
    pub(super) fn placed_body(&self, lvl: Lvl, node: NodeId, core: Rc<Core>, ty: &VTy) -> Rc<Core> {
        if self.places.is_none() || self.makes_type(lvl, ty) {
            return core;
        }
        let Some(place) = self.places.as_ref().and_then(|p| p.place(node)) else { return core };
        fn go(c: &Rc<Core>, place: &Rc<super::core::Place>) -> Rc<Core> {
            match &**c {
                Core::Lam(x, body) => Rc::new(Core::Lam(x.clone(), go(body, place))),
                Core::Runtime(n @ Note::Binds { .. }, inner) if matches!(**inner, Core::Lam(..)) => Rc::new(Core::Runtime(n.clone(), go(inner, place))),
                Core::Error => c.clone(),
                _ => at(place.clone(), c.clone()),
            }
        }
        go(&core, &place)
    }

    /// A definition's right side, `rhs` of type `ty`, at where it was written
    /// (see [`Note::At`]): a function's body under its parameters; a
    /// top-level value's, or a local `let`'s, if it computes.
    fn placed_definition(&self, lvl: Lvl, b: &hir::Bind, rhs: Rc<Core>, ty: &VTy) -> Rc<Core> {
        if self.places.is_none() {
            return rhs;
        }
        let function = match &*rhs {
            Core::Lam(..) => true,
            Core::Runtime(Note::Binds { .. }, inner) => matches!(**inner, Core::Lam(..)),
            _ => false,
        };
        if function {
            return self.placed_body(lvl, body_of(&b.rhs), rhs, ty);
        }
        if !self.computes(&rhs) {
            return rhs;
        }
        // (a top-level value is shown by its body, a `let` by the whole of
        // it, `x = f y`)
        let node = if self.lets == 0 { b.rhs.id } else { b.id };
        self.placed(lvl, node, rhs, ty)
    }

    /// Whether `core` is something a step may stop at: not a function, not
    /// placed already, and not something that went wrong.
    fn steps_at(&self, core: &Rc<Core>) -> bool {
        match &**core {
            Core::Lam(..) | Core::Error | Core::Runtime(Note::Erased, _) => false,
            Core::Runtime(Note::Binds { .. }, inner) => !matches!(**inner, Core::Lam(..)),
            _ => true,
        }
    }

    /// Whether a value of type `ty` (in `lvl`) is a type, a grade or an
    /// effect, or a function that makes one: nothing a program runs.
    pub(super) fn makes_type(&self, lvl: Lvl, ty: &VTy) -> bool {
        let mut ty = ty.clone();
        for i in 0.. {
            let forced = self.force(ty.clone());
            match &*forced {
                Value::Type(_) | Value::LitTy(Builtin::Grade | Builtin::Effect) => return true,
                Value::Pi { name, cod, .. } if i < 64 => ty = self.split_comp(self.apply(cod, vvar(lvl + i, name.clone()))).0,
                Value::Comp(t, _) => ty = t.clone(),
                _ => return false,
            }
        }
        false
    }

    /// Whether `core` computes: whether it is more than a value already made
    /// (a variable, a literal, a function, a constructor of such).
    pub(super) fn computes(&self, core: &Rc<Core>) -> bool {
        !core.is_pure_value(&|u| self.ctors.contains_key(&u))
    }

    /// Something supplied `grade` times.  Zero times means it is never looked
    /// at, and the backend is told not to compute it: this is where erasure
    /// stops being a promise and becomes a fact.
    pub(super) fn argument(&self, grade: &Rc<Value>, arg: Rc<Core>) -> Rc<Core> {
        match self.erased(grade) {
            true => Rc::new(Core::Runtime(Note::Erased, arg)),
            false => arg,
        }
    }

    /// Whether an argument for a parameter of grade `grade` is erased.
    pub(super) fn erased(&self, grade: &Rc<Value>) -> bool {
        self.constant(grade).is_some_and(|g| g.is_zero())
    }

    /// Whether a type is small enough to solve meta `m` with, as far as is
    /// known.
    fn fits_meta(&self, ctx: &Ctx, m: usize, ty: &VTy) -> bool {
        let super::MetaEntry::Unsolved(info) = &self.metas[m] else { return true };
        let Some(mt) = &info.ty else { return true };
        let Value::Type(allowed) = *self.force(mt.ty.clone()) else { return true };
        self.sort_of(&mut ctx.types(), ty.clone()).is_none_or(|actual| actual <= allowed)
    }

    /// As [`Self::insert`], but only the implicit arguments: up to an auto
    /// one, or anything else.
    pub(super) fn insert_implicit(&mut self, ctx: &Ctx, node: NodeId, mut core: Rc<Core>, mut ty: VTy, usage: &mut Usage) -> (Rc<Core>, VTy) {
        // (whether a row variable was given a row beside effects)
        let mut beside = false;
        loop {
            ty = self.force(ty);
            let Value::Pi { name, icit: Icit::Implicit, grade, dom, cod, .. } = &*ty else {
                if beside {
                    self.note_rows(ctx, node, &ty);
                }
                return (core, ty);
            };
            let desc = MetaOrigin::Inferred(format!("the implicit argument {name}"));
            let arg = self.fresh_meta_with(ctx, node, desc, Some(dom.clone()));
            let arg_v = self.eval(&ctx.env, &arg);
            let (name, dom, cod) = (name.clone(), dom.clone(), cod.clone());
            self.note_linear_want(ctx, node, &name, &dom, &cod, arg_v.clone());
            beside |= self.beside(ctx, &name, &dom, &cod).is_some();
            core = Rc::new(Core::App(core, self.argument(grade, arg)));
            ty = self.given(&cod, arg_v, usage);
        }
    }

    /// What a function whose result is `cod` gives for an argument worked
    /// out for it: calling it has its effects, whoever wrote the argument
    /// (`c : {a : Type} -> a ! Abort`, at `Void`).
    fn given(&self, cod: &Closure, arg: Rc<Value>, usage: &mut Usage) -> VTy {
        let (ty, effects) = self.split_comp(self.apply(cod, arg));
        usage.add_effect(effects);
        ty
    }

    /// Whether what a binder's `cod` comes to mentions its variable where
    /// unification could find it: as an argument of a data type (`MapBy k
    /// o v`), not inside a function's application (`Container.Elem self`,
    /// which does not say what `self` is).
    fn mentioned_after(&self, ctx: &Ctx, cod: &Closure, name: &str) -> bool {
        let rest = self.quote(ctx.lvl + 1, self.apply(cod, vvar(ctx.lvl, name.to_string())));
        self.determines(&rest, 0)
    }

    fn determines(&self, c: &Core, i: usize) -> bool {
        match c {
            Core::Pi { dom, cod, .. } => self.determines(dom, i) || self.determines(cod, i + 1),
            Core::Comp(t, _) | Core::Runtime(_, t) => self.determines(t, i),
            Core::App(..) => {
                let mut args = Vec::new();
                let mut head = c;
                while let Core::App(f, a) = head {
                    args.push(a);
                    head = f;
                }
                matches!(head, Core::Opaque(u, _) if self.datas.contains_key(u))
                    && args.iter().any(|a| matches!(&***a, Core::Var(j, _) if *j == i) || self.determines(a, i))
            }
            _ => false,
        }
    }

    /// The auto arguments a type begins with, found.
    fn insert_autos(&mut self, ctx: &Ctx, node: NodeId, mut core: Rc<Core>, mut ty: VTy, usage: &mut Usage) -> (Rc<Core>, VTy) {
        loop {
            ty = self.force(ty);
            let Value::Pi { icit: Icit::Auto, grade, dom, cod, .. } = &*ty else { return (core, ty) };
            let arg = self.auto_argument_in(ctx, node, dom.clone(), false, !self.erased(grade));
            self.charge_found(ctx, node, &arg, grade, usage);
            let arg_v = self.eval(&ctx.env, &arg);
            core = Rc::new(Core::App(core, self.argument(grade, arg)));
            ty = self.given(cod, arg_v, usage);
        }
    }

    /// Apply a term to what its type asks for that was not written: a fresh
    /// meta for an implicit argument, what is found for an auto one. What
    /// doing so has the effects of is added to `usage`.
    pub(super) fn insert(&mut self, ctx: &Ctx, node: NodeId, mut core: Rc<Core>, mut ty: VTy, usage: &mut Usage) -> (Rc<Core>, VTy) {
        // (whether a row variable was given a row beside effects: what it
        // was given is to have none of them, which is seen in the rows of
        // what the type comes to, once the arguments after it are given
        // too, as `State s` of `{e : Effect} -> {s : Type} -> .. {State s
        // | e}` is)
        let mut beside = false;
        loop {
            ty = self.force(ty);
            let Value::Pi { name, icit: icit @ (Icit::Implicit | Icit::Auto), grade, dom, cod, .. } = &*ty else {
                if beside {
                    self.note_rows(ctx, node, &ty);
                }
                return (core, ty);
            };
            // an auto argument is found by search; an implicit one, worked out
            let arg = if *icit == Icit::Auto {
                let later = self.mentioned_after(ctx, cod, name);
                let arg = self.auto_argument_in(ctx, node, dom.clone(), later, !self.erased(grade));
                self.charge_found(ctx, node, &arg, grade, usage);
                arg
            } else {
                let desc = MetaOrigin::Inferred(format!("the implicit argument {name}"));
                self.fresh_meta_with(ctx, node, desc, Some(dom.clone()))
            };
            let arg_v = self.eval(&ctx.env, &arg);
            if *icit == Icit::Implicit {
                let (name, dom, cod) = (name.clone(), dom.clone(), cod.clone());
                self.note_linear_want(ctx, node, &name, &dom, &cod, arg_v.clone());
                beside |= self.beside(ctx, &name, &dom, &cod).is_some();
            }
            core = Rc::new(Core::App(core, self.argument(grade, arg)));
            ty = self.given(cod, arg_v, usage);
        }
    }

    // -----------------------------------------------------------------------
    // Usage against grades
    // -----------------------------------------------------------------------

    /// `used ⊑ allowed`, for grades that may mention variables.
    ///
    /// Monomial by monomial: since `+` and `*` are monotone, a usage fits if
    /// each of its coefficients fits the corresponding one (an absent
    /// monomial having coefficient `0`).  So `r + 1 ⊑ r + 0..1`, whatever
    /// `r` is.  When that fails and a metavariable is involved, making the
    /// two equal is tried instead, which is how `[x]`'s grade gets inferred
    /// from how `x` may be used.
    pub(super) fn grade_fits(&mut self, ctx: &Ctx, used: &Poly, allowed: Rc<Value>) -> bool {
        let used = self.renormalise(used);
        let allowed = self.to_poly(allowed);
        if allowed.as_constant() == Some(Grade::ANY) {
            return true;
        }
        let atoms = || used.terms().chain(allowed.terms()).flat_map(|(atoms, _)| atoms.iter());
        // an ill-formed grade has been reported already
        if atoms().any(|a| matches!(**a, Value::Error)) {
            return true;
        }
        let fits = used.monomials().chain(allowed.monomials()).all(|m| used.coefficient(m).fits(allowed.coefficient(m)));
        if fits {
            return true;
        }
        let flexible = atoms().any(|a| matches!(**a, Value::Flex(..)));
        flexible && self.unify(ctx.lvl, used.clone().into_value(), allowed.clone().into_value())
    }

    /// A grade for a parameter that says none, to be worked out from its
    /// uses (see [`Self::settle_grade`]).
    /// It is a constant, so its meta is applied to nothing: a type whose
    /// arrows' grades are being worked out does not depend on the
    /// parameters before them for that.
    pub(super) fn inferred_grade(&mut self, ctx: &Ctx, node: NodeId, name: &str) -> (Rc<Core>, Rc<Value>) {
        let m = self.new_meta(node, MetaOrigin::Inferred(format!("the grade of {name}")), None, Rc::new([]));
        self.inferred.insert(m, super::Inferred { args: 0, waiting: Vec::new() });
        let c = Rc::new(Core::Meta(m));
        let v = self.eval(&ctx.env, &c);
        (c, v)
    }

    /// Two alternatives' usages joined: each count the larger of the two,
    /// as [`Usage::join`] makes it; but a count that mentions a grade still
    /// being worked out is a meta of its own, standing for the join, and
    /// worked out with it. Joined coefficient by coefficient, `join(1, ?g)`
    /// would be `0..1 + 0..1 ?g`, which is `0..2` once `?g` is `1`, where
    /// the join is `1`: a parameter used in one equation and handed to the
    /// recursion in the other could never be linear.
    pub(super) fn join_usage(&mut self, node: NodeId, mut a: Usage, b: Usage) -> Usage {
        let keys: std::collections::BTreeSet<usize> = a.counts.keys().chain(b.counts.keys()).copied().collect();
        let mut theirs = b.counts;
        for k in keys {
            let p = a.counts.remove(&k).unwrap_or_default();
            let q = theirs.remove(&k).unwrap_or_default();
            let joined = if self.waits_on(&p).is_some() || self.waits_on(&q).is_some() {
                let j = self.new_meta(node, MetaOrigin::Inferred("the larger of two uses".into()), None, Rc::new([]));
                debug_assert!(self.joins.last().is_none_or(|(last, _, _)| *last < j), "joins in the order of their metas");
                self.joins.push((j, p, q));
                Poly::atom(Rc::new(Value::Flex(j, Default::default())))
            } else {
                p.join(q)
            };
            a.counts.insert(k, joined);
        }
        a.unknown |= b.unknown;
        a.effects.extend(b.effects);
        a
    }

    /// Where the join `n` is in `joins`, if it is one. Each join's meta is
    /// made fresh as it is put there, and a roll-back forgets metas and
    /// joins together, so they are in the order of their metas.
    fn join_index(&self, n: MetaVar) -> Option<usize> {
        self.joins.binary_search_by_key(&n, |(j, _, _)| *j).ok()
    }

    /// A join meta still standing for its join: what it joins.
    fn unsolved_join(&self, n: MetaVar) -> Option<(&Poly, &Poly)> {
        if !matches!(self.metas[n], MetaEntry::Unsolved(_)) {
            return None;
        }
        self.join_index(n).map(|i| (&self.joins[i].1, &self.joins[i].2))
    }

    /// The first grade still being worked out that `p` mentions, itself or
    /// in a join it mentions.
    fn waits_on(&self, p: &Poly) -> Option<MetaVar> {
        self.waits_on_in(p, &mut HashMap::new())
    }

    /// [`Self::waits_on`], with what each join met waits on kept in `known`
    /// (a join may be met many times over, in the parts of others), for as
    /// long as nothing changes.
    fn waits_on_in(&self, p: &Poly, known: &mut HashMap<MetaVar, Option<MetaVar>>) -> Option<MetaVar> {
        for (atoms, _) in p.terms() {
            for a in atoms {
                if let Some(m) = self.unsettled(a) {
                    return Some(m);
                }
                if let Value::Flex(n, _) = &*self.force(a.clone()) {
                    if let Some(m) = self.join_waits_on(*n, known) {
                        return Some(m);
                    }
                }
            }
        }
        None
    }

    /// What the join `n` waits on, if it is one still standing: the first
    /// grade still being worked out in either of its parts.
    fn join_waits_on(&self, n: MetaVar, known: &mut HashMap<MetaVar, Option<MetaVar>>) -> Option<MetaVar> {
        if let Some(m) = known.get(&n) {
            return *m;
        }
        let m = self.unsolved_join(n).and_then(|(p, q)| self.waits_on_in(p, known).or_else(|| self.waits_on_in(q, known)));
        known.insert(n, m);
        m
    }

    /// Solve each join whose parts no longer wait on anything, now that a
    /// grade is settled; one with a grade variable in it, at `[]`.
    fn solve_joins(&mut self) {
        loop {
            let mut known = HashMap::new();
            let ready: Vec<(MetaVar, Poly, Poly)> = self
                .joins
                .iter()
                .filter(|(j, p, q)| {
                    matches!(self.metas[*j], MetaEntry::Unsolved(_))
                        && self.waits_on_in(p, &mut known).is_none()
                        && self.waits_on_in(q, &mut known).is_none()
                })
                .cloned()
                .collect();
            if ready.is_empty() {
                break;
            }
            for (j, p, q) in ready {
                let none = usize::MAX;
                let g = match (self.grade_under(&p, none, Grade::ANY), self.grade_under(&q, none, Grade::ANY)) {
                    (Some(a), Some(b)) => a.join(b),
                    _ => Grade::ANY,
                };
                if let MetaEntry::Unsolved(info) = &self.metas[j] {
                    let info = info.clone();
                    let value = self.eval(&Default::default(), &Rc::new(Core::GradeLit(g)));
                    self.set_solved(j, value, info);
                }
            }
        }
        self.joins.retain(|(j, _, _)| matches!(self.metas[*j], MetaEntry::Unsolved(_)));
    }

    /// The meta of a grade still being worked out, if `g` is one.
    fn unsettled(&self, g: &Rc<Value>) -> Option<MetaVar> {
        match &*self.force(g.clone()) {
            Value::Flex(m, _) if self.inferred.contains_key(m) && matches!(self.metas[*m], MetaEntry::Unsolved(_)) => Some(*m),
            _ => None,
        }
    }

    /// Whether `used` fits `allowed`, as [`Self::grade_fits`] says; or, if
    /// `allowed` mentions a grade still being worked out (a field's, of a
    /// parameter that says none), true for now, the question kept for when
    /// that grade is settled.
    pub(super) fn fits_or_waits(
        &mut self,
        ctx: &Ctx,
        node: NodeId,
        name: &str,
        used: &Poly,
        allowed: Rc<Value>,
        field: Option<Option<String>>,
    ) -> bool {
        let poly = self.to_poly(self.force(allowed.clone()));
        if let Some(m) = self.waits_on(&poly).or_else(|| self.waits_on(used)) {
            let waiting = super::Waiting { ctx: ctx.clone(), node, name: name.to_string(), used: used.clone(), allowed, field };
            self.inferred.get_mut(&m).expect("unsettled").waiting.push(waiting);
            return true;
        }
        self.grade_fits(ctx, used, allowed)
    }

    /// Settle a parameter's grade, which said none: the tightest of `1`,
    /// `0..1` and `[]` that its uses (`used`, if known) and what waited on it
    /// allow, as an everyday grade is; never `0`, which would erase it. In
    /// trying each, the grade is that one wherever it occurs (a recursive
    /// call's argument, a field of what it matched), and any other grade
    /// still being worked out is taken at `[]`. What waited on it is then
    /// checked against it. A `()` may be used as often as wanted, whatever
    /// its grade says, so its grade stays `[]`, as is written least.
    pub(super) fn settle_grade(&mut self, m: MetaVar, used: Option<&Poly>, unit: bool) {
        let candidates = [Grade::ONE, Grade::range(Grade::ZERO, Grade::ONE).expect("0 <= 1"), Grade::ANY];
        let mut chosen = Grade::ANY;
        if let (Some(used), false) = (used, unit) {
            let waiting = self.inferred.get(&m).map_or(&[][..], |i| &i.waiting[..]);
            for c in candidates {
                // (what each join comes to, with `m` at `c`, kept from one
                // question to the next: nothing changes while they are asked)
                let mut known = HashMap::new();
                let direct = self.grade_under_in(used, m, c, &mut known).is_some_and(|u| u.fits(c));
                let mut rest = || {
                    waiting.iter().all(|w| {
                        let allowed = self.to_poly(self.force(w.allowed.clone()));
                        match (self.grade_under_in(&w.used, m, c, &mut known), self.grade_under_in(&allowed, m, c, &mut known)) {
                            (Some(u), Some(a)) => u.fits(a),
                            _ => false,
                        }
                    })
                };
                if direct && rest() {
                    chosen = c;
                    break;
                }
            }
        }
        self.settle_as(m, chosen);
    }

    /// `p`'s grade with the meta `m` taken at `c` and every other grade
    /// still being worked out at `[]`; `None` if it mentions anything else
    /// not known (a grade variable).
    fn grade_under(&self, p: &Poly, m: MetaVar, c: Grade) -> Option<Grade> {
        self.grade_under_in(p, m, c, &mut HashMap::new())
    }

    /// [`Self::grade_under`], with what each join met comes to kept in
    /// `known` (a join may be met many times over, in the parts of others),
    /// for as long as nothing changes and `m` and `c` stay the same.
    fn grade_under_in(&self, p: &Poly, m: MetaVar, c: Grade, known: &mut HashMap<MetaVar, Option<Grade>>) -> Option<Grade> {
        let p = self.renormalise(p);
        let mut total = Grade::ZERO;
        for (atoms, coefficient) in p.terms() {
            let mut product = coefficient;
            for a in atoms {
                let g = match &*self.force(a.clone()) {
                    Value::Flex(n, _) if *n == m => c,
                    Value::Flex(n, _) if self.inferred.contains_key(n) => Grade::ANY,
                    // a join still standing: worked out from its parts
                    Value::Flex(n, _) => self.join_under(*n, m, c, known)?,
                    _ => return None,
                };
                product = product * g;
            }
            total = total + product;
        }
        Some(total)
    }

    /// What the join `n` comes to, as [`Self::grade_under_in`] works it
    /// out: `None` if it is no join still standing, or a part of it is not
    /// known.
    fn join_under(&self, n: MetaVar, m: MetaVar, c: Grade, known: &mut HashMap<MetaVar, Option<Grade>>) -> Option<Grade> {
        if let Some(g) = known.get(&n) {
            return *g;
        }
        let g = self.unsolved_join(n).and_then(|(p, q)| Some(self.grade_under_in(p, m, c, known)?.join(self.grade_under_in(q, m, c, known)?)));
        known.insert(n, g);
        g
    }

    /// Solve a grade being worked out as `g`, and check what waited on it.
    fn settle_as(&mut self, m: MetaVar, g: Grade) {
        let Some(inferred) = self.inferred.remove(&m) else { return };
        if let MetaEntry::Unsolved(info) = &self.metas[m] {
            let info = info.clone();
            let body = (0..inferred.args).fold(Rc::new(Core::GradeLit(g)), |body, _| Rc::new(Core::Lam("_".into(), body)));
            let value = self.eval(&Default::default(), &body);
            self.set_solved(m, value, info);
        }
        self.solve_joins();
        for w in inferred.waiting {
            if self.fits_or_waits(&w.ctx, w.node, &w.name, &w.used, w.allowed.clone(), w.field.clone()) {
                continue;
            }
            let used = self.quote(w.ctx.lvl, w.used.into_value());
            let allowed = self.quote(w.ctx.lvl, w.allowed);
            let kind = match w.field {
                Some(whole) => TypeErrorKind::FieldUsage { name: w.name, used, allowed, whole },
                None => TypeErrorKind::UsageMismatch { name: w.name, used, allowed, in_type: false, operation: None },
            };
            self.error(w.node, kind);
        }
    }

    /// The grades being worked out that nothing settled (a parameter whose
    /// definition did not check), but those in `keep`: `[]`.
    pub(super) fn settle_rest(&mut self, keep: &HashSet<MetaVar>) {
        // in the order they were made, as front/ settles them
        let mut rest: Vec<MetaVar> = self.inferred.keys().copied().filter(|m| !keep.contains(m)).collect();
        rest.sort_unstable();
        for m in rest {
            self.settle_as(m, Grade::ANY);
        }
    }

    /// The grades written on a binder, `(x : [g] a)`, against those the type
    /// it is checked against gives it (a lambda's, the function type wanted;
    /// a handler clause's, its operation's): each must be the one given.
    /// If one disagrees, say so once, and then hold the body to what was
    /// *written*: that is what its author counted against, so it avoids a
    /// second, derivative complaint. What the body is held to is returned.
    pub(super) fn written_grades(
        &mut self,
        ctx: &Ctx,
        node: NodeId,
        x: &hir::Ident,
        ann: Option<&hir::GradeAnn>,
        grade: &Rc<Value>,
        in_type: &Rc<Value>,
    ) -> Rc<Value> {
        let mut allowed = grade.clone();
        let (ann, left_out) = self.as_written(ann);
        self.note_came_to(left_out, grade);
        self.note_written(ann, |c| c.constant(grade) == Some(Grade::ANY));
        let Some(ann) = ann else { return allowed };
        let mut written = vec![(&ann.subject, grade, true)];
        written.extend(ann.in_type.as_ref().map(|r| (r, in_type, false)));
        for (term, wanted, is_subject) in written {
            let (_, given) = self.check_grade(ctx, term);
            if self.unify(ctx.lvl, given.clone(), wanted.clone()) {
                continue;
            }
            let name = x.text.clone();
            let expected = self.quote(ctx.lvl, wanted.clone());
            let kind = TypeErrorKind::BinderGradeMismatch { name, expected, given: self.quote(ctx.lvl, given.clone()) };
            self.error(node, kind);
            if is_subject {
                allowed = given;
            }
        }
        allowed
    }

    /// The type written on a binder, `(x : a)`, against the one it is given
    /// (see [`Self::written_grades`]): they must be the same.
    pub(super) fn written_type(&mut self, ctx: &Ctx, ty_ann: &hir::Term, dom: &Rc<Value>) {
        let (_, ann_v) = self.check_type(ctx, ty_ann);
        // (one the expected type is stuck on a meta for, `Token ?s ?d`,
        // is asked again once more is known)
        if !self.unify(ctx.lvl, ann_v.clone(), dom.clone()) && !self.postpone(ctx, &ann_v, dom, ty_ann.id) {
            let expected = self.quote(ctx.lvl, dom.clone());
            let given = self.quote(ctx.lvl, ann_v);
            self.error(ty_ann.id, TypeErrorKind::BinderMismatch { expected, given });
        }
    }

    /// Leaving `x`'s binder: its uses must fit its grade.  `ctx` is the
    /// context inside the binder.
    pub(super) fn leave_binder(
        &mut self,
        ctx: &Ctx,
        node: NodeId,
        x: &hir::Ident,
        allowed: Rc<Value>,
        usage: &mut Usage,
        in_type: bool,
    ) {
        self.leave_key(ctx, node, (x.unique, &x.text), allowed, usage, in_type);
    }

    /// [`Self::leave_binder`], for a slot known by the unique its uses are
    /// charged to.
    pub(super) fn leave_key(
        &mut self,
        ctx: &Ctx,
        node: NodeId,
        (key, name): (Option<usize>, &str),
        allowed: Rc<Value>,
        usage: &mut Usage,
        in_type: bool,
    ) {
        self.leave_key_of(ctx, node, (key, name), allowed, usage, in_type, None);
    }

    /// [`Self::leave_key`], for an argument of a handler's clause, whose
    /// grade is its operation's: `operation` names it, and its parameter,
    /// for what a complaint says to do.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn leave_key_of(
        &mut self,
        ctx: &Ctx,
        node: NodeId,
        (key, name): (Option<usize>, &str),
        allowed: Rc<Value>,
        usage: &mut Usage,
        in_type: bool,
        operation: Option<(String, String)>,
    ) {
        let used = usage.take(key);
        // a value of a linear type is used at most once, whatever its
        // binder's grade (see [`linear`])
        let ty = key.and_then(|_| ctx.binders.iter().rposition(|b| b.key == key)).map(|l| ctx.slot_ty(l).clone());
        if let Some(ty) = &ty {
            // (and is not held where an operation may be resumed again)
            if !in_type && !usage.is_unknown() {
                self.note_held(ctx, node, Some(name), ty, usage);
            }
            // (a local function to be called once for a variable it holds is
            // said to be used more than once where that variable is)
            let charged = key.is_some_and(|k| self.once_charged.contains(&k));
            if !in_type && !usage.is_unknown() && !charged && self.linear_usage(ctx, node, name, ty, &used) {
                return;
            }
        }
        // `()` is the only value of its type, so there is nothing to lose by
        // dropping one: a `Unit` may be used less than its grade says
        let unit = ty.map(|t| self.force(t));
        let is_unit = matches!(unit.as_deref(), Some(Value::LitTy(Builtin::Unit)));
        // a parameter that says no grade: its grade is worked out from its
        // uses, here, and what waited on it is checked against it
        if let Some(m) = self.unsettled(&allowed) {
            let unknown = usage.is_unknown();
            self.settle_grade(m, (!unknown).then_some(&used), is_unit);
        }
        if usage.is_unknown() || self.fits_or_waits(ctx, node, name, &used, allowed.clone(), None) {
            return;
        }
        if is_unit {
            let at_most = self.to_poly(allowed.clone()).join(Poly::zero()).into_value();
            if self.grade_fits(ctx, &used, at_most) {
                return;
            }
        }
        let used = self.quote(ctx.lvl, used.into_value());
        let allowed = self.quote(ctx.lvl, allowed);
        self.error(node, TypeErrorKind::UsageMismatch { name: name.to_string(), used, allowed, in_type, operation });
    }

    // -----------------------------------------------------------------------
    // Bindings
    // -----------------------------------------------------------------------

    /// Check a definition against its signature.  The variables the
    /// signature quantifies over are in scope in the definition (the renamer
    /// saw to that), so the implicit lambdas they call for are bound to those
    /// very names, which is what lets the body's annotations mention them.
    /// The first `bound` of them it was generalised over (see
    /// [`Self::generalise`]), and does not name.
    fn check_against_sig(&mut self, ctx: &Ctx, rhs: &hir::Term, sig: &hir::Term, vsig: VTy, bound: usize) -> (Rc<Core>, Usage) {
        let vsig = self.force(vsig);
        if let (true, Value::Pi { name, icit: Icit::Implicit, grade, dom, cod, .. }) = (bound > 0, &*vsig) {
            if !names_implicit(rhs, Icit::Implicit) {
                let key = self.fresh_key();
                let beside = self.beside(ctx, name, dom, cod);
                let ctx2 = ctx.bind_keyed(key, name, dom.clone(), Some(grade.clone())).beside(beside);
                let applied = self.apply(cod, vvar(ctx.lvl, name.clone()));
                let (ty, rest) = (self.quote(ctx.lvl, dom.clone()), self.quote(ctx2.lvl, applied.clone()));
                self.generalised.insert(key, generalised_note(name, &ty, sig, &rest, bound - 1));
                let (cod_v, allowed) = self.split_comp(applied);
                let (body, mut usage) = self.check_against_sig(&ctx2, rhs, sig, cod_v, bound - 1);
                self.close_effects(&ctx2, rhs.id, &mut usage, allowed);
                self.leave_key(&ctx2, rhs.id, (Some(key), name), grade.clone(), &mut usage, false);
                return (self.lam(ctx, name.clone(), grade, dom, body), usage);
            }
        }
        // (up to one the equations name, `f {n} xs = ..`)
        if let (
            TermKind::Pi(Some(x), sig_icit @ (Icit::Implicit | Icit::Auto), _, _, sig_cod),
            Value::Pi { name, icit: Icit::Implicit | Icit::Auto, grade, dom, cod, .. },
        ) = (&sig.kind, &*vsig)
        {
            if !names_implicit(rhs, *sig_icit) {
                let beside = self.beside(ctx, name, dom, cod);
                let ctx2 = ctx.bind(Some(x), name, dom.clone()).graded(grade).beside(beside);
                // an auto binder is what a search inside may find
                let ctx2 = if *sig_icit == Icit::Auto { ctx2.auto_bound() } else { ctx2 };
                let (cod_v, allowed) = self.split_comp(self.apply(cod, vvar(ctx.lvl, name.clone())));
                let (body, mut usage) = self.check_against_sig(&ctx2, rhs, sig_cod, cod_v, 0);
                self.close_effects(&ctx2, rhs.id, &mut usage, allowed);
                self.leave_binder(&ctx2, rhs.id, x, grade.clone(), &mut usage, false);
                return (self.lam(ctx, name.clone(), grade, dom, body), usage);
            }
        }
        // equations that name an implicit argument, `f {n} xs = ..`, bind
        // it and those after it themselves: those the signature names, as
        // it names them
        if names_implicit(rhs, Icit::Implicit) || names_implicit(rhs, Icit::Auto) {
            let mut sig = sig;
            let mut names = Vec::new();
            while let TermKind::Pi(x, icit, _, _, cod) = &sig.kind {
                if let (Some(x), Icit::Implicit | Icit::Auto) = (x, icit) {
                    names.push(x.clone());
                }
                sig = cod;
            }
            self.quantified = names;
        }
        let checked = self.check(ctx, rhs, vsig);
        self.quantified.clear();
        checked
    }

    /// Check one dependency-ordered group, returning the context extended
    /// with its bindings, what it owes, and how to re-bind it in Core.
    /// What an unannotated binder's grade is where the checker is: `[]`,
    /// or `1` in a linear module.  An implicit binder's is `0` either way.
    pub(super) fn default_grade(&self) -> Grade {
        if self.linear { Grade::ONE } else { Grade::DEFAULT }
    }

    fn check_group(&mut self, ctx: &Ctx, group: &hir::BindGroup) -> (Ctx, Pending, LetWrap) {
        // in the mode of the module the group was written in
        let linear = match group {
            hir::BindGroup::NonRec(b) => b.linear,
            hir::BindGroup::Rec(bs) => bs.iter().any(|b| b.linear),
        };
        let outer = std::mem::replace(&mut self.linear, linear);
        let printing = crate::core::print_linear(linear);
        // (a top-level one checked again if a term was put off in it)
        let result = match self.lets {
            0 => self.checked_again(|c| c.check_group_in(ctx, group)),
            _ => self.check_group_in(ctx, group),
        };
        crate::core::print_linear(printing);
        self.linear = outer;
        result
    }

    /// Declare each of the package's hints by its signature, before any
    /// definition is checked: a search finds only what is in scope, and an
    /// instance may want another written after it (`instance PartialEq A`,
    /// for `data A = A B`, wanting `instance PartialEq B`), in its own module
    /// or another. One whose signature does not check here, as it mentions
    /// what is declared later (a data type that comes after a definition, a
    /// type alias), is left to be declared where it is checked; and what
    /// checking it said is forgotten, as it is said again there.
    ///
    /// A search that takes one of these before it is checked is noted (see
    /// [`TypeCheckResult::ahead`]), as a dependency the order did not see.
    pub(super) fn declare_hints_ahead(&mut self, ctx: &Ctx, m: &hir::Module) -> Ctx {
        let own = |u: &usize| (m.uniques.0..m.uniques.1).contains(u);
        let mut ctx = ctx.clone();
        for b in m.groups.iter().flat_map(hir::BindGroup::binds) {
            let (Some(u), Some(sig)) = (b.name.unique.filter(|u| own(u) && m.hints.contains(u)), &b.ty) else { continue };
            // (one with effects in its signature is no constant to declare)
            if matches!(sig.kind, TermKind::Eff(..)) {
                continue;
            }
            self.work_on(b.id, super::work::called(&b.name.text));
            let mark = self.mark();
            // (and what a signature's checking leaves besides, which a
            // search's does not)
            let (holes, goals, wants) = (self.holes.len(), self.goals.len(), self.linear_wants.len());
            let row_wants = self.row_wants.len();
            self.infer_spine = parameters(&b.rhs);
            let before = self.before_sig();
            let sig_c = self.check_type(&ctx, sig).0;
            self.infer_spine = 0;
            let signature = self.generalise(&ctx, sig, sig_c, before);
            let open = self.metas.range(mark.metas..self.metas.len()).any(|e| matches!(e, MetaEntry::Unsolved(_)));
            let spent = self.spent();
            if spent || self.errors.len() > mark.errors || open || signature.core.mentions_error() {
                self.roll_back(mark);
                self.holes.truncate(holes);
                self.goals.truncate(goals);
                self.linear_wants.truncate(wants);
                self.row_wants.truncate(row_wants);
                // (one that takes too much work is an error here, whatever
                // comes of it where it is checked)
                self.finish_work();
                continue;
            }
            ctx = self.declare_constant(&ctx, &b.name, signature.value);
            self.ahead.insert(u, true);
        }
        ctx
    }

    /// A search at `node` took the hint `u`: if it is one declared ahead, the
    /// top-level definitions being checked need it.
    pub(super) fn note_ahead(&mut self, node: NodeId, u: usize) {
        if let Some(&unchecked) = self.ahead.get(&u) {
            let users: Vec<super::HintUse> = self.top_group.iter().map(|&user| super::HintUse { user, hint: u, unchecked, node }).collect();
            self.ahead_uses.extend(users);
        }
    }

    fn check_group_in(&mut self, ctx: &Ctx, group: &hir::BindGroup) -> (Ctx, Pending, LetWrap) {
        // (what of `rec_defs` this group makes, for its overloaded names)
        let mark = self.rec_defs.len();
        // a top-level definition's own variables are what is bound from here
        if self.lets == 0 {
            self.local_from = ctx.lvl;
        }
        match group {
            hir::BindGroup::NonRec(b) => {
                let (rhs, ty, usage, declared) = match &b.ty {
                    // no signature: infer, and let the definition be transparent
                    // (its parameters' grades worked out from its body)
                    None => {
                        self.infer_spine = parameters(&b.rhs);
                        self.own_parameters(ctx.lvl, &b.rhs);
                        let (rhs, ty, usage) = self.infer(ctx, &b.rhs);
                        // (being `main` says what it takes, as a signature
                        // would, where nothing else does)
                        if self.lets == 0 && b.name.unique.is_some() && b.name.unique == self.main {
                            if let Value::Pi { icit: Icit::Explicit, dom, .. } = &*self.force(ty.clone()) {
                                if matches!(*self.force(dom.clone()), Value::Flex(..)) {
                                    self.unify(ctx.lvl, dom.clone(), Rc::new(Value::LitTy(Builtin::Unit)));
                                }
                            }
                        }
                        (rhs, ty, usage, None)
                    }
                    // `x : b ! e`: computing `x` may have the effects `e`; a
                    // signature with no row allows none
                    Some(sig) => {
                        let (sig, allowed) = match &sig.kind {
                            TermKind::Eff(ty, row) => (&**ty, self.check_row(ctx, row)),
                            _ => (sig, Rc::new(Core::Row(Vec::new(), Vec::new()))),
                        };
                        self.infer_spine = parameters(&b.rhs);
                        let before = self.before_sig();
                        let (sig_c, _) = self.check_type(ctx, sig);
                        self.infer_spine = 0;
                        let Signature { value: vsig, bound, .. } = self.generalise(ctx, sig, sig_c, before);
                        self.own_parameters(ctx.lvl, &b.rhs);
                        // a local function may hold what may be used once:
                        // then it is one to be called once, as its uses show
                        // (`linear.rs`, *Call-once functions*)
                        let local_once = self.lets > 0
                            && bound == 0
                            && matches!(b.rhs.kind, TermKind::Lam(..))
                            && matches!(&*self.force(vsig.clone()), Value::Pi { icit: Icit::Explicit, .. });
                        let before_once = std::mem::take(&mut self.arg_once);
                        self.once_ok = local_once;
                        let (rhs, usage) = self.check_against_sig(ctx, &b.rhs, sig, vsig.clone(), bound);
                        self.once_ok = false;
                        let holds = std::mem::replace(&mut self.arg_once, before_once);
                        let vsig = if local_once && holds { Rc::new(Value::Once(vsig)) } else { vsig };
                        let allowed = self.eval(&ctx.env, &allowed);
                        if let Some(effects) = self.effects_of(&usage) {
                            if !self.effects_fit(ctx.lvl, effects.clone(), allowed.clone()) {
                                let (effects, allowed) = (self.quote(ctx.lvl, effects), self.quote(ctx.lvl, allowed.clone()));
                                self.error(b.rhs.id, TypeErrorKind::EffectNotAllowed { effects, allowed });
                            }
                        }
                        (rhs, vsig, usage, Some(allowed))
                    }
                };
                let rhs = self.placed_definition(ctx.lvl, b, rhs, &ty);
                // what its overloaded names mean, once all of it is checked
                let rhs = if self.lets == 0 {
                    self.settle_deferred();
                    self.resolve_rec_defs(mark);
                    self.specialize_rec_defs(ctx, mark);
                    let rhs = self.resolve(&rhs, ctx.lvl);
                    self.specialize(ctx, &rhs, ctx.lvl)
                } else {
                    rhs
                };
                // what it left open is closed before its type is recorded,
                // which is then what it was found to be and do
                if self.lets == 0 {
                    self.settle_definition();
                }
                // A definition with effects has a value only at run time: two
                // runs need not agree, so the types must not see it.
                let does = match self.effects_of(&usage) {
                    Some(effects) => Some(effects),
                    None => declared.clone().filter(|_| self.lets == 0).filter(|d| !self.row_is_empty(d)),
                };
                // And a top-level one has them in its type, `boom : Void !
                // Abort`, for whatever uses it to have too: a pure
                // definition must not be made of one that may never have a
                // value. (What uses a local one is in the `let` that has
                // its effects already.)
                let ty = match &does {
                    Some(effects) if self.lets == 0 => {
                        let row = declared.unwrap_or_else(|| effects.clone());
                        Rc::new(Value::Comp(ty, row))
                    }
                    _ => ty,
                };
                let quoted = self.quote(ctx.lvl, ty.clone());
                self.record(b.id, quoted);
                // and nothing after it sees it with anything unknown in it
                if self.lets == 0 {
                    self.close_definition(ctx, &[], &[]);
                }
                let ty_bound = ty.clone();
                let bound = match does {
                    Some(_) => ctx.define_opaque(&b.name, ty),
                    // (its value, only if a type asks for it: a value spells
                    // out what it computes, and `h20 x` spells 2^20 stuck
                    // `+`s, and `fib 90` takes longer than anyone has)
                    None if self.lets > 0 => ctx.define_delayed(&b.name, ty, rhs.clone()),
                    None => ctx.define_later(&b.name, ty, rhs.clone()),
                };
                // a local function to be called once for a linear variable it
                // holds: that variable is charged at each of its uses (G-Let),
                // and said to be used more than once where it is, so the
                // function is not said to be too (`linear.rs`)
                if self.lets > 0 && matches!(&*self.force(ty_bound.clone()), Value::Once(_)) && self.holds_linear_variable(ctx, &usage) {
                    if let Some(key) = bound.binders.last().and_then(|b| b.key) {
                        self.once_charged.insert(key);
                    }
                }
                (bound, Pending::NonRec { unique: b.name.unique, rhs: usage }, Some((b.name.text.clone(), rhs)))
            }
            hir::BindGroup::Rec(bs) => {
                // (what was wrong before it)
                let errors = self.errors.len();
                // 1. every member of a recursive group needs a signature;
                //    without one there is nothing to check the recursive
                //    occurrences against.
                let sigs: Vec<Signature> = bs
                    .iter()
                    .map(|b| match &b.ty {
                        None => {
                            self.error(b.id, TypeErrorKind::RecursiveBindingNeedsSignature(b.name.text.clone()));
                            Signature { core: Rc::new(Core::Error), value: Rc::new(Value::Error), bound: 0 }
                        }
                        Some(sig) => {
                            self.infer_spine = parameters(&b.rhs);
                            let before = self.before_sig();
                            let sig_c = self.check_type(ctx, sig).0;
                            self.infer_spine = 0;
                            self.generalise(ctx, sig, sig_c, before)
                        }
                    })
                    .collect();
                // 2. declare all of them as opaque constants, so unification
                //    cannot unfold a recursive definition forever.
                let (mut ctx_rec, mut own) = (ctx.clone(), Vec::new());
                for (b, ty) in bs.iter().zip(&sigs) {
                    let (next, unique) = self.declare_recursive(&ctx_rec, &b.name, ty.value.clone());
                    ctx_rec = next;
                    own.push(unique);
                    // (a hint declared ahead is now being checked)
                    if self.lets == 0 {
                        if let Some(u) = b.name.unique {
                            self.ahead.entry(u).and_modify(|unchecked| *unchecked = false);
                        }
                    }
                }
                // 3. check each right-hand side against its own signature.
                let mut rhs = Usage::none();
                let mut members = Vec::new();
                // (and each as the termination check may also see it, with
                // what only its lambdas that say `! Div` do left out)
                let mut views = Vec::new();
                for ((b, ty), unique) in bs.iter().zip(&sigs).zip(&own) {
                    self.own_parameters(ctx_rec.lvl, &b.rhs);
                    let (core, usage) = match &b.ty {
                        Some(sig) => self.check_against_sig(&ctx_rec, &b.rhs, sig, ty.value.clone(), ty.bound),
                        None => self.check(&ctx_rec, &b.rhs, ty.value.clone()),
                    };
                    let core = self.placed_definition(ctx_rec.lvl, b, core, &ty.value);
                    // a constant has no effects for what uses it to have: an
                    // instance, say, whose field aborts (a function's are
                    // its type's)
                    if self.lets == 0 {
                        if let Some(effects) = self.effects_of(&usage) {
                            let effects = self.quote(ctx_rec.lvl, effects);
                            let allowed = Rc::new(Core::Row(Vec::new(), Vec::new()));
                            self.error(b.rhs.id, TypeErrorKind::EffectNotAllowed { effects, allowed });
                        }
                    }
                    if let Some(unique) = *unique {
                        let name = b.name.text.clone();
                        views.push(self.without_div_parts(&core));
                        members.push((unique, core.clone()));
                        let local = self.lets > 0;
                        self.rec_defs.push(RecDef { unique, name, lvl: ctx_rec.lvl, core, local, from: self.local_from, ty: None });
                    }
                    rhs = rhs + usage;
                }
                // what their overloaded names mean, once all of them are
                // checked
                let named = |b: &hir::Bind, ty: &Signature, u: Option<usize>| Some((u?, b.name.text.clone(), b.id, ty.value.clone()));
                let named: Vec<super::closing::Member> =
                    bs.iter().zip(&sigs).zip(&own).filter_map(|((b, ty), u)| named(b, ty, *u)).collect();
                // (whether it ends, as far as what is inside it is concerned)
                let mut sound = true;
                if self.lets == 0 {
                    self.settle_deferred();
                    self.resolve_rec_defs(mark);
                    self.specialize_rec_defs(&ctx_rec, mark);
                    members = members.into_iter().map(|(u, core)| (u, self.resolve(&core, ctx_rec.lvl))).collect();
                    members = members.into_iter().map(|(u, core)| (u, self.specialize(&ctx_rec, &core, ctx_rec.lvl))).collect();
                    views = views.into_iter().map(|v| v.map(|v| self.specialize(&ctx_rec, &self.resolve(&v, ctx_rec.lvl), ctx_rec.lvl))).collect();
                    let traits = named.iter().filter(|(_, _, _, ty)| self.instance_said(ctx_rec.lvl, ty).is_some()).map(|(u, ..)| *u);
                    let traits: HashSet<usize> = traits.collect();
                    let seen: Vec<(usize, Rc<Core>)> =
                        members.iter().zip(&views).filter(|((u, _), _)| traits.contains(u)).filter_map(|((u, _), v)| Some((*u, v.clone()?))).collect();
                    sound = self.close_definition(&ctx_rec, &named, &seen);
                    // an instance with no parameters: what of it a method
                    // call can be made into
                    for (u, core) in &members {
                        if self.hints.contains(u) {
                            self.note_instance(&ctx_rec, *u, core);
                        }
                    }
                }
                // 4. if they terminate, they may compute in types from here
                //    on; if they may not, they have to say so, unless
                //    `@terminating` says they end after all. A group it says
                //    that of is taken at its word, and not checked: it stays
                //    opaque. (Checking it normalises each body, which for
                //    `Std.Json`'s parsers, combinators unfolded into
                //    combinators, took most of the time Std took to check.)
                //    An instance that is vouched for, or derived, is checked,
                //    and nothing is said of it.
                let vouched = own.iter().all(|u| u.is_some_and(|u| self.terminating.contains(&u) && !self.hints.contains(&u)));
                // (and there is nothing to say of a group that says it may not
                // end, all of it)
                let silent = members.iter().all(|(u, core)| {
                    named.iter().any(|(v, _, _, ty)| v == u && self.declares_div(ctx_rec.lvl, ty.clone(), super::termination::arity(core)))
                });
                // (nor of one found wrong already: the program is not run,
                // and its bodies need not be what its types say)
                let wrong = self.errors.len() > errors;
                let ended = match vouched || silent || wrong {
                    true => None,
                    false if sound => Some(self.check_termination(&ctx_rec, &members)),
                    false => Some(self.ends(&ctx_rec, &members)),
                };
                // What is called only inside a lambda whose type says `!
                // Div`, or a method whose destructor's does, is called only
                // where `Div` is allowed: the group may still be seen to end
                // without it. (Not to unfold, though:
                // it is ended only as far as what calls it can tell, and
                // a type that unfolded it would go on unfolding what is
                // in that lambda for ever.)
                let viewed: Option<Vec<(usize, Rc<Core>)>> = views
                    .iter()
                    .any(Option::is_some)
                    .then(|| members.iter().zip(&views).map(|((u, core), v)| (*u, v.clone().unwrap_or_else(|| core.clone()))).collect());
                let ended = match (ended, &viewed) {
                    (Some(e), Some(viewed)) if !e.ends => Some(self.ends(&ctx_rec, viewed)),
                    (ended, _) => ended,
                };
                self.unfold_instances(&ctx_rec, &members);
                // one inside another definition with something still to be
                // found in it, which may be a call, is asked of at the end
                // of that
                let judged = !ended.as_ref().is_some_and(|e| e.ends && e.unknown);
                if let Some(e) = ended.as_ref().filter(|e| !e.ends) {
                    for (u, name, node, ty) in &named {
                        self.may_not_end(ctx_rec.lvl, (*u, name, *node), ty, &members, e.counted);
                    }
                }
                if self.lets > 0 {
                    let group = Rc::new(viewed.unwrap_or_else(|| members.clone()));
                    for (unique, name, node, ty) in named {
                        self.nested.push(super::closing::Nested { unique, name, node, ctx: ctx_rec.clone(), group: group.clone(), ty, judged });
                    }
                }
                for (b, ty) in bs.iter().zip(&sigs) {
                    let quoted = self.quote(ctx_rec.lvl, ty.value.clone());
                    self.record(b.id, quoted);
                }
                let ctx_rec = if self.lets > 0 {
                    let group: Vec<(&hir::Ident, usize)> = bs.iter().zip(&own).filter_map(|(b, u)| Some((&b.name, (*u)?))).collect();
                    self.known_by(&ctx_rec, &group, &members)
                } else {
                    ctx_rec
                };
                // (its uses are counted by its name)
                let uniques = bs.iter().map(|b| b.name.unique).collect();
                (ctx_rec, Pending::Rec { uniques, rhs }, None)
            }
        }
    }

    /// `core` as the termination check sees it, if it has a part that runs
    /// only where something says `! Div` (see [`DivPart`]): with what each
    /// such part does left out. A lambda's body runs only where it is
    /// applied, and applying it has the effect `Div`, which whatever applies
    /// it has to say, all the way out to where a signature allows it; and so
    /// does a method's, which runs only where its destructor observes the
    /// value. So a call there is made only where something says it may not
    /// end. `None` if there is no such part in it.
    pub(super) fn without_div_parts(&self, core: &Rc<Core>) -> Option<Rc<Core>> {
        let (parts, _) = &self.div_parts;
        if parts.is_empty() {
            return None;
        }
        // (each part once, as it may be shared)
        let mut any = false;
        core.each_node(&mut |c| any |= parts.contains_key(&Rc::as_ptr(c)));
        if !any {
            return None;
        }
        Some(self.emptied_div_parts(core))
    }

    fn emptied_div_parts(&self, core: &Rc<Core>) -> Rc<Core> {
        let (parts, _) = &self.div_parts;
        core.transform(0, &|c, _| match parts.get(&Rc::as_ptr(c))? {
            // (its binder kept, as how many arguments a definition takes
            // is counted by its lambdas)
            DivPart::Lambda => Some(emptied_under(c, 1)),
            DivPart::Methods(which) => {
                let mut c = c;
                let mut notes = Vec::new();
                while let Core::Runtime(note, inner) = &**c {
                    notes.push(note.clone());
                    c = inner;
                }
                let Core::Cocase(ms) = &**c else { return None };
                let ms = ms
                    .iter()
                    .map(|m| match which.iter().find(|(d, _)| *d == m.dtor) {
                        Some((_, lambdas)) => CoMethod { body: emptied_under(&m.body, *lambdas), ..m.clone() },
                        None => CoMethod { body: self.emptied_div_parts(&m.body), ..m.clone() },
                    })
                    .collect();
                let emptied = Rc::new(Core::Cocase(Rc::new(ms)));
                Some(notes.into_iter().rev().fold(emptied, |c, note| Rc::new(Core::Runtime(note, c))))
            }
        })
    }

    /// Note a part of the top-level definition being checked that runs only
    /// where something says `! Div` (see [`Checker::without_div_parts`]).
    pub(super) fn note_div_part(&mut self, c: &Rc<Core>, part: DivPart) {
        if self.div_parts.0.insert(Rc::as_ptr(c), part).is_none() {
            self.div_parts.1.push(c.clone());
        }
    }

    /// Whether a row has `Div` in it.
    pub(super) fn says_div(&self, row: &Rc<Value>) -> bool {
        self.row_parts(row).labels.iter().any(|(_, l)| matches!(**l, Value::LitTy(Builtin::Div)))
    }

    /// Whether a type says `! Div` where a call with `arity` arguments gets
    /// to, or one with more: on the function type those arguments use up
    /// last, or on one it gives. A definition by `arity` lambdas may be
    /// written with fewer parameters than its signature has arrows before
    /// its `! Div`, `step n = loop (n - 1)` at `Int -> Int -> Int ! Div`:
    /// what a call of it does is still what the signature says.
    pub(super) fn declares_div(&self, lvl: Lvl, mut ty: VTy, arity: usize) -> bool {
        if matches!(*self.force(ty.clone()), Value::Error) {
            return true;
        }
        if arity == 0 {
            return false;
        }
        let mut given = 0;
        loop {
            let forced = self.force(ty);
            let Value::Pi { name, cod, .. } = &*forced else { return false };
            let row;
            (ty, row) = self.split_comp(self.apply(cod, vvar(lvl + given, name.clone())));
            given += 1;
            if given >= arity && self.says_div(&row) {
                return true;
            }
        }
    }

    /// The groups of a `let` block: what is defined there is local.
    fn enter_let(&mut self, ctx: &Ctx, groups: &[hir::BindGroup]) -> (Ctx, Vec<Pending>, Vec<LetWrap>) {
        self.lets += 1;
        let entered = self.enter_groups(ctx, groups);
        self.lets -= 1;
        entered
    }

    pub(super) fn enter_groups(&mut self, ctx: &Ctx, groups: &[hir::BindGroup]) -> (Ctx, Vec<Pending>, Vec<LetWrap>) {
        let mut ctx = ctx.clone();
        let (mut pending, mut wraps) = (Vec::new(), Vec::new());
        for g in groups {
            // (an enclosing definition's grades are not this group's to settle)
            let outer: HashSet<MetaVar> = self.inferred.keys().copied().collect();
            if self.lets == 0 {
                self.top_group = g.binds().iter().filter_map(|b| b.name.unique).collect();
                self.div_parts = Default::default();
            }
            let check = |c: &mut Self, ctx: &Ctx, g: &hir::BindGroup| {
                let checked = c.check_group(ctx, g);
                c.settle_rest(&outer);
                // what had to wait for the rest of the definition to be known
                c.retry_postponed(false);
                checked
            };
            if let (0, Some(b)) = (self.lets, g.binds().first()) {
                self.work_on(b.id, super::work::called(&b.name.text));
            }
            let before = (self.lets == 0 && self.unwritten.is_some()).then(|| self.clone());
            let (mut next, p, w) = check(self, &ctx, g);
            // (one that took too much work is not worked out again wherever
            // it is used: it is an error there too)
            if self.lets == 0 && self.finish_work() {
                let wrong = || Rc::new(Value::Error);
                next = match g {
                    hir::BindGroup::NonRec(b) => ctx.define(&b.name, wrong(), wrong()),
                    hir::BindGroup::Rec(bs) => bs.iter().fold(ctx.clone(), |c, b| self.declare_constant(&c, &b.name, wrong())),
                };
            }
            if let Some(before) = before {
                self.judge_group(before, &ctx, g, check);
            }
            ctx = next;
            // (a top-level definition's value, by its name: what a
            // dependency's exported right-hand side names the prelude's by)
            if self.lets == 0 {
                if let hir::BindGroup::NonRec(b) = g {
                    if let Some(super::Entry::Local(level)) = b.name.unique.and_then(|u| ctx.names.get(&u)) {
                        if ctx.binders[*level].info == BinderInfo::Defined {
                            let slot = ctx.env.outer(ctx.lvl - level - 1);
                            self.globals.entry(b.name.unique.expect("found by it")).or_insert(slot);
                        }
                    }
                }
            }
            pending.push(p);
            wraps.push(w);
        }
        (ctx, pending, wraps)
    }

    /// A term of type `actual` was to have type `expected`, and they do not
    /// unify yet: keep the question for later if either is stuck on a meta
    /// applied to something (`?b Z` against `Vec Z a`), which only what is
    /// checked after it may solve.  An argument is checked before the
    /// application's result meets the type it is to have, and that result is
    /// often what says what such a meta is: in `Sigma Z Nil`, checked
    /// against `Sigma Nat (\n -> Vec n a)`, it is the result that solves
    /// `?b := \n -> Vec n a`, after `Nil` has been checked against `?b Z`.
    /// Whether the question was kept.
    pub(super) fn postpone(&mut self, ctx: &Ctx, actual: &Rc<Value>, expected: &Rc<Value>, node: NodeId) -> bool {
        let lvl = ctx.lvl;
        if !(self.stuck_within(lvl, expected, 3) || self.stuck_within(lvl, actual, 3)) {
            return false;
        }
        let told = self.generalised_in(ctx);
        self.postponed.push(super::Postponed { lvl, actual: actual.clone(), expected: expected.clone(), node, told });
        true
    }

    /// Whether a type waits on a meta, at its head or inside it, as far as
    /// `depth` constructors down: a meta applied to something, or a
    /// definition that would unfold but for one (`Elem ?c ?d`), as the
    /// domain of a function type (`Elem ?c ?d -> Bool`) or an argument of a
    /// data type (`Box c (Elem ?c ?d)`) as much as on its own.  So does a
    /// primitive given one: `So.Oh` is a `So (-1 < ?i)` once `?i` is `0`.
    pub(super) fn stuck_within(&self, lvl: Lvl, v: &Rc<Value>, depth: usize) -> bool {
        match &*self.force(v.clone()) {
            Value::Flex(_, spine) => !spine.is_empty(),
            Value::Prim(_, args) => args.iter().any(|a| matches!(&*self.force(a.clone()), Value::Flex(..)) || self.stuck_within(lvl, a, depth)),
            Value::Opaque(u, _, sp) => {
                self.blocked(v)
                    || (depth > 0
                        && self.datas.contains_key(u)
                        && sp.iter().any(|e| matches!(e, Elim::App(a) if self.stuck_within(lvl, a, depth - 1))))
            }
            Value::Pi { name, dom, cod, .. } if depth > 0 => {
                self.stuck_within(lvl, dom, depth - 1) || self.stuck_within(lvl + 1, &self.apply(cod, vvar(lvl, name.clone())), depth - 1)
            }
            Value::Comp(t, _) if depth > 0 => self.stuck_within(lvl, t, depth - 1),
            _ => false,
        }
    }

    /// Ask the postponed questions again, until none can be answered; with
    /// `last`, what is still unanswered is a mismatch.
    pub(super) fn retry_postponed(&mut self, last: bool) {
        loop {
            let waiting = std::mem::take(&mut self.postponed);
            let before = waiting.len();
            for p in waiting {
                if !self.subtype(p.lvl, p.actual.clone(), p.expected.clone()) {
                    self.postponed.push(p);
                }
            }
            if self.postponed.len() == before {
                break;
            }
        }
        if last {
            for p in std::mem::take(&mut self.postponed) {
                let expected = self.quote(p.lvl, p.expected);
                let actual = self.quote(p.lvl, p.actual);
                self.error_told(&p.told, p.lvl, p.node, TypeErrorKind::Mismatch { expected, actual });
            }
        }
    }

    /// The type `ty` of the body of the `let` at `nid`, checked in `ctx`,
    /// where the `let` is, of `outer` variables: it may not mention what
    /// only has a value at run time.
    fn leave_type(&mut self, ctx: &Ctx, outer: Lvl, nid: NodeId, ty: VTy) -> VTy {
        let quoted = self.quote(ctx.lvl, ty.clone());
        let opaque = |k: &Lvl| ctx.binders[*k].info == BinderInfo::Opaque && mentions(&quoted, ctx.lvl - k - 1);
        let Some(k) = (outer..ctx.lvl).find(opaque) else { return ty };
        self.error(nid, TypeErrorKind::EffectfulLetEscapes(ctx.slot_name(k).clone()));
        Rc::new(Value::Error)
    }

    /// Leaving the `let` at `nid` for the context it is in, of `outer`
    /// variables: what all of it uses, and does, from its body's `usage` and
    /// its definitions', each of which sees those before it.
    fn leave_let(&mut self, ctx: &Ctx, outer: Lvl, nid: NodeId, usage: Usage, pending: Vec<Pending>) -> Usage {
        self.linear_lets(ctx, outer, nid, &usage, &pending);
        let mut usage = Self::leave_groups(usage, pending);
        self.leave_effects(ctx, outer, nid, LET, &mut usage);
        usage
    }

    /// Charge each definition's right-hand side for the uses its scope made
    /// of it: `let y = e in body` uses what `e` uses once per use of `y`.  A
    /// recursive group can call itself any number of times, so if it is used
    /// at all, whatever it captures is used without restriction.
    pub(super) fn leave_groups(usage: Usage, pending: Vec<Pending>) -> Usage {
        pending.into_iter().rev().fold(usage, |mut usage, p| match p {
            Pending::NonRec { unique, rhs } => {
                let mut n = usage.take(unique);
                // A right-hand side that calls something is run, once,
                // whether its value is used or not: `let u = writeOutput s in ..`
                // uses `s`.
                if rhs.calls() {
                    if let Some(g) = n.as_constant() {
                        n = Poly::constant(g.at_least_once());
                    }
                }
                usage + rhs.scale(&n)
            }
            Pending::Rec { uniques, mut rhs } => {
                let mut used = false;
                for u in uniques {
                    used |= !usage.take(u).is_zero();
                    rhs.take(u);
                }
                usage + rhs.scale(&Poly::constant(if used { Grade::ANY } else { Grade::ZERO }))
            }
        })
    }

    pub(super) fn wrap_lets(body: Rc<Core>, wraps: Vec<LetWrap>) -> Rc<Core> {
        wraps.into_iter().rev().flatten().fold(body, |acc, (name, rhs)| Rc::new(Core::Let(name, rhs, acc)))
    }

    // -----------------------------------------------------------------------
    // Inference
    // -----------------------------------------------------------------------

    /// Synthesise the type of a term, elaborating it to Core on the way.
    /// Implicit arguments are *not* inserted at the end, so a bare `id` keeps
    /// its implicit binders; the places that need a function or a particular type
    /// insert them.
    pub(super) fn infer(&mut self, ctx: &Ctx, t: &hir::Term) -> (Rc<Core>, VTy, Usage) {
        // (the function of an application is no call of its own)
        let head = std::mem::take(&mut self.in_head);
        let once_here = std::mem::take(&mut self.once_here);
        // `a ++ b`: what is said of it from here, for a hint if it joins lists
        let joining = joins_strings(t).then(|| self.errors.len());
        // headed by a name with several meanings: the one that fits
        if let Some(elaborated) = self.overloaded(ctx, t, None) {
            return self.placed_call(ctx, t, head, elaborated);
        }
        let nid = t.id;
        let err = || (Rc::new(Core::Error), Rc::new(Value::Error), Usage::unknown());
        let universe = |n: Level| Rc::new(Value::Type(n));
        // only a signature's own arrows are its spine, not a type inside one
        let spine = std::mem::replace(&mut self.infer_spine, 0);
        let result: (Rc<Core>, VTy, Usage) = match &t.kind {
            TermKind::Type => (Rc::new(Core::Type(0)), universe(1), Usage::none()),
            // `Type n` is `Type` applied to a level, which is how it parses.
            // (`Type [r]`, the modality on `Type`, is handled with the other
            // modalities below.)
            TermKind::App(f, n) if matches!(f.kind, TermKind::Type) && !matches!(n.kind, TermKind::BoxIntro(_)) => {
                let level = match &n.kind {
                    TermKind::Lit(Lit::Int(n)) => Level::try_from(*n).ok().filter(|n| *n < Level::MAX),
                    _ => None,
                };
                match level {
                    Some(level) => (Rc::new(Core::Type(level)), universe(level + 1), Usage::none()),
                    None => {
                        self.error(n.id, TypeErrorKind::LevelNotANumber);
                        err()
                    }
                }
            }
            TermKind::Lit(l) => {
                (Rc::new(Core::Lit(l.clone())), Rc::new(Value::LitTy(lit_builtin(l))), Usage::none())
            }
            // a hole in inference position needs a meta for its type as well
            // as for its value
            // (with nothing to say what to look for)
            TermKind::Search => {
                let ty_c = self.fresh_meta(ctx, nid, "what to look for");
                let ty = self.eval(&ctx.env, &ty_c);
                let found = self.auto_argument(ctx, nid, ty.clone());
                let mut usage = Usage::none();
                self.charge_found(ctx, nid, &found, &Poly::constant(Grade::ONE).into_value(), &mut usage);
                (found, ty, usage)
            }
            TermKind::Hole => {
                let ty_c = self.fresh_meta(ctx, nid, "the type of this hole");
                let ty = self.eval(&ctx.env, &ty_c);
                (self.elab_hole(ctx, nid, ty.clone()), ty, Usage::none())
            }
            TermKind::Goal(name) => {
                let ty_c = self.fresh_meta(ctx, nid, "the type of this goal");
                let ty = self.eval(&ctx.env, &ty_c);
                (self.elab_goal(ctx, nid, name, ty.clone()), ty, Usage::unknown())
            }
            TermKind::Var(x) => match self.meaning(nid, x) {
                x => match (x.unique, ctx.lookup(&x)) {
                // the renamer already reported this one; stay quiet
                (None, _) => err(),
                (Some(_), Some((core, ty, key))) => {
                    // a top-level definition whose computing has effects:
                    // its value is there only if that went well, so what
                    // uses it has them too
                    let (ty, effects) = self.split_comp(ty);
                    let mut usage = Usage::var(key);
                    usage.add_effect(effects);
                    (core, ty, usage)
                }
                (Some(_), None) => {
                    self.error(nid, TypeErrorKind::UnknownVariable(x.text.clone()));
                    err()
                }
                },
            },
            TermKind::Ann(e, sig) => {
                let (_, vsig) = self.check_type(ctx, sig);
                // what is applied where it is written is called that once:
                // `((handle .. : s -> a) first)` may hold what may be used
                // once (`linear.rs`, *Call-once functions*); it is a function
                // to be called once only if it does hold such a thing
                if (head || once_here) && matches!(&*self.force(vsig.clone()), Value::Pi { icit: Icit::Explicit, .. }) {
                    let before = std::mem::take(&mut self.arg_once);
                    let (e_c, usage) = self.check(ctx, e, Rc::new(Value::Once(vsig.clone())));
                    let holds = std::mem::replace(&mut self.arg_once, before);
                    let ty = if holds { Rc::new(Value::Once(vsig)) } else { vsig };
                    (e_c, ty, usage)
                } else {
                    let (e_c, usage) = self.check(ctx, e, vsig.clone());
                    (e_c, vsig, usage)
                }
            }
            TermKind::Inf => (Core::grade(Grade::INF), grade_ty(), Usage::none()),
            TermKind::Range(lo, hi) => {
                let (lo_c, lo_v) = self.check_grade(ctx, lo);
                let (hi_c, hi_v) = self.check_grade(ctx, hi);
                let ends = (self.to_poly(lo_v).as_constant(), self.to_poly(hi_v).as_constant());
                match ends {
                    (Some(lo), Some(hi)) if Grade::range(lo, hi).is_none() => {
                        self.error(nid, TypeErrorKind::EmptyRange { lo, hi });
                        err()
                    }
                    _ => (Rc::new(Core::GradeRange(lo_c, hi_c)), grade_ty(), Usage::none()),
                }
            }
            TermKind::App(f, a) => {
                // (what its spine is given, for `apply_to` to note: see
                // `linear.rs`, *Call-once functions*)
                let given_once = std::mem::take(&mut self.given_once);
                // (the head of `f x @{d}`: its auto argument is `d`)
                let given = std::mem::take(&mut self.auto_given);
                // `() [r]`: the unit *type*, since that is what can be boxed
                let (f_c, f_ty, mut f_usage) = match (&f.kind, &a.kind) {
                    (TermKind::Lit(Lit::Unit), TermKind::BoxIntro(_)) => {
                        let (c, _, _, usage) = self.infer_type(ctx, f);
                        (c, universe(0), usage)
                    }
                    _ => {
                        self.in_head = true;
                        self.infer(ctx, f)
                    }
                };
                let (f_c, f_ty) = self.insert(ctx, f.id, f_c, f_ty, &mut f_usage);
                match (&*f_ty, &a.kind) {
                    // Juxtaposing brackets to a *type* is the graded modality,
                    // `a [r]`, not an application to a promoted `r`: types
                    // are not functions, so there is nothing to confuse.
                    (Value::Type(n), TermKind::BoxIntro(grade)) => {
                        let n = *n;
                        let (grade_c, _) = self.check_grade(ctx, grade);
                        // boxing a type leaves it in the universe it was in
                        (Rc::new(Core::BoxTy(grade_c, f_c)), universe(n), f_usage)
                    }
                    // `a [r]` where nothing is known about `a` yet, as with a
                    // variable a signature binds for itself: brackets after
                    // something that could be a type make a modality, since a
                    // function is rarely applied to a promoted value
                    (Value::Flex(..), TermKind::BoxIntro(grade))
                        if self.unify(ctx.lvl, f_ty.clone(), universe(0)) =>
                    {
                        let (grade_c, _) = self.check_grade(ctx, grade);
                        (Rc::new(Core::BoxTy(grade_c, f_c)), universe(0), f_usage)
                    }
                    _ => {
                        let (core, ty, mut usage) = self.apply_to(ctx, f.id, (f_c, f_ty, f_usage), a);
                        // given what may be used once, and answering a
                        // function: it is to be called once
                        let ty = match head {
                            true => ty,
                            false => {
                                let once = std::mem::replace(&mut self.given_once, given_once)
                                    && matches!(&*self.force(ty.clone()), Value::Pi { icit: Icit::Explicit, .. });
                                if once { Rc::new(Value::Once(ty)) } else { ty }
                            }
                        };
                        // (what it was given, for an argument after it)
                        if let Some(given) = self.last_given.take() {
                            self.given_before.insert(nid, given);
                        }
                        // an auto argument after the last one given is
                        // found now: what it is for is all there
                        let (core, ty) = if given { (core, ty) } else { self.insert_autos(ctx, nid, core, ty, &mut usage) };
                        // and one waiting for its type may have it now, as
                        // Lean synthesizes an application's instances once
                        // its arguments are elaborated: so that `2 + 2` in a
                        // type computes, rather than waiting for the end of
                        // the definition
                        if !self.deferred_autos.is_empty() || !self.deferred_literals.is_empty() {
                            self.settle_autos_in(false, true);
                        }
                        (core, ty, usage)
                    }
                }
            }
            // `f {a}`: `f`'s next implicit argument is `a`, rather than one
            // worked out
            TermKind::ImplicitApp(f, a) => {
                self.in_head = true;
                let (f_c, f_ty, f_usage) = self.infer(ctx, f);
                let forced = self.force(f_ty.clone());
                match &*forced {
                    Value::Pi { icit: Icit::Implicit, .. } => self.apply_to(ctx, f.id, (f_c, f_ty, f_usage), a),
                    // `Box {Fs}`, where `Box` takes no implicit argument but
                    // an effect: the braces are a row of one effect, as they
                    // are after `!`, given as the explicit argument. (A row
                    // of more than one, `Box {Fs, Console}`, is one to the
                    // parser already.)
                    Value::Pi { icit: Icit::Explicit, dom, .. } if self.row_kind(dom).is_some() => {
                        self.apply_to(ctx, f.id, (f_c, forced.clone(), f_usage), a)
                    }
                    Value::Error => err(),
                    _ => {
                        let ty = self.quote(ctx.lvl, f_ty);
                        self.error(a.id, TypeErrorKind::NoImplicitArgument(ty));
                        err()
                    }
                }
            }
            // `f @{d}`: `f`'s next auto argument is `d`, rather than one
            // searched for; the implicit ones before it are worked out
            TermKind::AutoApp(f, a) => {
                self.auto_given = matches!(f.kind, TermKind::App(..));
                self.in_head = true;
                let (f_c, f_ty, mut f_usage) = self.infer(ctx, f);
                self.auto_given = false;
                let (f_c, f_ty) = self.insert_implicit(ctx, f.id, f_c, f_ty, &mut f_usage);
                match &*self.force(f_ty.clone()) {
                    Value::Pi { icit: Icit::Auto, .. } => self.apply_to(ctx, f.id, (f_c, f_ty, f_usage), a),
                    Value::Error => err(),
                    _ => {
                        let ty = self.quote(ctx.lvl, f_ty);
                        self.error(a.id, TypeErrorKind::NoAutoArgument(ty));
                        err()
                    }
                }
            }
            // Forming a function type uses what its domain and codomain use,
            // and the codomain must use the binder as its second grade says.
            // It lives in the larger of their two universes: a function type
            // quantifying over `Type` is not itself in `Type`, which is what
            // keeps the hierarchy from collapsing into `Type : Type`.
            TermKind::Pi(mx, icit, ann, dom, cod) => {
                let name = mx.as_ref().map_or("_", |x| x.text.as_str()).to_string();
                // an implicit argument is erased; an auto one is a value,
                // used as often as wanted
                let default = match icit {
                    Icit::Implicit => Grade::ZERO,
                    Icit::Auto => Grade::DEFAULT,
                    Icit::Explicit => self.default_grade(),
                };
                let (ann, left_out) = self.as_written(ann.as_ref());
                let ((grade, _), (in_type, in_type_v)) = self.binder_grades(ctx, ann, default);
                // a parameter of a definition that says no grade, in a module
                // that is not linear: its grade is worked out from the body
                let (dom_c, dom_v, dom_level, dom_usage) = match &dom.kind {
                    // a variable a signature mentions without binding it:
                    // its type is for unification to find, in whatever
                    // universe that turns out to be (a signature's own
                    // universe is never asked for)
                    TermKind::Omitted => {
                        let c = self.fresh_meta(ctx, dom.id, format!("the type of {name}"));
                        let v = self.eval(&ctx.env, &c);
                        (c, v, 0, Usage::none())
                    }
                    _ => self.infer_type(ctx, dom),
                };
                // (a binder of a linear type that says no grade is used
                // once, whatever the module's default: see [`linear`])
                let grade = if *icit == Icit::Explicit && ann.is_none() && self.is_linear(&dom_v) {
                    Rc::new(Core::GradeLit(Grade::ONE))
                } else if spine > 0 && *icit == Icit::Explicit && ann.is_none() && !self.linear {
                    self.inferred_grade(ctx, nid, &name).0
                } else {
                    grade
                };
                if *icit != Icit::Implicit {
                    self.note_written(ann, |c| *icit == Icit::Auto || (spine == 0 && !c.linear && !c.is_linear(&dom_v)));
                }
                if left_out.is_some() {
                    let grade = self.eval(&ctx.env, &grade);
                    self.note_came_to(left_out, &grade);
                }
                let ctx2 = ctx.bind(mx.as_ref(), &name, dom_v);
                // an auto binder is what a search in the rest of the type may
                // find: `{auto o : Ord k} -> Map k v` is `MapBy k o v`'s; and
                // so is a trait's superclass, a field of its record, in the
                // fields after it, and the record a projection reads its
                // fields off, `self` (`Elem c` in a method of a subtrait of
                // `Container`)
                let dictionary = name.starts_with("#super") || name == "self";
                let ctx2 = if *icit == Icit::Auto || dictionary { ctx2.auto_bound() } else { ctx2 };
                // the codomain goes on with the spine, one parameter fewer
                self.infer_spine = if *icit == Icit::Explicit { spine.saturating_sub(1) } else { spine };
                let (cod_c, cod_level, mut cod_usage) = match &cod.kind {
                    // `a -> b ! e`
                    TermKind::Eff(ty, row) => {
                        let (ty_c, _, level, usage) = self.infer_type(&ctx2, ty);
                        let row_c = self.check_row(&ctx2, row);
                        (Rc::new(Core::Comp(ty_c, row_c)), level, usage)
                    }
                    _ => {
                        let (c, _, level, usage) = self.infer_type(&ctx2, cod);
                        (c, level, usage)
                    }
                };
                if let Some(x) = mx {
                    self.leave_binder(&ctx2, nid, x, in_type_v, &mut cod_usage, true);
                }
                let pi = Core::Pi { name, icit: *icit, grade, in_type, dom: dom_c, cod: cod_c };
                (Rc::new(pi), universe(dom_level.max(cod_level)), dom_usage + cod_usage)
            }
            TermKind::Lam(x, ann, ty_ann, body) => {
                // (a lambda of several parameters is one function of them,
                // as a definition is: see `linear.rs`, *Call-once functions*)
                if !self.spine_lams.contains_key(&nid) {
                    self.own_parameters(ctx.lvl, t);
                }
                let name = x.text.clone();
                // with metavariables an unannotated binder is no longer a
                // dead end: invent its type and let unification discover it
                let dom = match ty_ann {
                    Some(ty_ann) => self.check_type(ctx, ty_ann).1,
                    None => {
                        let c = if core::made_up(&name) {
                            self.fresh_meta(ctx, nid, "the type of this argument")
                        } else {
                            self.fresh_meta(ctx, nid, format!("the type of the binder {name}"))
                        };
                        self.eval(&ctx.env, &c)
                    }
                };
                let (ann, left_out) = self.as_written(ann.as_ref());
                self.note_written(ann, |c| spine == 0 && !c.linear);
                if ann.is_some_and(|ann| ann.in_type.is_some()) {
                    self.error(nid, TypeErrorKind::UncheckedInTypeGrade(name.clone()));
                }
                let ((_, grade), (_, in_type)) = self.binder_grades(ctx, ann, self.default_grade());
                // a parameter of a definition with no signature, which says
                // no grade: its uses will. (Not any lambda's: one whose type
                // is inferred may then be what others must have exactly, as
                // a handler's clauses must.)
                let grade = if spine > 0 && ann.is_none() && !self.linear { self.inferred_grade(ctx, nid, &name).1 } else { grade };
                self.note_came_to(left_out, &grade);
                let ctx2 = ctx.bind(Some(x), &name, dom.clone()).graded(&grade);
                // the body goes on with the definition's parameters
                self.infer_spine = spine.saturating_sub(1);
                let (body_c, body_ty, mut usage) = self.infer(&ctx2, body);
                // (holding what may be used once, it is called once)
                let own = self.spine_lams.get(&nid).copied();
                let once = self.once_holds(ctx, &usage, own).is_some();
                // (held while the body runs, whose effects are taken next)
                self.note_held(&ctx2, nid, Some(&name), &dom, &usage);
                self.held_in(&ctx2, nid, &usage);
                // what calling it does is what its body does
                let effects = self.row(usage.take_effects().into_iter());
                if !usage.is_unknown() {
                    self.one_of_each(&ctx2, nid, &effects);
                }
                let body_ty = self.comp(body_ty, effects);
                // a row still to be found is what calling it does, whatever
                // it is called with: not one for each argument
                self.detach_rows(ctx.lvl, &dom, ctx2.lvl, body_ty.clone());
                self.leave_binder(&ctx2, nid, x, grade.clone(), &mut usage, false);
                // the codomain may mention the binder, so quote it one level
                // in and close it over the *outer* environment
                let cod = Closure { env: ctx.env.clone(), body: self.quote(ctx2.lvl, body_ty) };
                let lam = self.lam(ctx, name.clone(), &grade, &dom, body_c);
                let pi = Rc::new(Value::Pi { name, icit: Icit::Explicit, grade, in_type, dom, cod });
                let ty = if once { Rc::new(Value::Once(pi)) } else { pi };
                (lam, ty, usage)
            }
            // Promotion with nothing to say how many uses it must provide:
            // leave the grade to be found out.
            TermKind::BoxIntro(e) => {
                let grade_c = self.fresh_meta_with(ctx, nid, MetaOrigin::Inferred("the grade of this box".into()), Some(grade_ty()));
                let grade = self.eval(&ctx.env, &grade_c);
                let (e_c, e_ty, mut usage) = self.infer(ctx, e);
                // what goes in a box is a value: `[Nothing]` boxes a
                // `Maybe ?a`, its implicit argument given, not a function
                // of a type, which no box holds
                let (e_c, e_ty) = self.insert(ctx, e.id, e_c, e_ty, &mut usage);
                self.linear_box(ctx, e.id, &e_ty);
                let usage = usage.scale(&self.to_poly(grade.clone()));
                (Rc::new(Core::BoxIntro(e_c)), Rc::new(Value::BoxTy(grade, e_ty)), usage)
            }
            TermKind::LetBox(x, boxed, body) => match self.unbox(ctx, x, boxed) {
                Some((ctx2, grade, unboxed, boxed_usage)) => {
                    let (body_c, ty, mut usage) = self.infer(&ctx2, body);
                    let ty = self.leave_type(&ctx2, ctx.lvl, nid, ty);
                    self.leave_effects(&ctx2, ctx.lvl, nid, LET, &mut usage);
                    self.leave_binder(&ctx2, nid, x, grade, &mut usage, false);
                    let core = Rc::new(Core::Let(x.text.clone(), unboxed, body_c));
                    (core, ty, boxed_usage + usage)
                }
                None => err(),
            },
            TermKind::Let(groups, body) => {
                let (ctx2, pending, wraps) = self.enter_let(ctx, groups);
                let (body_c, ty, usage) = self.infer(&ctx2, body);
                let ty = self.leave_type(&ctx2, ctx.lvl, nid, ty);
                (Self::wrap_lets(body_c, wraps), ty, self.leave_let(&ctx2, ctx.lvl, nid, usage, pending))
            }
            TermKind::Case(scrutinee, clauses) => self.case_of(ctx, nid, scrutinee, clauses, None),
            // a row: effects and row variables
            TermKind::Row(labels, tail) => {
                let mut many = false;
                let mut parts = |this: &mut Self, ts: &mut dyn Iterator<Item = &hir::Term>| {
                    let mut out = Vec::new();
                    for t in ts {
                        let (c, m) = this.row_part(ctx, t);
                        many |= m;
                        out.push(c);
                    }
                    out
                };
                let labels = parts(self, &mut labels.iter());
                let tails = parts(self, &mut tail.iter().map(|t| &**t));
                let kind = if many { super::handlers::many_effect_kind() } else { Rc::new(Core::LitTy(Builtin::Effect)) };
                let row = Rc::new(Core::Row(labels, tails));
                // (one of each effect, as every row has)
                let value = self.eval(&ctx.env, &row);
                self.one_of_each(ctx, nid, &value);
                (row, self.eval(&ctx.env, &kind), Usage::none())
            }
            TermKind::Eff(..) => {
                self.error(nid, TypeErrorKind::EffectOutsideArrow);
                err()
            }
            TermKind::Handle(body, clauses) => self.handle(ctx, nid, body, clauses, None),
            TermKind::Match(clauses) => self.infer_match(ctx, nid, clauses),
            TermKind::SeqNil | TermKind::SeqCons(..) => self.infer_seq(ctx, t),
            TermKind::ArrayLit(items) => self.array_literal(ctx, t, items, None),
            TermKind::Update(subject, updates) => self.update_by_type(ctx, nid, subject, updates, None),
            TermKind::Omitted => {
                let ty_c = self.fresh_meta(ctx, nid, "the type of this");
                let ty = self.eval(&ctx.env, &ty_c);
                let c = self.fresh_meta_with(ctx, nid, MetaOrigin::Inferred("this".into()), Some(ty.clone()));
                (c, ty, Usage::none())
            }
        };
        if let Some(said) = joining {
            self.hint_join_lists(said);
        }
        let result = self.placed_call(ctx, t, head, result);
        self.recorded(ctx, nid, result)
    }

    /// `++` is the strings' alone: where one of the mismatches said since
    /// `said` is a list given it, say how lists are joined, once.
    fn hint_join_lists(&mut self, said: usize) {
        let Some(&list) = self.prelude.get("List") else { return };
        let of_list = |ty: &Rc<Core>| matches!(&**head_of(ty), Core::Opaque(d, _) if *d == list);
        let first = self.errors[said..].iter_mut().find(|e| matches!(&e.kind, TypeErrorKind::Mismatch { actual, .. } if of_list(actual)));
        if let Some(e) = first {
            e.notes.push(
                "`++` joins strings: join two lists with `append` from `Std.Collections.List` \
                 (`use Std.Collections.List as L`, then `L.append xs ys`), or a list of lists with `L.concat`"
                    .into(),
            );
        }
    }

    /// An application elaborated, at where it was written if it is a call
    /// (see [`Note::At`]): the whole of one, not the function of another,
    /// and not of a constructor or a primitive, which the lowering opens up.
    fn placed_call(&self, ctx: &Ctx, t: &hir::Term, head: bool, (core, ty, usage): (Rc<Core>, VTy, Usage)) -> (Rc<Core>, VTy, Usage) {
        if self.places.is_none() || head || !matches!(t.kind, TermKind::App(..) | TermKind::ImplicitApp(..) | TermKind::AutoApp(..)) {
            return (core, ty, usage);
        }
        let mut f = &core;
        let mut applied = false;
        while let Core::App(g, _) = &**f {
            f = g;
            applied = true;
        }
        let opened = match &**f {
            Core::Prim(_) => true,
            Core::Opaque(u, _) => self.ctors.contains_key(u),
            _ => false,
        };
        if !applied || opened {
            return (core, ty, usage);
        }
        let core = self.placed_as_call(ctx.lvl, t.id, core, &ty);
        (core, ty, usage)
    }

    /// `f a`, for an `f` already elaborated at `node`, with its implicit
    /// arguments inserted.
    pub(super) fn apply_to(
        &mut self,
        ctx: &Ctx,
        node: NodeId,
        (f_c, f_ty, f_usage): (Rc<Core>, VTy, Usage),
        a: &hir::Term,
    ) -> (Rc<Core>, VTy, Usage) {
        let err = || (Rc::new(Core::Error), Rc::new(Value::Error), Usage::unknown());
        // calling a function to be called once is calling the function, and
        // what it is not yet given all of holds it
        let f_ty = match &*self.force(f_ty.clone()) {
            Value::Once(f) => {
                self.given_once = true;
                self.force(f.clone())
            }
            _ => f_ty,
        };
        // (a thunk of a function, forced to be applied)
        let (f_c, f_ty) = match self.thunk_of(&f_ty) {
            Some(inner) => match self.forced(ctx, f_c.clone(), &inner) {
                Some(forced) => {
                    self.thunked.insert(node, false);
                    (forced, self.force(inner))
                }
                None => (f_c, f_ty),
            },
            None => (f_c, f_ty),
        };
        let param = match &*f_ty {
            Value::Pi { name, .. } => name.clone(),
            _ => String::new(),
        };
        let pi = match &*f_ty {
            Value::Pi { grade, dom, cod, .. } => Some((grade.clone(), dom.clone(), cod.clone())),
            Value::Error => return err(),
            // the head's type is not known to be a function yet: if
            // it is still flexible, force it to be one by unifying
            // with a fresh Pi
            Value::Flex(..) => {
                let dom_c = self.fresh_meta(ctx, node, "the argument type of this function");
                let dom = self.eval(&ctx.env, &dom_c);
                let ctx_arg = ctx.bind(None, "x", dom.clone());
                let cod_c = self.fresh_meta(&ctx_arg, node, "the result type of this function");
                // (what calling it does is to be found too, and is this
                // call's once it is: none, if nothing says. It is not up to
                // the argument, as nothing is known of one's value)
                let row_c = self.fresh_meta(ctx, node, "the effects of this function");
                self.opened.push((self.metas.len() - 1, ctx.bound_levels().count()));
                let row = self.eval(&ctx.env, &row_c);
                let row_c = self.quote(ctx_arg.lvl, row);
                let cod = Closure { env: ctx.env.clone(), body: Rc::new(Core::Comp(cod_c, row_c)) };
                let grade = constant_grade(Grade::DEFAULT).1;
                let pi = Rc::new(Value::Pi {
                    name: "x".into(),
                    icit: Icit::Explicit,
                    grade: grade.clone(),
                    in_type: constant_grade(Grade::DEFAULT_IN_TYPE).1,
                    dom: dom.clone(),
                    cod: cod.clone(),
                });
                self.unify(ctx.lvl, f_ty.clone(), pi).then_some((grade, dom, cod))
            }
            _ => None,
        };
        match pi {
            Some((grade, dom, cod)) => {
                // (a type a constructor is given, a record's field that is a
                // type, is used nowhere: a type has nothing at run time but
                // its descriptor, kept all the same; so an instance may give
                // its own parameter as an associated type, `Elem = a`)
                let is_type = matches!(*self.force(dom.clone()), Value::Type(_));
                // a parameter that calls what it is given at most once takes
                // a function to be called once (`linear.rs`); and one given
                // that, or a linear value, holds it in what answers a function
                let once = self.constant(&grade).is_some_and(|g| g != Grade::ZERO && g.fits(Grade::range(Grade::ZERO, Grade::ONE).expect("0 <= 1")))
                    && matches!(&*self.force(dom.clone()), Value::Pi { icit: Icit::Explicit, .. })
                    && !self.makes_types(ctx.lvl, &dom);
                if once {
                    match a.kind {
                        TermKind::Lam(..) => self.once_ok = true,
                        _ => self.accept_once = true,
                    }
                }
                self.arg_once = false;
                let (a_c, a_usage) = self.check(ctx, a, dom.clone());
                if std::mem::take(&mut self.arg_once) || self.is_linear(&dom) {
                    self.given_once = true;
                }
                // the arguments `f` was given are held while this one is
                // computed, after them: of no linear type if that may
                // resume an operation more than once (see `linear`)
                let mut given = self.given_before.remove(&node).map(|g| (*g).clone()).unwrap_or_default();
                if !a_usage.is_unknown() {
                    for (at, ty) in &given {
                        self.note_held(ctx, *at, None, ty, &a_usage);
                    }
                }
                given.push((a.id, dom.clone()));
                self.last_given = Some(Rc::new(given));
                // (its value is worked out only where something looks at it:
                // where it is a type, or the result's type depends on it. A
                // long term, a list literal of thousands, is an application
                // of `cons` to the rest of it, and evaluating that whole at
                // each made checking one quadratic in its length)
                let mut a_v = match is_type || self.depends(ctx.lvl, &cod) {
                    true => self.eval(&ctx.env, &a_c),
                    false => Rc::new(Value::Error),
                };
                self.note_linear_want(ctx, a.id, &param, &dom, &cod, a_v.clone());
                // (a row variable given a row: see `insert`)
                if self.beside(ctx, &param, &dom, &cod).is_some() {
                    let rest = self.apply(&cod, a_v.clone());
                    self.note_rows(ctx, a.id, &rest);
                }
                // A computation with effects never reaches a type: not
                // as an argument the result type mentions, and not as
                // an erased one, which is never run, so its effects
                // (not terminating, say) would never happen.
                if let Some(effects) = self.effects_of(&a_usage) {
                    let erased = self.constant(&grade) == Some(Grade::ZERO);
                    if (erased || self.depends(ctx.lvl, &cod)) && !self.effects_fit(ctx.lvl, effects.clone(), super::value::empty_row()) {
                        let effects = self.quote(ctx.lvl, effects);
                        self.error(a.id, TypeErrorKind::ImpureArgument { effects, erased });
                        // what the type would have said is unknown
                        a_v = Rc::new(Value::Error);
                    }
                }
                // the function uses its argument `grade` times, so
                // everything the argument uses is used that often;
                // and calling it has its effects
                let (result, effects) = self.split_comp(self.apply(&cod, a_v));
                // (a constructor's, a record's field)
                let built = matches!(&**head_of(&f_c), Core::Opaque(u, _) if self.ctors.contains_key(u));
                let charged = if is_type && built { Poly::constant(Grade::ZERO) } else { self.to_poly(grade.clone()) };
                let usage = f_usage + a_usage.scale(&charged) + Usage::effect(effects);
                let applied = Rc::new(Core::App(f_c, self.argument(&grade, a_c)));
                (self.projected(applied), result, usage)
            }
            None => {
                let q = self.quote(ctx.lvl, f_ty.clone());
                self.error_in(ctx, node, TypeErrorKind::NotAFunction(q));
                err()
            }
        }
    }

    /// A destructor applied to its type's parameters and to the value it
    /// observes, `D {a} e`, as the projection it is, `e.D` (docs/CODATA.md);
    /// anything else as it is.
    pub(super) fn projected(&self, c: Rc<Core>) -> Rc<Core> {
        let mut args = 0;
        let mut head = c.unplaced();
        while let Core::App(f, _) = &**head {
            args += 1;
            head = f.unplaced();
        }
        let Core::Opaque(u, name) = &**head else { return c };
        if self.dtors.get(u).is_none_or(|d| d.params + 1 != args) {
            return c;
        }
        let Core::App(_, e) = &**c.unplaced() else { return c };
        Rc::new(Core::Proj(e.clone(), *u, name.clone()))
    }

    fn recorded(&mut self, ctx: &Ctx, nid: NodeId, result: (Rc<Core>, VTy, Usage)) -> (Rc<Core>, VTy, Usage) {
        let quoted = self.quote(ctx.lvl, result.1.clone());
        self.record(nid, quoted);
        result
    }

    /// The shared half of `let [x] = boxed in ..`: elaborate the box, and
    /// extend the context with `x`, *defined* as `unbox boxed`.  Being a
    /// definition rather than an opaque binder is what lets the body's type
    /// mention `x` without it escaping its scope.
    fn unbox(
        &mut self,
        ctx: &Ctx,
        x: &hir::Ident,
        boxed: &hir::Term,
    ) -> Option<(Ctx, Rc<Value>, Rc<Core>, Usage)> {
        let (boxed_c, boxed_ty, mut boxed_usage) = self.infer(ctx, boxed);
        let (boxed_c, boxed_ty) = self.insert(ctx, boxed.id, boxed_c, boxed_ty, &mut boxed_usage);
        let parts = match &*boxed_ty {
            Value::BoxTy(grade, a) => Some((grade.clone(), a.clone())),
            Value::Error => return None,
            // not known to be a box yet (`\[x] -> ..` with no signature):
            // make it one.  The new metas take over the old one's spine, so
            // they depend on exactly what it could: metas made in *this*
            // context could mention the box itself, and then the old one —
            // made outside its binder — could not be solved with them.
            Value::Flex(m, sp) => {
                let spine = self.spine_of(*m);
                let mut part = |desc: &str| {
                    let m = self.new_meta(boxed.id, MetaOrigin::Inferred(desc.into()), None, spine.clone());
                    Rc::new(Value::Flex(m, sp.clone()))
                };
                let (grade, a) = (part("the grade of this box"), part("the type inside this box"));
                let box_ty = Rc::new(Value::BoxTy(grade.clone(), a.clone()));
                self.unify(ctx.lvl, boxed_ty.clone(), box_ty).then_some((grade, a))
            }
            _ => None,
        };
        let Some((grade, a)) = parts else {
            let q = self.quote(ctx.lvl, boxed_ty.clone());
            self.error(boxed.id, TypeErrorKind::NotABox(q));
            return None;
        };
        let unboxed = Rc::new(Core::Unbox(boxed_c));
        let ty = Some(self.quote(ctx.lvl, a.clone()));
        let unboxed = Rc::new(Core::Runtime(Note::Binds { grade: self.constant(&grade), ty }, unboxed));
        // (worked out if a type asks for it, as a `let`'s is; and as with a
        // `let`, one with effects has a value only at run time)
        let inside = match self.effects_of(&boxed_usage) {
            Some(_) => ctx.define_opaque(x, a),
            None => ctx.define_delayed(x, a, unboxed.clone()),
        };
        Some((inside, grade, unboxed, boxed_usage))
    }

    // -----------------------------------------------------------------------
    // Checking
    // -----------------------------------------------------------------------

    /// Check a term against an expected type, elaborating it to Core.
    pub(super) fn check(&mut self, ctx: &Ctx, t: &hir::Term, expected: VTy) -> (Rc<Core>, Usage) {
        let nid = t.id;
        // (a function to be called once is taken here, and only here: see
        // `apply_to`)
        let accept_once = std::mem::take(&mut self.accept_once);
        let expected = self.force(expected);
        // Working out what this term should be already failed, and was
        // reported.  There is nothing to check it against, and elaborating it
        // anyway only invents metavariables nothing can solve and piles
        // derivative errors onto the real one.
        if matches!(*expected, Value::Error) {
            return (Rc::new(Core::Error), Usage::unknown());
        }
        // headed by a name with several meanings: the one that fits (once
        // an implicit function wanted has bound its argument)
        if !matches!(&*expected, Value::Pi { icit: Icit::Implicit | Icit::Auto, .. }) {
            if let Some(elaborated) = self.overloaded(ctx, t, Some(&expected)) {
                let (core, _, usage) = self.placed_call(ctx, t, false, elaborated);
                return (core, usage);
            }
        }
        let result = match (&t.kind, &*expected) {
            // An implicit function is wanted, and the surface language has no
            // implicit lambda to be one: bind the argument here.  It has no
            // name in the term, so it cannot be used, only inferred.
            // (unless the term is equations that name it, `f {n} xs = ..`,
            // whose matching binds it: see `matching`)
            (_, Value::Pi { name, icit: icit @ (Icit::Implicit | Icit::Auto), grade, dom, cod, .. }) if !names_implicit(t, *icit) => {
                let beside = self.beside(ctx, name, dom, cod);
                let ctx2 = ctx.bind(None, name, dom.clone()).graded(grade).beside(beside);
                // an auto binder is what a search inside may find
                let ctx2 = if *icit == Icit::Auto { ctx2.auto_bound() } else { ctx2 };
                let (cod_v, allowed) = self.split_comp(self.apply(cod, vvar(ctx.lvl, name.clone())));
                let (body_c, mut usage) = self.check(&ctx2, t, cod_v);
                self.close_effects(&ctx2, nid, &mut usage, allowed);
                (self.lam(ctx, name.clone(), grade, dom, body_c), usage)
            }
            // a lambda wanted to be called at most once may hold what may be
            // used once (`linear.rs`)
            (TermKind::Lam(..), Value::Once(f)) => match &*self.force(f.clone()) {
                // (nothing known of it yet: what the lambda is, called once)
                Value::Flex(..) => {
                    let (core, ty, usage) = self.infer(ctx, t);
                    let ty = match &*self.force(ty.clone()) {
                        Value::Once(inner) => {
                            self.arg_once = true;
                            inner.clone()
                        }
                        _ => ty,
                    };
                    if self.subtype(ctx.lvl, ty.clone(), f.clone()) {
                        (core, usage)
                    } else {
                        let (expected, actual) = (self.quote(ctx.lvl, f.clone()), self.quote(ctx.lvl, ty));
                        self.error_in(ctx, nid, TypeErrorKind::Mismatch { expected, actual });
                        (Rc::new(Core::Error), usage)
                    }
                }
                _ => {
                    self.once_ok = true;
                    self.check(ctx, t, f.clone())
                }
            },
            // (and equations, a function by its clauses, as one)
            (TermKind::Match(..), Value::Once(f)) => self.check(ctx, t, f.clone()),
            // a lambda gets its binder's type and grade from the expected Pi
            (TermKind::Lam(x, ann, ty_ann, body), Value::Pi { grade: pi_grade, in_type: pi_in_type, dom, cod, .. }) => {
                let once_ok = std::mem::take(&mut self.once_ok);
                if !self.spine_lams.contains_key(&nid) {
                    self.own_parameters(ctx.lvl, t);
                }
                if let Some(ty_ann) = ty_ann {
                    self.written_type(ctx, ty_ann, dom);
                }
                let allowed = self.written_grades(ctx, nid, x, ann.as_ref(), pi_grade, pi_in_type);
                let name = x.text.clone();
                let beside = self.beside(ctx, &name, dom, cod);
                let ctx2 = ctx.bind(Some(x), &name, dom.clone()).graded(&allowed).beside(beside);
                let (cod_v, effects) = self.split_comp(self.apply(cod, vvar(ctx.lvl, name.clone())));
                // (what calling it once gives, a function too, is called once)
                if once_ok && matches!(body.kind, TermKind::Lam(..)) {
                    self.once_ok = true;
                }
                let (body_c, mut usage) = self.check(&ctx2, body, cod_v);
                // one that holds what may be used once is called once: where
                // a function that may be called again is wanted, it may not
                let own = self.spine_lams.get(&nid).copied();
                let holds = self.once_holds(ctx, &usage, own);
                if holds.is_some() && !once_ok {
                    self.error(nid, TypeErrorKind::CalledOnce { holds: holds.clone() });
                }
                // (held while the body runs, whose effects are taken next)
                self.note_held(&ctx2, nid, Some(&name), dom, &usage);
                // (whether what it does may not end, which only running it
                // with `Div` allowed does: see `without_div_parts`)
                let div = self.says_div(&effects);
                self.close_effects(&ctx2, nid, &mut usage, effects);
                let lam = self.lam(ctx, name, &allowed, dom, body_c);
                if div {
                    self.note_div_part(&lam, DivPart::Lambda);
                }
                self.leave_binder(&ctx2, nid, x, allowed, &mut usage, false);
                if holds.is_some() {
                    self.arg_once = true;
                }
                (lam, usage)
            }
            // promotion: to provide `e` `grade` times, everything `e` uses
            // must be available `grade` times over
            (TermKind::BoxIntro(e), Value::BoxTy(grade, a)) => {
                let (e_c, usage) = self.check(ctx, e, a.clone());
                self.linear_box(ctx, e.id, a);
                // a box nobody may open is never filled, so what would fill
                // it must not have effects that then never happen
                if self.constant(grade) == Some(Grade::ZERO) {
                    if let Some(effects) = self.effects_of(&usage).filter(|e| !self.effects_fit(ctx.lvl, e.clone(), super::value::empty_row())) {
                        let effects = self.quote(ctx.lvl, effects);
                        self.error(e.id, TypeErrorKind::ImpureArgument { effects, erased: true });
                    }
                }
                // a box nobody may open need not be filled
                (Rc::new(Core::BoxIntro(self.argument(grade, e_c))), usage.scale(&self.to_poly(grade.clone())))
            }
            // Where a grade is wanted, numerals and arithmetic are grades.
            // Nothing else is overloaded: a grade *variable* is an ordinary
            // variable, and gets here by the fallback.
            (TermKind::Lit(Lit::Unit), Value::Type(_)) => (Rc::new(Core::LitTy(Builtin::Unit)), Usage::none()),
            // a number is read at the type wanted (see `literals`)
            (TermKind::Lit(l), Value::LitTy(b)) if literals::reads_as(l, *b) => {
                (Rc::new(Core::Lit(self.read_number(nid, l, *b))), Usage::none())
            }
            // (a meta under binders is applied to them, `?a y`)
            (TermKind::Lit(l @ (Lit::Int(_) | Lit::Float(_))), _) if self.blocked(&expected) => {
                (self.defer_literal(ctx, nid, l, expected.clone()), Usage::none())
            }
            // at a type variable, through its instance (see `literals`)
            (TermKind::Lit(l @ (Lit::Int(_) | Lit::Float(_))), Value::Rigid(_, _, sp)) if sp.is_empty() => {
                (self.literal_through(ctx, nid, l, expected.clone()), Usage::none())
            }
            // and at a type of its own with an instance, `Nat`
            (TermKind::Lit(l @ (Lit::Int(_) | Lit::Float(_))), Value::Opaque(..)) if self.has_instance_at(ctx, literals::trait_of(l), &expected) => {
                if self.negative_count(ctx, nid, l, &expected) {
                    return (Rc::new(Core::Error), Usage::unknown());
                }
                (self.literal_through(ctx, nid, l, expected.clone()), Usage::none())
            }
            (TermKind::Lit(Lit::Int(n)), Value::LitTy(Builtin::Grade)) => match u64::try_from(*n) {
                Ok(n) => (Core::grade(Grade::exact(n)), Usage::none()),
                Err(_) if *n < 0 => {
                    self.error(nid, TypeErrorKind::NegativeNumber { number: n.to_string(), ty: "grade".into() });
                    (Rc::new(Core::Error), Usage::unknown())
                }
                Err(_) => {
                    self.error(nid, TypeErrorKind::GradeTooLarge);
                    (Rc::new(Core::Error), Usage::unknown())
                }
            },
            (TermKind::App(..), Value::LitTy(Builtin::Grade)) if arithmetic(t, &self.methods).is_some() => {
                let (op, a, b) = arithmetic(t, &self.methods).expect("guarded");
                let (a_c, _) = self.check_grade(ctx, a);
                let (b_c, _) = self.check_grade(ctx, b);
                let core = match op {
                    Prim::IntAdd => Core::GradeAdd(a_c, b_c),
                    Prim::IntMul => Core::GradeMul(a_c, b_c),
                    Prim::IntSub | Prim::IntDiv | Prim::IntMod | Prim::IntLt | Prim::IntEq | Prim::StrAppend => {
                        unreachable!("not grade arithmetic")
                    }
                };
                (Rc::new(core), Usage::none())
            }
            (TermKind::Case(scrutinee, clauses), _) => {
                let (core, _, usage) = self.case_of(ctx, nid, scrutinee, clauses, Some(expected.clone()));
                (core, usage)
            }
            (TermKind::Match(clauses), _) => self.elab_match(ctx, nid, clauses, expected.clone()),
            (TermKind::Handle(body, clauses), _) => {
                let (core, _, usage) = self.handle(ctx, nid, body, clauses, Some(expected.clone()));
                (core, usage)
            }
            // a sequence is built as the type it is expected to be, if that
            // is known yet
            (TermKind::SeqNil | TermKind::SeqCons(..), _) if !matches!(*expected, Value::Flex(..)) => {
                self.check_seq(ctx, t, expected.clone())
            }
            // an array of what is expected is made of elements checked
            // against that
            (TermKind::ArrayLit(items), _) if self.array_element(&expected).is_some() => {
                let elem = self.array_element(&expected);
                let (core, _, usage) = self.array_literal(ctx, t, items, elem);
                (core, usage)
            }
            (TermKind::Update(subject, updates), _) => {
                let (core, _, usage) = self.update_by_type(ctx, nid, subject, updates, Some(&expected));
                (core, usage)
            }
            (TermKind::Omitted, _) => {
                let origin = MetaOrigin::Inferred("this".into());
                (self.fresh_meta_with(ctx, nid, origin, Some(expected.clone())), Usage::none())
            }
            // a hole is exactly what a metavariable is for: its type is
            // whatever was expected here, so nothing needs to be inferred
            (TermKind::Hole, _) => (self.elab_hole(ctx, nid, expected.clone()), Usage::none()),
            // a goal is whatever was expected here, as a hole is; what it will
            // use is not known yet, so nothing is held to its grade over it
            (TermKind::Goal(name), _) => (self.elab_goal(ctx, nid, name, expected.clone()), Usage::unknown()),
            // what a search for something of the type expected finds
            (TermKind::Search, _) => {
                let found = self.auto_argument(ctx, nid, expected.clone());
                let mut usage = Usage::none();
                self.charge_found(ctx, nid, &found, &Poly::constant(Grade::ONE).into_value(), &mut usage);
                (found, usage)
            }
            (TermKind::LetBox(x, boxed, body), _) => match self.unbox(ctx, x, boxed) {
                Some((ctx2, grade, unboxed, boxed_usage)) => {
                    let (body_c, mut usage) = self.check(&ctx2, body, expected.clone());
                    self.leave_effects(&ctx2, ctx.lvl, nid, LET, &mut usage);
                    self.leave_binder(&ctx2, nid, x, grade, &mut usage, false);
                    (Rc::new(Core::Let(x.text.clone(), unboxed, body_c)), boxed_usage + usage)
                }
                None => (Rc::new(Core::Error), Usage::unknown()),
            },
            (TermKind::Let(groups, body), _) => {
                let (ctx2, pending, wraps) = self.enter_let(ctx, groups);
                let (body_c, usage) = self.check(&ctx2, body, expected.clone());
                (Self::wrap_lets(body_c, wraps), self.leave_let(&ctx2, ctx.lvl, nid, usage, pending))
            }
            // Everything else: infer, fill in any implicit arguments, then
            // unify.
            //
            // Unless nothing is known about the expected type yet.  Filling
            // in `id`'s implicit argument commits to using it at *some* one
            // type, and with no expected type to say which, that choice can
            // only end up unsolved: `id id` would be `id {?0} (id {?1})` with
            // nothing to determine `?1`.  So an unknown expected type takes
            // the term as it is, implicit binders and all — `?0 := {a : Type} -> a -> a`
            // — which is the most general thing it could be.  (Implicit
            // function types are ordinary types here, so that is allowed.)
            // But only if it fits: a meta that must be a type in `Type`
            // cannot be that one, which is in `Type 1`, and then the term is
            // instantiated after all.
            _ => {
                // (an ascription given where a function to be called once
                // may go may say what such a function is)
                self.once_here = accept_once && matches!(t.kind, TermKind::Ann(..));
                let (core, actual, mut usage) = self.infer(ctx, t);
                // (a meta applied to something is a type to be worked out
                // from what it is applied to, not a bare unknown)
                let (core, actual) = match &*self.force(expected.clone()) {
                    Value::Flex(m, spine) if spine.is_empty() && self.fits_meta(ctx, *m, &actual) => (core, actual),
                    _ => self.insert(ctx, nid, core, actual, &mut usage),
                };
                // a function to be called once fits where one is wanted, and so
                // does one that may be called again: what is compared is what
                // each calls (`linear.rs`, *Call-once functions*)
                let (actual_f, expected_f) = (self.force(actual.clone()), self.force(expected.clone()));
                let once = matches!(&*actual_f, Value::Once(_));
                // (where it is taken, what is compared is what it calls)
                let once_fits = accept_once || matches!(&*expected_f, Value::Once(_));
                let (actual, expected) = match (&*actual_f, &*expected_f) {
                    (Value::Once(a), Value::Once(b)) => (a.clone(), b.clone()),
                    (_, Value::Once(b)) => (actual, b.clone()),
                    (Value::Once(a), _) if accept_once => (a.clone(), expected.clone()),
                    _ => (actual, expected.clone()),
                };
                if once && !once_fits && matches!(&*self.force(expected.clone()), Value::Pi { icit: Icit::Explicit, .. }) {
                    // (a function to be called once, where it may be called again)
                    self.error_in(ctx, nid, TypeErrorKind::CalledOnce { holds: None });
                    (Rc::new(Core::Error), usage)
                } else {
                    // (put off, or forced, where the two differ by a thunk)
                    let (core, actual, usage) = self.thunked(ctx, nid, core, actual, &expected, usage);
                    if self.subtype(ctx.lvl, actual.clone(), expected.clone())
                        || (self.narrow(ctx.lvl, &actual, &expected) && self.subtype(ctx.lvl, actual.clone(), expected.clone()))
                    {
                        if once {
                            self.arg_once = true;
                        }
                        (core, usage)
                    } else if self.postpone(ctx, &actual, &expected, nid) {
                        (core, usage)
                    } else {
                        let e = self.quote(ctx.lvl, expected.clone());
                        let a = self.quote(ctx.lvl, actual);
                        self.error_in(ctx, nid, TypeErrorKind::Mismatch { expected: e, actual: a });
                        // An ill-typed term is never evaluated.  A type may ask
                        // for a definition's value, and one that fails to check
                        // may not terminate: a universe mismatch is exactly how
                        // a looping term like Girard's paradox gets stopped.
                        (Rc::new(Core::Error), usage)
                    }
                }
            }
        };
        // record the *expected* type; it is the more informative one, and it
        // overwrites whatever `infer` may have just written for this node
        let quoted = self.quote(ctx.lvl, expected);
        self.record(nid, quoted);
        result
    }
}

// ---------------------------------------------------------------------------
// Data types
// ---------------------------------------------------------------------------

impl Checker {
    /// Declare the module's data types.  All the types first and then all the
    /// constructors, so that a constructor may mention any of them.
    ///
    /// `data T (a : k) .. = C t .. | ..` declares two kinds of constant:
    ///
    /// ```text
    /// T : (a : k) -> .. -> Type
    /// C : {a : k} -> .. -> t -> .. -> T a ..
    /// ```
    ///
    /// A constructor takes the type's parameters implicitly and erased, and
    /// its fields linearly: building a value uses each part once, and taking
    /// it apart gives each part back once.  (A field to be used otherwise is
    /// a box, `List (a [])`.)
    ///
    /// `data T (a : k) .. : kind where C : ty; ..` gives the constructors'
    /// types in full instead, under the parameters: `T : (a : k) -> .. ->
    /// kind`, and `C : {a : k} -> .. -> ty`.  The kind's arguments are the
    /// type's *indices*, which each constructor can choose, and its type must
    /// end in `T`, applied to the parameters and then to indices.  Its
    /// implicit arguments come first and are erased; the rest are fields.
    ///
    /// A data type lives in `Type`, so each field must be a type in `Type`:
    /// a type with a field of type `Type` would be a set of all sets, which
    /// is a paradox.  An implicit argument may be larger only if it is
    /// *forced* — one of the indices, as the `a` of `Nil : Vec Z a` is — for
    /// then the type says what it is, and nothing is hidden in the value.
    /// And each type must be strictly positive in its own fields (see
    /// [`super::positivity`]), which is checked, of the shapes this gives,
    /// once every constructor has been elaborated and every effect's
    /// operations have.
    pub(super) fn declare_datas(&mut self, ctx: &Ctx, datas: &[hir::DataDecl]) -> (Ctx, Vec<DataShape>) {
        let pi = |name: &str, grade: Grade, icit: Icit, dom: Rc<Core>, cod: Rc<Core>| {
            Rc::new(Core::Pi {
                name: name.to_string(),
                icit,
                grade: Core::grade(grade),
                in_type: Core::grade(Grade::DEFAULT_IN_TYPE),
                dom,
                cod,
            })
        };
        let mut ctx = ctx.clone();
        let inherited = self.inherited_levels(datas);
        // the kind of each parameter, under the parameters before it, and
        // how many indices follow them
        let mut kinds: Vec<(Vec<Rc<Core>>, usize)> = Vec::new();
        for d in datas {
            self.work_on(d.id, &d.name.text);
            let mut under = ctx.clone();
            let mut ks = Vec::new();
            for (x, kind) in &d.params {
                let (k_c, k_v) = match kind {
                    Some(kind) => self.check_type(&under, kind),
                    None => (Rc::new(Core::Type(0)), Rc::new(Value::Type(0))),
                };
                self.close_type(&under, false);
                ks.push(self.known_core(under.lvl, k_c, &k_v));
                under = under.bind(Some(x), &x.text, k_v);
            }
            let (kind, indices) = match &d.kind {
                // one with a field that is a large record lives where it does
                None => match d.name.unique.and_then(|u| inherited.get(&u)) {
                    Some(&n) => {
                        self.large.insert(d.name.unique.expect("found by it"), n);
                        (Rc::new(Core::Type(n)), 0)
                    }
                    // a codata type one of whose destructors binds a type,
                    // `{a : Type} -> ..`, is as large as that: `Type 1`
                    None if d.codata && d.name.unique.is_some() && quantifies_over_types(d) => {
                        self.large.insert(d.name.unique.expect("checked"), 1);
                        (Rc::new(Core::Type(1)), 0)
                    }
                    None => (Rc::new(Core::Type(0)), 0),
                },
                Some(k) => {
                    let (k_c, k_v) = self.check_type(&under, k);
                    self.close_type(&under, false);
                    let k_c = self.known_core(under.lvl, k_c, &k_v);
                    let (indices, end) = self.telescope_end(under.lvl, k_v);
                    match &*end {
                        Value::Type(0) | Value::Error => (k_c, indices),
                        // a large data type, one with a type among its fields
                        // (a trait with an associated type): its fields may be
                        // as large as it is
                        Value::Type(n) => {
                            if let Some(u) = d.name.unique {
                                self.large.insert(u, *n);
                            }
                            (k_c, indices)
                        }
                        _ => {
                            let end = self.quote(under.lvl + indices, end);
                            self.error(k.id, TypeErrorKind::DataKindNotType(end));
                            (Rc::new(Core::Type(0)), 0)
                        }
                    }
                }
            };
            let ty = d
                .params
                .iter()
                .zip(&ks)
                .rev()
                .fold(kind, |acc, ((x, _), k)| pi(&x.text, Grade::DEFAULT, Icit::Explicit, k.clone(), acc));
            self.record(d.id, ty.clone());
            let ty = self.eval(&ctx.env, &ty);
            ctx = self.declare_constant(&ctx, &d.name, ty);
            match (d.name.unique, d.codata) {
                (Some(u), false) => {
                    self.datas.insert(u, d.ctors.iter().filter_map(|c| c.name.unique).collect());
                }
                (Some(u), true) => {
                    self.codatas.insert(u, d.ctors.iter().filter_map(|c| c.name.unique).collect());
                }
                (None, _) => {}
            }
            self.judge_declared(d.linear);
            kinds.push((ks, indices));
        }
        let mut shapes = Vec::new();
        for (d, (ks, indices)) in datas.iter().zip(&kinds) {
            self.work_on(d.id, &d.name.text);
            // the parameters again, now that the type itself is in scope
            let mut params = ctx.clone();
            for ((x, _), k) in d.params.iter().zip(ks) {
                let k_v = self.eval(&params.env, k);
                params = params.bind(Some(x), &x.text, k_v);
            }
            let mut shape = DataShape {
                unique: d.name.unique.unwrap_or(usize::MAX),
                name: d.name.text.clone(),
                params_at: ctx.lvl,
                params: d.params.len(),
                fields: Vec::new(),
            };
            let n = d.params.len();
            if d.codata {
                ctx = self.declare_dtors(ctx, d, &params, ks, *indices, &mut shape);
                self.judge_declared(d.linear);
                shapes.push(shape);
                continue;
            }
            for (tag, c) in d.ctors.iter().enumerate() {
                let declared = match &c.shape {
                    hir::CtorShape::Fields(fields) if *indices == 0 => {
                        Some(self.ctor_fields(d, &params, c, fields, &mut shape))
                    }
                    hir::CtorShape::Fields(_) => {
                        self.error(c.id, TypeErrorKind::IndexedNeedsSignatures(d.name.text.clone()));
                        None
                    }
                    hir::CtorShape::Sig(sig) => Some(self.ctor_sig(d, &params, c, sig, *indices, &mut shape)),
                };
                self.judge_declared(d.linear);
                let Some((ty, implicit, fields)) = declared else {
                    ctx = self.declare_constant(&ctx, &c.name, Rc::new(Value::Error));
                    continue;
                };
                // the parameters, implicit and erased
                let ty = d
                    .params
                    .iter()
                    .zip(ks)
                    .rev()
                    .fold(ty, |acc, ((x, _), k)| pi(&x.text, Grade::ZERO, Icit::Implicit, k.clone(), acc));
                let ty = self.eval(&ctx.env, &ty);
                // as the metas in its signature were solved
                let shown = self.quote(ctx.lvl, ty.clone());
                self.record(c.id, shown);
                ctx = self.declare_constant(&ctx, &c.name, ty);
                if let (Some(u), Some(data)) = (c.name.unique, d.name.unique) {
                    let opens = self.field_opens(&shape, c, fields);
                    let info = CtorInfo { name: c.name.text.clone(), data, tag, params: n + implicit, fields, opens, nat: false, list: false };
                    self.ctors.insert(u, info);
                }
            }
            // (known once every constructor is declared)
            if let Some((zero, succ)) = d.name.unique.and_then(|data| self.nat_zero_succ(data)) {
                for c in [zero, succ] {
                    if let Some(info) = self.ctors.get_mut(&c) {
                        info.nat = true;
                    }
                }
            }
            // (and a list's, `Nil` and `::`, the two in that order)
            let ctors: Vec<usize> = d.ctors.iter().filter_map(|c| c.name.unique).collect();
            let list = matches!(
                ctors.iter().map(|u| self.ctors.get(u).map(|i| (i.name.as_str(), i.fields))).collect::<Option<Vec<_>>>().as_deref(),
                Some([("Nil", 0), ("::", 2)])
            );
            if list {
                for c in &ctors {
                    if let Some(info) = self.ctors.get_mut(c) {
                        info.list = true;
                    }
                }
            }
            shapes.push(shape);
            self.declare_seq(d);
        }
        (ctx, shapes)
    }

    /// A codata type's destructors (docs/CODATA.md): each declared with its
    /// type, its type's parameters implicit and erased before it, and its
    /// first explicit argument the value it observes, at the parameters. What
    /// it gives after that is as a constructor's field is to its data type:
    /// no larger than the type, and with the type only strictly positively
    /// in it.
    fn declare_dtors(&mut self, mut ctx: Ctx, d: &hir::DataDecl, params: &Ctx, ks: &[Rc<Core>], indices: usize, shape: &mut DataShape) -> Ctx {
        let n = d.params.len();
        // (a later destructor's type may observe the value with an earlier
        // one, `Snd : (s : Sigma a b) -> b s.Fst`)
        let mut params = params.clone();
        if indices > 0 {
            if let Some(k) = &d.kind {
                self.error(k.id, TypeErrorKind::DataKindNotType(Rc::new(Core::Type(0))));
            }
        }
        for (index, c) in d.ctors.iter().enumerate() {
            let hir::CtorShape::Sig(sig) = &c.shape else {
                self.error(c.id, TypeErrorKind::DtorSelf { dtor: c.name.text.clone(), data: d.name.text.clone() });
                ctx = self.declare_constant(&ctx, &c.name, Rc::new(Value::Error));
                continue;
            };
            let before = self.before_sig();
            let (sig_c, _) = self.check_type(&params, sig);
            // (the value it observes is taken at `[0..1]`, not said)
            self.keep_written(sig, 1);
            let Signature { core: sig_c, value: sig_v, bound: extra } = self.generalise(&params, sig, sig_c, before);
            self.close_type(&params, true);
            let mut types = params.types();
            let fine = match &*self.force(sig_v) {
                Value::Pi { name, icit: Icit::Explicit, dom, cod, .. } if extra == 0 => {
                    let at_params = match &*self.force(dom.clone()) {
                        Value::Opaque(u, _, sp) => {
                            Some(*u) == d.name.unique
                                && sp.len() == n
                                && sp.iter().enumerate().all(|(j, e)| match e {
                                    Elim::App(a) => matches!(&*self.force(a.clone()), Value::Rigid(l, _, s) if *l == shape.params_at + j && s.is_empty()),
                                    _ => false,
                                })
                        }
                        _ => false,
                    };
                    if at_params {
                        let lvl = types.len();
                        types.push_back((name.clone(), dom.clone()));
                        let rest = self.apply(cod, vvar(lvl, name.clone()));
                        // as large as the type, at most: each argument, and
                        // what it gives
                        let mut t = rest.clone();
                        let mut inner = types.clone();
                        loop {
                            let forced = self.force(t.clone());
                            let (piece, next) = match &*forced {
                                Value::Pi { name, dom, cod, .. } => {
                                    let l = inner.len();
                                    (dom.clone(), Some((name.clone(), dom.clone(), self.apply(cod, vvar(l, name.clone())))))
                                }
                                Value::Comp(b, _) => (b.clone(), None),
                                _ => (forced.clone(), None),
                            };
                            if let Some(level) = self.sort_of(&mut inner.clone(), piece).filter(|l| *l > self.data_level(d)) {
                                self.error(sig.id, TypeErrorKind::LargeField { data: d.name.text.clone(), level });
                                break;
                            }
                            let Some((x, dom, next)) = next else { break };
                            inner.push_back((x, dom));
                            t = next;
                        }
                        shape.fields.push(Field { node: sig.id, ctor: c.name.text.clone(), part: Part::Field, lvl: lvl + 1, ty: rest });
                    }
                    at_params
                }
                Value::Error => true,
                _ => false,
            };
            if !fine {
                self.error(sig.id, TypeErrorKind::DtorSelf { dtor: c.name.text.clone(), data: d.name.text.clone() });
            }
            // the parameters, implicit and erased
            let ty = d.params.iter().zip(ks).rev().fold(sig_c, |acc, ((x, _), k)| {
                Rc::new(Core::Pi {
                    name: x.text.clone(),
                    icit: Icit::Implicit,
                    grade: Core::grade(Grade::ZERO),
                    in_type: Core::grade(Grade::DEFAULT_IN_TYPE),
                    dom: k.clone(),
                    cod: acc,
                })
            });
            let ty = if fine { self.eval(&ctx.env, &ty) } else { Rc::new(Value::Error) };
            let shown = self.quote(ctx.lvl, ty.clone());
            self.record(c.id, shown);
            ctx = self.declare_constant(&ctx, &c.name, ty.clone());
            params = params.declare_opaque(&c.name, c.name.unique.unwrap_or(usize::MAX), ty, Rc::new([]));
            if let (Some(u), Some(data), true) = (c.name.unique, d.name.unique, fine) {
                let info = super::DtorInfo { name: c.name.text.clone(), data, data_name: d.name.text.clone(), index, params: n };
                self.dtors.insert(u, info);
            }
        }
        ctx
    }

    /// Which of a constructor's `count` fields a type may read off a known
    /// instance: those that are types, and a trait's superclasses.
    fn field_opens(&self, shape: &DataShape, c: &hir::CtorDecl, count: usize) -> Vec<bool> {
        let fields: Vec<&Field> = shape.fields.iter().filter(|f| f.ctor == c.name.text && f.part == Part::Field).collect();
        let fields = &fields[fields.len().saturating_sub(count)..];
        let mut names = Vec::new();
        if let hir::CtorShape::Sig(sig) = &c.shape {
            let mut t = sig;
            while let TermKind::Pi(x, icit, _, _, cod) = &t.kind {
                if *icit == Icit::Explicit {
                    names.push(x.as_ref().map_or(String::new(), |x| x.text.clone()));
                }
                t = cod;
            }
        }
        let names = &names[names.len().saturating_sub(count)..];
        fields
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let (_, end) = self.telescope_end(f.lvl, f.ty.clone());
                matches!(*end, Value::Type(_)) || names.get(i).is_some_and(|n| n.starts_with("#super"))
            })
            .collect()
    }

    /// The universe a data type lives in: `Type`, unless its kind says more.
    /// The data types among `datas` whose kind is not written and that have
    /// a field of a large data type (a trait whose superclass has an
    /// associated type, a record holding such a trait's record): the
    /// universe each lives in, as large as the largest such field's.
    fn inherited_levels(&self, datas: &[hir::DataDecl]) -> std::collections::HashMap<usize, super::core::Level> {
        fn head(t: &hir::Term) -> Option<usize> {
            match &t.kind {
                hir::TermKind::Var(x) => x.unique,
                hir::TermKind::App(f, _) => head(f),
                _ => None,
            }
        }
        // the batch's own large ones, by their written kinds
        let written = |d: &hir::DataDecl| match d.kind.as_ref().map(|k| &k.kind) {
            Some(hir::TermKind::App(f, n)) if matches!(f.kind, hir::TermKind::Type) => match &n.kind {
                hir::TermKind::Lit(idyllic_ast::Lit::Int(n)) => usize::try_from(n.clone()).ok(),
                _ => None,
            },
            _ => None,
        };
        let mut levels: std::collections::HashMap<usize, super::core::Level> = self.large.clone();
        for d in datas {
            if let (Some(u), Some(n)) = (d.name.unique, written(d)) {
                levels.insert(u, n);
            }
        }
        let mut out = std::collections::HashMap::new();
        // (a field's type may be one of the batch's that is found large in
        // turn)
        loop {
            let mut changed = false;
            for d in datas.iter().filter(|d| d.kind.is_none()) {
                let Some(u) = d.name.unique else { continue };
                let fields = d.ctors.iter().flat_map(|c| match &c.shape {
                    hir::CtorShape::Fields(fs) => fs.iter().collect::<Vec<_>>(),
                    // (the domains of its signature)
                    hir::CtorShape::Sig(ty) => {
                        let (mut out, mut t) = (Vec::new(), ty);
                        while let hir::TermKind::Pi(_, _, _, dom, cod) = &t.kind {
                            out.push(&**dom);
                            t = cod;
                        }
                        out
                    }
                });
                let n = fields.filter_map(|f| head(f).and_then(|h| levels.get(&h).copied())).max().unwrap_or(0);
                if n > 0 && levels.get(&u).copied().unwrap_or(0) < n {
                    levels.insert(u, n);
                    out.insert(u, n);
                    changed = true;
                }
            }
            if !changed {
                return out;
            }
        }
    }

    fn data_level(&self, d: &hir::DataDecl) -> super::core::Level {
        d.name.unique.and_then(|u| self.large.get(&u).copied()).unwrap_or(0)
    }

    /// How many function types a type starts with, and what it ends in.
    fn telescope_end(&self, mut lvl: Lvl, mut ty: VTy) -> (usize, VTy) {
        let mut n = 0;
        loop {
            let forced = self.force(ty);
            let Value::Pi { name, cod, .. } = &*forced else { return (n, forced) };
            ty = self.apply(cod, vvar(lvl, name.clone()));
            lvl += 1;
            n += 1;
        }
    }

    /// `C t ..`: a constructor's type under the parameters, `t -> .. -> T a
    /// ..`, and how many implicit arguments and fields it has.
    fn ctor_fields(
        &mut self,
        d: &hir::DataDecl,
        params: &Ctx,
        c: &hir::CtorDecl,
        fields: &[hir::Term],
        shape: &mut DataShape,
    ) -> (Rc<Core>, usize, usize) {
        // each field under the parameters and the (anonymous) fields before
        // it, which is where it will sit in the type
        let mut under = params.clone();
        let mut elaborated = Vec::new();
        for f in fields {
            let (f_c, f_v, level, _not_charged) = self.infer_type(&under, f);
            if level > self.data_level(d) {
                self.error(f.id, TypeErrorKind::LargeField { data: d.name.text.clone(), level });
            }
            shape.fields.push(Field { node: f.id, ctor: c.name.text.clone(), part: Part::Field, lvl: under.lvl, ty: f_v.clone() });
            self.close_type(&under, false);
            elaborated.push(self.known_core(under.lvl, f_c, &f_v));
            under = under.bind(None, "_", f_v);
        }
        let (n, m) = (d.params.len(), elaborated.len());
        let head = Rc::new(Core::Opaque(d.name.unique.unwrap_or(usize::MAX), d.name.text.clone()));
        let result = (0..n).fold(head, |acc, j| {
            Rc::new(Core::App(acc, Rc::new(Core::Var(n + m - j - 1, d.params[j].0.text.clone()))))
        });
        let ty = elaborated.into_iter().rev().fold(result, |acc, f| {
            Rc::new(Core::Pi {
                name: "_".into(),
                icit: Icit::Explicit,
                // a field is linear, in any module: what goes into a value
                // is used once by it, which is what lets a value be built
                // of anything, a linear thing too
                grade: Core::grade(Grade::ONE),
                in_type: Core::grade(Grade::DEFAULT_IN_TYPE),
                dom: f,
                cod: acc,
            })
        });
        (ty, 0, m)
    }

    /// `C : ty`: the constructor's type under the parameters, checked to be
    /// one, and how many implicit arguments and fields it has.
    fn ctor_sig(
        &mut self,
        d: &hir::DataDecl,
        params: &Ctx,
        c: &hir::CtorDecl,
        sig: &hir::Term,
        indices: usize,
        shape: &mut DataShape,
    ) -> (Rc<Core>, usize, usize) {
        let before = self.before_sig();
        let (sig_c, _) = self.check_type(params, sig);
        self.keep_written(sig, usize::MAX);
        // the fields it gives no grade are linear, as a list of fields is
        let sig_c = linear_fields(sig, &sig_c);
        let Signature { core: sig_c, value: sig_v, bound: extra } = self.generalise(params, sig, sig_c, before);
        self.close_type(params, true);
        // the written domains, for errors about one argument (and for a
        // type it was generalised over, the signature)
        let mut nodes = vec![sig.id; extra];
        let mut t = sig;
        while let TermKind::Pi(_, _, _, dom, cod) = &t.kind {
            nodes.push(dom.id);
            t = cod;
        }
        let mut types = params.types();
        let (mut binders, mut names) = (Vec::new(), Vec::new());
        let mut ty = sig_v;
        loop {
            let forced = self.force(ty);
            let Value::Pi { name, icit, grade, dom, cod, .. } = &*forced else {
                ty = forced;
                break;
            };
            let lvl = types.len();
            binders.push((lvl, *icit, grade.clone(), dom.clone(), types.clone()));
            names.push(name.clone());
            types.push_back((name.clone(), dom.clone()));
            ty = self.apply(cod, vvar(lvl, name.clone()));
        }
        // the result: this type, at its parameters, then at any indices
        let n = d.params.len();
        let at_params = |sp: &[Elim]| {
            sp.iter().take(n).enumerate().all(|(j, e)| match e {
                Elim::App(a) => matches!(&**a, Value::Rigid(l, _, s) if *l == shape.params_at + j && s.is_empty()),
                _ => false,
            })
        };
        let forced: Vec<Lvl> = match &*ty {
            Value::Opaque(u, _, sp) if Some(*u) == d.name.unique && sp.len() == n + indices && at_params(sp) => sp[n..]
                .iter()
                .filter_map(|e| match e {
                    Elim::App(a) => match &**a {
                        Value::Rigid(l, _, s) if s.is_empty() => Some(*l),
                        _ => None,
                    },
                    _ => None,
                })
                .collect(),
            Value::Error => Vec::new(),
            _ => {
                let kind = TypeErrorKind::CtorResult { ctor: c.name.text.clone(), data: d.name.text.clone() };
                self.error(sig.id, kind);
                Vec::new()
            }
        };
        let implicit = binders.iter().take_while(|b| b.1 == Icit::Implicit).count();
        let erased = binders[..implicit].iter().all(|b| self.constant(&b.2) == Some(Grade::ZERO));
        if !erased || binders[implicit..].iter().any(|b| b.1 == Icit::Implicit) {
            self.error(sig.id, TypeErrorKind::CtorImplicit(c.name.text.clone()));
        }
        for (i, (lvl, icit, _, dom, mut types)) in binders.iter().cloned().enumerate() {
            let node = nodes.get(i).copied().unwrap_or(sig.id);
            let level = self.sort_of(&mut types, dom.clone());
            if let Some(level) = level.filter(|l| *l > self.data_level(d)) {
                if icit == Icit::Explicit || !forced.contains(&lvl) {
                    self.error(node, TypeErrorKind::LargeField { data: d.name.text.clone(), level });
                    // (one the signature was generalised over says so)
                    if i < extra {
                        let mut at = &sig_c;
                        for _ in 0..i {
                            let Core::Pi { cod, .. } = &**at else { break };
                            at = cod;
                        }
                        if let Core::Pi { name, dom, cod, .. } = &**at {
                            let note = generalised_note(name, dom, sig, cod, extra - i - 1);
                            self.errors.last_mut().expect("just made").notes.push(note);
                        }
                    }
                }
            }
            shape.fields.push(Field { node, ctor: c.name.text.clone(), part: Part::Field, lvl, ty: dom });
        }
        // a field that holds a type of the constructor's own that its result
        // does not show may be shared, where it says no grade (see
        // [`linear`](super::linear))
        let hidden = self.hidden_in(&binders.iter().map(|b| (b.0, b.3.clone())).collect::<Vec<_>>(), &ty);
        let shared: Vec<bool> = binders
            .iter()
            .map(|(_, icit, _, dom, _)| *icit == Icit::Explicit && hidden.iter().any(|&h| self.holds(dom, h, true)))
            .collect();
        let sig_c = if shared.contains(&true) {
            let mut written = vec![false; extra];
            let mut t = sig;
            while let TermKind::Pi(_, _, ann, _, cod) = &t.kind {
                written.push(ann.is_some());
                t = cod;
            }
            let shared: Vec<bool> = shared.iter().zip(written.iter().chain(std::iter::repeat(&true))).map(|(s, w)| *s && !w).collect();
            shared_fields(&sig_c, &shared)
        } else {
            sig_c
        };
        if let Some(sp) = match &*ty {
            Value::Opaque(u, _, sp) if Some(*u) == d.name.unique => Some(sp),
            _ => None,
        } {
            // (what matching on it finds out)
            for index in sp.iter().skip(n) {
                if let Elim::App(a) = index {
                    shape.fields.push(Field { node: t.id, ctor: c.name.text.clone(), part: Part::Index, lvl: types.len(), ty: a.clone() });
                }
            }
        }
        (sig_c, implicit, binders.len() - implicit)
    }
}

/// A constructor's signature, `C : a -> Vec n a -> Vec (S n) a`, with each of
/// How many explicit parameters a definition's equations take: its
/// lambdas, or its clauses' patterns. Only those of its signature's arrows
/// are its parameters, whose grades may be worked out from it; a function
/// it returns is a value, whose type is as written.
/// `core` at `place`. Where it is at the same place already, once: as a
/// step, if either is one (a function's body that is a call of a primitive,
/// `double x = x + x`, is a step all the same).
fn at(place: Rc<super::core::Place>, core: Rc<Core>) -> Rc<Core> {
    if let Core::Runtime(Note::At(here), inner) = &*core {
        if (here.file.clone(), here.start, here.end) == (place.file.clone(), place.start, place.end) {
            return match here.call && !place.call {
                true => Rc::new(Core::Runtime(Note::At(place), inner.clone())),
                false => core,
            };
        }
    }
    Rc::new(Core::Runtime(Note::At(place), core))
}

/// Whether a codata type's destructor binds a type after the value it
/// observes, `Walk : Tree -> {a : Type} -> ..`: then the type is large.
fn quantifies_over_types(d: &hir::DataDecl) -> bool {
    d.ctors.iter().any(|c| {
        let hir::CtorShape::Sig(sig) = &c.shape else { return false };
        let mut t = sig;
        let mut first = true;
        while let TermKind::Pi(_, _, _, dom, cod) = &t.kind {
            if !first && matches!(dom.kind, TermKind::Type) {
                return true;
            }
            first = false;
            t = cod;
        }
        false
    })
}

/// What of a function's right side is its body: under its lambdas, and
/// the one equation's right side if it has one.
fn body_of(rhs: &hir::Term) -> NodeId {
    let mut t = rhs;
    loop {
        match &t.kind {
            TermKind::Lam(_, _, _, body) => t = body,
            TermKind::Match(clauses) => match clauses.as_slice() {
                [hir::Clause { rhs: hir::Rhs::Plain(e), .. }] => return e.id,
                _ => return t.id,
            },
            _ => return t.id,
        }
    }
}

fn parameters(rhs: &hir::Term) -> usize {
    match &rhs.kind {
        TermKind::Lam(_, _, _, body) => 1 + parameters(body),
        TermKind::Match(clauses) => clauses.first().map_or(0, |c| super::matching::explicit_patterns(&c.pats)),
        _ => 0,
    }
}

/// its fields that says no grade linear, in any module, as a field of a
/// constructor written `C a (Vec n a)` is. Only the constructor's own
/// arrows: a field's type (`(a -> b) -> T`'s `a -> b`) keeps the module's
/// default.
fn linear_fields(sig: &hir::Term, core: &Rc<Core>) -> Rc<Core> {
    match (&sig.kind, &**core) {
        (TermKind::Pi(_, icit, ann, _, cod), Core::Pi { name, icit: i, grade, in_type, dom, cod: c }) => {
            let grade = if ann.is_none() && *icit == Icit::Explicit { Core::grade(Grade::ONE) } else { grade.clone() };
            Rc::new(Core::Pi { name: name.clone(), icit: *i, grade, in_type: in_type.clone(), dom: dom.clone(), cod: linear_fields(cod, c) })
        }
        _ => core.clone(),
    }
}

/// A constructor's signature with the fields `shared` says at the default
/// grade, `[]`, in place of `1`.
fn shared_fields(core: &Rc<Core>, shared: &[bool]) -> Rc<Core> {
    match (&**core, shared) {
        (Core::Pi { name, icit, grade, in_type, dom, cod }, [here, rest @ ..]) => {
            let grade = if *here { Core::grade(Grade::DEFAULT) } else { grade.clone() };
            Rc::new(Core::Pi { name: name.clone(), icit: *icit, grade, in_type: in_type.clone(), dom: dom.clone(), cod: shared_fields(cod, rest) })
        }
        _ => core.clone(),
    }
}

/// Where checking was before a signature was checked: how much was waiting,
/// and how many metavariables there were.
#[derive(Clone, Copy)]
pub(super) struct BeforeSig {
    postponed: usize,
    metas: usize,
}

/// A signature once it is checked: its type, as written back and as a value,
/// and how many variables it was generalised over, which come first.
#[derive(Clone)]
pub(super) struct Signature {
    pub core: Rc<Core>,
    pub value: VTy,
    pub bound: usize,
}

/// How what stands for an implicit argument is described, before its name.
pub(super) const IMPLICIT: &str = "the implicit argument ";

/// How a metavariable made with no type to say is described, if it is a type.
const TYPES: [&str; 4] = ["the type of ", "the argument type of ", "the result type of ", "what to look for"];

/// What [`Checker::leave_effects`] calls a `let`.
const LET: &str = "this";

/// Further than every level there is.
const FAR: Lvl = 1 << 32;

/// The metavariable an application is of, if it is of one.
fn meta_head(c: &Rc<Core>) -> Option<MetaVar> {
    let mut head = c;
    while let Core::App(f, _) = &**head {
        head = f;
    }
    match &**head {
        Core::Meta(m) => Some(*m),
        _ => None,
    }
}

/// The metavariables in `c`, read at `lvl`, in the order they are met, each
/// with what it is applied to: the level of each argument that is a variable.
fn applications(c: &Rc<Core>, lvl: Lvl) -> Vec<(MetaVar, Vec<Option<Lvl>>)> {
    let found = std::cell::RefCell::new(Vec::new());
    c.transform(0, &|c, d| {
        let m = meta_head(c)?;
        let (mut args, mut head) = (Vec::new(), c);
        while let Core::App(f, a) = &**head {
            args.push(a);
            head = f;
        }
        args.reverse();
        let level = |a: &&Rc<Core>| match &***a {
            Core::Var(i, _) if *i < lvl + d => Some(lvl + d - i - 1),
            _ => None,
        };
        found.borrow_mut().push((m, args.iter().map(level).collect()));
        for a in args {
            let inner = applications(a, lvl + d);
            found.borrow_mut().extend(inner);
        }
        Some(c.clone())
    });
    found.into_inner()
}

/// Whether `c`, read at `lvl`, mentions a variable bound outside it whose
/// level is one `p` picks.
fn mentions_level(c: &Rc<Core>, lvl: Lvl, p: &dyn Fn(Lvl) -> bool) -> bool {
    let found = std::cell::Cell::new(false);
    c.transform(0, &|c, d| {
        if matches!(&**c, Core::Var(i, _) if *i >= d && p(lvl + d - i - 1)) {
            found.set(true);
        }
        None
    });
    found.get()
}

/// Whether `c`, read at [`FAR`], mentions a variable bound outside it from
/// the level `outer` on, other than as what something still to be found is
/// applied to, which need not depend on it.
fn told_by(c: &Rc<Core>, outer: Lvl) -> bool {
    let known = c.transform(0, &|c, _| meta_head(c).map(|_| Rc::new(Core::Error)));
    mentions_level(&known, FAR, &|l| (outer..FAR).contains(&l))
}

/// A part of a definition that runs only where something says `! Div`
/// (see [`Checker::without_div_parts`]).
#[derive(Clone, Debug)]
pub(super) enum DivPart {
    /// a lambda whose own type says so
    Lambda,
    /// a `cocase` with methods whose destructors' types say so where they
    /// get to: each by its destructor, with how many lambdas it starts with
    Methods(Vec<(usize, usize)>),
}

/// `c` with what it does after its first `lambdas` lambdas left out: those
/// lambdas kept, with the notes on them.
fn emptied_under(c: &Rc<Core>, lambdas: usize) -> Rc<Core> {
    match &**c {
        Core::Runtime(note, inner) => Rc::new(Core::Runtime(note.clone(), emptied_under(inner, lambdas))),
        Core::Lam(x, body) if lambdas > 0 => Rc::new(Core::Lam(x.clone(), emptied_under(body, lambdas - 1))),
        _ => Rc::new(Core::Lit(Lit::Unit)),
    }
}

/// Whether a term is `a ++ b`, of the primitive that joins strings.
fn joins_strings(t: &hir::Term) -> bool {
    let TermKind::App(f, _) = &t.kind else { return false };
    let TermKind::App(op, _) = &f.kind else { return false };
    matches!(&op.kind, TermKind::Var(x) if x.unique == Some(Prim::StrAppend.unique()))
}

/// What an application is of.
pub(super) fn head_of(c: &Rc<Core>) -> &Rc<Core> {
    // (through where a call was written: see `Note::At`)
    let mut c = c.unplaced();
    while let Core::App(f, _) = &**c {
        c = f.unplaced();
    }
    c
}

/// Where two types differ, as far as both are made alike: what is there in
/// each, if it is a variable, applied or not, and how many binders in it is.
/// What is still to be found differs from nothing.
fn differences(a: &Rc<Core>, b: &Rc<Core>, out: &mut Vec<(Rc<Core>, usize)>) {
    fn go(a: &Rc<Core>, b: &Rc<Core>, d: usize, out: &mut Vec<(Rc<Core>, usize)>) {
        if meta_head(a).is_some() || meta_head(b).is_some() {
            return;
        }
        match (&**a, &**b) {
            (Core::Pi { dom: a1, cod: a2, .. }, Core::Pi { dom: b1, cod: b2, .. }) => {
                go(a1, b1, d, out);
                go(a2, b2, d + 1, out);
            }
            (Core::Lam(_, a), Core::Lam(_, b)) => go(a, b, d + 1, out),
            (Core::BoxTy(_, a), Core::BoxTy(_, b)) | (Core::Comp(a, _), Core::Comp(b, _)) | (Core::Runtime(_, a), Core::Runtime(_, b)) => go(a, b, d, out),
            (Core::App(f, x), Core::App(g, y)) if head_of(a) == head_of(b) => {
                go(f, g, d, out);
                go(x, y, d, out);
            }
            _ if a == b => {}
            _ => {
                let variables = [a, b].into_iter().map(head_of).filter(|c| matches!(&***c, Core::Var(..)));
                out.extend(variables.map(|c| (c.clone(), d)));
            }
        }
    }
    go(a, b, 0, out);
}

/// Whether `c` can be written as a program has it: nothing in it is still to
/// be found, is an error or has no name.
pub(super) fn writable(c: &Rc<Core>) -> bool {
    let cannot = std::cell::Cell::new(false);
    c.transform(0, &|c, _| {
        if matches!(&**c, Core::Meta(_) | Core::Error) || matches!(&**c, Core::Var(_, x) if x == "_") {
            cannot.set(true);
        }
        cannot.get().then(|| c.clone())
    });
    !cannot.get()
}

/// Whether there is something still to be found in `c`.
pub(super) fn unknown_in(c: &Rc<Core>) -> bool {
    // (each part once, as it may be shared: see `Checker::quote_shared`)
    let mut found = false;
    c.each_node(&mut |c| found |= matches!(**c, Core::Meta(_)));
    found
}

/// Whether the universe of the type (or family of types) `c` is at least the
/// type `m`'s: `m` is it, is in it under a box, or is either end of a
/// function type in it. (`List m` is in `Type` whatever `m` is in.)
fn raises(c: &Rc<Core>, m: MetaVar) -> bool {
    match &**c {
        Core::Lam(_, b) | Core::BoxTy(_, b) | Core::Comp(b, _) => raises(b, m),
        Core::Pi { dom, cod, .. } => raises(dom, m) || raises(cod, m),
        _ => meta_head(c) == Some(m),
    }
}

/// The type of a family, `a -> Type 1`, with what it gives in `Type level`.
fn ending_in(c: &Rc<Core>, level: Level) -> Rc<Core> {
    match &**c {
        Core::Pi { name, icit, grade, in_type, dom, cod } => Rc::new(Core::Pi {
            name: name.clone(),
            icit: *icit,
            grade: grade.clone(),
            in_type: in_type.clone(),
            dom: dom.clone(),
            cod: ending_in(cod, level),
        }),
        Core::Type(_) => Rc::new(Core::Type(level)),
        _ => c.clone(),
    }
}

/// What an error is told of `a`, of type `ty`, which the signature `sig` was
/// generalised over, `rest` being what comes after it, `more` others it was
/// first: which variable of the user's it is of, and how to say it.
pub(super) fn generalised_note(a: &str, ty: &Rc<Core>, sig: &hir::Term, rest: &Rc<Core>, more: usize) -> String {
    let is_type = matches!(&**ty, Core::Type(_));
    let any = if is_type { "type".to_string() } else { format!("`{ty}`") };
    let (mut t, mut at, mut depth) = (sig, rest, 0);
    for _ in 0..more {
        let Core::Pi { cod, .. } = &**at else { break };
        (at, depth) = (cod, depth + 1);
    }
    while let (TermKind::Pi(Some(_), Icit::Implicit, None, written, sig_cod), Core::Pi { name, dom, cod, .. }) = (&t.kind, &**at) {
        if !matches!(written.kind, TermKind::Omitted) {
            break;
        }
        let found = std::cell::Cell::new(false);
        let said = dom.transform(depth, &|c, d| {
            matches!(&**c, Core::Var(i, _) if *i == d).then(|| {
                found.set(true);
                if is_type { Rc::new(Core::LitTy(Builtin::Int)) } else { Rc::new(Core::Opaque(usize::MAX, "..".into())) }
            })
        });
        if found.get() {
            if !writable(dom) {
                return format!("nothing in the signature says what `{a}` is in the type of `{name}`, so it is any {any}; give `{name}` a binder of its own to say");
            }
            let of = match &**dom {
                Core::Var(..) => format!("the type of `{name}`"),
                _ => format!("what `{a}` is in the type of `{name}`, `{dom}`"),
            };
            return format!("nothing in the signature says {of}, so it is any {any}; write `{{{name} : {said}}} ->` to say");
        }
        (t, at, depth) = (sig_cod, cod, depth + 1);
    }
    format!("nothing in the signature says what `{a}` is, a type it leaves out, so it is any {any}; give it by hand where it is wanted, as `{{Int}}`, to say")
}

/// `n` names for types a signature is generalised over: `a`, `b`, .. `z`,
/// then `a1`, `b1`, .., none of them a name `c` has in it already.
fn fresh_names(c: &Rc<Core>, n: usize) -> Vec<String> {
    let taken = names_in(c);
    (0..)
        .map(|i: usize| {
            let letter = char::from(b'a' + (i % 26) as u8);
            if i < 26 {
                letter.to_string()
            } else {
                format!("{letter}{}", i / 26)
            }
        })
        .filter(|x| !taken.contains(x))
        .take(n)
        .collect()
}

/// The names `c` binds or mentions.
fn names_in(c: &Rc<Core>) -> HashSet<String> {
    let taken = std::cell::RefCell::new(HashSet::new());
    c.transform(0, &|c, _| {
        let mut taken = taken.borrow_mut();
        match &**c {
            Core::Var(_, x) | Core::Opaque(_, x) | Core::Lam(x, _) | Core::Let(x, _, _) | Core::Pi { name: x, .. } => {
                taken.insert(x.clone());
            }
            Core::Case(_, alts) => taken.extend(alts.iter().flat_map(|a| a.vars.iter().cloned())),
            _ => {}
        }
        None
    });
    taken.into_inner()
}

/// A name for a value a signature is generalised over: its `own`, if
/// neither `c` nor those `given` already have it, or else the next letter.
fn next_name(c: &Rc<Core>, own: Option<String>, given: &[String]) -> String {
    let free = |x: &String| !names_in(c).contains(x) && !given.contains(x);
    match own.filter(free) {
        Some(x) => x,
        None => fresh_names(c, given.len() + 1).into_iter().find(|x| !given.contains(x)).expect("one more than are given"),
    }
}

/// Whether `t` is equations one of which names its next argument, which is
/// `icit`: `{p}` for an implicit one, `@{p}` for an auto one.
fn names_implicit(t: &hir::Term, icit: Icit) -> bool {
    match &t.kind {
        TermKind::Match(clauses) => clauses.iter().any(|c| matches!(c.pats.first().map(|p| &p.kind), Some(hir::PatKind::Implicit(i, _)) if *i == icit)),
        _ => false,
    }
}
