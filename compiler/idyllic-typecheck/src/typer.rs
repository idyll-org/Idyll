//! The types of an elaborated program after checking, for whoever lowers it.
//!
//! A back end typed by representations (the shared back end's Cut) needs to
//! know, for every value the program computes, how it is represented at run
//! time: a 64-bit integer, a pointer, a value whose representation a type
//! variable stands for.  That is a question about the value's type, which
//! the checker knew and the elaborated program does not say.  So the
//! [`Typer`] keeps the checker, and works the type of any term out again,
//! by normalisation by evaluation as checking did: from the types the
//! elaborator noted on binders ([`Note::Binds`]), the constants' types, and
//! the constructors' types, whose fields it instantiates as matching does.
//! [`Typer::rep`] then reads a representation off a type.
//!
//! A term it cannot type (a solved hole, which carries no type of its own)
//! is `None`, and a value of a type it cannot read a representation from is
//! [`Rep::Any`]: boxed, and self-describing at run time.

use super::core::{lit_builtin, CaseAlt, Core, Head, Lvl, Note};
use super::value::{vvar, Closure, Elim, Poly, Row, Value};
use super::{BinderInfo, Checker, Ctx, MetaEntry};
use crate::grade::Grade;
use idyllic_builtins::{Builtin, Native, Prim};
use idyllic_hir::NodeId;
use std::rc::Rc;

/// How a value is represented at run time, as the shared back end's IRs
/// have it (`docs/CUT.md` in the Glade repository).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rep {
    /// a 64-bit integer, untagged: `Int`
    I64,
    /// a sized integer, at its width
    Word(idyllic_builtins::Width),
    /// a `Float`, and a `Float32`
    F64,
    F32,
    Bool,
    Unit,
    /// an immutable string
    Str,
    /// a character, a Unicode scalar value: on Idyll's own back ends its code
    /// point, as an `I64` is
    Char,
    /// anything else on the heap: data, a function, a box
    Ptr,
    /// whatever the type variable bound at this level of the context is,
    /// which a descriptor says at run time
    ///
    /// The variable may also be a type family, `b : a -> Type`, and then it
    /// is what `b x` is: for every `x` alike, as a family that answered one
    /// way for some and another for others would have to look at `x`.
    Var(Lvl),
    /// what a family that takes types is at some of them, `f a` for an `f :
    /// Type -> Type`: which the descriptors of `f` and of `a` say together
    /// (see [`Typer::applied`], which this is an index into)
    Of(u32),
    /// whatever the type is that a field of the record bound at this level
    /// holds (the field by its place among a `case` alternative's
    /// variables): an associated type, `Elem c` at a dictionary `d`, which
    /// a descriptor passed with `d` says
    Field(Lvl, usize),
    /// a type held at run time, as a record's field that is a type holds
    /// one: its descriptor
    Desc,
    /// in the one form every value has (`docs/CUT.md`'s `any`): a pointer
    /// or a string as it is, and a word in a box. What is of a type that
    /// computes, as far as a function generic in it is told
    /// ([`Typer::walk`]); and what is a pointer or a string whichever type
    /// its type computes to
    Any,
    /// not known when compiled, and not told by anything at run time: `Of
    /// b`, where `Of True = Int` and `Of False = String`. A value of such a
    /// type is as a value of the type it computes to is, an `i64` or a
    /// `str`, so nothing can be done with one but to give it back
    Computed,
    /// the same, of a type worth working out when the program runs: `Of b`
    /// is told by what `b` is, as the family's own definition says (see
    /// [`Typer::stuck_type`], which this is an index into)
    Stuck(u32),
    /// a type, a grade or an effect: nothing at run time
    Erased,
}

/// What a value of a type looks like written out, as the REPL shows one:
/// what a back end that prints a program's answer must write.
#[derive(Clone, Debug)]
pub enum Shown {
    Int,
    Bool,
    Unit,
    Str,
    /// `'a'`, from its code point
    Char,
    /// a sized integer or a float, as the runtimes' `display` writes it
    Number,
    /// a box, `[v]`, of what is inside
    Box(Rc<Value>),
    /// an array, `#[a; b]`, of these
    Array(Rc<Value>),
    /// data: the type, written out (which names what shows it), and each
    /// constructor that can make a value of it, with its fields' types
    Data { key: String, ctors: Vec<ShownCtor> },
    /// a function, a type, or a value of a type not known even by its
    /// head: nothing the REPL would show
    Nothing,
}

/// A constructor that can make a value of a type, with its fields' types
/// there.
#[derive(Clone, Debug)]
pub struct ShownCtor {
    pub unique: usize,
    pub name: String,
    pub fields: Vec<ShownField>,
    /// how each is held: see [`Typer::alt_reps`]
    pub held: Vec<Rep>,
}

/// The constant that stands for a type that computes, given to a function
/// that is told only that what is of it is `any`: see [`Typer::walk`].
const ANY: usize = usize::MAX - 1;

/// The same, for one whose values are all pointers or strings, which are `any`
/// as they are: how a value of it is given, and not how one inside another is
/// held, is all that is different.
const HEAP: usize = usize::MAX - 2;

/// Where the levels of variables bound nowhere start.
const FRESH: usize = 1 << 32;

/// More variables than are ever in scope, with those.
const TOP: usize = FRESH << 1;

impl Rep {
    /// Whether how a value is represented is not known.
    pub fn is_unknown(self) -> bool {
        matches!(self, Rep::Computed | Rep::Stuck(_))
    }
}

/// What a head is given and gives back: see [`Typer::walk`].
#[derive(Clone, Debug)]
pub struct Walk {
    /// how each argument is to be represented
    pub args: Vec<Rep>,
    /// how what comes back is
    pub result: Rep,
    /// whether what it still takes, or gives once it has it, is of a type
    /// given that it is told is `any`
    pub waits: bool,
    /// the type given that the head cannot be told how values of are
    /// represented, written out
    pub spoiled: Option<String>,
    /// the variable that would tell it if it were matched on, where that is
    /// one: the `a` of an `F a` whose every `F a b` is held one way, and
    /// another for another `a`
    pub by: Option<String>,
    /// the functions given that take or give what is of it, each with its
    /// type here, and as the head is told it: what is given is a function
    /// that does with `any` what that one does (see `Lower::converted`)
    pub wraps: Vec<(usize, Rc<Value>, Rc<Value>)>,
    /// how many of the arguments the head is told of, where what it gives
    /// for those is of a type it is told is `any`, and a function: `app {W}
    /// True f 4`, where a `W True` is an `Int -> Int`. The rest are for what
    /// comes back.
    pub applied: Option<usize>,
}

/// A constructor's field, to be written out.
#[derive(Clone, Debug)]
pub enum ShownField {
    /// a value of this type
    Value(Rc<Value>),
    /// a type, or a family, held as its descriptor, with nothing to write
    Type,
    /// one that is erased, and not there
    Erased,
}

/// A program's types after checking: see the module docs.
/// The largest literal [`Typer::counted_literal`] works out.
pub const COUNTED_LITERAL: i64 = 1 << 10;

pub struct Typer {
    chk: Checker,
    /// what each [`Rep::Of`] is of: the family, by its variable's level,
    /// and how each type it is applied to is represented
    applied: std::cell::RefCell<Vec<(Lvl, Vec<Rep>)>>,
    /// what each [`Rep::Stuck`] is of: the type, read back where [`TOP`]
    /// variables are in scope, so that it is the same one wherever it is met
    stuck: std::cell::RefCell<Vec<Rc<Core>>>,
    /// the scope every module starts in ([`Self::scope`]), made once: what
    /// asks of a constructor starts from it, once for each one a long term
    /// applies, each element of a list literal of thousands
    top: Scope,
    /// `identity[k]`: the environment of `k` variables each standing for
    /// itself, `x`, which is how far it has been asked for (see
    /// [`Typer::identity`])
    identity: std::cell::RefCell<Vec<super::value::Env>>,
}

/// What is known at some point of the variables before it: see
/// [`Scope::known_before`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known(Vec<(Lvl, Rc<Core>)>);

impl Known {
    /// What both know.
    pub fn both(&self, other: &Known) -> Known {
        Known(self.0.iter().filter(|k| other.0.contains(k)).cloned().collect())
    }
}

/// The variables in scope at a point of the program, with their types (and
/// the values of definitions, which types may compute with).
#[derive(Clone)]
pub struct Scope {
    ctx: Ctx,
    /// the variables a `case` has matched on, each with what it turned out
    /// to be: what types computed from it are known by
    matched: Vec<(Lvl, Rc<Value>)>,
}

impl Scope {
    /// How many variables are in scope.
    pub fn len(&self) -> usize {
        self.ctx.lvl
    }

    pub fn is_empty(&self) -> bool {
        self.ctx.lvl == 0
    }

    /// The scope as it was when it had `lvl` variables: where something
    /// defined with that many in scope was defined.
    pub fn prefix(&self, lvl: usize) -> Scope {
        self.with(self.ctx.prefix(lvl))
    }

    /// What is known here of the variables before `lvl`, by those alone:
    /// each a variable matched on, and what it is.
    pub fn known_before(&self, lvl: usize, typer: &Typer) -> Known {
        let of = |v: &Rc<Value>| typer.chk.quote(TOP, v.clone());
        let before = |c: &Rc<Core>| {
            let all = std::cell::Cell::new(true);
            c.transform(0, &|c, d| {
                if let Core::Var(i, _) = &**c {
                    all.set(all.get() && (*i < d || TOP + d - i - 1 < lvl));
                }
                None
            });
            all.get()
        };
        Known(self.matched.iter().filter(|(l, _)| *l < lvl).map(|(l, v)| (*l, of(v))).filter(|(_, c)| before(c)).collect())
    }

    /// The scope as it was when it had `lvl` variables, with `known` known of
    /// them.
    pub fn prefix_knowing(&self, lvl: usize, known: &Known, typer: &Typer) -> Scope {
        let env = typer.identity(lvl);
        let here = |c: &Rc<Core>| {
            let c = c.transform(0, &|c, d| match &**c {
                Core::Var(i, x) if *i >= d => Some(Rc::new(Core::Var((lvl + *i).wrapping_sub(TOP), x.clone()))),
                _ => None,
            });
            typer.chk.eval(&env, &c)
        };
        Scope { ctx: self.ctx.prefix(lvl), matched: known.0.iter().map(|(l, c)| (*l, here(c))).collect() }
    }

    /// This one, inside `outer`, with only what is known here and not there.
    fn only_since(&self, outer: &Scope) -> Scope {
        Scope { ctx: self.ctx.clone(), matched: self.matched[outer.matched.len().min(self.matched.len())..].to_vec() }
    }

    /// `ctx`, what this one is or a part of it, with what is known here.
    fn with(&self, ctx: Ctx) -> Scope {
        Scope { matched: self.matched.iter().filter(|(l, _)| *l < ctx.lvl).cloned().collect(), ctx }
    }
}

impl Typer {
    pub(super) fn new(chk: Checker) -> Typer {
        let top = Scope { ctx: Ctx::initial(&chk), matched: Vec::new() };
        Typer { chk, applied: Default::default(), stuck: Default::default(), identity: Default::default(), top }
    }

    /// Know what other packages give too: a program linked from them refers
    /// to their constants.
    pub fn import(&mut self, deps: &[&super::packages::CompiledPackage]) {
        let ctx = Ctx::initial(&self.chk);
        let _ = self.chk.import(&ctx, deps);
    }

    /// Whether the constant `u` has a type here.
    pub fn knows(&self, u: usize) -> bool {
        self.chk.constants.contains_key(&u)
    }

    /// Where an elaborated program starts: the builtins, then the
    /// primitives.
    pub fn scope(&self) -> Scope {
        self.top.clone()
    }

    /// `s` with a variable of type `ty` (a term in `s`) bound.
    pub fn bind(&mut self, s: &Scope, name: &str, ty: &Rc<Core>) -> Scope {
        let ty = self.chk.eval(&s.ctx.env, ty);
        s.with(s.ctx.bind(None, name, ty))
    }

    /// `s` with a variable bound whose type is not known: what a binder the
    /// elaborator noted nothing on gets.
    pub fn bind_unknown(&mut self, s: &Scope, name: &str) -> Scope {
        s.with(s.ctx.bind(None, name, Rc::new(Value::Error)))
    }

    /// `s` with `name` defined as `rhs`, a `let`.
    pub fn define(&mut self, s: &Scope, name: &str, rhs: &Rc<Core>) -> Scope {
        let ty = self.ty(s, rhs).unwrap_or_else(|| Rc::new(Value::Error));
        // what performs something is worked out where it is, and is only the
        // variable from there: a type told by it is not to do it again
        if self.effects(s, rhs, &[]).is_some_and(|row| !row.is_empty()) {
            return s.with(s.ctx.bind(None, name, ty));
        }
        // (its value only if a type asks for it: `let a = f x` is not to run
        // `f` here, which a type of something after it seldom wants, and
        // which would unfold every call under `f` there is.  Lowering asks
        // for the type of a `let` several times over, so with each `f` of a
        // chain calling the one before twice that was 2^depth evaluations
        // each time.  Safe here, and not in elaboration: see
        // `Env::push_later`.)
        let mut ctx = s.ctx.clone();
        ctx.grow_later(name, ty, rhs.clone());
        s.with(ctx)
    }

    /// [`Typer::define`], of a top-level definition the program was pruned of
    /// (so pure: see [`super::prune`]), whose unique is `u`: its type is the
    /// one its package gives it, where that is known, rather than worked out
    /// from `rhs` again. A program is linked with all of Std, and uses little
    /// of it.
    pub fn define_unused(&mut self, s: &Scope, u: usize, name: &str, rhs: &Rc<Core>) -> Scope {
        let Some(ty) = self.chk.constants.get(&u).cloned() else { return self.define(s, name, rhs) };
        let mut ctx = s.ctx.clone();
        ctx.grow_later(name, ty, rhs.clone());
        s.with(ctx)
    }

    /// What a function's type, `.. -> cod`, gives for the argument `a` (in
    /// `s`): that is worked out only if what is given is said by it, as a
    /// call in a call in a call would each be for every one round it.
    fn given(&self, s: &Scope, cod: &super::value::Closure, a: &Rc<Core>) -> Rc<Value> {
        let v = if cod.body.mentions(0) { self.chk.eval(&s.ctx.env, a) } else { Rc::new(Value::Error) };
        self.chk.apply(cod, v)
    }

    /// The type of the variable at `lvl`.
    pub fn var_type(&self, s: &Scope, lvl: Lvl) -> Rc<Value> {
        s.ctx.slot_ty(lvl).clone()
    }

    /// The type of a term in `s`.
    pub fn type_of(&mut self, s: &Scope, c: &Rc<Core>) -> Option<Rc<Value>> {
        self.ty(s, c)
    }

    /// A number literal at a type of natural numbers (see `CtorInfo::nat`),
    /// `fromInt 5` as the literal `5` elaborates there, as the number it
    /// computes to, where checking can tell: its instance's `fromInt` is
    /// worked out as checking works out a term in a type, which unfolds only
    /// what is seen to end. So it is what the program would compute, once,
    /// when compiled. Only a literal up to [`COUNTED_LITERAL`], which takes
    /// checking few steps to count out; a larger one is left to run.
    pub fn counted_literal(&mut self, s: &Scope, c: &Rc<Core>) -> Option<u128> {
        let Core::App(_, arg) = &**c else { return None };
        let Core::Lit(idyllic_ast::Lit::Int(k)) = &**arg else { return None };
        if !(0..=COUNTED_LITERAL).contains(k) {
            return None;
        }
        let ty = self.ty(s, c)?;
        let Value::Opaque(data, _, sp) = &*self.chk.force(ty) else { return None };
        if !sp.is_empty() || self.chk.nat_zero_succ(*data).is_none() {
            return None;
        }
        match &*self.chk.force(self.chk.eval(&s.ctx.env, c)) {
            Value::Nat(n) if n.data == *data && n.atoms.is_empty() => Some(n.constant),
            _ => None,
        }
    }

    /// How a value of a term in `s` is represented: [`Rep::Any`] if its
    /// type cannot be worked out.
    pub fn rep_of(&mut self, s: &Scope, c: &Rc<Core>) -> Rep {
        match self.ty(s, c) {
            Some(ty) => self.rep(s, &ty),
            None => Rep::Computed,
        }
    }

    /// How a value of type `ty` (in `s`) is represented.
    pub fn rep(&self, s: &Scope, ty: &Rc<Value>) -> Rep {
        match self.rep_as(s, ty) {
            // (as what is matched on says it is: what is told of one type is
            // not told of it under another name, `Of (fr m)` where `m` is
            // `Just b` and so an `Of b`)
            Rep::Computed if !s.matched.is_empty() => {
                let ty = self.matched_in(s, ty);
                match self.rep_as(s, &ty) {
                    Rep::Computed if self.stuck(&ty) => self.stuck_at(&ty),
                    known => known,
                }
            }
            Rep::Computed if self.stuck(ty) => self.stuck_at(ty),
            // (a type that is known here, `a` where a `Rep a` is `RI`, is as
            // what it is; one known to be what computes is told by its own
            // descriptor still)
            told @ (Rep::Var(_) | Rep::Of(_) | Rep::Field(..)) if !s.matched.is_empty() => match self.rep_as(s, &self.matched_in(s, ty)) {
                Rep::Computed => told,
                known => known,
            },
            rep => rep,
        }
    }

    /// What was represented as `r` before more was matched on, as `s` says it
    /// is: the same, under the name it has here.
    pub fn again(&self, s: &Scope, r: Rep) -> Rep {
        match r {
            Rep::Stuck(at) => {
                let ty = self.chk.eval(&s.ctx.env, &self.stuck_type(at, s.ctx.lvl));
                self.rep(s, &ty)
            }
            Rep::Of(at) => {
                let (l, types) = self.applied(at);
                self.applied_to(l, types.into_iter().map(|t| self.again(s, t)).collect())
            }
            r => r,
        }
    }

    /// The [`Rep::Stuck`] of `ty`, if all it is told by is variables.
    fn stuck_at(&self, ty: &Rc<Value>) -> Rep {
        let c = self.chk.quote(TOP, ty.clone());
        let unknown = std::cell::Cell::new(false);
        c.transform(0, &|c, _| {
            if matches!(&**c, Core::Meta(_) | Core::Error) {
                unknown.set(true);
            }
            None
        });
        if unknown.get() {
            return Rep::Computed;
        }
        let mut all = self.stuck.borrow_mut();
        let at = all.iter().position(|k| *k == c).unwrap_or_else(|| {
            all.push(c);
            all.len() - 1
        });
        Rep::Stuck(at as u32)
    }

    /// The type a [`Rep::Stuck`] is of, where `lvl` variables are in scope.
    pub fn stuck_type(&self, at: u32, lvl: usize) -> Rc<Core> {
        let c = self.stuck.borrow()[at as usize].clone();
        c.transform(0, &|c, d| match &**c {
            Core::Var(i, x) if *i >= d => Some(Rc::new(Core::Var((lvl + *i).wrapping_sub(TOP), x.clone()))),
            _ => None,
        })
    }

    /// How values of the type `ty` (a term in `s`) are represented.
    pub fn rep_of_type(&self, s: &Scope, ty: &Rc<Core>) -> Rep {
        self.rep(s, &self.chk.eval(&s.ctx.env, ty))
    }

    /// The type family `u`, as a function that gives a type by looking at
    /// what it is given, or a function only types use, as what it does:
    /// closed, where a program starts. `None` if it is none the types may
    /// compute with.
    pub fn family(&self, u: usize) -> Option<Rc<Core>> {
        let mut kind = self.chk.constants.get(&u)?.clone();
        let base = self.scope().ctx.lvl;
        let (mut args, mut binds) = (Vec::new(), Vec::new());
        while let Value::Pi { name, dom, cod, .. } = &*self.chk.force(kind.clone()) {
            let x = vvar(base + args.len(), name.clone());
            binds.push((name.clone(), self.chk.quote(base + args.len(), dom.clone())));
            args.push(Elim::App(x.clone()));
            kind = self.chk.apply(cod, x);
        }
        let body = self.chk.quote(base + args.len(), self.chk.unfold_stuck(u, &args)?);
        Some(binds.into_iter().rev().fold(body, |body, (x, dom)| {
            Rc::new(Core::Runtime(Note::Binds { grade: None, ty: Some(dom) }, Rc::new(Core::Lam(x, body))))
        }))
    }

    /// The environment of the variables below `lvl`, each itself (named
    /// `x`): made once, and shared, as making one is as long as the scope.
    fn identity(&self, lvl: Lvl) -> super::value::Env {
        let mut made = self.identity.borrow_mut();
        if made.is_empty() {
            made.push(super::value::Env::empty());
        }
        while made.len() <= lvl {
            let k = made.len() - 1;
            let next = made[k].push(vvar(k, "x"));
            made.push(next);
        }
        made[lvl].clone()
    }

    /// `ty` (in `s`), with each variable matched on what it turned out to
    /// be.
    fn matched_in(&self, s: &Scope, ty: &Rc<Value>) -> Rc<Value> {
        let mut ty = ty.clone();
        // (a variable one turned out to have in it may be matched on too)
        for (l, is) in &s.matched {
            let c = self.chk.quote(s.ctx.lvl, ty);
            let from = (*l).min(s.ctx.lvl);
            let env = (from..s.ctx.lvl).fold(self.identity(from), |env, k| env.push(if k == *l { is.clone() } else { vvar(k, "x") }));
            ty = self.chk.eval(&env, &c);
        }
        ty
    }

    /// What `ty` (in `s`) is, worked out as far as what is matched on lets
    /// it be: a function's type, where `F b` is one as `b` is `True`.
    /// `ty` (in `s`) with its head worked out, and its effects left off:
    /// what a back end that reads types itself (`idyllic --extract`) looks at.
    pub fn head_of(&self, s: &Scope, ty: &Rc<Value>) -> Rc<Value> {
        self.known(s, ty)
    }

    /// Whether `ty` is a type of types (`Type`, `Type -> Type`, ..): what a
    /// value of it is, is nothing at run time.
    pub fn is_kind(&self, ty: &Rc<Value>) -> bool {
        self.former(ty).is_some()
    }

    fn known(&self, s: &Scope, ty: &Rc<Value>) -> Rc<Value> {
        let v = self.chk.force(self.chk.split_comp(ty.clone()).0);
        match &*v {
            // (at run time a function to be called once is the function)
            Value::Once(f) => self.known(s, f),
            Value::Pi { .. } | Value::BoxTy(..) | Value::LitTy(_) | Value::Type(_) => v,
            _ if s.matched.is_empty() => v,
            _ => self.chk.force(self.matched_in(s, &v)),
        }
    }

    /// The scope inside an alternative, a `Bool`'s among them.
    fn inside(&mut self, s: &Scope, scrutinee: &Rc<Core>, alt: &CaseAlt) -> Scope {
        match alt.head {
            Head::Bool(b) => self.bool_scope(s, scrutinee, b),
            _ => self.alt_scope(s, scrutinee, alt),
        }
    }

    /// `ty`, of what an alternative gives (in `inner`), as it is outside it,
    /// in `s`: one of the alternative's variables in it is what the
    /// constructor says it is of those. `None` where it says nothing.
    fn outside(&self, s: &Scope, inner: &Scope, ty: Rc<Value>) -> Option<Rc<Value>> {
        let (out, lvl) = (s.ctx.lvl, inner.ctx.lvl);
        if out == lvl {
            return Some(ty);
        }
        // (what it knows of its own variables, first)
        let own: Vec<_> = inner.matched.iter().filter(|(l, _)| *l >= out).cloned().collect();
        let ty = if own.is_empty() { ty } else { self.matched_in(&Scope { ctx: inner.ctx.clone(), matched: own }, &ty) };
        let (moved, lost) = (std::cell::Cell::new(false), std::cell::Cell::new(false));
        let is = |k: Lvl| inner.matched.iter().find(|(l, v)| *l < out && matches!(&*self.chk.force(v.clone()), Value::Rigid(r, _, sp) if *r == k && sp.is_empty()));
        let c = self.chk.quote(lvl, ty.clone()).transform(0, &|c, d| match &**c {
            Core::Var(i, x) if *i >= d && lvl + d - i > out => match is(lvl + d - i - 1) {
                Some((l, _)) => {
                    moved.set(true);
                    Some(Rc::new(Core::Var(lvl + d - l - 1, x.clone())))
                }
                None => {
                    lost.set(true);
                    None
                }
            },
            _ => None,
        });
        match (lost.get(), moved.get()) {
            (true, _) => None,
            (_, true) => Some(self.chk.eval(&inner.ctx.env, &c)),
            _ => Some(ty),
        }
    }

    /// The type of a scrutinee, as what is matched on says: which data it is,
    /// and at what (an `Env ts`, where `ts` is known to be `t :: us`).
    fn data_in(&self, s: &Scope, ty: Rc<Value>) -> Rc<Value> {
        if s.matched.is_empty() { ty } else { self.matched_in(s, &ty) }
    }

    /// The same, by what `ty` says alone.
    fn rep_as(&self, s: &Scope, ty: &Rc<Value>) -> Rep {
        self.rep_by_head(s, ty).or_else(|| self.computed(s, ty, &mut Vec::new())).unwrap_or(Rep::Computed)
    }

    /// The same, of a type that its head says how values of are represented:
    /// `None` for one that computes.
    fn rep_by_head(&self, s: &Scope, ty: &Rc<Value>) -> Option<Rep> {
        Some(match &*self.chk.force(ty.clone()) {
            Value::LitTy(Builtin::Int) => Rep::I64,
            Value::LitTy(Builtin::Bool) => Rep::Bool,
            Value::LitTy(Builtin::Unit) => Rep::Unit,
            Value::LitTy(Builtin::Str) => Rep::Str,
            Value::LitTy(Builtin::Char) => Rep::Char,
            Value::LitTy(Builtin::Float) => Rep::F64,
            Value::LitTy(Builtin::Float32) => Rep::F32,
            Value::LitTy(b) if b.width().is_some() => Rep::Word(b.width().expect("guarded")),
            Value::LitTy(_) | Value::Type(_) | Value::Row(_) => Rep::Erased,
            Value::Pi { .. } | Value::BoxTy(..) | Value::Once(_) => Rep::Ptr,
            Value::Comp(a, _) => self.rep_as(s, a),
            Value::Opaque(ANY | HEAP, _, _) => Rep::Any,
            // a data type is on the heap; an effect is no value at all
            Value::Opaque(u, _, _) if self.chk.datas.contains_key(u) => Rep::Ptr,
            // a codata value is an object, as a closure is
            Value::Opaque(u, _, _) if self.chk.codatas.contains_key(u) => Rep::Ptr,
            // an array: a heap object
            Value::Opaque(u, _, _) if self.chk.natives.get(u).is_some_and(|n| n.native.is_type()) => Rep::Ptr,
            Value::Opaque(u, _, _) if self.chk.effects.contains_key(u) => Rep::Erased,
            // a type variable, which a descriptor stands for
            // or a type family, applied to something
            Value::Rigid(l, _, sp) if sp.iter().all(|e| matches!(e, Elim::App(_))) => match s.ctx.types.get(*l) {
                Some((_, ty)) => self.family_at(s, *l, ty, sp),
                None => Rep::Computed,
            },
            v => {
                let (l, i) = self.field_of(v, 4)?;
                Rep::Field(l, i)
            }
        })
    }

    /// How values of a type that computes, and is stuck, are represented, if
    /// whatever it computes to they are alike: an `i64` if every alternative
    /// is `Int`, and `any`, which takes a pointer or a string as it is, if
    /// every one is one or the other. `None` if it only goes round again, as
    /// `Printf` does where a format has no more to it than its tail:
    /// `seen` is the recursive families being looked into.
    fn computed(&self, s: &Scope, ty: &Rc<Value>, seen: &mut Vec<(usize, Vec<Option<Rc<Core>>>)>) -> Option<Rep> {
        let ty = self.chk.force(ty.clone());
        if let Value::Opaque(u, _, sp) = &*ty {
            if !self.chk.transparent.contains_key(u) {
                return Some(Rep::Computed);
            }
            // a recursive family: at any values at all, so that it is the
            // same one wherever it comes round, if at the same types
            let Some(mut kind) = self.chk.constants.get(u).cloned() else { return Some(Rep::Computed) };
            let (mut at, mut types) = (Vec::new(), Vec::new());
            for (i, e) in sp.iter().enumerate() {
                let (Value::Pi { dom, cod, .. }, Elim::App(a)) = (&*self.chk.force(kind), e) else { return Some(Rep::Computed) };
                let former = self.former(dom).is_some();
                types.push(former.then(|| self.chk.quote(TOP, a.clone())));
                let a = if former { a.clone() } else { vvar(FRESH + seen.len() * 64 + i, "x") };
                kind = self.chk.apply(cod, a.clone());
                at.push(Elim::App(a));
            }
            let entry = (*u, types);
            if seen.iter().any(|(v, types)| *v == entry.0 && *types == entry.1) {
                return None;
            }
            if seen.len() > 8 {
                return Some(Rep::Computed);
            }
            let Some(v) = self.chk.unfold_stuck(*u, &at) else { return Some(Rep::Computed) };
            seen.push(entry);
            let rep = self.alternatives(s, &v, seen);
            seen.pop();
            return rep;
        }
        self.alternatives(s, &ty, seen)
    }

    /// The rest of [`Self::computed`]: what each alternative of the `case`
    /// `v` is stuck on is, if they are alike.
    fn alternatives(&self, s: &Scope, v: &Rc<Value>, seen: &mut Vec<(usize, Vec<Option<Rc<Core>>>)>) -> Option<Rep> {
        let sp = match &**v {
            Value::Rigid(_, _, sp) | Value::Opaque(_, _, sp) | Value::Stuck(_, sp) => sp,
            _ => return Some(self.rep_by_head(s, v).unwrap_or(Rep::Computed)),
        };
        let Some(at) = sp.iter().position(|e| matches!(e, Elim::Case(..))) else { return Some(self.rep_by_head(s, v).unwrap_or(Rep::Computed)) };
        let Elim::Case(env, alts) = &sp[at] else { unreachable!("found above") };
        let mut all: Option<Rep> = None;
        for alt in alts.iter() {
            let env = alt.vars.iter().enumerate().fold(env.clone(), |env, (i, x)| env.push(vvar(FRESH + (seen.len() * 64) + 32 + i, x.clone())));
            let body = self.chk.apply_spine(self.chk.eval(&env, &alt.body), &sp[at + 1..].to_vec());
            let body = self.chk.force(body);
            let rep = match &*body {
                Value::Rigid(_, _, sp) | Value::Opaque(_, _, sp) | Value::Stuck(_, sp) if sp.iter().any(|e| matches!(e, Elim::Case(..))) => {
                    self.alternatives(s, &body, seen)
                }
                Value::Opaque(u, _, _) if self.chk.transparent.contains_key(u) => self.computed(s, &body, seen),
                _ => Some(self.rep_by_head(s, &body).unwrap_or(Rep::Computed)),
            };
            all = match (all, rep) {
                (None, rep) | (rep, None) => rep,
                (Some(a), Some(b)) if a == b => Some(a),
                // (and the unit value, which nothing looks at)
                (Some(Rep::Ptr | Rep::Str | Rep::Any | Rep::Unit), Some(Rep::Ptr | Rep::Str | Rep::Any | Rep::Unit)) => Some(Rep::Any),
                _ => return Some(Rep::Computed),
            };
        }
        all
    }

    /// What the type former at `l`, of kind `kind`, is at the arguments
    /// `sp`.
    fn family_at(&self, s: &Scope, l: Lvl, kind: &Rc<Value>, sp: &[Elim]) -> Rep {
        let (mut kind, mut lvl) = (self.chk.force(kind.clone()), s.ctx.lvl);
        let mut types = Vec::new();
        for e in sp {
            let (Value::Pi { name, dom, cod, .. }, Elim::App(a)) = (&*kind, e) else { return Rep::Computed };
            if matches!(*self.chk.force(dom.clone()), Value::Type(_)) {
                types.push(self.rep(s, a));
            }
            let next = self.chk.force(self.chk.apply(cod, vvar(lvl, name.clone())));
            lvl += 1;
            kind = next;
        }
        if !matches!(*kind, Value::Type(_)) {
            return Rep::Computed;
        }
        if types.is_empty() {
            return Rep::Var(l);
        }
        self.applied_to(l, types)
    }

    /// The [`Rep::Of`] of the family at `l`, at `types`.
    fn applied_to(&self, l: Lvl, types: Vec<Rep>) -> Rep {
        let mut applied = self.applied.borrow_mut();
        let known = (l, types);
        let at = applied.iter().position(|k| *k == known).unwrap_or_else(|| {
            applied.push(known);
            applied.len() - 1
        });
        Rep::Of(at as u32)
    }

    /// The family a [`Rep::Of`] is of, and the types it is at.
    pub fn applied(&self, of: u32) -> (Lvl, Vec<Rep>) {
        self.applied.borrow()[of as usize].clone()
    }

    /// Every variable a representation is told by.
    pub fn told_by(&self, r: Rep) -> Vec<Lvl> {
        match r {
            Rep::Var(l) | Rep::Field(l, _) => vec![l],
            Rep::Of(of) => {
                let (l, args) = self.applied(of);
                std::iter::once(l).chain(args.into_iter().flat_map(|a| self.told_by(a))).collect()
            }
            Rep::Stuck(at) => {
                let told = std::cell::RefCell::new(Vec::new());
                self.stuck.borrow()[at as usize].transform(0, &|c, d| {
                    if let Core::Var(i, _) = &**c {
                        if *i >= d && !told.borrow().contains(&(TOP + d - i - 1)) {
                            told.borrow_mut().push(TOP + d - i - 1);
                        }
                    }
                    None
                });
                told.into_inner()
            }
            _ => Vec::new(),
        }
    }

    /// Whether `ty` is the kind of a type former, `Type` or a function that
    /// ends in it, and how many types such a one takes: none for a type, or
    /// for a family over values.
    fn former(&self, ty: &Rc<Value>) -> Option<usize> {
        let (mut kind, mut lvl, mut types) = (self.chk.force(ty.clone()), 1 << 32, 0);
        loop {
            match &*kind.clone() {
                Value::Type(_) => return Some(types),
                Value::Pi { name, dom, cod, .. } => {
                    if matches!(*self.chk.force(dom.clone()), Value::Type(_)) {
                        types += 1;
                    }
                    kind = self.chk.force(self.chk.apply(cod, vvar(lvl, name.clone())));
                    lvl += 1;
                }
                _ => return None,
            }
        }
    }

    /// How the values of the type former `ty` (a term in `s`) are
    /// represented, whatever it is applied to: with the level each type it
    /// takes was given, as if bound after everything in `s`.
    pub fn rep_of_former(&mut self, s: &Scope, ty: &Rc<Core>) -> (Rep, Vec<Lvl>) {
        let v = self.chk.eval(&s.ctx.env, ty);
        let Some(kind) = self.ty(s, ty) else { return (Rep::Computed, Vec::new()) };
        self.rep_of_kind(s, v, kind)
    }

    /// The same, of the type former `v`, of kind `kind`.
    fn rep_of_kind(&self, s: &Scope, mut v: Rc<Value>, kind: Rc<Value>) -> (Rep, Vec<Lvl>) {
        let mut kind = self.chk.force(kind);
        // (copied only to bind something in it: it is the whole scope)
        let (mut inner, mut types) = (std::borrow::Cow::Borrowed(s), Vec::new());
        while let Value::Pi { name, dom, cod, .. } = &*kind.clone() {
            let lvl = inner.ctx.lvl;
            if matches!(*self.chk.force(dom.clone()), Value::Type(_)) {
                types.push(lvl);
            }
            let x = vvar(lvl, name.clone());
            inner = std::borrow::Cow::Owned(inner.with(inner.ctx.bind(None, name, dom.clone())));
            v = self.chk.vapp(v, x.clone());
            kind = self.chk.force(self.chk.apply(cod, x));
        }
        (self.rep(&inner, &v), types)
    }

    /// The variable a type former is, if it is one and nothing more.
    pub fn bare_variable(&self, s: &Scope, ty: &Rc<Core>) -> Option<Lvl> {
        match &*self.chk.force(self.chk.eval(&s.ctx.env, ty)) {
            Value::Rigid(l, _, sp) if sp.is_empty() => Some(*l),
            _ => None,
        }
    }

    /// The record variable and the field of it that a type is, if it is
    /// one: a `case` on the variable choosing a field that is a type, or a
    /// definition that unfolds to one (`Elem c @{d}`, through
    /// `Container.Elem d`), at most `depth` deep.
    fn field_of(&self, v: &Value, depth: usize) -> Option<(Lvl, usize)> {
        match v {
            // (a family's, `F b`, is as it is for every `b`)
            Value::Rigid(l, _, sp) => {
                let [Elim::Case(_, alts), given @ ..] = sp.as_slice() else { return None };
                if !given.iter().all(|e| matches!(e, Elim::App(_))) {
                    return None;
                }
                let [alt] = alts.as_slice() else { return None };
                let Head::Con(ctor) = alt.head else { return None };
                let mut body = &alt.body;
                while let Core::Runtime(_, inner) = &**body {
                    body = inner;
                }
                let Core::Var(k, _) = &**body else { return None };
                let field = alt.vars.len().checked_sub(k + 1)?;
                self.type_fields(ctor).iter().any(|(i, _)| *i == field).then_some((*l, field))
            }
            Value::Opaque(u, _, sp) if depth > 0 => {
                let v = self.chk.unfold_stuck(*u, sp)?;
                self.field_of(&v, depth - 1)
            }
            _ => None,
        }
    }

    /// What a constructor's value holds of each of its arguments that is a
    /// type or a family, the erased ones first: for one, how many types it
    /// takes, as [`Self::former`] says; `None` for anything else, and for one
    /// the value's own type tells, as an `a` of `Just : a -> Maybe a`.
    ///
    /// What a type makes of how a value is held is a descriptor, and one a
    /// constructor takes and its type does not say is nowhere else: the `a`
    /// of `Sh : a -> (a -> String) -> Sh`, or the `b` of `Fst : Ex (a, b) ->
    /// Ex a`. So it is in the value, as a function is given one for its `{a :
    /// Type}`.
    pub fn held_types(&self, ctor: usize) -> Vec<Option<usize>> {
        let Some(mut ty) = self.chk.constants.get(&ctor).cloned() else { return Vec::new() };
        let params = self.ctor_params(ctor);
        let base = self.scope().ctx.lvl;
        let mut out = Vec::new();
        while let Value::Pi { name, dom, cod, .. } = &*self.chk.force(ty.clone()) {
            let lvl = base + out.len();
            out.push(self.former(dom));
            ty = self.chk.apply(cod, vvar(lvl, name.clone()));
        }
        if let Value::Opaque(_, _, sp) = &*self.chk.force(self.chk.split_comp(ty).0) {
            for e in sp {
                let Elim::App(a) = e else { continue };
                if let Value::Rigid(l, _, sp) = &*self.chk.force(a.clone()) {
                    if sp.is_empty() && (base..base + params).contains(l) {
                        out[*l - base] = None;
                    }
                }
            }
        }
        out
    }

    /// A constructor's fields that are types, or families over values, each
    /// by its place among a
    /// `case` alternative's variables (after the constructor's parameters),
    /// with its name: what a record holds as descriptors at run time.
    pub fn type_fields(&self, ctor: usize) -> Vec<(usize, String)> {
        let Some(mut ty) = self.chk.constants.get(&ctor).cloned() else { return Vec::new() };
        let params = self.ctor_params(ctor);
        let mut lvl = self.scope().ctx.lvl;
        let mut out = Vec::new();
        let mut i = 0;
        while let Value::Pi { name, dom, cod, .. } = &*self.chk.force(ty.clone()) {
            if i >= params && self.former(dom) == Some(0) {
                out.push((i, name.clone()));
            }
            ty = self.chk.apply(cod, vvar(lvl, name.clone()));
            lvl += 1;
            i += 1;
        }
        out
    }

    /// The fields that are types of the record a value of type `ty` is, if
    /// it is a record (a data type with one constructor) with any: its
    /// constructor, and those fields (see [`Self::type_fields`]).  A
    /// parameter of such a type comes with a descriptor for each.
    pub fn record_type_fields(&self, ty: &Rc<Value>) -> Option<(usize, Vec<(usize, String)>)> {
        let Value::Opaque(u, _, _) = &*self.chk.force(ty.clone()) else { return None };
        let [ctor] = self.chk.datas.get(u)?.as_slice() else { return None };
        let fields = self.type_fields(*ctor);
        (!fields.is_empty()).then_some((*ctor, fields))
    }

    /// The type that field `field` of `record`, whose constructor is `ctor`,
    /// holds, as a term: a `case` that reads it off.
    pub fn field_of_record(&self, record: &Rc<Core>, ctor: usize, field: usize) -> Option<Rc<Core>> {
        let info = self.chk.ctors.get(&ctor)?;
        // (the field by its own name, which a message may say)
        let name = self.type_fields(ctor).into_iter().find(|f| f.0 == field).map_or_else(|| format!("#f{field}"), |f| f.1);
        let vars: Vec<String> = (0..info.params + info.fields).map(|i| if i == field { name.clone() } else { format!("#f{i}") }).collect();
        let k = vars.len() - 1 - field;
        let alt = CaseAlt { head: Head::Con(ctor), name: info.name.clone(), vars, body: Rc::new(Core::Var(k, name)) };
        Some(Rc::new(Core::Case(record.clone(), Rc::new(vec![alt]))))
    }

    /// How a value of the type that field `field` of `record` (a term in
    /// `s`, of a record whose constructor is `ctor`) holds is represented:
    /// what a descriptor passed with the record says.
    pub fn field_rep(&mut self, s: &Scope, record: &Rc<Core>, ctor: usize, field: usize) -> Rep {
        let Some(c) = self.field_of_record(record, ctor, field) else { return Rep::Computed };
        let v = self.chk.eval(&s.ctx.env, &c);
        let whole = v.clone();
        // (a family: what it makes of anything)
        let mut v = self.chk.force(v);
        let mut given = 0;
        while let Value::Lam(x, cl) = &*v.clone() {
            v = self.chk.force(self.chk.apply(cl, vvar(FRESH + given, x.clone())));
            given += 1;
        }
        // (one that computes, whatever is given it: the record was told that
        // what is of it is `any`, see [`Self::walk`])
        match self.rep(s, &v) {
            r if r.is_unknown() && self.steady(s, &whole) => Rep::Any,
            r => r,
        }
    }

    /// What the record `record`, of type `ty`, is to a function given it, if a
    /// field of its that is a family is one that computes: [`ANY`] is there
    /// for that, and the rest is as it is.
    fn told_record(&mut self, s: &Scope, ty: &Rc<Value>, record: &Rc<Core>) -> Option<Rc<Value>> {
        let (ctor, fields) = self.record_type_fields(ty)?;
        let any: Vec<usize> = fields.iter().map(|f| f.0).filter(|f| self.field_rep(s, record, ctor, *f) == Rep::Any).collect();
        if any.is_empty() {
            return None;
        }
        let info = self.chk.ctors.get(&ctor)?.clone();
        let mut args = Vec::new();
        for i in 0..info.params + info.fields {
            args.push(Elim::App(match any.contains(&i) {
                true => Rc::new(Value::Opaque(ANY, "any".into(), Vec::new())),
                false => {
                    let c = self.field_of_record(record, ctor, i)?;
                    self.chk.eval(&s.ctx.env, &c)
                }
            }));
        }
        Some(Rc::new(Value::Opaque(ctor, info.name.as_str().into(), args)))
    }

    /// Whether a binder of type `ty` (a term in `s`) is a type parameter,
    /// or a type family: what a descriptor stands for at run time. And how
    /// many types it takes, which what it is may depend on.
    pub fn type_binder(&mut self, s: &Scope, ty: &Rc<Core>) -> Option<usize> {
        let v = self.chk.eval(&s.ctx.env, ty);
        self.former(&v)
    }

    /// The kind of the effect variable a binder of type `ty` binds:
    /// `Some(false)` for `Effect`, `Some(true)` for `Effect []` (one that
    /// may stand for an effect resumed more than once), `None` for a binder
    /// of anything else.
    pub fn effect_binder_kind(&mut self, s: &Scope, ty: &Rc<Core>) -> Option<bool> {
        let v = self.chk.eval(&s.ctx.env, ty);
        self.chk.row_kind(&v)
    }

    /// Declare the recursive definition `u`, inside another, of type `ty`,
    /// said where `at` variables were in scope, as linking has put it: the
    /// variable at each level `l` is now at `moved(l)`. (Its type may mention
    /// the variables of the one it is in, and linking puts the packages
    /// before it in front of them.)
    pub fn declare_local(&mut self, u: usize, at: Lvl, ty: &Rc<Core>, moved: impl Fn(Lvl) -> Lvl) {
        let env = (0..at).fold(super::value::Env::empty(), |env, l| env.push(vvar(moved(l), "x")));
        let ty = self.chk.eval(&env, ty);
        self.chk.constants.insert(u, ty);
    }

    /// Declare `copy`, the recursive definition `u` inside another again, with
    /// the variables it is defined under, `at` of them, at `moved` of each.
    pub fn declare_copy(&mut self, u: usize, copy: usize, at: Lvl, moved: impl Fn(Lvl) -> Lvl) {
        let Some(ty) = self.chk.constants.get(&u).cloned() else { return };
        let ty = self.chk.quote(at, ty);
        self.declare_local(copy, at, &ty, moved);
    }

    /// The name and kind of the effect variable at `lvl` in `s`, as
    /// [`Typer::effect_binder_kind`] gives it, or `None` if it binds
    /// anything else.
    pub fn effect_var(&self, s: &Scope, lvl: Lvl) -> Option<(String, bool)> {
        let (name, ty) = &s.ctx.types[lvl];
        self.chk.row_kind(ty).map(|many| (name.clone(), many))
    }

    /// Whether the term `c` (in `s`) is a type or a type family, what an
    /// argument for a type parameter is, and how many types it takes.
    pub fn type_args(&mut self, s: &Scope, c: &Rc<Core>) -> Option<usize> {
        let t = self.ty(s, c)?;
        self.former(&t)
    }

    /// The parameters a term (in `s`) of function type still takes, as its
    /// type says: each one's representation (in `s`, so a type variable of
    /// the function's own is [`Rep::Computed`]), whether it is a type parameter
    /// and of how many types, whether it is erased, and whether it is a record with fields that are
    /// types (which a descriptor for each comes with).  What a partial
    /// application waits for, at most `n` of them; and how what it then
    /// gives is represented.
    pub fn function_params(&mut self, s: &Scope, c: &Rc<Core>, n: usize) -> (Vec<(Rep, Option<usize>, bool, bool)>, Rep) {
        let Some(mut t) = self.ty(s, c) else { return (Vec::new(), Rep::Computed) };
        // (a variable of the function's own is not in `s`)
        let outer = |this: &Self, r: Rep| if this.told_by(r).iter().any(|l| *l >= s.ctx.lvl) { Rep::Computed } else { r };
        let mut inner = s.clone();
        let mut out = Vec::new();
        while let (true, Value::Pi { name, grade, dom, cod, .. }) = (out.len() < n, &*self.known(&inner, &t)) {
            let is_type = self.former(dom);
            let erased = self.chk.to_poly(self.chk.force(grade.clone())).as_constant().is_some_and(|g| g.is_zero());
            let rep = outer(self, self.rep(&inner, dom));
            out.push((rep, is_type, erased, !erased && self.record_type_fields(dom).is_some()));
            let lvl = inner.ctx.lvl;
            inner = inner.with(inner.ctx.bind(None, name, dom.clone()));
            t = self.chk.split_comp(self.chk.apply(cod, vvar(lvl, name.clone()))).0;
        }
        let result = outer(self, self.rep(&inner, &t));
        (out, result)
    }

    /// Whether a value of type `ty` (in `s`) is a function that takes `n`
    /// values one after another, none a type, erased, a record with fields
    /// that are types, or of a type that computes: what may be given all `n`
    /// at once.
    pub fn takes_values(&self, s: &Scope, ty: &Rc<Value>, n: usize) -> bool {
        let (mut t, mut inner) = (self.chk.split_comp(ty.clone()).0, s.clone());
        for _ in 0..n {
            let Value::Pi { name, grade, dom, cod, .. } = &*self.known(&inner, &t) else { return false };
            let erased = self.chk.to_poly(self.chk.force(grade.clone())).as_constant().is_some_and(|g| g.is_zero());
            if erased || self.former(dom).is_some() || self.record_type_fields(dom).is_some() {
                return false;
            }
            // (each held as its type says, where the function is: not as what
            // a type that computes, or the one before, makes it)
            let plain = matches!(
                self.rep(&inner, dom),
                Rep::I64 | Rep::Word(_) | Rep::F64 | Rep::F32 | Rep::Bool | Rep::Unit | Rep::Str | Rep::Char | Rep::Ptr | Rep::Var(_)
            );
            if !plain {
                return false;
            }
            let lvl = inner.ctx.lvl;
            inner = inner.with(inner.ctx.bind(None, name, dom.clone()));
            t = self.chk.split_comp(self.chk.apply(cod, vvar(lvl, name.clone()))).0;
        }
        true
    }

    /// `head` given only some of its arguments, `args` (in `s`), as a
    /// function that takes the rest and calls it: what is computed for
    /// those given, once, and a lambda for each still to come, which says
    /// what its type is. `None` if it is of no function type.
    pub fn expanded(&mut self, s: &Scope, whole: &Rc<Core>, head: &Rc<Core>, args: &[Rc<Core>]) -> Option<Rc<Core>> {
        let shifted = |c: &Rc<Core>, by: usize| {
            c.transform(0, &|c, d| match &**c {
                Core::Var(i, x) if *i >= d => Some(Rc::new(Core::Var(i + by, x.clone()))),
                _ => None,
            })
        };
        let there = is_there;
        let mut t = self.ty(s, whole)?;
        // each argument to compute, with how many are before it
        let mut lets: Vec<(usize, Rc<Core>)> = Vec::new();
        for a in args {
            if !there(a) && self.type_args(s, a).is_none() {
                lets.push((lets.len(), a.clone()));
            }
        }
        let base = s.ctx.lvl + lets.len();
        let mut binds = Vec::new();
        // (what it still takes is bound after what is computed first)
        let mut inner = lets.iter().fold(s.clone(), |s, _| self.bind_unknown(&s, "given"));
        while let Value::Pi { name, grade, dom, cod, .. } = &*self.known(&inner, &t) {
            let lvl = base + binds.len();
            inner = self.bind_value(&inner, name, dom);
            let grade = self.chk.to_poly(self.chk.force(grade.clone())).as_constant();
            binds.push((name.clone(), grade, self.chk.quote(lvl, dom.clone())));
            t = self.chk.apply(cod, vvar(lvl, name.clone()));
        }
        if binds.is_empty() {
            return None;
        }
        let all = lets.len() + binds.len();
        let mut body = shifted(head, all);
        let mut computed = 0;
        for a in args {
            let a = match lets.get(computed) {
                Some((_, c)) if Rc::ptr_eq(c, a) => {
                    computed += 1;
                    Rc::new(Core::Var(all - computed, "given".into()))
                }
                _ => shifted(a, all),
            };
            body = Rc::new(Core::App(body, a));
        }
        for (i, (x, grade, _)) in binds.iter().enumerate() {
            let x = Rc::new(Core::Var(binds.len() - 1 - i, x.clone()));
            let erased = grade.is_some_and(|g| g.is_zero());
            body = Rc::new(Core::App(body, if erased { Rc::new(Core::Runtime(Note::Erased, x)) } else { x }));
        }
        for (x, grade, ty) in binds.into_iter().rev() {
            body = Rc::new(Core::Runtime(Note::Binds { grade, ty: Some(ty) }, Rc::new(Core::Lam(x, body))));
        }
        for (before, c) in lets.into_iter().rev() {
            body = Rc::new(Core::Let("given".into(), shifted(&c, before), body));
        }
        Some(body)
    }

    /// What `head` (in `s`) is given and gives back, applied to `args`.
    ///
    /// A type that computes, `Of b`, or a family that does, `Of`, given for
    /// a type parameter has no descriptor that says how a value of it is
    /// represented. So the head is told that it is `any`, and a value of it
    /// goes in that form, and comes back in it ([`Rep::Any`]): a word in a
    /// box. That is only so of a value that the head takes or gives as it
    /// is. Inside another, a `List (Of b)` or a function that gives an `Of
    /// b`, it is as it is where the other was made, which the head would
    /// take for a box: then the application is `spoiled`. `told` says which
    /// variables, by level, are there when the program runs, which may tell
    /// what the type is (see [`Rep::Stuck`]). `wrapped` is which arguments
    /// are functions that have been made ones of `any`.
    pub fn walk(&mut self, s: &Scope, told: &dyn Fn(Lvl) -> bool, wrapped: &[bool], head: &Rc<Core>, args: &[Rc<Core>]) -> Option<Walk> {
        let mut t = self.ty(s, head)?;
        let constructor = matches!(&**head, Core::Opaque(u, _) if self.chk.ctors.contains_key(u));
        let operation = matches!(&**head, Core::Opaque(u, _) if self.chk.ops.contains_key(u));
        // what its effect is of, the clause that handles it knows as it is
        // here, and takes what is of it so: only what is the operation's own
        // is it told of
        let theirs = match &**head {
            Core::Opaque(u, _) => self.effect_params(*u),
            _ => 0,
        };
        // (a type that a constructor holds, its values are told of as a
        // function is of one it is given)
        let held = match &**head {
            Core::Opaque(u, _) if constructor => self.held_types(*u),
            _ => Vec::new(),
        };
        let (mut of_value, mut of_type) = (false, false);
        let mut out = Walk { args: Vec::new(), result: Rep::Computed, waits: false, spoiled: None, by: None, wraps: Vec::new(), applied: None };
        // (the same, of the types given as they are)
        let mut plain = t.clone();
        let (mut marked, mut doms, mut steady) = (None, Vec::new(), true);
        let mut heap = false;
        for (i, a) in args.iter().enumerate() {
            let here = match &*self.known(s, &plain) {
                Value::Pi { dom, cod, .. } => Some((dom.clone(), cod.clone())),
                _ => None,
            };
            let Value::Pi { grade, dom, cod, .. } = &*self.known(s, &t) else {
                if here.is_none() || marked.is_none() && !heap {
                    return None;
                }
                out.applied = Some(i);
                break;
            };
            let zero = self.chk.to_poly(self.chk.force(grade.clone())).as_constant().is_some_and(|g| g.is_zero());
            let n = self.former(dom);
            let mut v = if n.is_some() || cod.body.mentions(0) { self.chk.eval(&s.ctx.env, a) } else { Rc::new(Value::Error) };
            if constructor && n.is_some() {
                // (a family is what it is here, as it is where the value is
                // matched on: see `alt_reps`)
                v = self.data_in(s, v);
            }
            out.args.push(if n.is_some() { Rep::Desc } else { self.rep(s, dom) });
            if n.is_none() && !zero && wrapped.get(i) != Some(&true) {
                match &here {
                    Some((logical, _)) if (!constructor || of_value) && self.converts(s.ctx.lvl, dom) => out.wraps.push((i, logical.clone(), dom.clone())),
                    _ => doms.push(dom.clone()),
                }
            }
            if let Some((_, cod)) = here {
                plain = self.chk.apply(&cod, v.clone());
            }
            // (a record with a family in it that computes, which the head is
            // told of as it is of one it is given itself)
            if !constructor && n.is_none() {
                if let Some(told) = self.told_record(s, dom, a) {
                    marked = marked.or_else(|| Some(self.text(s, a)));
                    v = told;
                }
            }
            let given = if n.is_some() { self.rep_of_kind(s, v.clone(), dom.clone()).0 } else { Rep::Desc };
            // (one that can be told when the program runs is: see `Stuck`)
            if i >= theirs && given.is_unknown() && !self.can_tell(given, told) {
                // (what a constructor holds of a type is as it is, and so
                // is never made `any`; of a family, as it is told)
                let same = self.steady(s, &v);
                let own = i < held.len() && held[i].is_some();
                if !constructor || same || own {
                    of_value |= own;
                    of_type |= constructor && !own;
                    steady &= same;
                    marked = marked.or(Some(self.value_text(s, &v)));
                    v = Rc::new(Value::Opaque(ANY, "any".into(), Vec::new()));
                    // (its descriptor: see `Lower::arguments`)
                    *out.args.last_mut().expect("just made") = Rep::Any;
                } else if out.spoiled.is_none() && self.told_by(given).iter().any(|l| *l >= s.ctx.lvl) && self.keeps(s, cod) {
                    // (`F a`, where `F True b` is an `Int` and `F False b` an
                    // `Of b`: what is of it is kept as it is for the one and
                    // as `any` for the other, and it is not known which)
                    out.spoiled = Some(self.value_text(s, &v));
                    out.by = self.told_by(given).into_iter().filter(|l| *l < s.ctx.lvl).min().map(|l| self.name_of(s, l));
                }
            }
            if n.is_some() && given == Rep::Any {
                (v, heap) = (Rc::new(Value::Opaque(HEAP, "any".into(), Vec::new())), true);
            }
            t = self.chk.apply(cod, v);
        }
        out.result = self.rep(s, &self.chk.split_comp(t.clone()).0);
        if marked.is_some() {
            // what it still takes, and gives in the end
            let rest = self.chk.split_comp(t.clone()).0;
            out.waits = matches!(*self.known(s, &rest), Value::Pi { .. }) && self.told_any(s.ctx.lvl, &t);
        }
        if marked.is_some() && (!constructor || of_value) {
            // (what an operation takes and gives is `any` at its handler too,
            // whatever its effect is told)
            let seen = &mut Vec::new();
            // (of two families, one it is told of and one its type is, what is
            // of which is not known)
            let both = of_value && of_type;
            if both || doms.iter().any(|d| self.spoils(s.ctx.lvl, d, steady, seen)) || self.rest_spoils(s.ctx.lvl, &t, operation, steady, seen) {
                (out.spoiled, out.by) = (marked, None);
            }
        }
        Some(out)
    }

    /// Whether a constructor, what is left of whose type is `rest` of a
    /// family, has a field there when the program runs that is of it.
    fn keeps(&self, s: &Scope, rest: &super::value::Closure) -> bool {
        let mut at = self.chk.apply(rest, Rc::new(Value::Opaque(ANY, "any".into(), Vec::new())));
        let mut lvl = s.ctx.lvl;
        while let Value::Pi { name, grade, dom, cod, .. } = &*self.chk.force(at.clone()) {
            let zero = self.chk.to_poly(self.chk.force(grade.clone())).as_constant().is_some_and(|g| g.is_zero());
            if !zero && self.told_any(lvl, dom) {
                return true;
            }
            at = self.chk.apply(cod, vvar(lvl, name.clone()));
            lvl += 1;
        }
        false
    }

    /// Whether a type given, a family over values, is the same whatever is
    /// matched on here: one that computes from what it is given alone.
    fn steady(&self, s: &Scope, v: &Rc<Value>) -> bool {
        let c = self.chk.quote(TOP, v.clone());
        // a variable bound here in it
        let (free, base) = (std::cell::Cell::new(false), self.scope().ctx.lvl);
        c.transform(0, &|c, d| {
            if let Core::Var(i, _) = &**c {
                let lvl = TOP + d - i - 1;
                if lvl >= base && lvl < s.ctx.lvl {
                    free.set(true);
                }
            }
            None
        });
        !free.get()
    }

    /// Whether something of type `ty` (in a context of `lvl`) that mentions
    /// [`ANY`] has in it what is of it: not if it is so itself, or is
    /// data of a family whose constructors hold what it makes as it is. What
    /// that is must be the same wherever the data goes (`steady`): an `Of
    /// b` is an `Int` where `b` is `True`.
    fn spoils(&self, lvl: Lvl, ty: &Rc<Value>, steady: bool, seen: &mut Vec<(usize, usize)>) -> bool {
        let mentioned = |v: &Rc<Value>| self.told_any(lvl, v);
        if !mentioned(ty) {
            return false;
        }
        match &*self.chk.force(ty.clone()) {
            // (whatever it is at: what a family that computes makes is `any`
            // there as anywhere)
            Value::Opaque(ANY, ..) => false,
            Value::Comp(a, e) => mentioned(e) || self.spoils(lvl, a, steady, seen),
            Value::Opaque(u, _, sp) if self.chk.datas.contains_key(u) => sp.iter().enumerate().any(|(i, e)| match e {
                Elim::App(a) if matches!(&*self.chk.force(a.clone()), Value::Opaque(ANY, _, sp) if sp.is_empty()) => !steady || self.holds(*u, i, seen),
                // (a value, as a length is, is held the same whatever it is of)
                Elim::App(a) => mentioned(a) && self.takes_type(*u, i),
                _ => true,
            }),
            _ => true,
        }
    }

    /// Whether `ty`, as [`Typer::walk`] marks it, is of a function that takes
    /// or gives what is `any` there, and nothing that has that inside it but
    /// other such functions.
    fn converts(&self, lvl: Lvl, ty: &Rc<Value>) -> bool {
        if !self.told_any(lvl, ty) {
            return false;
        }
        let f = self.chk.split_comp(ty.clone()).0;
        let Value::Pi { .. } = &*self.chk.force(f.clone()) else { return false };
        let fits = |t: &Rc<Value>| {
            let (t, e) = self.chk.split_comp(t.clone());
            let plain = match &*self.chk.force(t.clone()) {
                Value::Pi { .. } => true,
                Value::Opaque(ANY, ..) => true,
                _ => false,
            };
            !self.told_any(FRESH, &e) && (!self.told_any(FRESH, &t) || plain)
        };
        let (mut at, mut lvl) = (f, lvl);
        while let Value::Pi { name, dom, cod, .. } = &*self.chk.force(self.chk.split_comp(at.clone()).0) {
            let inner = matches!(*self.chk.force(dom.clone()), Value::Pi { .. });
            if self.former(dom).is_some() || !fits(dom) || (inner && self.told_any(lvl, dom) && !self.converts(lvl, dom)) {
                return false;
            }
            at = self.chk.apply(cod, vvar(lvl, name.clone()));
            lvl += 1;
            if !fits(&at) {
                return false;
            }
        }
        true
    }

    /// A function type's argument, and what it gives of the variable that
    /// would be bound next in `s`: its name, whether it is erased, its type,
    /// and the type of what comes back.
    pub fn arrow(&self, s: &Scope, ty: &Rc<Value>) -> Option<(String, bool, Rc<Value>, Rc<Value>)> {
        let Value::Pi { name, grade, dom, cod, .. } = &*self.known(s, ty) else { return None };
        let zero = self.chk.to_poly(self.chk.force(grade.clone())).as_constant().is_some_and(|g| g.is_zero());
        Some((name.clone(), zero, dom.clone(), self.chk.split_comp(self.chk.apply(cod, vvar(s.ctx.lvl, name.clone()))).0))
    }

    /// The functions among what `head` takes (in `s`) that take something
    /// erased, and no type: each with its place, its name, and what those are
    /// called.
    pub fn takes_erasing(&mut self, s: &Scope, head: &Rc<Core>, args: &[Rc<Core>]) -> Vec<(usize, String, Vec<String>)> {
        let mut out = Vec::new();
        let Some(mut t) = self.ty(s, head) else { return out };
        for (i, a) in args.iter().enumerate() {
            let Value::Pi { name, dom, cod, .. } = &*self.known(s, &t) else { break };
            let (mut erased, mut ty, mut s2) = (Vec::new(), dom.clone(), s.clone());
            while let Some((x, zero, dom, cod)) = self.arrow(&s2, &ty) {
                if zero && self.former(&dom).is_none() {
                    erased.push(x.clone());
                }
                s2 = self.bind_value(&s2, &x, &dom);
                ty = cod;
            }
            if !erased.is_empty() {
                out.push((i, name.clone(), erased));
            }
            t = self.given(s, cod, a);
        }
        out
    }

    /// How each value a function type takes, or gives in the end, is
    /// represented, and each that a function it takes does.
    pub fn arrow_reps(&self, s: &Scope, ty: &Rc<Value>) -> Vec<Rep> {
        let (mut out, mut ty, mut s) = (Vec::new(), self.chk.split_comp(ty.clone()).0, s.clone());
        while let Some((name, erased, dom, cod)) = self.arrow(&s, &ty) {
            if !erased {
                out.extend(self.arrow_reps(&s, &dom));
            }
            s = self.bind_value(&s, &name, &dom);
            ty = cod;
        }
        out.push(self.rep(&s, &ty));
        out
    }

    /// The variables a type mentions, by their levels.
    pub fn variables_in(&self, ty: &Rc<Value>) -> Vec<Lvl> {
        let found = std::cell::RefCell::new(Vec::new());
        self.chk.quote(TOP, ty.clone()).transform(0, &|c, d| {
            if let Core::Var(i, _) = &**c {
                if *i >= d && !found.borrow().contains(&(TOP + d - i - 1)) {
                    found.borrow_mut().push(TOP + d - i - 1);
                }
            }
            None
        });
        found.into_inner()
    }

    /// Whether two types are one, as they are written.
    pub fn same(&self, a: &Rc<Value>, b: &Rc<Value>) -> bool {
        self.chk.quote(TOP, a.clone()) == self.chk.quote(TOP, b.clone())
    }

    /// `s` with a variable of type `ty`, a value, bound.
    pub fn bind_value(&self, s: &Scope, name: &str, ty: &Rc<Value>) -> Scope {
        s.with(s.ctx.bind(None, name, ty.clone()))
    }

    /// `head` applied to `args` (in `s`), where one more variable is bound,
    /// the `at`th of them that variable.
    pub fn with_argument(&self, head: &Rc<Core>, args: &[Rc<Core>], at: usize) -> Rc<Core> {
        let shifted = |c: &Rc<Core>| {
            c.transform(0, &|c, d| match &**c {
                Core::Var(i, x) if *i >= d => Some(Rc::new(Core::Var(i + 1, x.clone()))),
                _ => None,
            })
        };
        args.iter().enumerate().fold(shifted(head), |f, (i, a)| {
            Rc::new(Core::App(f, if i == at { Rc::new(Core::Var(0, "given".into())) } else { shifted(a) }))
        })
    }

    /// The same of what a function still takes, and gives in the end.
    fn rest_spoils(&self, lvl: Lvl, ty: &Rc<Value>, operation: bool, steady: bool, seen: &mut Vec<(usize, usize)>) -> bool {
        let (f, e) = self.chk.split_comp(ty.clone());
        let Value::Pi { name, grade, dom, cod, .. } = &*self.chk.force(f.clone()) else {
            return self.spoils(lvl, if operation { &f } else { ty }, steady, seen);
        };
        let zero = self.chk.to_poly(self.chk.force(grade.clone())).as_constant().is_some_and(|g| g.is_zero());
        (!operation && self.told_any(lvl, &e))
            || (!zero && self.spoils(lvl, dom, steady, seen))
            || self.rest_spoils(lvl + 1, &self.chk.apply(cod, vvar(lvl, name.clone())), operation, steady, seen)
    }

    /// Whether the parameter of the data type `u` at `place` is a type, or a
    /// family of them.
    fn takes_type(&self, u: usize, place: usize) -> bool {
        let Some(mut ty) = self.chk.constants.get(&u).cloned() else { return true };
        for i in 0.. {
            let Value::Pi { name, dom, cod, .. } = &*self.chk.force(ty.clone()) else { break };
            if i == place {
                return self.former(dom).is_some();
            }
            ty = self.chk.apply(cod, vvar(FRESH + i, name.clone()));
        }
        true
    }

    /// Whether [`ANY`] is anywhere in `v`.
    fn told_any(&self, lvl: Lvl, v: &Rc<Value>) -> bool {
        let found = std::cell::Cell::new(false);
        self.chk.quote(lvl, v.clone()).transform(0, &|c, _| {
            if matches!(&**c, Core::Opaque(ANY, _)) {
                found.set(true);
            }
            None
        });
        found.get()
    }

    /// Whether a value of the data type `data` may have in it, other than
    /// as a field of its own, something its parameter at `place`, a family,
    /// makes: a `List (b x)`, or a function that gives a `b x`.
    fn holds(&self, data: usize, place: usize, seen: &mut Vec<(usize, usize)>) -> bool {
        // (a type, and not a family: its fields hold what is of it as it is)
        let Some(mut kind) = self.chk.constants.get(&data).cloned() else { return true };
        let base = self.scope().ctx.lvl;
        for i in 0..=place {
            let Value::Pi { name, dom, cod, .. } = &*self.chk.force(kind.clone()) else { return true };
            if i == place && !matches!(*self.chk.force(dom.clone()), Value::Pi { .. }) {
                return true;
            }
            kind = self.chk.apply(cod, vvar(base + i, name.clone()));
        }
        if seen.contains(&(data, place)) {
            return false;
        }
        seen.push((data, place));
        self.chk.datas[&data].clone().into_iter().any(|c| {
            let Some(mut ty) = self.chk.constants.get(&c).cloned() else { return true };
            // the constructor's own parameter for it: what its result has at
            // the place, made `any` from the start
            let params = self.ctor_params(c);
            let arity = params + self.chk.ctors.get(&c).map_or(0, |i| i.fields);
            let mut lvl = base;
            let mut t = ty.clone();
            while let Value::Pi { name, cod, .. } = &*self.chk.force(t.clone()) {
                t = self.chk.apply(cod, vvar(lvl, name.clone()));
                lvl += 1;
                if lvl == base + arity {
                    break;
                }
            }
            let (result, _) = self.chk.split_comp(t);
            let own = match &*self.chk.force(result) {
                Value::Opaque(_, _, sp) => match sp.get(place) {
                    Some(Elim::App(a)) => match &*self.chk.force(a.clone()) {
                        Value::Rigid(l, _, sp) if sp.is_empty() && *l < base + params => *l - base,
                        _ => return true,
                    },
                    _ => return true,
                },
                _ => return true,
            };
            let mut lvl = base;
            for i in 0..arity {
                let Value::Pi { name, grade, dom, cod, .. } = &*self.chk.force(ty.clone()) else { return true };
                let zero = self.chk.to_poly(self.chk.force(grade.clone())).as_constant().is_some_and(|g| g.is_zero());
                if i >= params && !zero && self.spoils(lvl, dom, true, seen) {
                    return true;
                }
                let v = if i == own { Rc::new(Value::Opaque(ANY, "any".into(), Vec::new())) } else { vvar(lvl, name.clone()) };
                ty = self.chk.apply(cod, v);
                lvl += 1;
            }
            false
        })
    }

    /// `head`'s arguments `args` (in `s`), each lambda among them whose
    /// binders the program does not say the types of (one read back from a
    /// value, as a solved metavariable's is) given the types of the
    /// parameter it is passed for: what lowering it as a function of those
    /// representations needs.
    pub fn annotate_args(&mut self, s: &Scope, head: &Rc<Core>, args: &[Rc<Core>]) -> Vec<Rc<Core>> {
        // (a type family given, `{\k -> Int}`, is one too, though erased;
        // and one that is still a solved hole is what that was solved with)
        let solved = |a: &Rc<Core>| match &**a {
            Core::Runtime(Note::Erased, inner) if meta_head(inner).is_some() => {
                Rc::new(Core::Runtime(Note::Erased, self.chk.quote(s.ctx.lvl, self.chk.eval(&s.ctx.env, inner))))
            }
            _ => a.clone(),
        };
        let args: Vec<Rc<Core>> = args.iter().map(solved).collect();
        let args = &args[..];
        let bare = |a: &Rc<Core>| match &**a {
            Core::Runtime(Note::Erased, inner) => matches!(**inner, Core::Lam(..)),
            a => matches!(a, Core::Lam(..)),
        };
        if !args.iter().any(bare) {
            return args.to_vec();
        }
        let Some(mut t) = self.ty(s, head) else { return args.to_vec() };
        let mut out = Vec::new();
        for a in args {
            let Value::Pi { dom, cod, .. } = &*self.known(s, &t) else { break };
            out.push(match &**a {
                Core::Lam(..) => self.annotated(s, a, dom),
                Core::Runtime(Note::Erased, inner) if bare(a) => Rc::new(Core::Runtime(Note::Erased, self.annotated(s, inner, dom))),
                _ => a.clone(),
            });
            t = self.given(s, cod, a);
        }
        out.extend(args[out.len()..].iter().cloned());
        out
    }

    /// A lambda, its binders noted with the types `ty` (a function type, in
    /// `s`) gives them.
    fn annotated(&mut self, s: &Scope, c: &Rc<Core>, ty: &Rc<Value>) -> Rc<Core> {
        let Core::Lam(x, body) = &**c else { return c.clone() };
        let (f, _) = self.chk.split_comp(ty.clone());
        let Value::Pi { grade, dom, cod, .. } = &*self.chk.force(f) else { return c.clone() };
        let noted = self.chk.quote(s.ctx.lvl, dom.clone());
        let grade = self.chk.to_poly(self.chk.force(grade.clone())).as_constant();
        let inner = s.with(s.ctx.bind(None, x, dom.clone()));
        let under = self.chk.apply(cod, vvar(s.ctx.lvl, x.clone()));
        let body = self.annotated(&inner, body, &under);
        Rc::new(Core::Runtime(Note::Binds { grade, ty: Some(noted) }, Rc::new(Core::Lam(x.clone(), body))))
    }

    /// Whether a term (in `s`) is nothing at run time: a type, an effect
    /// row, a grade, or a function that makes one (a type family).
    pub fn is_type_former(&mut self, s: &Scope, c: &Rc<Core>) -> bool {
        let Some(mut t) = self.ty(s, c) else { return false };
        let mut lvl = s.ctx.lvl;
        loop {
            match &*self.chk.force(t.clone()) {
                Value::Type(_) | Value::LitTy(Builtin::Effect | Builtin::Grade) => return true,
                Value::Pi { name, cod, .. } => {
                    t = self.chk.apply(cod, vvar(lvl, name.clone()));
                    lvl += 1;
                }
                _ => return false,
            }
        }
    }

    /// A constructor's shape, from its type: its erased arguments, each with
    /// whether it is a type parameter of its data type's, and its fields' representations,
    /// where `Rep::Var(i)` is the type parameter that is its `i`th erased
    /// argument.
    pub fn ctor_shape(&mut self, ctor: usize) -> Option<(Vec<bool>, Vec<Rep>)> {
        let ty = self.chk.constants.get(&ctor)?.clone();
        let params = self.ctor_params(ctor);
        let held = self.held_types(ctor);
        let mut s = self.scope();
        let base = s.ctx.lvl;
        let mut ty = ty;
        let (mut kinds, mut fields) = (Vec::new(), Vec::new());
        let mut i = 0;
        while let Value::Pi { name, dom, cod, .. } = &*self.chk.force(ty.clone()) {
            let lvl = s.ctx.lvl;
            if i < params {
                // (one the value itself tells is no parameter of its type)
                kinds.push(self.former(dom).is_some() && held[i].is_none());
            } else if self.former(dom).is_some() {
                // a type, or a family, held as its descriptor
                fields.push(Rep::Desc);
            } else {
                let rep = match self.rep(&s, dom) {
                    Rep::Var(l) if l >= base => Rep::Var(l - base),
                    // what a family of the type's own is at some types: as
                    // long as it is told by the type's parameters alone
                    r @ Rep::Of(_) if self.told_by(r).iter().all(|l| (base..base + params).contains(l) && held[*l - base].is_none()) => r,
                    Rep::Var(_) | Rep::Field(..) | Rep::Of(_) | Rep::Computed | Rep::Stuck(_) => Rep::Any,
                    other => other,
                };
                fields.push(rep);
            }
            s = s.with(s.ctx.bind(None, name, dom.clone()));
            ty = self.chk.apply(cod, vvar(lvl, name.clone()));
            i += 1;
        }
        Some((kinds, fields))
    }

    /// Which of a constructor's fields are erased, taken at grade `0`
    /// (`ok : [0] So b`): a value of its holds nothing for them, as a
    /// function is given nothing for such an argument. (A type, or a family,
    /// is held as its descriptor all the same.)
    pub fn erased_fields(&self, ctor: usize) -> Vec<bool> {
        let Some(mut ty) = self.chk.constants.get(&ctor).cloned() else { return Vec::new() };
        let params = self.ctor_params(ctor);
        let mut lvl = self.scope().ctx.lvl;
        let mut out = Vec::new();
        let mut i = 0;
        while let Value::Pi { name, grade, dom, cod, .. } = &*self.chk.force(ty.clone()) {
            if i >= params {
                let zero = self.chk.to_poly(self.chk.force(grade.clone())).as_constant().is_some_and(|g| g.is_zero());
                out.push(zero && self.former(dom).is_none());
            }
            ty = self.chk.apply(cod, vvar(lvl, name.clone()));
            lvl += 1;
            i += 1;
        }
        out
    }

    /// An operation's shape, from its type: its arguments' representations
    /// (after the erased ones) and its result's.  A type variable of the
    /// operation's own is `Rep::Any`: the operation is not generic at run
    /// time.
    pub fn op_shape(&mut self, op: usize) -> Option<(Vec<Rep>, Rep)> {
        let ty = self.chk.constants.get(&op)?.clone();
        let info = self.chk.ops.get(&op)?.clone();
        let mut s = self.scope();
        let mut ty = ty;
        let mut params = Vec::new();
        let mut i = 0;
        while let Value::Pi { name, dom, cod, .. } = &*self.chk.force(ty.clone()) {
            if i >= info.erased + info.arity {
                break;
            }
            let lvl = s.ctx.lvl;
            if i >= info.erased {
                params.push(match self.rep(&s, dom) {
                    Rep::Var(_) | Rep::Field(..) | Rep::Of(_) | Rep::Computed | Rep::Stuck(_) => Rep::Any,
                    other => other,
                });
            }
            s = s.with(s.ctx.bind(None, name, dom.clone()));
            ty = self.chk.apply(cod, vvar(lvl, name.clone()));
            i += 1;
        }
        let (result, _) = self.chk.split_comp(ty);
        let result = match self.rep(&s, &result) {
            Rep::Var(_) | Rep::Field(..) | Rep::Of(_) | Rep::Computed | Rep::Stuck(_) => Rep::Any,
            other => other,
        };
        Some((params, result))
    }

    /// The scope inside an alternative of a `case` on `scrutinee` (in
    /// `s`): its variables, the constructor's erased arguments and then its
    /// fields, with their types instantiated as the scrutinee's type says.
    pub fn alt_scope(&mut self, s: &Scope, scrutinee: &Rc<Core>, alt: &CaseAlt) -> Scope {
        let ty = self.ty(s, scrutinee).map(|ty| self.data_in(s, ty));
        let mut inner = s.with(self.alt_ctx_of(&s.ctx, ty.clone(), alt));
        if let Some(ty) = ty {
            self.indices(s, &mut inner, &ty, alt);
        }
        if let Some(l) = self.matched_on(s, scrutinee) {
            let Head::Con(u) = alt.head else { return inner };
            let args = alt.vars.iter().enumerate().map(|(i, x)| Elim::App(vvar(s.ctx.lvl + i, x.clone()))).collect();
            inner.matched.push((l, Rc::new(Value::Opaque(u, alt.name.clone().into(), args))));
        }
        inner
    }

    /// What an alternative's constructor says the variables in the type
    /// `ty` of what it makes are: `Y : IsT True` that the `b` of an `IsT b`
    /// is `True`.
    fn indices(&mut self, s: &Scope, inner: &mut Scope, ty: &Rc<Value>, alt: &CaseAlt) {
        let Head::Con(u) = alt.head else { return };
        let Some(mut made) = self.chk.constants.get(&u).cloned() else { return };
        for i in 0..alt.vars.len() {
            let Value::Pi { cod, .. } = &*self.chk.force(made.clone()) else { return };
            let Some(v) = inner.ctx.env.get(alt.vars.len() - 1 - i, &self.chk) else { return };
            made = self.chk.apply(cod, v);
        }
        // (an erased argument of the constructor's own is what the variable it
        // is equated with is, and not the other way: that may be there when
        // the program runs)
        let own = s.ctx.lvl..s.ctx.lvl + self.ctor_params(u);
        let mut pairs = vec![(self.chk.split_comp(made).0, ty.clone())];
        while let Some((made, is)) = pairs.pop() {
            // (each as what is known of it so far says: `Idn : Iso c c` making
            // an `Iso a b` says that the `a` is the `b`)
            let (made, is) = (self.resolved(inner, made), self.resolved(inner, is));
            match (&*made, &*is) {
                (Value::Rigid(a, _, xs), Value::Rigid(b, _, ys)) if a == b && xs.is_empty() && ys.is_empty() => {}
                (Value::Flex(..) | Value::Error, _) | (_, Value::Flex(..) | Value::Error) => {}
                (Value::Rigid(l, _, sp), _) if sp.is_empty() && own.contains(l) => self.learn(inner, *l, &is),
                // (of two that were there, the later is the one before it, as
                // the checker has it)
                (Value::Rigid(l, _, xs), Value::Rigid(k, _, ys)) if xs.is_empty() && ys.is_empty() && *k < *l && *l < s.ctx.lvl => {
                    self.learn(inner, *l, &is)
                }
                (_, Value::Rigid(l, _, sp)) if sp.is_empty() && *l < s.ctx.lvl => self.learn(inner, *l, &made),
                // (`Refl : Eq x x` making an `Eq b True`, the `x` being `b`)
                (Value::Rigid(l, _, sp), _) if sp.is_empty() && *l < s.ctx.lvl => self.learn(inner, *l, &is),
                (Value::Opaque(a, _, xs), Value::Opaque(b, _, ys)) if a == b && xs.len() == ys.len() => {
                    for (x, y) in xs.iter().zip(ys) {
                        if let (Elim::App(x), Elim::App(y)) = (x, y) {
                            pairs.push((x.clone(), y.clone()));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// `v`, as what is known in `s` says it is if it is a variable.
    fn resolved(&self, s: &Scope, v: Rc<Value>) -> Rc<Value> {
        let mut v = self.chk.force(v);
        // (each is known once, by what is known of those before it)
        for (l, is) in &s.matched {
            if matches!(&*v, Value::Rigid(k, _, sp) if k == l && sp.is_empty()) {
                v = self.chk.force(is.clone());
            }
        }
        v
    }

    /// Know in `s` that the variable at `l` is `is`, a type or what one is
    /// told by.
    fn learn(&self, s: &mut Scope, l: Lvl, is: &Rc<Value>) {
        let is = self.matched_in(s, is);
        s.matched.push((l, is));
    }

    /// The scope inside an alternative of a `case` on the `Bool`
    /// `scrutinee` (in `s`).
    pub fn bool_scope(&self, s: &Scope, scrutinee: &Rc<Core>, b: bool) -> Scope {
        let mut inner = s.clone();
        if let Some(l) = self.matched_on(s, scrutinee) {
            inner.matched.push((l, Rc::new(Value::Lit(idyllic_ast::Lit::Bool(b)))));
        } else if let Some(known) = self.compared(s, scrutinee).filter(|_| b) {
            inner.matched.push(known);
        }
        inner
    }

    /// The variable `test` compares with a number, as a pattern that is one
    /// is matched (`f 0 = ..`: see `Split::Lit`), and what it is if it is
    /// that. (A type says nothing of a character or a string it is of: they
    /// are compared by what types do not compute.)
    fn compared(&self, s: &Scope, test: &Rc<Core>) -> Option<(Lvl, Rc<Value>)> {
        let Core::App(f, with) = &**test else { return None };
        let (Core::App(eq, of), Core::Lit(lit)) = (&**f, &**with) else { return None };
        if !matches!(**eq, Core::Prim(Prim::IntEq)) {
            return None;
        }
        Some((self.matched_on(s, of)?, Rc::new(Value::Lit(lit.clone()))))
    }

    /// The variable a scrutinee is, if it is one.
    fn matched_on(&self, s: &Scope, scrutinee: &Rc<Core>) -> Option<Lvl> {
        let mut c = scrutinee;
        while let Core::Runtime(_, inner) = &**c {
            c = inner;
        }
        let Core::Var(i, _) = &**c else { return None };
        // (a `let`'s slot is no variable bound, and is not worked out to
        // see that it is not: lowering binds a `case`'s scrutinee by one)
        if s.ctx.env.is_lazy(*i) {
            return None;
        }
        let v = s.ctx.env.get(*i, &self.chk)?;
        matches!(&*v, Value::Rigid(l, _, sp) if sp.is_empty() && *l + i + 1 == s.ctx.lvl).then(|| s.ctx.lvl - i - 1)
    }

    /// How each of an alternative's variables is represented where it is
    /// held: [`Rep::Any`] for one of what a family that computes makes,
    /// which a constructor is told is (see [`Typer::walk`]).
    pub fn alt_reps(&mut self, s: &Scope, scrutinee: &Rc<Core>, alt: &CaseAlt) -> Vec<Rep> {
        let Some(ty) = self.ty(s, scrutinee) else { return Vec::new() };
        let ty = self.data_in(s, ty);
        let ty = self.marked(s, &ty);
        let inner = s.with(self.alt_ctx_of(&s.ctx, Some(ty), alt));
        (s.ctx.lvl..inner.ctx.lvl).map(|l| self.rep(&inner, &inner.ctx.slot_ty(l).clone())).collect()
    }

    /// A data type `ty`, with [`ANY`] for each family it is given that
    /// computes, as its constructors were told.
    fn marked(&self, s: &Scope, ty: &Rc<Value>) -> Rc<Value> {
        let ty = self.chk.force(ty.clone());
        let Value::Opaque(u, name, sp) = &*ty else { return ty };
        let Some(mut kind) = self.chk.constants.get(u).cloned() else { return ty };
        let mut at = Vec::new();
        for e in sp {
            let (Value::Pi { dom, cod, .. }, Elim::App(a)) = (&*self.chk.force(kind), e) else { return ty };
            let computes = self.former(dom).is_some() && self.rep_of_kind(s, a.clone(), dom.clone()).0.is_unknown() && self.steady(s, a);
            let a = if computes { Rc::new(Value::Opaque(ANY, "any".into(), Vec::new())) } else { a.clone() };
            kind = self.chk.apply(cod, a.clone());
            at.push(Elim::App(a));
        }
        Rc::new(Value::Opaque(*u, name.clone(), at))
    }

    /// How many of an operation's erased arguments are its effect's own
    /// parameters: none, for what is no operation.
    fn effect_params(&self, op: usize) -> usize {
        self.chk.ops.get(&op).and_then(|o| self.chk.effects.get(&o.effect)).map_or(0, |e| e.kinds.len())
    }

    /// Which of an operation's erased arguments are types, or families, of
    /// its own (with how many types each takes) that
    /// what it is given is of, `collect : {a : Type} -> a -> List a`: what
    /// handles one is told how that is represented, as a function is. (A
    /// type only what it gives back is of, `abort`'s, tells it nothing: it
    /// has no value of it to give.)
    pub fn op_types(&self, op: usize) -> Vec<(usize, usize)> {
        let Some((info, mut ty)) = self.chk.ops.get(&op).zip(self.chk.constants.get(&op).cloned()) else { return Vec::new() };
        let (base, theirs) = (self.scope().ctx.lvl, self.effect_params(op));
        let mut types: Vec<(usize, usize)> = Vec::new();
        let told = std::cell::RefCell::new(Vec::new());
        for i in 0..info.erased + info.arity {
            let Value::Pi { name, dom, cod, .. } = &*self.chk.force(ty.clone()) else { break };
            if i >= info.erased {
                self.chk.quote(base + i, dom.clone()).transform(0, &|c, d| {
                    if let Core::Var(k, _) = &**c {
                        if *k >= d && *k < i + d {
                            told.borrow_mut().push(i + d - k - 1);
                        }
                    }
                    None
                });
            } else if i >= theirs {
                types.extend(self.former(dom).map(|n| (i, n)));
            }
            ty = self.chk.apply(cod, vvar(base + i, name.clone()));
        }
        types.retain(|t| told.borrow().contains(&t.0));
        types
    }

    /// The types of an alternative's variables, in the scope it makes.
    pub fn alt_types(&mut self, s: &Scope, scrutinee: &Rc<Core>, alt: &CaseAlt) -> Vec<Rc<Value>> {
        let inner = self.alt_scope(s, scrutinee, alt);
        (s.ctx.lvl..inner.ctx.lvl).map(|l| inner.ctx.slot_ty(l).clone()).collect()
    }

    /// A type, as a value, in `s`.
    pub fn eval_type(&self, s: &Scope, ty: &Rc<Core>) -> Rc<Value> {
        self.chk.eval(&s.ctx.env, ty)
    }

    /// Whether `ty` is a type that computes, and is stuck: `Of x`, with `x`
    /// what a field before this one holds.
    pub fn stuck(&self, ty: &Rc<Value>) -> bool {
        match &*self.chk.force(ty.clone()) {
            Value::Opaque(u, _, _) if self.chk.transparent.contains_key(u) => true,
            Value::Rigid(_, _, sp) | Value::Opaque(_, _, sp) | Value::Stuck(_, sp) => sp.iter().any(|e| matches!(e, Elim::Case(..))),
            _ => false,
        }
    }

    /// What a value of `ty` looks like written out: see [`Shown`].
    pub fn shown(&mut self, s: &Scope, ty: &Rc<Value>) -> Shown {
        let ty = self.chk.force(ty.clone());
        match &*ty {
            Value::LitTy(Builtin::Int) => Shown::Int,
            Value::LitTy(Builtin::Bool) => Shown::Bool,
            Value::LitTy(Builtin::Unit) => Shown::Unit,
            Value::LitTy(Builtin::Str) => Shown::Str,
            Value::LitTy(Builtin::Char) => Shown::Char,
            Value::LitTy(b) if b.number().is_some() => Shown::Number,
            Value::BoxTy(_, a) => Shown::Box(a.clone()),
            Value::Opaque(u, _, sp) if self.chk.natives.get(u).is_some_and(|n| n.native == Native::Array) => {
                match sp.as_slice() {
                    [super::value::Elim::App(a)] => Shown::Array(a.clone()),
                    _ => Shown::Nothing,
                }
            }
            Value::Opaque(u, _, _) if self.chk.datas.contains_key(u) => {
                let key = self.shown_key(s, &ty);
                let mut ctors: Vec<usize> = self.chk.datas[u].clone();
                ctors.sort_by_key(|c| self.chk.ctors.get(c).map_or(0, |i| i.tag));
                let mut out = Vec::new();
                for c in ctors {
                    let name = self.chk.ctors.get(&c).map_or_else(String::new, |i| i.name.clone());
                    // one that cannot make a value of this type, as `Nil`
                    // cannot a `Vec (S n) a`, has no value to show (each
                    // asked of the type anew: `Nil` making a `Vec _ Int`
                    // says nothing of whether `Cons` can)
                    let ty = self.freshened(s, &ty);
                    if let Some(fields) = self.ctor_fields(s, c, &ty) {
                        let marked = self.marked(s, &ty);
                        let marked = self.freshened(s, &marked);
                        let held = self.ctor_fields(s, c, &marked).unwrap_or_default();
                        let held = held.iter().map(|t| self.rep(s, t)).collect();
                        let erased = self.erased_fields(c);
                        let field = |(i, ty): (usize, Rc<Value>)| match self.former(&ty) {
                            _ if erased.get(i) == Some(&true) => ShownField::Erased,
                            Some(_) => ShownField::Type,
                            None => ShownField::Value(ty),
                        };
                        let fields = fields.into_iter().enumerate().map(field).collect();
                        out.push(ShownCtor { unique: c, name, fields, held });
                    }
                }
                Shown::Data { key, ctors: out }
            }
            _ => Shown::Nothing,
        }
    }

    /// The type of a term in `s`, written out: what a message says it is.
    pub fn type_text(&mut self, s: &Scope, c: &Rc<Core>) -> String {
        match self.ty(s, c) {
            Some(ty) => self.value_text(s, &ty),
            None => "?".into(),
        }
    }

    /// A type in `s`, written out, what it does not say as `_`.
    pub fn value_text(&self, s: &Scope, ty: &Rc<Value>) -> String {
        let c = self.chk.quote(s.ctx.lvl, ty.clone());
        c.transform(0, &|c, _| meta_head(c).map(|_| Rc::new(Core::Opaque(usize::MAX, "_".into())))).to_string()
    }

    /// A term in `s` that is a type, worked out and written out.
    pub fn text(&self, s: &Scope, c: &Rc<Core>) -> String {
        self.value_text(s, &self.chk.eval(&s.ctx.env, c))
    }

    /// The name of the variable at `lvl`.
    pub fn name_of(&self, s: &Scope, lvl: Lvl) -> String {
        s.ctx.slot_name(lvl).clone()
    }

    /// Whether the variable at `lvl` is a type, or a family over values:
    /// what a descriptor stands for.
    pub fn is_type(&self, s: &Scope, lvl: Lvl) -> bool {
        self.former(&s.ctx.slot_ty(lvl)) == Some(0)
    }

    /// Whether the type `c` (in `s`) is one that computes, as far as is
    /// known here, and cannot be told by the variables that are (`told`).
    pub fn computes(&mut self, s: &Scope, c: &Rc<Core>, told: &dyn Fn(Lvl) -> bool) -> bool {
        let rep = self.rep_of_former(s, c).0;
        rep.is_unknown() && !self.can_tell(rep, told)
    }

    /// Whether what a [`Rep::Stuck`] is of can be worked out when the
    /// program runs: whether all it is told by is there, `told` saying
    /// which variables are.
    pub fn can_tell(&self, rep: Rep, told: &dyn Fn(Lvl) -> bool) -> bool {
        matches!(rep, Rep::Stuck(_)) && self.told_by(rep).iter().all(|l| told(*l))
    }

    /// The constants a type mentions, by their uniques: two types written
    /// alike are one where these are the same, and not where each has a `T`
    /// of its own module's.
    pub fn constants_in(&self, s: &Scope, ty: &Rc<Value>) -> Vec<usize> {
        let found = std::cell::RefCell::new(Vec::new());
        self.chk.quote(s.ctx.lvl, ty.clone()).transform(0, &|c, _| {
            if let Core::Opaque(u, _) = &**c {
                found.borrow_mut().push(*u);
            }
            None
        });
        found.into_inner()
    }

    /// The written form of a type, as `Shown::Data`'s key is: `None` if
    /// it has an unsolved metavariable in it.
    /// `ty` written out as what shows a value of it is known by. A
    /// metavariable in it is what a field before this one holds, which only
    /// the value says: `Vec ?n Int`, the second field of a
    /// `Sigma Nat (\k -> Vec k Int)`, is written `Vec _ Int`, and may be any
    /// of them. One of several is numbered: `D _1 _1` is not all that a
    /// `D _1 _2` may be
    pub fn shown_key(&mut self, s: &Scope, ty: &Rc<Value>) -> String {
        let met = std::cell::RefCell::new(Vec::new());
        let quoted = self.chk.quote(s.ctx.lvl, ty.clone());
        let name = |c: &Rc<Core>| {
            let m = meta_head(c)?;
            let mut met = met.borrow_mut();
            Some(met.iter().position(|n| *n == m).unwrap_or_else(|| {
                met.push(m);
                met.len() - 1
            }))
        };
        let times = std::cell::Cell::new(0);
        quoted.transform(0, &|c, _| {
            name(c).map(|_| {
                times.set(times.get() + 1);
                c.clone()
            })
        });
        let alone = times.get() == 1;
        quoted
            .transform(0, &|c, _| {
                let i = name(c)?;
                Some(Rc::new(Core::Opaque(usize::MAX, if alone { "_".into() } else { format!("_{}", i + 1) })))
            })
            .to_string()
    }

    pub fn type_key(&mut self, s: &Scope, ty: &Rc<Value>) -> Option<String> {
        let key = self.chk.quote(s.ctx.lvl, ty.clone()).to_string();
        (!key.contains('?')).then_some(key)
    }

    /// `ty` with each metavariable in it a new one, which matching a
    /// constructor against it may solve without that telling the next
    /// constructor anything. One met twice is one new one.
    fn freshened(&mut self, s: &Scope, ty: &Rc<Value>) -> Rc<Value> {
        let c = self.chk.quote(s.ctx.lvl, ty.clone());
        let found = std::cell::RefCell::new(Vec::new());
        c.transform(0, &|c, _| {
            let m = meta_head(c)?;
            if !found.borrow().contains(&m) {
                found.borrow_mut().push(m);
            }
            Some(c.clone())
        });
        let found = found.into_inner();
        if found.is_empty() {
            return ty.clone();
        }
        let fresh: Vec<(usize, Rc<Core>)> =
            found.into_iter().map(|m| (m, self.chk.fresh_meta(&s.ctx, NodeId(0), "what a field before this one holds"))).collect();
        let c = c.transform(0, &|c, d| {
            let m = meta_head(c)?;
            let (_, new) = fresh.iter().find(|(x, _)| *x == m)?;
            // (made where the type is, and here under `d` binders of its own)
            Some(new.transform(0, &|v, e| match &**v {
                Core::Var(i, x) if *i >= e => Some(Rc::new(Core::Var(i + d, x.clone()))),
                _ => None,
            }))
        });
        self.chk.eval(&s.ctx.env, &c)
    }

    /// The types of the fields of constructor `c` making a value of `ty`,
    /// if it can make one.
    fn ctor_fields(&mut self, s: &Scope, c: usize, ty: &Rc<Value>) -> Option<Vec<Rc<Value>>> {
        let mut cty = self.chk.constants.get(&c)?.clone();
        let params = self.ctor_params(c);
        let all = params + self.chk.ctors.get(&c)?.fields;
        let mut fields = Vec::new();
        for i in 0..all {
            let forced = self.chk.force(cty.clone());
            let Value::Pi { dom, cod, .. } = &*forced else { return None };
            // every argument a metavariable: the parameters are what the
            // type says, and a field another's type depends on is unknown
            let m = self.chk.fresh_meta(&s.ctx, NodeId(0), "a constructor's argument");
            let v = self.chk.eval(&s.ctx.env, &m);
            if i >= params {
                fields.push(dom.clone());
            }
            cty = self.chk.apply(cod, v);
        }
        let (result, _) = self.chk.split_comp(cty);
        // argument by argument, so that an index that is not worked out yet,
        // `plus n (S Z)` with `n` another field's, leaves the rest to be
        // solved all the same; and it is no reason to leave the constructor
        // out, which only an index that is another's is
        let (made, ty) = (self.chk.force(result), self.chk.force(ty.clone()));
        let (Value::Opaque(a, _, xs), Value::Opaque(b, _, ys)) = (&*made, &*ty) else { return None };
        if a != b || xs.len() != ys.len() {
            return None;
        }
        for (x, y) in xs.iter().zip(ys) {
            if let (Elim::App(x), Elim::App(y)) = (x, y) {
                if !self.chk.unify(s.ctx.lvl, x.clone(), y.clone()) && self.apart(x, y) {
                    return None;
                }
            }
        }
        Some(fields)
    }

    /// Whether two indices can never be one: different constructors, or
    /// literals, at the head, or in the same place under the same one.
    fn apart(&self, a: &Rc<Value>, b: &Rc<Value>) -> bool {
        let made = |u: &usize| self.chk.ctors.contains_key(u) || self.chk.datas.contains_key(u);
        match (&*self.chk.force(a.clone()), &*self.chk.force(b.clone())) {
            (Value::Opaque(a, _, xs), Value::Opaque(b, _, ys)) if made(a) && made(b) => {
                a != b
                    || xs.iter().zip(ys).any(|(x, y)| match (x, y) {
                        (Elim::App(x), Elim::App(y)) => self.apart(x, y),
                        _ => false,
                    })
            }
            // (natural numbers: one is always more than the other can be)
            (Value::Nat(n), _) | (_, Value::Nat(n)) => self.chk.nats_apart(n.data, a.clone(), b.clone()),
            (Value::Lit(a), Value::Lit(b)) => a != b,
            (Value::LitTy(a), Value::LitTy(b)) => a != b,
            (Value::Opaque(u, _, _), Value::LitTy(_) | Value::Pi { .. } | Value::BoxTy(..))
            | (Value::LitTy(_) | Value::Pi { .. } | Value::BoxTy(..), Value::Opaque(u, _, _)) => made(u),
            _ => false,
        }
    }

    /// How many of a constructor's arguments are erased type parameters.
    pub fn ctor_params(&self, ctor: usize) -> usize {
        self.chk.ctors.get(&ctor).map_or(0, |c| c.params)
    }

    /// The same, for a scrutinee of type `scrut_ty`.
    ///
    /// An erased argument that this does not tell, as `Ap : {a b : Ty} ->
    /// Expr (TFun a b) -> Expr a -> Expr b`'s `a` is not told by an `Expr b`,
    /// is a variable like the fields.
    fn alt_ctx_of(&mut self, ctx: &Ctx, scrut_ty: Option<Rc<Value>>, alt: &CaseAlt) -> Ctx {
        let inner = self.alt_ctx_with(ctx, scrut_ty.clone(), alt, &[]);
        let Head::Con(u) = alt.head else { return inner };
        let given = ctx.lvl..inner.lvl.min(ctx.lvl + self.ctor_params(u));
        let untold = |l: &Lvl| inner.env.get(inner.lvl - l - 1, &self.chk).is_some_and(|v| matches!(&*self.chk.force(v), Value::Flex(..)));
        let own: Vec<usize> = given.filter(untold).map(|l| l - ctx.lvl).collect();
        if own.is_empty() { inner } else { self.alt_ctx_with(ctx, scrut_ty, alt, &own) }
    }

    /// The same, where each of the constructor's arguments at the places `own`
    /// is a variable.
    fn alt_ctx_with(&mut self, ctx: &Ctx, scrut_ty: Option<Rc<Value>>, alt: &CaseAlt, own: &[usize]) -> Ctx {
        let Head::Con(u) = alt.head else { return ctx.clone() };
        let unknown = |ctx: &Ctx| alt.vars.iter().fold(ctx.clone(), |c, x| c.bind(None, x, Rc::new(Value::Error)));
        let (Some(mut ty), Some(scrut_ty)) = (self.chk.constants.get(&u).cloned(), scrut_ty) else {
            return unknown(ctx);
        };
        let params = self.ctor_params(u);
        let mut inner = ctx.clone();
        for (i, x) in alt.vars.iter().enumerate() {
            let Value::Pi { dom, cod, .. } = &*self.chk.force(ty.clone()) else { return unknown(ctx) };
            if i < params && !own.contains(&i) {
                // an erased argument: whatever makes the constructor's type
                // the scrutinee's, which unification works out below
                let m = self.chk.fresh_meta(&inner, NodeId(0), "a constructor's argument");
                let v = self.chk.eval(&inner.env, &m);
                inner = inner.extend(None, x, dom.clone(), BinderInfo::Defined, v.clone());
                ty = self.chk.apply(cod, v);
            } else {
                let lvl = inner.lvl;
                inner = inner.bind(None, x, dom.clone());
                ty = self.chk.apply(cod, vvar(lvl, x.clone()));
            }
        }
        let (result, _) = self.chk.split_comp(ty);
        // argument by argument, so that an index unification cannot solve
        // (`S m` against the rigid `n` of a refined family) leaves the rest
        // to be solved all the same
        let (result, scrut_ty) = (self.chk.force(result), self.chk.force(scrut_ty));
        match (&*result, &*scrut_ty) {
            (Value::Opaque(a, _, xs), Value::Opaque(b, _, ys)) if a == b && xs.len() == ys.len() => {
                for (x, y) in xs.iter().zip(ys) {
                    if let (super::value::Elim::App(x), super::value::Elim::App(y)) = (x, y) {
                        self.chk.unify(inner.lvl, x.clone(), y.clone());
                    }
                }
            }
            _ => {
                self.chk.unify(inner.lvl, result, scrut_ty);
            }
        }
        inner
    }

    /// What a term (in `s`) may perform when it runs, as the back end names
    /// a row: the effects, by the uniques of their declarations, and the
    /// effect variables, by their levels.  `None` if that cannot be worked
    /// out (a call to a function of a type not known, or an effect it has
    /// no name for), which the back end takes as anything at all.  `Div`,
    /// which nothing performs, is left out.
    pub fn performs(&mut self, s: &Scope, c: &Rc<Core>) -> Option<(Vec<usize>, Vec<Lvl>)> {
        let row = self.effects(s, c, &[])?;
        self.row_names(&row)
    }

    /// A row's effects and variables, as [`Typer::performs`] gives them.
    fn row_names(&self, row: &Row) -> Option<(Vec<usize>, Vec<Lvl>)> {
        let mut effects = Vec::new();
        for (_, v) in &row.labels {
            match &*self.chk.force(v.clone()) {
                Value::LitTy(Builtin::Div) => {}
                Value::Opaque(u, _, _) if self.chk.effects.contains_key(u) => {
                    if !effects.contains(u) {
                        effects.push(*u);
                    }
                }
                _ => return None,
            }
        }
        let mut vars = Vec::new();
        for (_, v) in &row.tails {
            match &*self.chk.force(v.clone()) {
                Value::Rigid(l, _, sp) if sp.is_empty() => vars.push(*l),
                _ => return None,
            }
        }
        Some((effects, vars))
    }

    /// The effects of running `c`, a row.  `resumptions` are the levels of
    /// the handlers' resumptions in scope: resuming does the rest of the
    /// handled computation, whose effects the handle has already.  A
    /// lambda performs nothing until it is called, and an erased term never
    /// runs.
    fn effects(&mut self, s: &Scope, c: &Rc<Core>, resumptions: &[Lvl]) -> Option<Row> {
        let mut row = Row::default();
        match &**c {
            Core::Runtime(Note::Erased, _) | Core::Lam(..) | Core::Cocase(_) => {}
            // observing it does what its destructor's type says
            Core::Proj(e, d, _) => {
                union(&mut row, self.effects(s, e, resumptions)?);
                let observed = self.observed(s, e, *d)?;
                let (_, effects) = self.chk.split_comp(observed);
                union(&mut row, self.chk.row_parts(&effects));
            }
            Core::Runtime(Note::Binds { .. }, inner) if matches!(**inner, Core::Lam(..)) => {}
            Core::Runtime(_, inner) | Core::BoxIntro(inner) | Core::Unbox(inner) => return self.effects(s, inner, resumptions),
            Core::App(f, a) => {
                union(&mut row, self.effects(s, f, resumptions)?);
                union(&mut row, self.effects(s, a, resumptions)?);
                let resumes = matches!(&**f, Core::Var(i, _) if s.ctx.lvl.checked_sub(i + 1).is_some_and(|l| resumptions.contains(&l)));
                if !resumes {
                    let f_ty = self.ty(s, f)?;
                    let Value::Pi { cod, .. } = &*self.known(s, &f_ty) else { return None };
                    let (_, e) = self.chk.split_comp(self.given(s, cod, a));
                    union(&mut row, self.chk.row_parts(&e));
                }
            }
            // (a chain of them in one scope, which grows: a copy for each
            // would be as long as the chain)
            Core::Let(..) => {
                let (mut under, mut at) = (s.clone(), c);
                while let Core::Let(x, rhs, body) = &**at {
                    union(&mut row, self.effects(&under, rhs, resumptions)?);
                    let ty = self.ty(&under, rhs).unwrap_or_else(|| Rc::new(Value::Error));
                    // (lazily, as in `define`)
                    under.ctx.grow_later(x, ty, rhs.clone());
                    at = body;
                }
                union(&mut row, self.effects(&under, at, resumptions)?);
            }
            Core::Case(scrutinee, alts) => {
                union(&mut row, self.effects(s, scrutinee, resumptions)?);
                for alt in alts.iter() {
                    let inner = self.inside(s, scrutinee, alt);
                    union(&mut row, self.effects(&inner, &alt.body, resumptions)?);
                }
            }
            Core::Handle(body, ret, clauses) => {
                let handled = clauses.first().and_then(|cl| self.chk.ops.get(&cl.op)).map(|o| o.effect);
                let mut done = self.effects(s, body, resumptions)?;
                if let Some(e) = handled {
                    let is_it = |this: &Self, v: &Rc<Value>| matches!(&*this.chk.force(v.clone()), Value::Opaque(u, _, _) if *u == e);
                    // which of two instances of the effect it handles is not
                    // known here
                    if done.labels.iter().filter(|(_, v)| is_it(self, v)).count() > 1 {
                        return None;
                    }
                    done.labels.retain(|(_, v)| !is_it(self, v));
                }
                union(&mut row, done);
                union(&mut row, self.under_lambdas(s, ret, 1, resumptions, false)?);
                for cl in clauses.iter() {
                    union(&mut row, self.under_lambdas(s, &cl.body, cl.erased + 2, resumptions, true)?);
                }
            }
            Core::Error => return None,
            _ => {}
        }
        Some(row)
    }

    /// The effects of the body under `n` lambdas, the last of them a
    /// resumption if `resumes`.
    fn under_lambdas(&mut self, s: &Scope, c: &Rc<Core>, n: usize, resumptions: &[Lvl], resumes: bool) -> Option<Row> {
        let (mut s, mut c, mut resumptions) = (s.clone(), c.clone(), resumptions.to_vec());
        for i in 0..n {
            let (x, dom, body) = match &*c {
                Core::Runtime(Note::Binds { ty, .. }, inner) => match &**inner {
                    Core::Lam(x, body) => (x.clone(), ty.clone(), body.clone()),
                    _ => return None,
                },
                Core::Lam(x, body) => (x.clone(), None, body.clone()),
                _ => return None,
            };
            if resumes && i + 1 == n {
                resumptions.push(s.ctx.lvl);
            }
            let dom = dom.map_or_else(|| Rc::new(Value::Error), |t| self.chk.eval(&s.ctx.env, &t));
            s = s.with(s.ctx.bind(None, &x, dom));
            c = body;
        }
        self.effects(&s, &c, &resumptions)
    }

    fn ty(&mut self, s: &Scope, c: &Rc<Core>) -> Option<Rc<Value>> {
        let erased = |t: Rc<Value>| Some(t);
        Some(match &**c {
            // (a definition with effects has them in its type, which what it
            // gives has not: `c : Int ! Abort` is an `Int`)
            Core::Var(i, _) => self.chk.split_comp(s.ctx.types.get(s.ctx.lvl.checked_sub(i + 1)?)?.1.clone()).0,
            Core::Opaque(u, _) => self.chk.split_comp(self.chk.constants.get(u)?.clone()).0,
            Core::Lit(l) => Rc::new(Value::LitTy(lit_builtin(l))),
            Core::Prim(p) => match s.ctx.names.get(&p.unique())? {
                super::Entry::Local(l) => s.ctx.slot_ty(*l).clone(),
                _ => return None,
            },
            // (a hole's solution carries no type of its own)
            Core::Meta(m) => match &self.chk.metas[*m] {
                MetaEntry::Solved(_, info) | MetaEntry::Unsolved(info) => {
                    let mt = info.ty.as_ref()?;
                    if !mt.spine.is_empty() {
                        return None;
                    }
                    mt.ty.clone()
                }
            },
            Core::Type(n) => return erased(Rc::new(Value::Type(n + 1))),
            Core::LitTy(Builtin::Div) => return erased(Rc::new(Value::LitTy(Builtin::Effect))),
            Core::LitTy(_) | Core::Pi { .. } | Core::BoxTy(..) | Core::Once(_) | Core::Comp(..) => Rc::new(Value::Type(0)),
            Core::GradeLit(_) | Core::GradeAdd(..) | Core::GradeMul(..) | Core::GradeRange(..) => {
                Rc::new(Value::LitTy(Builtin::Grade))
            }
            Core::Row(..) => Rc::new(Value::LitTy(Builtin::Effect)),
            Core::Runtime(Note::Binds { grade, ty: Some(dom) }, inner) => match &**inner {
                Core::Lam(x, body) => {
                    let dom_v = self.chk.eval(&s.ctx.env, dom);
                    let under = s.with(s.ctx.bind(None, x, dom_v.clone()));
                    let body_ty = self.ty(&under, body).unwrap_or_else(|| Rc::new(Value::Error));
                    // with what calling it performs: a row of nothing known if
                    // that is not known
                    let row = self.effects(&under, body, &[]).map_or_else(|| Rc::new(Value::Error), Row::into_value);
                    let cod = Closure { env: s.ctx.env.clone(), body: self.chk.quote(under.ctx.lvl, self.chk.comp(body_ty, row)) };
                    let grade = Poly::constant(grade.unwrap_or(Grade::DEFAULT)).into_value();
                    let in_type = Poly::constant(Grade::DEFAULT_IN_TYPE).into_value();
                    Rc::new(Value::Pi { name: x.clone(), icit: idyllic_ast::Icit::Explicit, grade, in_type, dom: dom_v, cod })
                }
                // what comes out of the box
                Core::Unbox(_) => self.chk.eval(&s.ctx.env, dom),
                _ => return self.ty(s, inner),
            },
            Core::Runtime(Note::Erased, _) => return None,
            Core::Runtime(Note::Has(ty), _) => self.chk.eval(&s.ctx.env, ty),
            Core::Runtime(_, inner) => return self.ty(s, inner),
            Core::Lam(..) => return None,
            Core::App(f, a) => {
                let f_ty = self.ty(s, f)?;
                let Value::Pi { cod, .. } = &*self.known(s, &f_ty) else { return None };
                self.chk.split_comp(self.given(s, cod, a)).0
            }
            Core::BoxIntro(e) => {
                let a = self.ty(s, e)?;
                Rc::new(Value::BoxTy(Poly::constant(Grade::ANY).into_value(), a))
            }
            Core::Unbox(e) => match &*{
                let t = self.ty(s, e)?;
                self.known(s, &t)
            } {
                Value::BoxTy(_, a) => a.clone(),
                _ => return None,
            },
            Core::Let(x, rhs, body) => {
                let ty = self.ty(s, rhs).unwrap_or_else(|| Rc::new(Value::Error));
                // (lazily, as in `define`)
                let mut ctx = s.ctx.clone();
                ctx.grow_later(x, ty, rhs.clone());
                let under = s.with(ctx);
                return self.ty(&under, body);
            }
            // the alternatives are all of one type, or it would be noted: so
            // whichever says what it is. One that only says what it is in
            // that alternative (an `Of b` where `b` is `True`, or a function
            // that gives one) says it of all of them if they all do, and is
            // what it is there if not
            Core::Case(scrutinee, alts) => {
                let mut first: Option<(Rc<Value>, Option<Rc<Value>>)> = None;
                let mut alike = alts.len() > 1;
                for alt in alts.iter() {
                    let inner = self.inside(s, scrutinee, alt);
                    let Some(found) = self.ty(&inner, &alt.body) else { continue };
                    let Some(t) = self.outside(s, &inner, found.clone()) else { continue };
                    let there = || self.outside(s, &inner, self.matched_in(&inner.only_since(s), &found));
                    if !self.rep(s, &t).is_unknown() {
                        // (a type that has nothing in it is one everywhere)
                        let plain = matches!(&*t, Value::LitTy(_)) || matches!(&*t, Value::Opaque(_, _, sp) if sp.is_empty());
                        if plain || there().is_none_or(|there| self.same(&t, &there)) {
                            return Some(t);
                        }
                    }
                    match &first {
                        Some((t1, _)) => alike &= self.same(t1, &t),
                        None => first = Some((t, there())),
                    }
                }
                let (t, there) = first?;
                if alike { t } else { there.unwrap_or(t) }
            }
            Core::Handle(_, ret, _) => {
                let ret_ty = self.ty(s, ret)?;
                let Value::Pi { cod, .. } = &*self.known(s, &ret_ty) else { return None };
                self.chk.split_comp(self.chk.apply(cod, vvar(s.ctx.lvl, "x"))).0
            }
            // (what it is of is said where it is used, as a lambda's is)
            Core::Cocase(_) => return None,
            Core::Proj(e, d, _) => {
                let observed = self.observed(s, e, *d)?;
                self.chk.split_comp(observed).0
            }
            Core::Error => return None,
        })
    }

    /// What the destructor `d` gives of `e`, with the effects of observing
    /// it: its type at the parameters `e`'s type gives, and at `e`.
    pub fn observed(&mut self, s: &Scope, e: &Rc<Core>, d: usize) -> Option<Rc<Value>> {
        let e_ty = self.ty(s, e)?;
        let Value::Opaque(_, _, sp) = &*self.known(s, &e_ty) else { return None };
        let mut ty = self.chk.constants.get(&d)?.clone();
        for elim in sp.iter() {
            let Elim::App(a) = elim else { return None };
            let Value::Pi { cod, .. } = &*self.chk.force(ty) else { return None };
            ty = self.chk.apply(cod, a.clone());
        }
        let Value::Pi { cod, .. } = &*self.chk.force(ty) else { return None };
        Some(self.given(s, cod, e))
    }
}

/// The metavariable an application is of, if it is of one.
fn meta_head(c: &Rc<Core>) -> Option<usize> {
    let mut head = c;
    while let Core::App(f, _) = &**head {
        head = f;
    }
    match &**head {
        Core::Meta(m) => Some(*m),
        _ => None,
    }
}

/// Add `more`'s effects and variables to `row`.
fn union(row: &mut Row, more: Row) {
    for (k, v) in more.labels {
        row.insert(k, v, false);
    }
    for (k, v) in more.tails {
        row.insert(k, v, true);
    }
}

/// Whether a term is there, or is read off a record that is (`d.un`).
pub fn is_read(c: &Rc<Core>) -> bool {
    match &**c {
        Core::Runtime(_, c) if !is_there(c) => is_read(c),
        Core::Case(record, alts) => match alts.as_slice() {
            [alt] => {
                let mut body = &alt.body;
                while let Core::Runtime(_, c) = &**body {
                    body = c;
                }
                matches!(&**body, Core::Var(i, _) if *i < alt.vars.len()) && is_read(record)
            }
            _ => false,
        },
        _ => is_there(c),
    }
}

/// Whether a term is there without computing it.
pub fn is_there(c: &Rc<Core>) -> bool {
    match &**c {
        Core::Runtime(Note::Erased, _) | Core::Var(..) | Core::Lit(_) | Core::Opaque(..) | Core::Prim(_) | Core::Lam(..) => true,
        Core::Runtime(Note::Binds { .. }, c) => matches!(**c, Core::Lam(..)),
        _ => false,
    }
}
