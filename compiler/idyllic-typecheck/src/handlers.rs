//! Effects of the program's own: declarations, operations and handlers.
//!
//! ```text
//! effect State (s : Type) where
//!   get : () -> s
//!   put : s -> ()
//! ```
//!
//! declares an effect, `State : Type -> Effect`, and an operation for each
//! line, whose type is the one written with the effect's parameters in front
//! and the effect on its last arrow: `put : {s : Type} -> s -> () ! State s`.
//! An operation takes as many arguments as its type has arrows, one at the
//! least: `write : String -> String -> ()` takes two, and is performed once
//! it has both.
//! Performing an operation is applying it, so there is nothing more to type:
//! the row of its arrow is what the application has.
//!
//! `handle e with clauses` runs `e` with one of the effects in its row taken
//! care of:
//!
//! ```text
//! handle e with
//!   return x -> r       -- what `e`'s value becomes (by default, itself)
//!   get _ k -> ..       -- what `get ()` does: `k` is the rest of `e`
//!   put s k -> ..
//! ```
//!
//! A handler handles every operation of one effect.  The effect's parameters
//! are read off the row of `e`, and each clause is checked with them: in
//! `op x k -> body`, `x` has the type of the operation's argument, and `k`,
//! the *resumption*, takes the operation's result and gives back what the
//! whole `handle` does.  Handlers are deep: resuming runs the rest of `e`
//! under the same handler, so `k` has the handle expression's effects, which
//! are those of `e` other than the one handled, and those of the clauses.
//!
//! How often a clause resumes is its resumption's grade, and it is not
//! written: it is inferred from the clause's use of `k`, as `[0]` (an
//! exception), `1`, `0..1`, or more.  More than once is allowed only for an
//! operation declared `@many`: unmarked, an operation is resumed at most
//! once, which is what lets the back end keep the continuation on a stack.
//! The declaration is on the operation because the back end needs it where
//! the operation is performed, which knows nothing of the handler.
//!
//! A handler answers an operation by its name, whatever its effect's
//! parameters, so a row has one effect of each head (`{State String, State
//! Int}` is an error). A row variable beside an effect, `{State s | e}`, is
//! then to stand for effects with no `State` in them, and what a handler of
//! `State` handles is to have none in its row variables but the one it
//! handles: one there would be answered at this handler's parameters, not
//! its own. What says a row variable has none is the type that binds it:
//! every use of `threaded : (body : () -> a ! {State s | e}) -> ..` gives
//! its `e` a row without a `State` ([`Checker::note_rows`]), so inside,
//! `e` is known to have none ([`Beside`]), and `handle body () with ..`
//! answers only `body`'s own. A function that says nothing of its `e`,
//! `(f : () -> Int ! e) -> Int ! e`, may be given any row for it, so it
//! may not handle a `State` around `f` ([`RowWant`]).

use super::core::{Core, Lvl, OpClause};
use super::value::{vvar, Closure, VTy, Value};
use super::{Checker, Ctx, TypeErrorKind, Usage};
use crate::grade::Grade;
use idyllic_ast::Icit;
use idyllic_builtins::Builtin;
use idyllic_hir::{self as hir, NodeId};
use std::rc::Rc;

/// What is known about a declared effect.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct EffectInfo {
    pub name: String,
    /// the kinds of its parameters, each under the ones before
    pub kinds: Vec<Rc<Core>>,
    /// its operations, in order
    pub ops: Vec<usize>,
}

/// What is known about an operation.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct OpInfo {
    pub name: String,
    /// the unique of its effect
    pub effect: usize,
    /// its position among its effect's operations
    pub index: usize,
    /// how many erased arguments come before the ones it takes: its
    /// effect's parameters, then its own implicit ones
    pub erased: usize,
    /// how many arguments it takes, after those
    pub arity: usize,
    /// whether a handler may resume it more than once (`@many`); unmarked,
    /// at most once, which is what lets the back end keep its continuation
    /// on a stack
    pub many: bool,
}

/// What [`Checker::leave_effects`] calls a handler's clause.
const CLAUSE: &str = "this clause";

/// The kind of a row that may hold operations resumed more than once,
/// `Effect []`: an effect with an `@many` operation has it, and a row
/// variable has it only if it says so.  `Effect` is the kind of a row whose
/// operations are resumed at most once, and is accepted wherever `Effect []`
/// is.  (The shared back end's IR calls it `ManyEffect`.)
pub(super) fn many_effect_kind() -> Rc<Core> {
    Rc::new(Core::BoxTy(Core::grade(Grade::ANY), Rc::new(Core::LitTy(Builtin::Effect))))
}

/// The effects a function type has beside the row variable it binds, in
/// its rows: `State s` of `(body : () -> a ! {State s | e}) -> ..`. (Each is
/// read where it is, under the variable and the binders inside the type it
/// is under; only its head is looked at.)
pub type Beside = Rc<Vec<Rc<Value>>>;

/// What is to have one effect of each head, checked once the definition is
/// closed and every row variable in it found.
#[derive(Clone)]
pub struct RowWant {
    pub(super) ctx: Ctx,
    pub(super) node: NodeId,
    pub(super) wanted: Wanted,
}

#[derive(Clone)]
pub(super) enum Wanted {
    /// The rows of a type a row variable was given in (each with the level
    /// it is read at): an effect of the same head at other parameters is
    /// one twice, and a row variable beside an effect is to be one known to
    /// have none of it ([`Beside`]).
    Rows(Vec<(Rc<Value>, Lvl)>),
    /// The row variables of what a handler handles, `given`, beside the
    /// effect it handles, `label`, which it would answer at its own
    /// parameters: the same.
    Handled { label: Rc<Value>, given: Rc<Value> },
    /// The effects of a `part` of a term, left for a context of `outer`
    /// variables while something in them was still to be found: to be told
    /// by nothing bound in it (see [`Checker::leave_effects`]).
    Left { part: &'static str, effects: Rc<Value>, outer: Lvl },
    /// A value of type `ty`, a variable (`name`) or an argument, held
    /// where what follows has `effects`: if they may resume an operation
    /// more than once, a value of a linear type held there would be used
    /// once for each time (see [`super::linear`]).
    Held { name: Option<String>, ty: VTy, effects: Rc<Value> },
}

impl Checker {
    /// What a function type `(name : dom) -> cod` has beside its variable,
    /// if it binds a row variable and has anything beside it.
    pub(super) fn beside(&mut self, ctx: &Ctx, name: &str, dom: &VTy, cod: &Closure) -> Option<Beside> {
        self.row_kind(dom)?;
        let body = self.apply(cod, vvar(ctx.lvl, name.to_string()));
        let body = self.quote(ctx.lvl + 1, body);
        // each row whose variables include it (index `d`, `d` binders in),
        // and its effects
        let found = std::cell::RefCell::new(Vec::new());
        body.transform(0, &|c, d| {
            if let Core::Row(labels, tails) = &**c {
                if tails.iter().any(|t| matches!(&**super::elab::head_of(t), Core::Var(i, _) if *i == d)) {
                    found.borrow_mut().extend(labels.iter().map(|l| (l.clone(), d)));
                }
            }
            None
        });
        let found = found.into_inner();
        if found.is_empty() {
            return None;
        }
        let under = ctx.bind(None, name, dom.clone());
        Some(Rc::new(found.into_iter().map(|(label, d)| self.eval(&self.dummies(&under, d).env, &label)).collect()))
    }

    /// `ctx` with `n` binders more, of nothing in particular: to read what
    /// is under binders, whose variables it may mention.
    fn dummies(&self, ctx: &Ctx, n: usize) -> Ctx {
        (0..n).fold(ctx.clone(), |at, _| at.bind(None, "_", Rc::new(Value::Error)))
    }

    /// `ty`, a type whose row variables have just been given rows: each of
    /// its rows to have one effect of each head once they are known.
    pub(super) fn note_rows(&mut self, ctx: &Ctx, node: NodeId, ty: &VTy) {
        let core = self.quote(ctx.lvl, ty.clone());
        let found = std::cell::RefCell::new(Vec::new());
        core.transform(0, &|c, d| {
            if matches!(&**c, Core::Row(..)) {
                found.borrow_mut().push((c.clone(), d));
            }
            None
        });
        let rows = found
            .into_inner()
            .into_iter()
            .map(|(row, d)| {
                let at = self.dummies(ctx, d);
                (self.eval(&at.env, &row), at.lvl)
            })
            .collect();
        self.row_wants.push(RowWant { ctx: ctx.clone(), node, wanted: Wanted::Rows(rows) });
    }

    /// Each row noted, now that every row variable in it is known.
    pub(super) fn check_row_wants(&mut self) {
        for w in std::mem::take(&mut self.row_wants) {
            match &w.wanted {
                Wanted::Rows(rows) => {
                    for (row, lvl) in rows {
                        if !self.one_of_each_known(&w, row, None, *lvl) {
                            break;
                        }
                    }
                }
                Wanted::Handled { label, given } => {
                    let row = self.row([label.clone(), given.clone()].into_iter());
                    self.one_of_each_known(&w, &row, Some(label), w.ctx.lvl);
                }
                Wanted::Left { part, effects, outer } => {
                    self.check_left(w.node, part, effects, *outer);
                }
                Wanted::Held { name, ty, effects } => {
                    // (a function to be called once is so for what it holds,
                    // which is held where it is, and said to be there)
                    let once = matches!(&*self.force(ty.clone()), Value::Once(_));
                    if self.row_is_many(&w.ctx.types, effects) && self.is_linear(ty) && !once {
                        let ty = self.quote(w.ctx.lvl, ty.clone());
                        self.error(w.node, TypeErrorKind::LinearAcrossMany { name: name.clone(), ty });
                    }
                }
            }
        }
    }

    /// Whether `row`, read at `lvl`, has one effect of each head (or of the
    /// head of `only`, if given), its row variables (those of `w`'s
    /// context) known to have none of the heads beside them; reported if
    /// not.
    fn one_of_each_known(&mut self, w: &RowWant, row: &Rc<Value>, only: Option<&Rc<Value>>, lvl: Lvl) -> bool {
        if self.row_has_error(row) {
            return true;
        }
        let parts = self.row_parts(row);
        let labels: Vec<Rc<Value>> = parts.labels.iter().map(|(_, v)| v.clone()).collect();
        let only_head = only.and_then(|l| self.effect_head(l));
        let wanted = |c: &Self, x: &Rc<Value>| only.is_none() || (c.effect_head(x).is_some() && c.effect_head(x) == only_head);
        for (i, x) in labels.iter().enumerate() {
            let Some(head) = self.effect_head(x) else { continue };
            if !wanted(self, x) {
                continue;
            }
            let effect = match &*self.force(x.clone()) {
                Value::Opaque(_, name, _) | Value::Rigid(_, name, _) => name.to_string(),
                _ => "effect".to_string(),
            };
            let twice = labels[i + 1..].iter().find(|y| self.effect_head(y) == Some(head) && self.effect_key(x) != self.effect_key(y));
            if let Some(y) = twice {
                let (first, second) = (self.quote(lvl, x.clone()), self.quote(lvl, y.clone()));
                self.error(w.node, TypeErrorKind::EffectTwice { effect, first, second });
                return false;
            }
            for (_, tail) in &parts.tails {
                let Value::Rigid(k, ..) = &*self.force(tail.clone()) else { continue };
                // (a variable the type binds itself is that type's to say)
                if *k >= w.ctx.lvl {
                    continue;
                }
                let known = w.ctx.binders.get(*k).and_then(|b| b.beside.clone());
                if known.is_some_and(|known| known.iter().any(|l| self.effect_head(l) == Some(head))) {
                    continue;
                }
                let row = self.quote(w.ctx.lvl, tail.clone());
                let handled = only.is_some();
                self.error(w.node, TypeErrorKind::MayHaveEffect { effect, row, handled });
                return false;
            }
        }
        true
    }

    /// Which kind of row a type is: `Some(false)` for `Effect`, `Some(true)`
    /// for `Effect []`, and `None` for neither.
    pub(super) fn row_kind(&self, ty: &Rc<Value>) -> Option<bool> {
        match &*self.force(ty.clone()) {
            Value::LitTy(Builtin::Effect) => Some(false),
            Value::BoxTy(g, a) if matches!(*self.force(a.clone()), Value::LitTy(Builtin::Effect)) => {
                (self.to_poly(self.force(g.clone())).as_constant() == Some(Grade::ANY)).then_some(true)
            }
            _ => None,
        }
    }

    /// Whether a row, as a value, holds an operation that may be resumed
    /// more than once: an effect of kind `Effect []`, or a row variable of
    /// that kind.  `types` are the types of the variables in scope.
    pub(super) fn row_is_many(&self, types: &super::Types, row: &Rc<Value>) -> bool {
        let neutral = |this: &Self, mut ty: Rc<Value>, sp: &[super::value::Elim]| {
            for elim in sp {
                let forced = this.force(ty);
                ty = match (elim, &*forced) {
                    (super::value::Elim::App(a), Value::Pi { cod, .. }) => this.apply(cod, a.clone()),
                    _ => return false,
                };
            }
            this.row_kind(&ty) == Some(true)
        };
        match &*self.force(row.clone()) {
            Value::Row(r) => r.labels.iter().chain(&r.tails).any(|(_, v)| self.row_is_many(types, v)),
            Value::Opaque(u, _, sp) => self.constant_at(*u, sp).is_some_and(|(ty, sp)| neutral(self, ty, sp)),
            Value::Rigid(k, _, sp) => types.get(*k).is_some_and(|(_, ty)| neutral(self, ty.clone(), sp)),
            Value::Flex(m, _) => match &self.metas[*m] {
                super::MetaEntry::Unsolved(info) | super::MetaEntry::Solved(_, info) => {
                    info.ty.as_ref().is_some_and(|t| self.row_kind(&t.ty) == Some(true))
                }
            },
            _ => false,
        }
    }

    /// Declare each effect: `E : (a : k) -> .. -> Effect`, or `Effect []`
    /// if a handler may resume one of its operations more than once.
    pub(super) fn declare_effects(&mut self, ctx: &Ctx, effects: &[hir::EffectDecl]) -> Ctx {
        let mut ctx = ctx.clone();
        for e in effects {
            self.work_on(e.id, &e.name.text);
            let mut under = ctx.clone();
            let mut kinds = Vec::new();
            for (x, kind) in &e.params {
                let (k_c, k_v) = match kind {
                    Some(kind) => self.check_type(&under, kind),
                    None => (Rc::new(Core::Type(0)), Rc::new(Value::Type(0))),
                };
                self.close_type(&under, false);
                kinds.push(self.known_core(under.lvl, k_c, &k_v));
                under = under.bind(Some(x), &x.text, k_v);
            }
            self.judge_declared(e.linear);
            let kind = if e.ops.iter().any(|op| op.many) { many_effect_kind() } else { Rc::new(Core::LitTy(Builtin::Effect)) };
            let ty = e.params.iter().zip(&kinds).rev().fold(kind, |acc, ((x, _), k)| {
                pi(&x.text, Grade::DEFAULT, Icit::Explicit, k.clone(), acc)
            });
            self.record(e.id, ty.clone());
            let ty = self.eval(&ctx.env, &ty);
            ctx = self.declare_constant(&ctx, &e.name, ty);
            if let Some(u) = e.name.unique {
                let ops = e.ops.iter().filter_map(|op| op.name.unique).collect();
                self.effects.insert(u, EffectInfo { name: e.name.text.clone(), kinds, ops });
            }
        }
        ctx
    }

    /// Then their operations, once the data types they may mention are
    /// declared too.
    pub(super) fn declare_ops(&mut self, ctx: &Ctx, effects: &[hir::EffectDecl]) -> Ctx {
        let mut ctx = ctx.clone();
        for e in effects {
            let Some(info) = e.name.unique.and_then(|u| self.effects.get(&u).cloned()) else { continue };
            self.work_on(e.id, &e.name.text);
            let n = e.params.len();
            let mut params = ctx.clone();
            for ((x, _), k) in e.params.iter().zip(&info.kinds) {
                let k_v = self.eval(&params.env, k);
                params = params.bind(Some(x), &x.text, k_v);
            }
            for (index, op) in e.ops.iter().enumerate() {
                let before = self.before_sig();
                let (sig_c, _) = self.check_type(&params, &op.ty);
                self.judge_declared(e.linear);
                let sig_c = self.generalise(&params, &op.ty, sig_c, before).core;
                self.close_type(&params, true);
                // the effect, applied to its parameters, under `depth`
                // binders of the operation's own
                let label = |depth: usize| {
                    let head = Rc::new(Core::Opaque(e.name.unique.unwrap_or(usize::MAX), e.name.text.clone()));
                    let applied = (0..n).fold(head, |acc, j| {
                        Rc::new(Core::App(acc, Rc::new(Core::Var(depth + n - j - 1, e.params[j].0.text.clone()))))
                    });
                    Rc::new(Core::Row(vec![applied], Vec::new()))
                };
                let Some((ty, implicit, arity)) = with_row(&sig_c, 0, &label) else {
                    if !matches!(*sig_c, Core::Error) {
                        self.error(op.id, TypeErrorKind::OpSignature(op.name.text.clone()));
                    }
                    ctx = self.declare_constant(&ctx, &op.name, Rc::new(Value::Error));
                    continue;
                };
                let ty = e
                    .params
                    .iter()
                    .zip(&info.kinds)
                    .rev()
                    .fold(ty, |acc, ((x, _), k)| pi(&x.text, Grade::ZERO, Icit::Implicit, k.clone(), acc));
                let ty = self.eval(&ctx.env, &ty);
                let shown = self.quote(ctx.lvl, ty.clone());
                self.record(op.id, shown);
                ctx = self.declare_constant(&ctx, &op.name, ty);
                if let (Some(u), Some(effect)) = (op.name.unique, e.name.unique) {
                    let info = OpInfo { name: op.name.text.clone(), effect, index, erased: n + implicit, arity, many: op.many };
                    self.ops.insert(u, info);
                }
            }
        }
        ctx
    }

    /// `handle body with clauses`, against `expected` if there is one.
    pub(super) fn handle(
        &mut self,
        ctx: &Ctx,
        nid: NodeId,
        body: &hir::Term,
        clauses: &[hir::HandleClause],
        expected: Option<VTy>,
    ) -> (Rc<Core>, VTy, Usage) {
        let err = || (Rc::new(Core::Error), Rc::new(Value::Error), Usage::unknown());
        // which effect: the one all the operations belong to
        let mut effect: Option<usize> = None;
        for c in clauses {
            let Some(op) = &c.op else { continue };
            let Some(u) = op.unique else { return err() };
            let Some(info) = self.ops.get(&u).cloned() else {
                self.error(c.id, TypeErrorKind::NotAnOperation(op.text.clone()));
                return err();
            };
            match effect {
                None => effect = Some(info.effect),
                Some(e) if e != info.effect => {
                    self.error(c.id, TypeErrorKind::HandlerMixesEffects);
                    return err();
                }
                Some(_) => {}
            }
        }
        let Some(effect) = effect else {
            self.error(nid, TypeErrorKind::HandlerHandlesNothing);
            return err();
        };
        let info = self.effects[&effect].clone();
        let clause_for = |op: usize| clauses.iter().filter(move |c| c.op.as_ref().and_then(|x| x.unique) == Some(op));
        let missing: Vec<String> = info
            .ops
            .iter()
            .filter(|op| clause_for(**op).next().is_none())
            .map(|op| self.ops[op].name.clone())
            .collect();
        if !missing.is_empty() {
            self.error(nid, TypeErrorKind::MissingOperations(missing));
            return err();
        }
        for op in &info.ops {
            if let Some(again) = clause_for(*op).nth(1) {
                self.error(again.id, TypeErrorKind::DuplicateOperation(self.ops[op].name.clone()));
                return err();
            }
        }
        for c in clauses {
            let (op, expected) = match &c.op {
                None => ("return".to_string(), 1),
                Some(op) => (op.text.clone(), op.unique.map_or(1, |u| self.ops[&u].arity) + 1),
            };
            if c.params.len() != expected {
                self.error(c.id, TypeErrorKind::ClauseParams { op, expected });
                return err();
            }
        }

        // what is handled: the effect, at the arguments the body has it at
        let (body_c, body_ty, mut body_usage) = self.infer(ctx, body);
        let (body_c, body_ty) = self.insert(ctx, body.id, body_c, body_ty, &mut body_usage);
        let row = self.row(body_usage.take_effects().into_iter());
        let parts = self.row_parts(&row);
        let ours: Vec<&(String, Rc<Value>)> = parts
            .labels
            .iter()
            .filter(|(_, l)| matches!(&*self.force(l.clone()), Value::Opaque(u, ..) if *u == effect))
            .collect();
        let args: Vec<Rc<Value>> = match ours.as_slice() {
            [(_, label)] => match &*self.force(label.clone()) {
                Value::Opaque(_, _, sp) => sp
                    .iter()
                    .filter_map(|e| match e {
                        super::value::Elim::App(a) => Some(a.clone()),
                        _ => None,
                    })
                    .collect(),
                _ => unreachable!("matched above"),
            },
            // (what the body does has been reported already)
            [] if self.row_has_error(&row) => vec![Rc::new(Value::Error); info.kinds.len()],
            // the body does not have the effect: the handler does nothing,
            // but is still checked, at arguments nothing determines yet
            [] => (0..info.kinds.len())
                .map(|_| {
                    let m = self.fresh_meta(ctx, nid, format!("a parameter of {}", info.name));
                    self.eval(&ctx.env, &m)
                })
                .collect(),
            _ => {
                let row = self.quote(ctx.lvl, row);
                self.error(nid, TypeErrorKind::AmbiguousHandler { effect: info.name.clone(), row });
                return err();
            }
        };
        // its row variables may stand for more of the effect, which this
        // handler would answer too, at its own parameters: they are to be
        // known to have none (see `RowWant`)
        if !parts.tails.is_empty() {
            let label = match ours.as_slice() {
                [(_, label)] => label.clone(),
                _ => {
                    let at = |c: Rc<Core>, a: &Rc<Value>| Rc::new(Core::App(c, self.quote(ctx.lvl, a.clone())));
                    let c = args.iter().fold(Rc::new(Core::Opaque(effect, info.name.clone())), at);
                    self.eval(&ctx.env, &c)
                }
            };
            let given = self.row(parts.tails.iter().map(|(_, v)| v.clone()));
            self.row_wants.push(RowWant { ctx: ctx.clone(), node: nid, wanted: Wanted::Handled { label, given } });
        }
        let handled: Vec<String> = ours.iter().map(|(k, _)| k.clone()).collect();
        let rest = self.row(
            parts.labels.iter().filter(|(k, _)| !handled.contains(k)).chain(&parts.tails).map(|(_, v)| v.clone()),
        );

        // clauses that are functions of what is still to come, as
        // `Std.State`'s are of the state, hold `k`: the handle is a function
        // to be called once (`linear.rs`)
        let threads = clauses.iter().any(|c| c.op.is_some() && matches!(c.body.kind, hir::TermKind::Lam(..)));
        let result = match expected {
            Some(ty) => ty,
            None => {
                let m = self.fresh_meta(ctx, nid, "the type of this handle");
                let m = self.eval(&ctx.env, &m);
                if threads { Rc::new(Value::Once(m)) } else { m }
            }
        };
        // what resuming gives back: the handle's own value, to be called once
        // when the clauses thread it; otherwise what it is, so that a clause
        // that only resumes, `op x k -> k x`, holds nothing of its own
        let resumes_to = match (&*self.force(result.clone()), threads) {
            (Value::Once(inner), false) => inner.clone(),
            _ => result.clone(),
        };
        // what resuming does: to be worked out once the clauses are known
        let resumed = {
            let m = self.fresh_meta(ctx, nid, "the effects of resuming");
            self.eval(&ctx.env, &m)
        };

        // `return x -> ..`
        let (ret_core, mut ret_usage) = match clauses.iter().find(|c| c.op.is_none()) {
            Some(c) => {
                let [p] = c.params.as_slice() else {
                    self.error(c.id, TypeErrorKind::ClauseParams { op: "return".into(), expected: 1 });
                    return err();
                };
                let x = &p.name;
                // (what is written on it, `return (x : [1] a)`, must agree)
                let one = super::value::Poly::constant(Grade::ONE).into_value();
                let in_type = super::value::Poly::constant(Grade::DEFAULT_IN_TYPE).into_value();
                if let Some(ty) = &p.ty {
                    self.written_type(ctx, ty, &body_ty);
                }
                let one = self.written_grades(ctx, c.id, x, p.grade.as_ref(), &one, &in_type);
                let inner = ctx.bind(Some(x), &x.text, body_ty.clone()).graded(&one);
                let (c_body, mut usage) = self.check(&inner, &c.body, result.clone());
                let c_body = self.placed(inner.lvl, c.body.id, c_body, &result);
                self.leave_effects(&inner, ctx.lvl, c.id, CLAUSE, &mut usage);
                self.leave_binder(&inner, c.id, x, one.clone(), &mut usage, false);
                (self.lam(ctx, x.text.clone(), &one, &body_ty, c_body), usage)
            }
            None => {
                if !self.subtype(ctx.lvl, body_ty.clone(), result.clone()) {
                    let (expected, actual) = (self.quote(ctx.lvl, result.clone()), self.quote(ctx.lvl, body_ty.clone()));
                    self.error_in(ctx, body.id, TypeErrorKind::Mismatch { expected, actual });
                }
                let one = super::value::Poly::constant(Grade::ONE).into_value();
                (self.lam(ctx, "x".into(), &one, &body_ty, Rc::new(Core::Var(0, "x".into()))), Usage::none())
            }
        };

        // `op x k -> ..`, for each operation in turn
        let mut ops = Vec::new();
        let mut ops_usage = Usage::none();
        // whether a clause may resume its operation again
        let mut resumes_again = false;
        for &op in &info.ops {
            let c = clause_for(op).next().expect("checked above");
            let op_info = self.ops[&op].clone();
            // its arguments, then the resumption (counted above)
            let (xs, k) = c.params.split_at(op_info.arity);
            let k = &k[0].name;
            // the operation's type at the handled arguments, then its own
            // implicit arguments as variables the clause knows nothing of
            let mut ty = self.constants[&op].clone();
            for a in &args {
                let forced = self.force(ty);
                let Value::Pi { cod, .. } = &*forced else { return err() };
                ty = self.apply(cod, a.clone());
            }
            let mut inner = ctx.clone();
            // each binder of the clause, with the context it is bound in and
            // its type, for the lambdas it becomes
            let mut erased = Vec::new();
            loop {
                let forced = self.force(ty.clone());
                let Value::Pi { name, icit: Icit::Implicit, dom, cod, .. } = &*forced else { break };
                let lvl = inner.lvl;
                erased.push((name.clone(), inner.clone(), dom.clone()));
                inner = inner.bind(None, name, dom.clone());
                ty = self.apply(cod, vvar(lvl, name.clone()));
            }
            // each argument, of the type the operation gives it (which may
            // mention the ones before), and at its grade: what is written on
            // its binder, `op (x : [0] a) k`, must agree with both, as a
            // lambda's must with the function type wanted
            let mut inner_x = inner;
            let mut x_grades = Vec::new();
            let mut x_binders = Vec::new();
            // the operation and its parameter, for each argument whose grade
            // is the operation's (see `TypeErrorKind::UsageMismatch`)
            let mut x_declared = Vec::new();
            for p in xs {
                let x = &p.name;
                let forced = self.force(ty);
                let Value::Pi { name, grade, in_type, dom, cod, .. } = &*forced else { return err() };
                if let Some(t) = &p.ty {
                    self.written_type(&inner_x, t, dom);
                }
                let allowed = self.written_grades(&inner_x, c.id, x, p.grade.as_ref(), grade, in_type);
                let param = if name == "_" { "x".to_string() } else { name.clone() };
                x_declared.push(Rc::ptr_eq(&allowed, grade).then(|| (op_info.name.clone(), param)));
                let lvl = inner_x.lvl;
                x_binders.push((inner_x.clone(), dom.clone()));
                inner_x = inner_x.bind(Some(x), &x.text, dom.clone()).graded(&allowed);
                x_grades.push(allowed);
                ty = self.apply(cod, vvar(lvl, x.text.clone()));
            }
            let (op_result, _) = self.split_comp(ty);
            // k : (y : op_result) -> result ! resumed
            let k_ty = {
                let l = inner_x.lvl;
                let dom = self.quote(l, op_result.clone());
                let cod = Rc::new(Core::Comp(self.quote(l + 1, resumes_to.clone()), self.quote(l + 1, resumed.clone())));
                // (a resumption uses what it is resumed with once: any
                // value can be given to it)
                let k_c = pi("y", Grade::ONE, Icit::Explicit, dom, cod);
                self.eval(&inner_x.env, &k_c)
            };
            let k_grade = {
                let m = self.fresh_meta(&inner_x, c.id, format!("how often {} resumes", op_info.name));
                self.eval(&inner_x.env, &m)
            };
            // (what is written on it, `(k : [0..1] _)`, says how often)
            let k_param = &c.params[op_info.arity];
            if let Some(t) = &k_param.ty {
                self.written_type(&inner_x, t, &k_ty);
            }
            let in_type = super::value::Poly::constant(Grade::DEFAULT_IN_TYPE).into_value();
            let k_grade = self.written_grades(&inner_x, c.id, k, k_param.grade.as_ref(), &k_grade, &in_type);
            let inner_k = inner_x.bind(Some(k), &k.text, k_ty.clone()).graded(&k_grade);
            // (resumed at most once, what holds it is called at most once)
            if !op_info.many {
                if let Some(u) = k.unique {
                    self.one_shot.insert(u);
                }
            }
            let (c_body, mut usage) = self.check(&inner_k, &c.body, result.clone());
            let c_body = self.placed(inner_k.lvl, c.body.id, c_body, &result);
            // how often it resumes is how often it uses `k`, which is at
            // most once unless the operation says otherwise
            let unknown = usage.is_unknown();
            self.leave_effects(&inner_k, ctx.lvl, c.id, CLAUSE, &mut usage);
            self.leave_binder(&inner_k, c.id, k, k_grade.clone(), &mut usage, false);
            let resumes = self.to_poly(self.force(k_grade.clone())).as_constant();
            if !unknown && !resumes.is_some_and(|g| g.fits(Grade::range(Grade::ZERO, Grade::ONE).expect("0 <= 1"))) {
                resumes_again = true;
                if !op_info.many {
                    let effect = info.name.clone();
                    self.error(c.id, TypeErrorKind::ResumesTooOften { op: op_info.name.clone(), effect });
                }
            }
            for ((p, grade), declared) in xs.iter().zip(&x_grades).zip(x_declared) {
                let x = &p.name;
                self.leave_key_of(&inner_x, c.id, (x.unique, &x.text), grade.clone(), &mut usage, false, declared);
            }
            let body = self.lam(&inner_x, k.text.clone(), &k_grade, &k_ty, c_body);
            let body = xs
                .iter()
                .zip(&x_grades)
                .zip(&x_binders)
                .rev()
                .fold(body, |acc, ((p, grade), (at, dom))| self.lam(at, p.name.text.clone(), grade, dom, acc));
            let zero = super::value::Poly::constant(Grade::ZERO).into_value();
            let body = erased.iter().rev().fold(body, |acc, (name, at, dom)| self.lam(at, name.clone(), &zero, dom, acc));
            ops.push(OpClause { op, name: op_info.name.clone(), erased: erased.len(), body });
            // a clause runs as often as its operation is performed
            ops_usage = ops_usage + usage.scale(&super::value::Poly::constant(Grade::ANY));
        }

        // What the body and the `return` clause use of what is around the
        // handler is held while the body runs, and an operation resumed
        // again runs what is after it, and the `return` clause, again. (The
        // clauses of the operations use what they do any number of times.)
        if let ([(_, label)], true) = (ours.as_slice(), resumes_again) {
            let mut uses = body_usage.clone() + ret_usage.clone();
            uses.take_effects();
            uses.add_effect(self.row(std::iter::once(label.clone())));
            self.held_in(ctx, nid, &uses);
        }

        // What the handle expression does: the body's other effects, and
        // what the clauses do.  Resuming is running the rest of the body
        // under this handler, which is the same again.
        let resumed_key = super::value::atom_key(&self.force(resumed.clone()));
        let clause_effects: Vec<Rc<Value>> = ret_usage.take_effects().into_iter().chain(ops_usage.take_effects()).collect();
        let clause_parts = self.row_parts(&self.row(clause_effects.into_iter()));
        let total = self.row(
            std::iter::once(rest)
                .chain(clause_parts.labels.iter().map(|(_, v)| v.clone()))
                .chain(clause_parts.tails.iter().filter(|(k, _)| *k != resumed_key).map(|(_, v)| v.clone())),
        );
        // (a clause may have made it more already: one that gives back a
        // function, calling the resumption and performing the handled effect
        // itself, `\st -> let u = writeOutput s in k () st`, has made resuming
        // that function's effects; claiming more than it does is sound)
        if !self.unify(ctx.lvl, resumed.clone(), total.clone()) && !self.effects_fit(ctx.lvl, total.clone(), resumed) {
            let row = self.quote(ctx.lvl, total.clone());
            self.error(nid, TypeErrorKind::ResumedEffects { effect: info.name.clone(), row });
        }
        let usage = body_usage + ret_usage + ops_usage + Usage::effect(total);
        (Rc::new(Core::Handle(body_c, ret_core, Rc::new(ops))), result, usage)
    }
}

fn pi(name: &str, grade: Grade, icit: Icit, dom: Rc<Core>, cod: Rc<Core>) -> Rc<Core> {
    Rc::new(Core::Pi {
        name: name.to_string(),
        icit,
        grade: Core::grade(grade),
        in_type: Core::grade(Grade::DEFAULT_IN_TYPE),
        dom,
        cod,
    })
}

/// An operation's type, `{..} -> a -> .. -> b`, with the effect's row put on
/// its last arrow; how many implicit arguments come first, and how many
/// explicit ones follow.  `None` if it is not a function type of at least one
/// explicit argument, whose result is pure.
fn with_row(c: &Rc<Core>, depth: usize, label: &dyn Fn(usize) -> Rc<Core>) -> Option<(Rc<Core>, usize, usize)> {
    match &**c {
        Core::Pi { name, icit: Icit::Implicit, grade, in_type, dom, cod } => {
            let (cod, n, arity) = with_row(cod, depth + 1, label)?;
            let pi = Core::Pi { name: name.clone(), icit: Icit::Implicit, grade: grade.clone(), in_type: in_type.clone(), dom: dom.clone(), cod };
            Some((Rc::new(pi), n + 1, arity))
        }
        Core::Pi { icit: Icit::Explicit, .. } => {
            let (ty, arity) = arguments(c, depth, label)?;
            Some((ty, 0, arity))
        }
        _ => None,
    }
}

/// The explicit arguments of an operation's type, and the row on the last.
fn arguments(c: &Rc<Core>, depth: usize, label: &dyn Fn(usize) -> Rc<Core>) -> Option<(Rc<Core>, usize)> {
    match &**c {
        Core::Pi { name, icit: Icit::Explicit, grade, in_type, dom, cod } => {
            let (cod, arity) = arguments(cod, depth + 1, label)?;
            let pi = Core::Pi { name: name.clone(), icit: Icit::Explicit, grade: grade.clone(), in_type: in_type.clone(), dom: dom.clone(), cod };
            Some((Rc::new(pi), arity + 1))
        }
        // (a result with a row of its own is not an operation's)
        Core::Comp(..) => None,
        _ => Some((Rc::new(Core::Comp(c.clone(), label(depth))), 0)),
    }
}
