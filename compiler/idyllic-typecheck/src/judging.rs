//! What evaluation keeps while a group's calls are looked for in it
//! ([`Checker::judging`]), that it otherwise has no use for.
//!
//! A group's bodies are judged normal, and normalising loses two things
//! that matter to whether it ends:
//!
//! - **What is run and thrown away.** `f n = let u = f n in 3` is `3`, and
//!   so is `const 3 (f n)`; but it runs `f n` first. So what a `let` binds,
//!   a function is given or a `case` takes apart is kept beside what comes
//!   of it, `FIRST (f n) 3`, if running it may call the group
//!   ([`Checker::kept_first`]). It is kept where it is run, too, and not only
//!   where it is used, which may be under a test that says more.
//! - **What a recursion inside another definition is made with.** `call k n
//!   = go n where { go Z = k n; go (S m) = go m }`, given `f`, is `go n`, and
//!   nothing says that `go` calls `f`. So it is given what it mentions of
//!   what is around it, `go (AROUND f n) n` ([`Checker::caught`]).
//!
//! Neither is a constant of any program, and nothing but the termination
//! check sees them.

use super::core::{Core, Head};
use super::packages::CompiledPackage;
use super::value::{Elim, Env, Held, Spine, Value};
use super::{Checker, Ctx, MetaEntry, RecDef};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// The constant that keeps what is run beside what comes after it.
pub(super) const FIRST: usize = usize::MAX - 1;

/// The one that holds what is around a definition inside another.
pub(super) const AROUND: usize = usize::MAX - 2;

/// The group being judged, to the evaluation of its bodies.
#[derive(Clone, Default)]
pub(super) struct Group {
    /// how many arguments each of its definitions takes
    pub(super) arities: Rc<HashMap<usize, usize>>,
    /// the definitions that are not to be given what is around them: its
    /// own, or those that have been already
    pub(super) as_written: Rc<HashSet<usize>>,
    /// what was defined before it, which does not mention it
    pub(super) before: Env,
}

impl Group {
    /// The members of `group`, defined in `ctx`, those of `as_written`
    /// having been given what is around them.
    pub(super) fn of(ctx: &Ctx, group: &[(usize, Rc<Core>)], as_written: &[(usize, Rc<Core>)]) -> Group {
        Group {
            arities: Rc::new(group.iter().map(|(u, core)| (*u, super::termination::arity(core))).collect()),
            as_written: Rc::new(as_written.iter().map(|(u, _)| *u).collect()),
            before: ctx.env.clone(),
        }
    }
}

/// A recursive definition, for what calls it to be looked for in.
pub(super) struct Definition {
    /// its body, under the top-level definitions there were before it, if it
    /// is this package's, or else under none; and then the `local` variables
    /// around it
    pub(super) core: Rc<Core>,
    pub(super) before: usize,
    pub(super) local: usize,
    /// which of those it mentions, or something it calls does
    pub(super) around: Vec<usize>,
    pub(super) arity: usize,
}

/// The recursive definitions of a package depended on, as it compiled them.
pub(super) struct Recursions {
    defs: HashMap<usize, RecDef>,
    /// the top-level definitions, by level
    top: Vec<Option<(usize, String)>>,
    solutions: Vec<Option<Rc<Core>>>,
}

impl Recursions {
    /// Those of `p`, whose code starts after the builtins and the primitives,
    /// which `ctx` has, and the prelude's own definitions, `prelude`, which
    /// come next in every package's context but are not in `ctx` yet when a
    /// package is imported.
    pub(super) fn of(p: &CompiledPackage, ctx: &Ctx, prelude: &[(usize, String)]) -> Recursions {
        let builtin = ctx.binders.iter().enumerate().map(|(l, b)| Some((b.key?, ctx.slot_name(l).clone())));
        let before = builtin.chain(prelude.iter().cloned().map(Some)).take(p.base);
        let top: Vec<_> = before.chain(p.lets.iter().map(|(u, name, _)| Some((*u, name.clone())))).collect();
        debug_assert_eq!(top.len(), p.base + p.lets.len(), "`{}` starts after the prelude", p.name);
        Recursions {
            defs: p.rec_defs.iter().map(|d| (d.unique, d.clone())).collect(),
            top,
            solutions: p.meta_solutions.clone(),
        }
    }

    /// The body of one, closed but for the variables around it.
    fn closed(&self, d: &RecDef) -> Rc<Core> {
        d.core.zonked(&self.solutions).rewrite(0, &|c, depth| match c {
            Core::Var(i, _) if *i >= depth => {
                let level = d.lvl.checked_sub(i - depth + 1)?;
                let (u, name) = self.top.get(level).filter(|_| level < d.from)?.clone()?;
                Some(Rc::new(Core::Opaque(u, name)))
            }
            _ => None,
        })
    }
}

/// What a term mentions.
#[derive(Default)]
struct Free {
    /// its variables, by index, ascending
    vars: Vec<usize>,
    metas: Vec<usize>,
    constants: Vec<usize>,
}

fn free(c: &Rc<Core>, known: &mut HashMap<*const Core, (Rc<Core>, Rc<Free>)>) -> Rc<Free> {
    if let Some((_, f)) = known.get(&Rc::as_ptr(c)) {
        return f.clone();
    }
    let mut all = Free::default();
    let mut add = |c: &Rc<Core>, under: usize| {
        let f = free(c, known);
        all.vars.extend(f.vars.iter().filter_map(|i| i.checked_sub(under)));
        all.metas.extend(&f.metas);
        all.constants.extend(&f.constants);
    };
    match &**c {
        Core::Var(i, _) => all.vars.push(*i),
        Core::Meta(m) => all.metas.push(*m),
        Core::Opaque(u, _) => all.constants.push(*u),
        Core::Lam(_, b) => add(b, 1),
        Core::Let(_, e, b) => {
            add(e, 0);
            add(b, 1);
        }
        Core::Pi { grade, in_type, dom, cod, .. } => {
            [grade, in_type, dom].into_iter().for_each(|c| add(c, 0));
            add(cod, 1);
        }
        Core::Case(s, alts) => {
            add(s, 0);
            alts.iter().for_each(|a| add(&a.body, a.vars.len()));
        }
        // (and not what a note says of its type)
        Core::Runtime(_, inner) => add(inner, 0),
        _ => c.each_child(&mut |k| add(k, 0)),
    }
    for of in [&mut all.vars, &mut all.metas, &mut all.constants] {
        of.sort_unstable();
        of.dedup();
    }
    let all = Rc::new(all);
    known.insert(Rc::as_ptr(c), (c.clone(), all.clone()));
    all
}

thread_local! {
    /// What is known while a group's calls are being looked for.
    static JUDGING: RefCell<Option<Judging>> = const { RefCell::new(None) };
}

/// What has been found of values and terms while a group's calls are looked
/// for, each kept with its answer, so that its address is not another's
/// while this lasts.
#[derive(Default)]
struct Judging {
    group: Group,
    data: HashMap<*const Value, (Rc<Value>, bool)>,
    free: HashMap<*const Core, (Rc<Core>, Rc<Free>)>,
    mentions: HashMap<*const Value, (Rc<Value>, bool)>,
    terms: HashMap<(*const Core, *const ()), (Rc<Core>, Env, bool)>,
}

impl Judging {
    /// Whether a value is data made of literals alone: a literal or a type
    /// constant, or a constructor, a primitive, or a recursive definition
    /// that terminates, applied to such.  What it computes is the same
    /// wherever it is, and calls nothing but what it names.
    fn data(&mut self, chk: &Checker, v: &Rc<Value>) -> bool {
        let at = Rc::as_ptr(v);
        if let Some((_, answer)) = self.data.get(&at) {
            return *answer;
        }
        let answer = match &**v {
            Value::Lit(_) | Value::LitTy(_) | Value::Type(_) => true,
            Value::Opaque(u, _, sp) if chk.ctors.contains_key(u) || chk.transparent.contains_key(u) => {
                sp.iter().all(|e| matches!(e, Elim::App(a) if self.data(chk, a)))
            }
            Value::Prim(_, args) => args.iter().all(|a| self.data(chk, a)),
            Value::Nat(n) => n.atoms.iter().all(|(_, a, _)| self.data(chk, a)),
            Value::BoxIntro(a) => self.data(chk, a),
            Value::Flex(m, sp) if sp.is_empty() => match &chk.metas[*m] {
                MetaEntry::Solved(sol, _) => self.data(chk, &sol.clone()),
                MetaEntry::Unsolved(_) => false,
            },
            _ => false,
        };
        self.data.insert(at, (v.clone(), answer));
        answer
    }

    /// Whether a value, evaluated, may name a definition of the group.
    fn mentions(&mut self, chk: &Checker, v: &Rc<Value>) -> bool {
        let at = Rc::as_ptr(v);
        if let Some((_, answer)) = self.mentions.get(&at) {
            return *answer;
        }
        let answer = match &**v {
            Value::Opaque(u, _, sp) => self.group.arities.contains_key(u) || self.spine_mentions(chk, sp),
            Value::Rigid(_, _, sp) => self.spine_mentions(chk, sp),
            Value::Flex(m, sp) => self.solution_mentions(chk, *m) || self.spine_mentions(chk, sp),
            Value::Stuck(h, sp) => self.mentions(chk, h) || self.spine_mentions(chk, sp),
            Value::Lam(_, cl) => self.under(chk, &cl.env, &cl.body, 1),
            Value::Prim(_, args) => args.iter().any(|a| self.mentions(chk, a)),
            Value::Nat(n) => n.atoms.iter().any(|(_, a, _)| self.mentions(chk, a)),
            Value::BoxIntro(a) => self.mentions(chk, a),
            Value::Cocase(env, ms) => ms.iter().any(|m| self.term(chk, env, &m.body)),
            Value::Handle(env, c) => self.term(chk, env, c),
            // (a type is not run)
            _ => false,
        };
        self.mentions.insert(at, (v.clone(), answer));
        answer
    }

    fn solution_mentions(&mut self, chk: &Checker, m: usize) -> bool {
        match &chk.metas[m] {
            MetaEntry::Solved(sol, _) => self.mentions(chk, &sol.clone()),
            MetaEntry::Unsolved(_) => false,
        }
    }

    fn spine_mentions(&mut self, chk: &Checker, sp: &Spine) -> bool {
        sp.iter().any(|e| match e {
            Elim::App(a) => self.mentions(chk, a),
            Elim::Case(env, alts) => alts.iter().any(|a| self.under(chk, env, &a.body, a.vars.len())),
            Elim::Unbox | Elim::Proj(..) => false,
        })
    }

    /// Whether what a term evaluates to may.
    fn term(&mut self, chk: &Checker, env: &Env, c: &Rc<Core>) -> bool {
        self.under(chk, env, c, 0)
    }

    /// The same, of a term under `n` variables more than `env` has.
    fn under(&mut self, chk: &Checker, env: &Env, c: &Rc<Core>, n: usize) -> bool {
        let key = (Rc::as_ptr(c), env.addr());
        if let Some((.., answer)) = self.terms.get(&key) {
            return *answer;
        }
        let f = free(c, &mut self.free);
        let answer = f.constants.iter().any(|u| self.group.arities.contains_key(u))
            || f.metas.iter().any(|m| self.solution_mentions(chk, *m))
            || f.vars.iter().filter_map(|i| i.checked_sub(n)).any(|i| match env.held(i) {
                _ if env.shares(&self.group.before, i) => false,
                Some(Held::Value(v)) => self.mentions(chk, v),
                Some(Held::Term(env, body)) => self.term(chk, env, body),
                None => false,
            });
        self.terms.insert(key, (c.clone(), env.clone(), answer));
        answer
    }
}

/// `c`, without the notes on it.
pub(super) fn bare(mut c: &Core) -> &Core {
    while let Core::Runtime(_, inner) = c {
        c = inner;
    }
    c
}

/// Whether running a term does something: it is no value already.
fn computes(c: &Core) -> bool {
    match c {
        Core::Runtime(_, inner) => computes(inner),
        Core::App(..) | Core::Case(..) | Core::Let(..) | Core::Proj(..) | Core::Unbox(_) | Core::Handle(..) => true,
        Core::BoxIntro(a) => computes(a),
        // (a constant with no parameters is worked out)
        Core::Opaque(..) => true,
        _ => false,
    }
}

/// `v`, run before what comes to `then`.
fn first(v: Rc<Value>, then: Rc<Value>) -> Rc<Value> {
    if Rc::ptr_eq(&v, &then) {
        return then;
    }
    Rc::new(Value::Opaque(FIRST, "first".into(), vec![Elim::App(v), Elim::App(then)]))
}

/// What is run first and what comes of the rest, if a value is such.
pub(super) fn after<'v>(v: &'v Value) -> Option<(&'v Rc<Value>, &'v Rc<Value>)> {
    match v {
        Value::Opaque(FIRST, _, sp) => match &sp[..] {
            [Elim::App(v), Elim::App(then)] => Some((v, then)),
            _ => None,
        },
        _ => None,
    }
}

/// Whether a term is what is around a definition (see [`Checker::caught`]).
pub(super) fn is_around(c: &Core) -> bool {
    match c {
        Core::App(f, _) => is_around(f),
        Core::Opaque(u, _) => *u == AROUND,
        _ => false,
    }
}

/// The same with `then` in the place of the rest.
pub(super) fn first_then(v: &Rc<Value>, then: Rc<Value>) -> Rc<Value> {
    first(v.clone(), then)
}

/// The same of a term.
pub(super) fn after_term(c: &Core) -> Option<(&Rc<Core>, &Rc<Core>)> {
    match c {
        Core::App(f, then) => match &**f {
            Core::App(head, v) if matches!(**head, Core::Opaque(FIRST, _)) => Some((v, then)),
            _ => None,
        },
        _ => None,
    }
}

impl Checker {
    /// While `go` runs, the bodies of `group` being made normal to look for
    /// the calls in them, with what they run first kept, and what is around
    /// a definition inside another (see the module docs); and a recursive
    /// definition that terminates does not unfold given
    /// data made of literals alone ([`Judging::data`]).  What it would
    /// unfold to is data too, the same on every call, and calls nothing but
    /// what it names, none of which is defined after it; but it may be a
    /// picture, built a pixel at a time while checking.  So it is left a
    /// call.  Where a test or a step is a number it computes, which says how
    /// many times round a recursion goes, it is worked out after all
    /// ([`super::termination::Walk`]).  What values force to differs here, so nothing
    /// kept of that around it is used, nor kept after it ([`Checker::apart`]).
    pub(super) fn judging<T>(&self, group: Group, go: impl FnOnce() -> T) -> T {
        let around = JUDGING.with(|j| j.borrow_mut().replace(Judging { group, ..Default::default() }));
        let judged = self.judged.replace(true);
        let out = self.apart(go);
        self.judged.set(judged);
        JUDGING.with(|j| *j.borrow_mut() = around);
        out
    }

    /// Whether a recursive definition that terminates, given `sp`, may
    /// unfold: always, but given data (see [`Checker::judging`]).  One that
    /// is given nothing, an instance, is not data being computed.
    pub(super) fn may_unfold(&self, sp: &Spine) -> bool {
        if !self.judged.get() {
            return true;
        }
        JUDGING.with(|j| match j.borrow_mut().as_mut() {
            None => true,
            Some(judging) => sp.is_empty() || !sp.iter().all(|e| matches!(e, Elim::App(a) if judging.data(self, a))),
        })
    }

    /// Whether running `c` in `env` may call the group being judged, if one
    /// is.
    #[inline]
    pub(super) fn may_run(&self, env: &Env, c: &Rc<Core>) -> bool {
        self.judged.get() && JUDGING.with(|j| j.borrow_mut().as_mut().is_some_and(|j| computes(c) && j.term(self, env, c)))
    }

    /// Whether running what evaluated to `v` calls the group being judged,
    /// if one is, and not only once what it gives is used: `f n`, and `g (f
    /// n)`, but not `\n -> f n`, nor `f`.
    pub(super) fn runs(&self, v: &Rc<Value>) -> bool {
        if !self.judged.get() || !JUDGING.with(|j| j.borrow_mut().as_mut().is_some_and(|j| j.mentions(self, v))) {
            return false;
        }
        match &**v {
            Value::Lam(..) | Value::Cocase(..) => false,
            Value::Prim(_, args) => args.iter().any(|a| self.runs(a)),
            Value::Nat(n) => n.atoms.iter().any(|(_, a, _)| self.runs(a)),
            Value::BoxIntro(a) => self.runs(a),
            Value::Flex(m, sp) if sp.is_empty() => match &self.metas[*m] {
                MetaEntry::Solved(sol, _) => self.runs(sol),
                MetaEntry::Unsolved(_) => false,
            },
            Value::Opaque(u, _, sp) => self.is_called(*u, sp) || sp.iter().any(|e| matches!(e, Elim::App(a) if self.runs(a))),
            _ => true,
        }
    }

    /// Whether the constant `u` does something, given that.
    fn is_called(&self, u: usize, sp: &Spine) -> bool {
        let given = sp.iter().take_while(|e| matches!(e, Elim::App(_))).count();
        if u == AROUND || self.ctors.contains_key(&u) {
            return false;
        }
        if self.gives_instance(u) {
            // (a method taken out of it is one, until it is given something)
            return !matches!(&sp[given..], [] | [Elim::Case(..)]) || self.works_when_made(u);
        }
        // (nor is a method, by itself, but for making what it is of)
        if self.method_field(u).is_some() {
            let made = |v: &Rc<Value>| matches!(&*self.force(v.clone()), Value::Opaque(i, ..) if self.gives_instance(*i) && self.works_when_made(*i));
            let of_made = matches!(sp.last(), Some(Elim::App(v)) if made(v));
            return given < sp.len() || given > self.takes(u).unwrap_or(0) || of_made;
        }
        let member = JUDGING.with(|j| j.borrow().as_ref().and_then(|j| j.group.arities.get(&u).copied()));
        given < sp.len() || member.or_else(|| self.takes(u)).is_none_or(|n| given >= n)
    }

    /// `then`, with `v`, run before it, beside it, if that calls the group
    /// being judged.
    pub(super) fn kept_first(&self, v: Rc<Value>, then: Rc<Value>) -> Rc<Value> {
        if self.runs(&v) { first(v, then) } else { then }
    }

    /// Whether a function may throw away what it is given: one that is
    /// stuck keeps it.
    pub(super) fn may_discard(&self, f: &Value) -> bool {
        match f {
            Value::Lam(..) | Value::Flex(..) => true,
            Value::Opaque(u, ..) => self.transparent.contains_key(u) || after(f).is_some_and(|(_, f)| self.may_discard(f)),
            _ => false,
        }
    }

    /// Whether a `case` on a value has an alternative to go on with, and so
    /// may throw some of it away.
    pub(super) fn is_chosen(&self, v: &Rc<Value>) -> bool {
        let v = self.force(v.clone());
        match &*v {
            Value::Lit(_) | Value::Nat(_) => true,
            Value::Opaque(u, ..) => self.ctors.contains_key(u) || after(&v).is_some_and(|(_, v)| self.is_chosen(v)),
            _ => false,
        }
    }

    /// How many of the arguments that the recursive definition `u` is given
    /// where it is written are what is around it for the types (see
    /// [`super::around`]), while a group is judged: they are left out, for
    /// what it is given by [`Checker::caught`].
    pub(super) fn given_around(&self, u: usize) -> usize {
        let as_written = |j: &RefCell<Option<Judging>>| j.borrow().as_ref().is_none_or(|j| j.group.as_written.contains(&u));
        match self.around.get(&u) {
            Some(&n) if self.judged.get() && !JUDGING.with(as_written) => n,
            _ => 0,
        }
    }

    /// Whether a reference to `u`, defined so, says what is around it.
    pub(super) fn says_around(&self, u: usize, d: &Definition) -> bool {
        !d.around.is_empty() || self.around.contains_key(&u)
    }

    /// What the recursive definition `u`, one inside another, is given of
    /// what is around it in `env`, while a group is judged.
    pub(super) fn caught(&self, u: usize, env: &Env) -> Spine {
        if !self.judged.get() {
            return Vec::new();
        }
        let as_written = |j: &RefCell<Option<Judging>>| j.borrow().as_ref().is_none_or(|j| j.group.as_written.contains(&u));
        if JUDGING.with(as_written) || self.transparent.contains_key(&u) {
            return Vec::new();
        }
        let Some(d) = self.definition(u).filter(|d| self.says_around(u, d)) else { return Vec::new() };
        let from = d.before;
        let around = d.around.iter().map(|at| {
            let v = env.len().checked_sub(from + at + 1).and_then(|i| env.get(i, self));
            Elim::App(v.unwrap_or_else(|| Rc::new(Value::Error)))
        });
        vec![Elim::App(Rc::new(Value::Opaque(AROUND, "around".into(), around.collect())))]
    }

    /// How many arguments a constant takes before it does anything, if that
    /// is known: a definition its lambdas, and a native what its type says.
    fn takes(&self, u: usize) -> Option<usize> {
        if let Some(d) = self.definition(u) {
            return Some(d.arity + usize::from(self.says_around(u, &d)));
        }
        let mut ty = self.constants.get(&u)?.clone();
        let mut n = 0;
        // (what its type makes of its arguments is no matter)
        while let Value::Pi { cod, .. } = &*self.force(ty.clone()) {
            ty = self.apply(cod, Rc::new(Value::Error));
            n += 1;
        }
        Some(n)
    }

    /// The field a constant is, if it is a trait's method: a definition that
    /// takes that out of the instance it is given.
    pub(super) fn method_field(&self, u: usize) -> Option<usize> {
        let d = self.definition(u)?;
        let (n, body) = super::termination::lambdas_of(&d.core);
        self.field_read(body).filter(|(of, _)| n > 0 && matches!(***of, Core::Var(0, _))).map(|(_, k)| k)
    }

    /// What a `case` that takes one field of an instance takes it of, and
    /// which it is.
    pub(super) fn field_read<'c>(&self, c: &'c Core) -> Option<(&'c Rc<Core>, usize)> {
        let Core::Case(of, alts) = bare(c) else { return None };
        let [alt] = &***alts else { return None };
        let (Head::Con(ctor), Core::Var(i, _)) = (alt.head, bare(&alt.body)) else { return None };
        let info = self.ctors.get(&ctor).filter(|i| self.traits.contains(&i.data))?;
        // (its variables are the type's parameters, and then the fields)
        let field = alt.vars.len().checked_sub(i + 1)?.checked_sub(info.params)?;
        Some((of, field))
    }

    /// The fields of the instance that `u` is, or gives, that are worked out
    /// as it is made, and are not values already: `lo = h Z`, and not a
    /// function. All of them, if what it gives is not a record written out.
    pub(super) fn made_with(&self, u: usize) -> Vec<usize> {
        self.made_with_in(u, &mut HashSet::new())
    }

    fn works_when_made(&self, u: usize) -> bool {
        !self.made_with(u).is_empty()
    }

    fn made_with_in(&self, u: usize, around: &mut HashSet<usize>) -> Vec<usize> {
        // (one made of itself is never made)
        let all = vec![0];
        // (one that is no recursive definition was made before any of this,
        // and a superclass when what it is taken out of was)
        let Some(d) = self.definition(u).filter(|_| self.method_field(u).is_none()) else { return Vec::new() };
        if !around.insert(u) {
            return all;
        }
        let (_, body) = super::termination::lambdas_of(&d.core);
        let (head, args) = super::follow::spine(body);
        let made = match head {
            Core::Opaque(ctor, _) => self.ctors.get(ctor).filter(|i| self.traits.contains(&i.data) && args.len() == i.params + i.fields),
            _ => None,
        };
        let fields = made.map(|i| args[i.params..].iter().enumerate().filter(|(_, f)| !self.is_still(f, around)).map(|(k, _)| k).collect());
        around.remove(&u);
        fields.unwrap_or(all)
    }

    /// Whether a term is a value as it is written, whatever its variables
    /// are.
    fn is_still(&self, c: &Core, around: &mut HashSet<usize>) -> bool {
        // (a type is not run)
        if matches!(c, Core::Runtime(super::core::Note::Erased, _)) {
            return true;
        }
        let (head, args) = super::follow::spine(c);
        let still = match head {
            Core::Opaque(u, _) if self.ctors.contains_key(u) => true,
            Core::Opaque(u, _) if self.gives_instance(*u) => self.made_with_in(*u, around).is_empty(),
            // (what is taken out of an instance was worked out as that was
            // made)
            Core::Opaque(u, _) => {
                // (and what is no recursive definition, before anything here)
                let method = usize::from(self.method_field(*u).is_some());
                args.is_empty() && self.definition(*u).is_none() || self.takes(*u).is_some_and(|n| args.len() < n + method)
            }
            _ => args.is_empty() && !computes(head),
        };
        still && args.iter().all(|a| self.is_still(a, around))
    }

    /// Whether a constant is an instance of a trait, or gives one.
    pub(super) fn gives_instance(&self, u: usize) -> bool {
        if self.hints.contains(&u) {
            return true;
        }
        let Some(mut ty) = self.constants.get(&u).cloned() else { return false };
        while let Value::Pi { cod, .. } = &*self.force(ty.clone()) {
            ty = self.apply(cod, Rc::new(Value::Error));
        }
        matches!(&*self.force(ty), Value::Opaque(t, ..) if self.traits.contains(t))
    }

    /// The recursive definition `u`, this package's or one it depends on.
    pub(super) fn definition(&self, u: usize) -> Option<Rc<Definition>> {
        if let Some(known) = self.definitions.borrow().get(&u) {
            return Some(known.clone());
        }
        let (found, closed) = match self.recursion(u) {
            Some(at) => {
                let d = &self.rec_defs[at];
                let written = |d: &RecDef| RecDef { core: self.without_around(&d.core), ..d.clone() };
                let around = around(&written(d), &|v| self.recursion(v).map(|at| written(&self.rec_defs[at])));
                (Definition { core: d.core.clone(), before: d.from, local: d.lvl - d.from, around, arity: super::termination::arity(&d.core) }, at < self.rec_closed)
            }
            None => {
                let p = self.recursions.iter().find(|p| p.defs.contains_key(&u))?;
                let closed = |v: usize| p.defs.get(&v).map(|d| RecDef { core: p.closed(d), ..d.clone() });
                let d = closed(u)?;
                let around = around(&d, &closed);
                (Definition { before: 0, local: d.lvl - d.from, around, arity: super::termination::arity(&d.core), core: self.with_around(&d.core) }, true)
            }
        };
        let found = Rc::new(found);
        // (one of a declaration that is not closed may still change)
        if closed {
            self.definitions.borrow_mut().insert(u, found.clone());
        }
        Some(found)
    }

    /// Where this package's recursive definition `u` is in `rec_defs`.
    fn recursion(&self, u: usize) -> Option<usize> {
        let mut index = self.rec_index.borrow_mut();
        let (seen, at) = &mut *index;
        if *seen > self.rec_defs.len() {
            (*seen, *at) = Default::default();
        }
        for (i, d) in self.rec_defs.iter().enumerate().skip(*seen) {
            at.insert(d.unique, i);
        }
        *seen = self.rec_defs.len();
        at.get(&u).copied()
    }
}

/// Which of the variables around a definition inside another it mentions, or
/// one it calls that has them around it does, from the first of the
/// top-level definition it is in.
fn around(d: &RecDef, get: &dyn Fn(usize) -> Option<RecDef>) -> Vec<usize> {
    let (mut found, mut seen, mut known) = (std::collections::BTreeSet::new(), HashSet::new(), HashMap::new());
    let mut todo = vec![d.clone()];
    while let Some(next) = todo.pop().filter(|_| d.local) {
        let f = free(&next.core, &mut known);
        found.extend(f.vars.iter().filter_map(|i| (next.lvl - i - 1).checked_sub(next.from)).filter(|at| *at < d.lvl - d.from));
        todo.extend(f.constants.iter().filter(|u| seen.insert(**u)).filter_map(|u| get(*u)).filter(|v| v.local));
    }
    found.into_iter().collect()
}
