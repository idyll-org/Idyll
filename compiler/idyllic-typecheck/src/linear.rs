//! Linear types: types whose values are never shared, so that changing one
//! in place is never seen. `MArray` is one (a native, [`Native::is_linear_type`]),
//! and so is a data type with a field of a linear type, or applied to one
//! (`Pair (Int []) (MArray a)`).
//!
//! A grade says how often a binder may be used, but a binder's grade is the
//! module's to choose (`[]` where it says nothing, outside `@linear`), and
//! a value is not its binder. So what is linear is kept so by its type:
//!
//! - a variable of a linear type is used at most once, whatever its grade
//!   says and whatever binds it ([`Checker::linear_usage`], from `leave_key`
//!   for a parameter, `leave_field` for what a pattern takes out of a
//!   value, by its type once what is matched is known, and `leave_matched`
//!   for a pattern that names all of it);
//! - a function type's binder of a linear type that says no grade is `[1]`,
//!   whatever the module's default ([`Checker::linear_default`]), so that a
//!   constructor's field or a parameter does not charge what is given for
//!   it without limit;
//! - a value of a linear type is never boxed, `[e]`, to be used more often;
//! - a linear type is given for a type parameter only of something that
//!   holds values of that type at most once: `Pair`, whose fields are
//!   linear, but not a function taking `(x : [] a)`, which could share it
//!   ([`Checker::note_linear_want`], checked when the module is). The same
//!   of a parameter that makes types, `(f : [0] () -> Type) -> (x : [] f
//!   ()) -> ..`, and of one a type applied to it is given, `{a : Type} ->
//!   {f : Type -> Type} -> (x : [] f a) -> ..`: the function's domains, with
//!   what it is given in place, are to be no linear types where it may
//!   share them;
//! - a constructor's field that holds a type of the constructor's own that
//!   its result does not show, `MkEx : {a : Type} -> a -> (a -> Int) ->
//!   Ex`, is one that may be shared, `[]`, where it says no grade: nothing
//!   in `Ex` says what it holds, so nothing would keep one of it to a use.
//!   With a grade that keeps it to one, written, the data type is linear
//!   ([`Checker::hidden_in`]);
//! - no top-level definition is of a linear type, every use of it
//!   being the same value;
//! - and no value of a linear type is held where an operation may be
//!   resumed more than once (`@many`): a handler that resumes it twice runs
//!   the rest of the computation twice, each time with the same value, so
//!   a variable of a linear type is not bound around such an operation, and
//!   no argument of one is given before another that performs one
//!   ([`Checker::note_held`]). Nor does a function that performs one use a
//!   variable of a linear type from around it, or a `handle` whose own clause
//!   resumes one again ([`Checker::held_in`]).
//!
//! **Call-once functions.** Grades charge what a lambda uses only while
//! what it uses is in scope, so a function that leaves that scope holding
//! a linear value could be called twice and give the value twice: `hold
//! (new 2 0)`, with `hold m u = m`, was one array to each call. So a
//! function that holds what may be used at most once is itself to be
//! called at most once, [`Value::Once`], and is linear, so that all of the
//! above holds of it:
//!
//! - a lambda, or a local function, that uses from outside its own
//!   parameters a value of a linear type, a continuation resumed at most
//!   once, or a function that may be used at most once
//!   ([`Checker::once_holds`]), is one; a definition's own parameters are
//!   its own, so `hold` itself is an ordinary function;
//! - an application given such a thing that answers a function is one:
//!   `hold (new 2 0)`, `hold m`;
//! - one fits where one is wanted, as an argument for a parameter graded at
//!   most once, and an ordinary function fits there too, but one fits
//!   nowhere a function that may be called again is wanted
//!   ([`TypeErrorKind::CalledOnce`]);
//! - a `handle` whose clauses are lambdas, each a function of the state
//!   still to come as `Std.State`'s, is one when nothing says what it is,
//!   as its clauses that resume `k` hold it; and a `cocase` that holds what
//!   may be used once is refused, its type saying nothing of it.
//!
//! It is never written. A function that would give one back, so that its
//! signature would have to say so, takes what it would be called with
//! instead, as `Std.State`'s `threaded` takes the first state, and applies
//! the function where it is made, ascribed: `((handle ..) : s -> a) first`
//! is checked as one to be called once, and is one only if it holds such a
//! thing. A local function with a signature that holds one is one too, as
//! its uses show.
//!
//! Not yet: what resuming gives back is the handle's own value to be called
//! once only when a clause is a lambda; and a function to be called once,
//! held where an `@many` operation may resume the rest twice, is not said
//! to be held, what it holds being said to be where it holds it (unless
//! that is a continuation).

use super::value::{Elim, VTy, Value};
use super::elab::Pending;
use idyllic_hir as hir;
use super::{Checker, Ctx, Lvl, TypeErrorKind, Usage};
use crate::grade::Grade;
use crate::Poly;
use idyllic_ast::Icit;
use idyllic_builtins::Native;
use idyllic_hir::NodeId;
use std::rc::Rc;

/// A type parameter given a type that may be linear, to something that may
/// hold a value of it more than once: checked once the type is known.
#[derive(Clone, Debug)]
pub(super) struct LinearWant {
    pub node: NodeId,
    pub lvl: Lvl,
    pub given: Rc<Value>,
    pub param: String,
    /// what is wanted of it: that it be no linear type, or (the same check,
    /// made at the same places) one a compact region may hold
    pub want: crate::compact::Want,
    /// where the parameter makes types, or is held only as what one is
    /// given: the rest of the function's type, whose domains (or the
    /// `Compact` it answers) are looked at with `given` in place
    pub within: Option<super::value::Closure>,
}

/// A use of something whose type is not all known yet: of a variable, as
/// often as `used` says, or boxed if that is nothing. Looked at again once
/// its definition is closed.
#[derive(Clone)]
pub(super) struct Undecided {
    pub ctx: Ctx,
    pub node: NodeId,
    pub name: String,
    pub ty: VTy,
    pub used: Option<Poly>,
}

/// `[0..1]`: at most once.
pub(super) fn at_most_once() -> Grade {
    Grade::range(Grade::ZERO, Grade::ONE).expect("not empty")
}

impl Checker {
    /// Whether values of `ty` are linear.
    pub(super) fn is_linear(&mut self, ty: &VTy) -> bool {
        match &*self.force(ty.clone()) {
            Value::Opaque(u, _, spine) => {
                if self.natives.get(u).is_some_and(|n| n.native.is_linear_type()) {
                    return true;
                }
                // (an array is as linear as what it holds, which each read
                // of it would give again; and so is a thunk, which each
                // force gives again)
                let array = self.natives.get(u).is_some_and(|n| matches!(n.native, Native::Array | Native::Thunk));
                if !array && !self.datas.contains_key(u) {
                    return false;
                }
                let spine = spine.clone();
                self.data_is_linear(*u) || spine.iter().any(|e| matches!(e, Elim::App(a) if self.is_linear(a)))
            }
            Value::BoxTy(_, inner) | Value::Comp(inner, _) => {
                let inner = inner.clone();
                self.is_linear(&inner)
            }
            // (a function that holds what may be used once)
            Value::Once(_) => true,
            _ => false,
        }
    }

    /// Whether something in `ty` that may make it linear is still to be
    /// found.
    fn undecided(&self, ty: &VTy) -> bool {
        match &*self.force(ty.clone()) {
            Value::Flex(..) => true,
            Value::Opaque(_, _, spine) => spine.iter().any(|e| matches!(e, Elim::App(a) if self.undecided(a))),
            Value::BoxTy(_, inner) | Value::Comp(inner, _) => self.undecided(inner),
            _ => false,
        }
    }

    /// The uses whose types were not known, now that they are: those of a
    /// linear type held to one.
    pub(super) fn check_undecided(&mut self) {
        for u in std::mem::take(&mut self.undecided) {
            match &u.used {
                Some(used) => {
                    self.linear_usage(&u.ctx, u.node, &u.name, &u.ty, used);
                }
                None => self.linear_box(&u.ctx, u.node, &u.ty),
            }
        }
    }

    /// Whether a data type has a field of a linear type, its parameters
    /// aside: worked out once.
    fn data_is_linear(&mut self, u: usize) -> bool {
        if let Some(known) = self.linear_datas.get(&u) {
            return *known;
        }
        // (a data type that holds itself is not linear for that)
        self.linear_datas.insert(u, false);
        let ctors = self.datas.get(&u).cloned().unwrap_or_default();
        let mut linear = false;
        'ctors: for c in ctors {
            let Some(mut ty) = self.constants.get(&c).cloned() else { continue };
            let mut l = 0;
            let mut binders = Vec::new();
            loop {
                let Value::Pi { name, icit, grade, dom, cod, .. } = &*self.force(ty.clone()) else { break };
                if *icit == Icit::Explicit && self.is_linear(dom) {
                    linear = true;
                    break 'ctors;
                }
                binders.push((l, *icit, grade.clone(), dom.clone()));
                ty = self.apply(cod, super::value::vvar(l, name.clone()));
                l += 1;
            }
            // and a field held at a grade that keeps it to a use, of a type
            // the result does not show, which may be a linear one
            let hidden = self.hidden_in(&binders.iter().map(|b| (b.0, b.3.clone())).collect::<Vec<_>>(), &ty);
            if binders.iter().any(|(_, icit, grade, dom)| {
                let shared = self.constant(grade).is_some_and(|g| g == Grade::ANY || g == Grade::ZERO);
                *icit == Icit::Explicit && !shared && hidden.iter().any(|&h| self.holds(dom, h, true))
            }) {
                linear = true;
                break 'ctors;
            }
        }
        self.linear_datas.insert(u, linear);
        linear
    }

    /// Of a constructor's binders, each at its level with its type, and the
    /// type it makes: the binders of types (or of what makes them) that
    /// the type does not show as linearity looks at it, as an argument of a
    /// data type or an array (see [`Checker::is_linear`]). `{a : Type} -> a
    /// -> Ex`'s `a`, and `Cons : .. -> a -> Env (Sn g a)`'s, which is in an
    /// index.
    pub(super) fn hidden_in(&self, binders: &[(Lvl, VTy)], result: &VTy) -> Vec<Lvl> {
        binders.iter().filter(|(l, dom)| self.makes_types(*l, dom) && !self.shows(result, *l)).map(|(l, _)| *l).collect()
    }

    /// Whether `ty` is the type variable at `a`, or has it among the
    /// arguments of a data type or an array, or in a box.
    fn shows(&self, ty: &VTy, a: Lvl) -> bool {
        match &*self.force(ty.clone()) {
            Value::Rigid(l, _, spine) => *l == a && spine.is_empty(),
            Value::Opaque(u, _, spine) if self.datas.contains_key(u) || self.natives.get(u).is_some_and(|n| matches!(n.native, Native::Array | Native::Thunk)) => {
                spine.iter().any(|e| matches!(e, Elim::App(x) if self.shows(x, a)))
            }
            Value::BoxTy(_, inner) | Value::Comp(inner, _) => self.shows(inner, a),
            _ => false,
        }
    }

    /// Whether `ty` holds a value of the type variable at `a`: is it, or
    /// has it among a data type's arguments or in a box, but not under a
    /// function type (a function of one is no value of one). And `through`
    /// a variable's application: `a ()`, where `a` makes types, or `f a`,
    /// where `f` may give back what it is given.
    pub(super) fn holds(&self, ty: &VTy, a: Lvl, through: bool) -> bool {
        match &*self.force(ty.clone()) {
            Value::Rigid(l, _, spine) if *l == a => spine.is_empty() || through,
            Value::Rigid(_, _, spine) if through => spine.iter().any(|e| matches!(e, Elim::App(x) if self.holds(x, a, through))),
            Value::Opaque(_, _, spine) => spine.iter().any(|e| matches!(e, Elim::App(x) if self.holds(x, a, through))),
            Value::BoxTy(_, inner) | Value::Comp(inner, _) => self.holds(inner, a, through),
            _ => false,
        }
    }

    /// Whether a function type, after its implicit type parameter `name`
    /// bound at `lvl` (its body `cod`), takes a value holding one of that
    /// type at a grade that allows more than one use.
    fn shares(&self, lvl: Lvl, name: &str, cod: &super::value::Closure, through: bool) -> bool {
        let a = lvl;
        let mut ty = self.apply(cod, super::value::vvar(lvl, name.to_string()));
        let mut l = lvl + 1;
        loop {
            let forced = self.force(ty.clone());
            let Value::Pi { name, grade, dom, cod, .. } = &*forced else { return false };
            let once = self.constant(grade).is_some_and(|g| g.fits(at_most_once()));
            if !once && self.holds(dom, a, through) {
                return true;
            }
            ty = self.split_comp(self.apply(cod, super::value::vvar(l, name.clone()))).0;
            l += 1;
        }
    }

    /// Of a function type whose parameter at `lvl` (its body `cod`) is given
    /// `given`: a domain that holds the parameter, at a grade that allows
    /// more than one use, that is a linear type with `given` in its place.
    /// The level it is at, it as written, and it with `given`.
    fn shared_instance(&mut self, lvl: Lvl, name: &str, cod: &super::value::Closure, given: &VTy) -> Option<(Lvl, VTy, VTy)> {
        let mut written = self.apply(cod, super::value::vvar(lvl, name.to_string()));
        let mut instance = self.apply(cod, given.clone());
        let mut l = lvl + 1;
        loop {
            let forced = self.force(written.clone());
            let Value::Pi { name, grade, dom, cod, .. } = &*forced else { return None };
            let Value::Pi { dom: dom_i, cod: cod_i, .. } = &*self.force(instance.clone()) else { return None };
            let (dom_i, cod_i) = (dom_i.clone(), cod_i.clone());
            let once = self.constant(grade).is_some_and(|g| g.fits(at_most_once()));
            if !once && self.holds(dom, lvl, true) && self.is_linear(&dom_i) {
                return Some((l, dom.clone(), dom_i));
            }
            let x = super::value::vvar(l, name.clone());
            written = self.split_comp(self.apply(cod, x.clone())).0;
            instance = self.split_comp(self.apply(&cod_i, x)).0;
            l += 1;
        }
    }

    /// Whether `ty`, at level `l`, is `Type` or a function that makes one.
    pub(super) fn makes_types(&self, l: Lvl, ty: &VTy) -> bool {
        let (mut ty, mut l) = (ty.clone(), l);
        loop {
            match &*self.force(ty.clone()) {
                Value::Type(_) => return true,
                Value::Pi { name, cod, .. } => {
                    ty = self.apply(cod, super::value::vvar(l, name.clone()));
                    l += 1;
                }
                _ => return false,
            }
        }
    }

    /// An implicit argument `given` inserted for the parameter `name` of a
    /// function type whose body is `cod`, a type: if the function may share
    /// a value of that type, the argument is to be no linear type, which is
    /// checked once what it is is known.
    ///
    /// And if the function answers a `Compact` of values of that type, the
    /// argument is to be a type a compact region may hold (see
    /// [`compact`](super::compact)).
    ///
    /// A parameter that makes types, `f : () -> Type`, or one held only as
    /// what one is given, `f a`, is checked with the rest of the function's
    /// type: each domain it may share is to be no linear type with the
    /// argument in place, and what it answers a `Compact` of is to be what
    /// a region may hold.
    pub(super) fn note_linear_want(&mut self, ctx: &Ctx, node: NodeId, name: &str, dom: &VTy, cod: &super::value::Closure, given: Rc<Value>) {
        use crate::compact::Want;
        let family = match &*self.force(dom.clone()) {
            Value::Type(_) => false,
            _ if self.makes_types(ctx.lvl, dom) => true,
            _ => return,
        };
        let want = |want, within: Option<&super::value::Closure>| LinearWant {
            node,
            lvl: ctx.lvl,
            given: given.clone(),
            param: name.to_string(),
            want,
            within: within.cloned(),
        };
        if !family && self.shares(ctx.lvl, name, cod, false) {
            self.linear_wants.push(want(Want::Unshared, None));
        } else if self.shares(ctx.lvl, name, cod, true) {
            self.linear_wants.push(want(Want::Unshared, Some(cod)));
        }
        if self.compacts(ctx.lvl, name, cod) {
            self.linear_wants.push(want(Want::Compactable, family.then_some(cod)));
        }
    }

    /// The type parameters given what may be linear types: each that is one
    /// is an error. And those given what a compact region is to hold: each
    /// that could hold what changes or runs.
    pub(super) fn check_linear_wants(&mut self) {
        for w in std::mem::take(&mut self.linear_wants) {
            match (w.want, &w.within) {
                (crate::compact::Want::Unshared, Some(cod)) => {
                    if let Some((l, written, ty)) = self.shared_instance(w.lvl, &w.param, cod, &w.given) {
                        let (ty, param) = (self.quote(l, ty), self.quote(l, written).to_string());
                        self.error(w.node, TypeErrorKind::LinearInstance { ty, param });
                    }
                }
                (crate::compact::Want::Compactable, Some(cod)) => {
                    if let Some((l, ty, what)) = self.compacted_instance(w.lvl, cod, &w.given) {
                        let ty = self.quote(l, ty);
                        self.error(w.node, TypeErrorKind::Uncompactable { ty, what });
                    }
                }
                (crate::compact::Want::Unshared, None) => {
                    if self.is_linear(&w.given) {
                        let ty = self.quote(w.lvl, w.given.clone());
                        self.error(w.node, TypeErrorKind::LinearInstance { ty, param: w.param });
                    }
                }
                (crate::compact::Want::Compactable, None) => {
                    if let Some(what) = self.uncompactable(&w.given) {
                        let ty = self.quote(w.lvl, w.given.clone());
                        self.error(w.node, TypeErrorKind::Uncompactable { ty, what });
                    }
                }
            }
        }
    }

    /// A value of type `ty`, a variable `name` (or an argument, if `None`),
    /// held while what `usage` is of runs: if that may resume an operation
    /// more than once, it is to be of no linear type, which is seen once
    /// both are known.
    pub(super) fn note_held(&mut self, ctx: &Ctx, node: NodeId, name: Option<&str>, ty: &VTy, usage: &Usage) {
        let Some(effects) = self.effects_of(usage) else { return };
        let name = name.map(str::to_string);
        let wanted = super::handlers::Wanted::Held { name, ty: ty.clone(), effects };
        self.row_wants.push(super::handlers::RowWant { ctx: ctx.clone(), node, wanted });
    }

    /// What a function's body, or what a `handle` handles, uses of what is
    /// around it in `ctx` is held while it runs, as what is bound in it is:
    /// a function made of one is called where the effects are another's to
    /// handle, and what is around it is not.
    pub(super) fn held_in(&mut self, ctx: &Ctx, node: NodeId, usage: &Usage) {
        if self.effects_of(usage).is_none() {
            return;
        }
        for l in 0..ctx.lvl {
            if ctx.binders[l].key.is_some_and(|key| usage.counts.contains_key(&key)) {
                let (name, ty) = ctx.types[l].clone();
                self.note_held(ctx, node, Some(&name), &ty, usage);
            }
        }
    }

    /// The variables a `let` bound, from level `from` of `ctx` on, used in
    /// its body as `usage` says, and by the right-hand sides of the groups
    /// after their own (`let m = new 2 0; a = Wrap m in ..` uses `m` in
    /// `a`, once for each use of `a`): those of a linear type at most once.
    /// (A `let`'s uses are charged to its right-hand side, its binder having
    /// no grade of its own.)
    pub(super) fn linear_lets(&mut self, ctx: &Ctx, from: Lvl, node: NodeId, usage: &Usage, pending: &[Pending]) {
        if usage.is_unknown() {
            return;
        }
        // each binder is held while the body runs
        for l in from..ctx.lvl {
            let Some(key) = ctx.binders[l].key else { continue };
            if !pending.iter().any(|p| matches!(p, Pending::NonRec { unique: Some(u), .. } if *u == key)) {
                continue;
            }
            let (name, ty) = ctx.types[l].clone();
            self.note_held(ctx, node, Some(&name), &ty, usage);
        }
        // from the last group, charging each as `leave_groups` does
        let mut usage = usage.clone();
        for p in pending.iter().rev() {
            if let Pending::NonRec { unique: Some(key), .. } = p {
                if let Some(l) = (from..ctx.lvl).find(|&l| ctx.binders[l].key == Some(*key)) {
                    let (name, ty) = ctx.types[l].clone();
                    let used = usage.clone().take(Some(*key));
                    // (a local function to be called once for a linear
                    // variable it holds is said to be used more than once
                    // where that variable is)
                    if !self.once_charged.contains(key) {
                        self.linear_usage(ctx, node, &name, &ty, &used);
                    }
                }
            }
            usage = Self::leave_groups(usage, vec![p.clone()]);
            if usage.is_unknown() {
                return;
            }
        }
    }

    /// A module's top-level definitions of a linear type. In a program (a
    /// module with an expression, or a `main`, which `uses` is the uses of),
    /// each is used at most once: what a definition uses is used once per
    /// use of it, as a `let`'s right-hand side is. Elsewhere, any module may
    /// use one, as often as it likes, so there is to be none.
    pub(super) fn linear_top_level(&mut self, ctx: &Ctx, groups: &[hir::BindGroup], owed: &[Pending], uses: Option<Usage>) {
        let Some(mut usage) = uses else {
            for b in groups.iter().filter_map(|g| if let hir::BindGroup::NonRec(b) = g { Some(b) } else { None }) {
                let Some((_, ty, _)) = ctx.lookup(&b.name) else { continue };
                self.work_on_again(b.id, super::work::called(&b.name.text));
                if self.is_linear(&ty) {
                    let ty = self.quote(ctx.lvl, ty);
                    self.error(b.id, TypeErrorKind::LinearTopLevel { name: b.name.text.clone(), ty });
                }
            }
            return;
        };
        for (g, p) in groups.iter().zip(owed).rev() {
            if usage.is_unknown() {
                return;
            }
            match p {
                Pending::NonRec { unique, rhs } => {
                    let n = usage.take(*unique);
                    if let hir::BindGroup::NonRec(b) = g {
                        if let Some((_, ty, _)) = ctx.lookup(&b.name) {
                            self.work_on_again(b.id, super::work::called(&b.name.text));
                            self.linear_usage(ctx, b.id, &b.name.text, &ty, &n);
                        }
                    }
                    usage = usage + rhs.clone().scale(&n);
                }
                Pending::Rec { uniques, rhs } => {
                    let mut rhs = rhs.clone();
                    let mut used = false;
                    for u in uniques {
                        used |= !usage.take(*u).is_zero();
                        rhs.take(*u);
                    }
                    usage = usage + rhs.scale(&Poly::constant(if used { Grade::ANY } else { Grade::ZERO }));
                }
            }
        }
    }

    /// Of what a lambda (or a `cocase`) uses, as `usage` says, from the
    /// context `ctx` it is made in: something that may be used at most
    /// once, so that it is to be called at most once, and the name of the
    /// first. A definition's own parameters, from the level of its first
    /// (`own`), are no such thing: a function given all of them is called
    /// once for each call of it.
    pub(super) fn once_holds(&mut self, ctx: &Ctx, usage: &Usage, own: Option<Lvl>) -> Option<String> {
        if usage.is_unknown() {
            return None;
        }
        let upto = own.map_or(ctx.lvl, |l| l.min(ctx.lvl));
        for l in 0..upto {
            let Some(key) = ctx.binders[l].key else { continue };
            if !usage.counts.get(&key).is_some_and(|c| !c.is_zero()) {
                continue;
            }
            let (name, ty) = ctx.types[l].clone();
            // (a function, or a value of a type that may be linear, held
            // to a use: what it is given may be one to be used once)
            let maybe = matches!(&*self.force(ty.clone()), Value::Pi { icit: Icit::Explicit, .. } | Value::Rigid(..));
            let graded_once = || ctx.binders[l].grade.clone();
            let once = self.one_shot.contains(&key)
                || self.is_linear(&ty)
                || (maybe && graded_once().and_then(|g| self.constant(&g)).is_some_and(|g| g != Grade::ZERO && g.fits(at_most_once())));
            if once {
                return Some(name);
            }
        }
        None
    }

    /// Whether `usage` uses a variable of `ctx` of a linear type: a local
    /// definition made of it is charged it at each of its own uses.
    pub(super) fn holds_linear_variable(&mut self, ctx: &Ctx, usage: &Usage) -> bool {
        if usage.is_unknown() {
            return false;
        }
        (0..ctx.lvl).any(|l| {
            let used = ctx.binders[l].key.is_some_and(|key| usage.counts.get(&key).is_some_and(|c| !c.is_zero()));
            used && {
                let ty = ctx.types[l].1.clone();
                self.is_linear(&ty)
            }
        })
    }

    /// The lambdas of a definition's right side `rhs` that are its own
    /// parameters, the first bound at `lvl` (see [`Checker::once_holds`]).
    pub(super) fn own_parameters(&mut self, lvl: Lvl, rhs: &hir::Term) {
        let mut t = rhs;
        while let hir::TermKind::Lam(_, _, _, body) = &t.kind {
            self.spine_lams.insert(t.id, lvl);
            t = body;
        }
    }

    /// A value of type `ty` boxed, `[e]`: no linear type may be.
    pub(super) fn linear_box(&mut self, ctx: &Ctx, node: NodeId, ty: &VTy) {
        if self.is_linear(ty) {
            let ty = self.quote(ctx.lvl, ty.clone());
            self.error(node, TypeErrorKind::LinearBox(ty));
        } else if self.undecided(ty) {
            self.undecided.push(Undecided { ctx: ctx.clone(), node, name: String::new(), ty: ty.clone(), used: None });
        }
    }

    /// A variable of a linear type `ty`, used as `used` says: at most once,
    /// or the error is reported (`true`), or waits on a grade being worked
    /// out.
    pub(super) fn linear_usage(&mut self, ctx: &Ctx, node: NodeId, name: &str, ty: &VTy, used: &Poly) -> bool {
        if !self.is_linear(ty) {
            // (one used at most once is as it should be, linear or not)
            if !used.as_constant().is_some_and(|g| g.fits(at_most_once())) && self.undecided(ty) {
                self.undecided.push(Undecided { ctx: ctx.clone(), node, name: name.to_string(), ty: ty.clone(), used: Some(used.clone()) });
            }
            return false;
        }
        let allowed = Poly::constant(at_most_once()).into_value();
        if self.fits_or_waits(ctx, node, name, used, allowed, None) {
            return false;
        }
        let used = self.quote(ctx.lvl, used.clone().into_value());
        let ty = self.quote(ctx.lvl, ty.clone());
        self.error(node, TypeErrorKind::LinearUsage { name: name.to_string(), ty, used });
        true
    }
}
