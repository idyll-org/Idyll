//! Normalisation by evaluation.
//!
//! These would be plain functions in a calculus without metavariables.  They
//! are methods on the checker because solving a meta must retroactively
//! change what every value that mentions it *means*: a [`Value::Flex`] whose
//! meta has since been solved is no longer stuck.  [`Checker::force`] is what
//! makes that visible, and every place that inspects a value's head goes
//! through it first.

use super::core::{CaseAlt, CoMethod, Core, Lvl, OpClause};
use super::judging::{after, first_then, is_around};
use super::value::{vvar, Closure, Elim, Env, Poly, Row, Spine, Value};
use super::{Checker, MetaEntry};
use idyllic_ast::Lit;
use idyllic_builtins::{IntResult, Native, Prim};
use crate::grade::Grade;
use std::rc::Rc;

/// Whether `v`, a function given `n` more, waits on what it was given, and so
/// has thrown none of it away.
fn waits(f: &Value, v: &Value, n: usize) -> bool {
    matches!((f, v), (Value::Opaque(u, _, before), Value::Opaque(w, _, after)) if u == w && after.len() == before.len() + n)
}

impl Checker {
    /// `force`, but a definition that would unfold stays by its name: what
    /// a solution is read off (`Checker::solve`).
    pub(super) fn force_named(&self, v: Rc<Value>) -> Rc<Value> {
        self.force_head(v, false)
    }

    /// Expand the head of a value until it is no longer a solved metavariable.
    ///
    /// A stuck primitive forces its arguments to see whether they are
    /// literals yet, and a definition that unfolds is unfolded again, each
    /// time. So a value whose parts are shared, `doe` four times in `yoe` and
    /// `yoe` three times in `doy` (`Std.Time.utc`), was forced as the tree it
    /// spells out, exponentially. Within one `force` nothing can change what
    /// a value forces to (it takes `&self`) but the instances being opened,
    /// so what each value forced to with those is kept until the outermost
    /// one returns (or [`Checker::sharing`] does), and each shared part
    /// is forced once.
    pub fn force(&self, v: Rc<Value>) -> Rc<Value> {
        if !matches!(&*v, Value::Prim(..) | Value::Stuck(..) | Value::Opaque(..)) {
            return self.force_head(v, true);
        }
        // (and by the instances being opened, which an instance does not
        // open inside itself: see `Checker::opened`)
        let key = (Rc::as_ptr(&v), self.opening.borrow().clone());
        let outermost = begin(&FORCED);
        let known = FORCED.with(|f| f.borrow().as_ref().and_then(|m| m.get(&key).map(|(_, r)| r.clone())));
        let forced = known.unwrap_or_else(|| {
            let r = self.force_head(v.clone(), true);
            // (the value is kept with what it forced to, so that its address
            // is not another's while this lasts)
            FORCED.with(|f| f.borrow_mut().as_mut().map(|m| m.insert(key, (v, r.clone()))));
            r
        });
        if outermost {
            FORCED.with(|f| *f.borrow_mut() = None);
        }
        forced
    }

    /// `force`, unfolding definitions or not.
    fn force_head(&self, mut v: Rc<Value>, unfold: bool) -> Rc<Value> {
        loop {
            let next = match &*v {
                // (no step: a metavariable solved with another, and so on,
                // is as long a way round each time a literal is looked at,
                // and makes nothing)
                Value::Flex(m, sp) if sp.is_empty() => match &self.metas[*m] {
                    MetaEntry::Solved(sol, _) => {
                        v = sol.clone();
                        continue;
                    }
                    MetaEntry::Unsolved(_) => return v,
                },
                Value::Flex(m, sp) => match &self.metas[*m] {
                    MetaEntry::Solved(sol, _) => self.apply_spine(sol.clone(), sp),
                    MetaEntry::Unsolved(_) => return v,
                },
                // a primitive stuck on a meta computes once that meta is solved
                Value::Prim(p, args) => match self.reduce_prim(*p, args) {
                    Some(reduced) => reduced,
                    None => return v,
                },
                // and what was waiting on it goes on once it does
                Value::Stuck(h, sp) => match &*self.force(h.clone()) {
                    Value::Prim(..) => return v,
                    // a sum of atoms alone, which no `case` can choose on
                    Value::Nat(n) if n.constant == 0 && !n.atoms.is_empty() => return v,
                    _ => self.apply_spine(h.clone(), sp),
                },
                // a natural number whose atoms have since been solved
                Value::Nat(n) => return if self.nat_is_stale(n) { self.renat(n).into_value() } else { v },
                // a constructor of natural numbers, or their addition: a sum
                Value::Opaque(u, _, sp) if (self.ctors.contains_key(u) || (unfold && self.transparent.contains_key(u)))
                    && self.nat_role(*u) != super::nats::NatRole::None =>
                {
                    match self.nat_of(*u, sp, unfold) {
                        Some(n) => n,
                        None => return v,
                    }
                }
                // grade arithmetic stuck on a meta likewise; this one cannot
                // expose a new head to expand, so there is no going round again
                Value::Grade(p) => return if self.is_stale(p) { self.renormalise(p).into_value() } else { v },
                Value::GradeRange(lo, hi) => return self.grade_range(lo.clone(), hi.clone()),
                // a row whose variables have since been solved
                Value::Row(r) => {
                    let stale = r.labels.iter().chain(&r.tails).any(|(k, a)| *k != self.effect_key(a));
                    return if stale { self.row(r.labels.iter().chain(&r.tails).map(|(_, a)| a.clone())) } else { v };
                }
                // effects that have turned out to be none
                Value::Comp(t, e) => match &*self.force(e.clone()) {
                    Value::Row(r) if r.is_empty() => t.clone(),
                    _ => return v,
                },
                // a recursive definition that terminates, applied to enough
                // to choose a right-hand side
                Value::Opaque(u, _, sp) if unfold && self.transparent.contains_key(u) && self.may_unfold(sp) => match self.unfold(*u, sp) {
                    Some(unfolded) => unfolded,
                    None => return v,
                },
                // an integer native given all it takes, each a literal:
                // `uint32Lt 3 64` is `True` (and what it was given next,
                // a `case` on it, goes on)
                Value::Opaque(u, _, sp) if self.natives.get(u).is_some_and(|n| matches!(n.native, Native::Num(..))) => {
                    match self.reduce_native(*u, sp) {
                        Some(reduced) => reduced,
                        None => return v,
                    }
                }
                // a definition named before its value was known (the
                // prelude's, in a dependency's exported right-hand side)
                Value::Opaque(u, _, sp) if unfold => match self.global(*u) {
                    Some(known) => self.apply_spine(known, sp),
                    None => return v,
                },
                _ => return v,
            };
            if !self.step() {
                return Rc::new(Value::Error);
            }
            v = next;
        }
    }

    /// Compute a saturated primitive whose arguments are all literals.
    /// `None` means it is (still) stuck: too few arguments, or one of them is
    /// a variable or an unsolved meta.  No algebraic laws are applied, so
    /// `n + 0` stays as it is.
    fn reduce_prim(&self, p: Prim, args: &[Rc<Value>]) -> Option<Rc<Value>> {
        if args.len() != p.arity() {
            return None;
        }
        // every rule below wants every argument a literal: the first that is
        // not settles it, and those after it are not forced (forcing one
        // that is itself a stuck primitive forces everything under it)
        let mut forced = Vec::with_capacity(args.len());
        for a in args {
            let a = self.force(a.clone());
            if !matches!(&*a, Value::Lit(_)) {
                return None;
            }
            forced.push(a);
        }
        let args: Vec<&Value> = forced.iter().map(|a| &**a).collect();
        match (p, args.as_slice()) {
            // (one longer than a checker should hold is not built, and is
            // only what it is written as)
            (Prim::StrAppend, [Value::Lit(Lit::Str(a)), Value::Lit(Lit::Str(b))]) => {
                let len = a.len() + b.len();
                (len <= super::work::STRING && self.steps_for(len)).then(|| Rc::new(Value::Lit(Lit::Str(format!("{a}{b}")))))
            }
            // (by zero it is stuck: an error at run time, not a value)
            (p, [Value::Lit(Lit::Int(a)), Value::Lit(Lit::Int(b))]) => Some(Rc::new(Value::Lit(match p.on_ints(*a, *b)? {
                IntResult::Int(n) => Lit::Int(n),
                IntResult::Bool(t) => Lit::Bool(t),
            }))),
            _ => None,
        }
    }

    /// Compute an integer native (`uint32Lt`, `int8Add`, `intBitAnd`, ..)
    /// whose arguments are all integer literals, as the runtimes do
    /// (`idyllic_builtins::num::apply`), and go on with what it was given
    /// after them. `None` means it is stuck: too few arguments, one not a
    /// literal yet, or an operation with no literal answer here. What is on
    /// or gives a float, or text, is never computed (a float's rounding is
    /// the platform's, and conversion must not depend on it), nor a hash;
    /// a division by zero is stuck, as `1 / 0` is (Eq-Prim).
    fn reduce_native(&self, u: usize, sp: &Spine) -> Option<Rc<Value>> {
        use idyllic_builtins::num::{self, Answer, Number};
        use idyllic_builtins::NumOp;
        let info = self.natives.get(&u)?;
        let Native::Num(op, ty) = info.native else { return None };
        if ty.is_float() || matches!(op, NumOp::Show | NumOp::Hash | NumOp::ToFloat | NumOp::ToFloat32 | NumOp::Floor) {
            return None;
        }
        let taken = info.params + op.arity();
        if sp.len() < taken {
            return None;
        }
        // as `reduce_prim`: the first argument that is no literal settles it
        let mut numbers = Vec::with_capacity(op.arity());
        for e in &sp[info.params..taken] {
            let Elim::App(a) = e else { return None };
            numbers.push(match &*self.force(a.clone()) {
                Value::Lit(Lit::Int(n)) => Number::Int(*n),
                Value::Lit(Lit::Word(w, b)) => Number::Word(*w, *b),
                _ => return None,
            });
        }
        let lit = match num::apply(op, ty, &numbers).ok()? {
            Answer::Num(Number::Int(n)) => Lit::Int(n),
            Answer::Num(Number::Word(w, b)) => Lit::Word(w, b),
            Answer::Bool(t) => Lit::Bool(t),
            Answer::Num(Number::Float(_) | Number::Float32(_)) | Answer::Text(_) => return None,
        };
        Some(self.apply_spine(Rc::new(Value::Lit(lit)), &sp[taken..]))
    }

    /// The value of the [`Env::push_delayed`] slot `id`, of `body` in
    /// `env`: what this checker worked it out to before, or worked out now
    /// (with its parts shared, [`Checker::consing`]) and kept. Not kept
    /// while instances are opened ([`Checker::opened`]), which changes what
    /// it is.
    pub(super) fn delayed_value(&self, id: usize, env: &Env, body: &Rc<Core>) -> Rc<Value> {
        if let Some(v) = self.delayed.borrow().get(&id) {
            return v.clone();
        }
        let v = self.consing(|| self.eval_part(env, body));
        if self.opening.borrow().is_empty() {
            self.delayed.borrow_mut().insert(id, v.clone());
        }
        v
    }

    /// The value of the [`Env::push_later`] slot of `body` in `env`. It is
    /// kept for good, so it is what it is anywhere: not while instances are
    /// opened, nor with what the termination check keeps
    /// ([`Checker::judging`]), and with its parts shared
    /// ([`Checker::consing`]).
    pub(super) fn later_value(&self, env: &Env, body: &Rc<Core>) -> Rc<Value> {
        if !self.judged.get() && self.opening.borrow().is_empty() {
            return self.consing(|| self.eval_part(env, body));
        }
        let (judged, opening) = (self.judged.replace(false), self.opening.take());
        let v = self.apart(|| self.consing(|| self.eval(env, body)));
        self.judged.set(judged);
        self.opening.replace(opening);
        v
    }

    /// The value of a top-level definition another package, or this one, has
    /// by its unique, worked out the first time it is asked for.
    pub(super) fn global(&self, u: usize) -> Option<Rc<Value>> {
        self.globals.get(&u)?.get(0, self)
    }

    /// Instantiate a closure.
    pub fn apply(&self, cl: &Closure, v: Rc<Value>) -> Rc<Value> {
        self.eval_under(&cl.env, vec![v], &cl.body)
    }

    /// `body` evaluated in `env` with `given` pushed: within a `consing`,
    /// once for each `given` made the same way, however many times that is
    /// built ([`Checker::consing`]).
    fn eval_under(&self, env: &Env, given: Vec<Rc<Value>>, body: &Rc<Core>) -> Rc<Value> {
        if CONSED.with(|c| c.borrow().is_none()) || !self.opening.borrow().is_empty() {
            return self.eval(&given.into_iter().fold(env.clone(), |e, v| e.push(v)), body);
        }
        let given: Vec<Rc<Value>> = given.into_iter().map(canonical).collect();
        let key = (Rc::as_ptr(body), env.addr(), given.iter().map(Rc::as_ptr).collect::<Vec<_>>());
        if let Some(known) = CONSED.with(|c| c.borrow().as_ref().and_then(|c| c.applied.get(&key).map(|(.., r)| r.clone()))) {
            return known;
        }
        let r = self.eval(&given.iter().fold(env.clone(), |e, v| e.push(v.clone())), body);
        CONSED.with(|c| c.borrow_mut().as_mut().map(|c| c.applied.insert(key, (body.clone(), env.clone(), given, r.clone()))));
        r
    }

    /// While `go` runs, a closure applied to an argument it was applied to
    /// before, or to one made the same way, gives what it gave then, as do
    /// a `case`'s alternatives given fields, and read back on variables
    /// ([`Checker::eval_under`]). Two values are the same if they are made
    /// the same of the same parts, a closure of the same term in the same
    /// environment ([`canonical`]). [`Checker::sharing`] reads back each
    /// value once, and evaluates each part of a term once in each
    /// environment, but each call of a definition put in place is evaluated
    /// in an environment of its own: `h2 x = h1 x + h1 (x + 1)`, `h1` the
    /// same of `h0`, and so on, is a value of `2^k` parts for `hk` where it
    /// is a graph of `k^2`, each `h1 (x + 1)` evaluated afresh. (A recursion
    /// that calls such a chain is normalised so, to look for its calls: see
    /// [`Checker::ends`].) What a term evaluates to is the same in the same
    /// environment while nothing changes what values mean (it takes
    /// `&self`), but for the instances being opened, where nothing is kept.
    pub(super) fn consing<T>(&self, go: impl FnOnce() -> T) -> T {
        let outermost = CONSED.with(|c| {
            let mut c = c.borrow_mut();
            let outermost = c.is_none();
            c.get_or_insert_with(Default::default);
            outermost
        });
        let r = go();
        if outermost {
            CONSED.with(|c| *c.borrow_mut() = None);
        }
        r
    }

    pub fn vapp(&self, f: Rc<Value>, a: Rc<Value>) -> Rc<Value> {
        match &*f {
            Value::Lam(_, cl) => self.apply(cl, a),
            // a destructor given its type's parameters, and now the value it
            // observes (written `D x`, or partly applied and given it later)
            Value::Opaque(u, n, sp) if self.dtors.get(u).is_some_and(|d| d.params == sp.len()) => self.vproj(a, *u, n),
            Value::Prim(p, args) if args.len() < p.arity() => {
                let mut args = args.clone();
                args.push(a);
                self.reduce_prim(*p, &args).unwrap_or_else(|| Rc::new(Value::Prim(*p, args)))
            }
            _ => self.stuck(f, Elim::App(a)),
        }
    }

    /// `v.D`: what the method for `D` gives, if `v` is a `cocase`;
    /// otherwise the observation waits on the stuck head.
    pub fn vproj(&self, v: Rc<Value>, d: usize, name: &str) -> Rc<Value> {
        let v = self.force(v);
        match &*v {
            Value::Cocase(env, ms) => match ms.iter().find(|m| m.dtor == d) {
                Some(m) => self.eval_part(env, &m.body),
                // (one a `cocase` being checked has not got yet: see
                // `Checker::result_split`)
                None => Rc::new(Value::Error),
            },
            Value::Error => v,
            _ => self.stuck(v, Elim::Proj(d, name.to_string())),
        }
    }

    /// `unbox [v]` is `v`; otherwise the unboxing waits on the stuck head.
    pub fn vunbox(&self, v: Rc<Value>) -> Rc<Value> {
        match &*v {
            Value::BoxIntro(inner) => inner.clone(),
            _ => self.stuck(v, Elim::Unbox),
        }
    }

    /// Whether a value waits on an unsolved metavariable: is one, or is a
    /// definition that would unfold but for one it is applied to
    /// (`Container.Elem ?p`, whose instance is still to be found).
    pub(super) fn blocked(&self, v: &Rc<Value>) -> bool {
        match &*self.force(v.clone()) {
            Value::Flex(..) => true,
            Value::Opaque(u, _, sp) if self.transparent.contains_key(u) => {
                sp.iter().any(|e| matches!(e, Elim::App(a) if self.blocked(a)))
            }
            _ => false,
        }
    }

    /// Record an elimination on a stuck head.  Eliminating anything else is
    /// ill-typed — already reported, so keep going with an error value.
    fn stuck(&self, head: Rc<Value>, elim: Elim) -> Rc<Value> {
        // (what waits on what comes after something, comes after it too)
        if let Some((v, then)) = after(&head) {
            return first_then(v, self.apply_spine(then.clone(), &[elim]));
        }
        let push = |sp: &Spine| {
            let mut sp = sp.clone();
            sp.push(elim.clone());
            sp
        };
        Rc::new(match &*head {
            Value::Flex(m, sp) => Value::Flex(*m, push(sp)),
            Value::Rigid(l, n, sp) => Value::Rigid(*l, n.clone(), push(sp)),
            Value::Opaque(u, n, sp) => Value::Opaque(*u, n.clone(), push(sp)),
            Value::Stuck(h, sp) => Value::Stuck(h.clone(), push(sp)),
            Value::Prim(..) => Value::Stuck(head.clone(), vec![elim]),
            Value::Nat(..) if matches!(elim, Elim::Case(..)) => Value::Stuck(head.clone(), vec![elim]),
            _ => Value::Error,
        })
    }

    pub fn apply_spine(&self, head: Rc<Value>, sp: &[Elim]) -> Rc<Value> {
        let mut acc = head;
        let mut at = 0;
        while let Some(elim) = sp.get(at) {
            acc = match elim {
                // a run of arguments at once (see `vapps`)
                Elim::App(_) => {
                    let run = sp[at..].iter().take_while(|e| matches!(e, Elim::App(_))).count();
                    let args = sp[at..at + run].iter().map(|e| match e {
                        Elim::App(a) => a.clone(),
                        _ => unreachable!("only arguments are taken"),
                    });
                    at += run;
                    self.vapps(acc, &mut args.into_iter())
                }
                Elim::Unbox => {
                    at += 1;
                    self.vunbox(acc)
                }
                Elim::Case(env, alts) => {
                    at += 1;
                    self.vcase(acc, env, alts)
                }
                Elim::Proj(d, n) => {
                    at += 1;
                    self.vproj(acc, *d, n)
                }
            };
        }
        acc
    }

    /// Evaluate a Core term in an environment.  Total: eliminating a value of
    /// the wrong shape yields [`Value::Error`] rather than panicking, because
    /// the checker keeps going after reporting an error.
    pub fn eval(&self, env: &Env, c: &Core) -> Rc<Value> {
        if !self.step() {
            return Rc::new(Value::Error);
        }
        match c {
            Core::Type(n) => Rc::new(Value::Type(*n)),
            Core::LitTy(b) => Rc::new(Value::LitTy(*b)),
            Core::Lit(l) if !self.steps_for_lit(l) => Rc::new(Value::Error),
            Core::Lit(l) => Rc::new(Value::Lit(l.clone())),
            Core::Prim(p) => Rc::new(Value::Prim(*p, Vec::new())),
            Core::Error => Rc::new(Value::Error),
            Core::Var(i, _) => env.get(*i, self).unwrap_or_else(|| Rc::new(Value::Error)),
            // another package's transparent definition is what it is
            Core::Opaque(u, n) => match self.global(*u) {
                Some(v) => v,
                None => Rc::new(Value::Opaque(*u, n.clone(), self.caught(*u, env))),
            },
            Core::Meta(m) => match &self.metas[*m] {
                MetaEntry::Solved(sol, _) => sol.clone(),
                MetaEntry::Unsolved(_) => Rc::new(Value::Flex(*m, Vec::new())),
            },
            Core::Pi { name, icit, grade, in_type, dom, cod } => Rc::new(Value::Pi {
                name: name.clone(),
                icit: *icit,
                grade: self.eval_part(env, grade),
                in_type: self.eval_part(env, in_type),
                dom: self.eval_part(env, dom),
                cod: Closure { env: env.clone(), body: cod.clone() },
            }),
            Core::Lam(x, b) => {
                Rc::new(Value::Lam(x.clone(), Closure { env: env.clone(), body: b.clone() }))
            }
            Core::App(..) => self.eval_apps(env, c),
            Core::BoxTy(g, a) => Rc::new(Value::BoxTy(self.eval_part(env, g), self.eval_part(env, a))),
            Core::Once(a) => Rc::new(Value::Once(self.eval_part(env, a))),
            Core::GradeLit(g) => Poly::constant(*g).into_value(),
            Core::GradeAdd(a, b) => (self.to_poly(self.eval_part(env, a)) + self.to_poly(self.eval_part(env, b))).into_value(),
            Core::GradeMul(a, b) => (&self.to_poly(self.eval_part(env, a)) * &self.to_poly(self.eval_part(env, b))).into_value(),
            Core::GradeRange(a, b) => self.grade_range(self.eval_part(env, a), self.eval_part(env, b)),
            Core::BoxIntro(e) => Rc::new(Value::BoxIntro(self.eval_part(env, e))),
            Core::Unbox(e) => self.vunbox(self.eval_part(env, e)),
            Core::Runtime(_, inner) => self.eval_part(env, inner),
            Core::Comp(t, e) => self.comp(self.eval_part(env, t), self.eval_part(env, e)),
            Core::Row(labels, tails) => self.row(labels.iter().chain(tails).map(|c| self.eval_part(env, c))),
            Core::Handle(..) => Rc::new(Value::Handle(env.clone(), Rc::new(c.clone()))),
            Core::Case(scrutinee, alts) => {
                let s = self.eval_part(env, scrutinee);
                let v = self.vcase(s.clone(), env, alts);
                if self.may_run(env, scrutinee) && self.is_chosen(&s) { self.kept_first(s, v) } else { v }
            }
            Core::Cocase(ms) => Rc::new(Value::Cocase(env.clone(), ms.clone())),
            Core::Proj(e, d, n) => self.vproj(self.eval_part(env, e), *d, n),
            // (the value bound, worked out if the body asks for it, as the
            // elaborator's `let`s are; but at once while instances are
            // opened, when it would be worked out again each time it is)
            Core::Let(_, e, body) if self.opening.borrow().is_empty() => {
                let inner = env.push_delayed(e.clone());
                let v = self.eval_part(&inner, body);
                match self.may_run(env, e).then(|| inner.get(0, self)).flatten() {
                    Some(e) => self.kept_first(e, v),
                    None => v,
                }
            }
            Core::Let(_, e, body) => {
                let e = self.eval_part(env, e);
                self.eval_part(&env.push(e), body)
            }
        }
    }

    /// An application, `f a b c`, evaluated at once: a head that is stuck,
    /// as a metavariable applied to every variable bound is, takes all of
    /// its arguments in one spine, rather than a copy of it for each.
    fn eval_apps(&self, env: &Env, c: &Core) -> Rc<Value> {
        let mut args = Vec::new();
        let mut at = c;
        // (down to its head, or to an application shared, which is
        // evaluated as a part is, once)
        let f = loop {
            match at {
                Core::App(f, a) => {
                    args.push(a);
                    if Rc::strong_count(f) > 1 && !matches!(**f, Core::Opaque(..)) && !self.is_given_around(f) {
                        break self.eval_part(env, f);
                    }
                    at = f;
                }
                // (given what is around it already)
                Core::Opaque(u, n) if args.last().is_some_and(|a| is_around(a)) => {
                    break Rc::new(Value::Opaque(*u, n.clone(), Vec::new()));
                }
                // (what it is given for the types' sake is left out)
                Core::Opaque(u, _) if self.given_around(*u) > 0 => {
                    args.truncate(args.len().saturating_sub(self.given_around(*u)));
                    break self.eval(env, at);
                }
                head => break self.eval(env, head),
            }
        };
        args.reverse();
        // (what it is given and may throw away is run all the same)
        if self.judged.get() && self.may_discard(&f) && args.iter().any(|a| self.may_run(env, a)) {
            let given: Vec<Rc<Value>> = args.iter().map(|a| self.eval_part(env, a)).collect();
            let v = self.vapps(f.clone(), &mut given.iter().cloned());
            if waits(&f, &v, given.len()) {
                return v;
            }
            let ran = given.into_iter().zip(&args).rev().filter(|(_, a)| self.may_run(env, a));
            return ran.fold(v, |then, (v, _)| self.kept_first(v, then));
        }
        self.vapps(f, &mut args.into_iter().map(|a| self.eval_part(env, a)))
    }

    /// Whether an application is of a definition to some of what is around
    /// it, which is to be left out.
    fn is_given_around(&self, mut c: &Core) -> bool {
        if !self.judged.get() {
            return false;
        }
        while let Core::App(f, a) = c {
            if is_around(a) {
                return false;
            }
            c = f;
        }
        matches!(c, Core::Opaque(u, _) if self.given_around(*u) > 0)
    }

    /// `f` applied to each of `args` in turn: a head that is stuck takes
    /// all that are left in one spine, rather than a copy of it for each.
    fn vapps(&self, mut f: Rc<Value>, args: &mut dyn Iterator<Item = Rc<Value>>) -> Rc<Value> {
        let pushed = |sp: &Spine, args: &mut dyn Iterator<Item = Rc<Value>>| {
            let mut sp = sp.clone();
            sp.extend(args.map(Elim::App));
            sp
        };
        loop {
            if let Some((v, then)) = after(&f) {
                return first_then(v, self.vapps(then.clone(), args));
            }
            f = match &*f {
                Value::Flex(m, sp) => return Rc::new(Value::Flex(*m, pushed(sp, args))),
                Value::Rigid(l, n, sp) => return Rc::new(Value::Rigid(*l, n.clone(), pushed(sp, args))),
                // (a destructor is not stuck: given its parameters, it
                // observes the next argument, as `vapp` has it)
                Value::Opaque(u, n, sp) if self.dtors.get(u).is_none() => {
                    return Rc::new(Value::Opaque(*u, n.clone(), pushed(sp, args)));
                }
                Value::Stuck(h, sp) => return Rc::new(Value::Stuck(h.clone(), pushed(sp, args))),
                _ => match args.next() {
                    Some(a) => self.vapp(f, a),
                    None => return f,
                },
            };
        }
    }

    /// `eval` of a part of a term: within a [`Checker::sharing`], one that
    /// the term holds in more than one place is evaluated once in each
    /// environment, so that a term read back with its parts shared is
    /// evaluated in the time its graph takes, not the tree it spells.
    fn eval_part(&self, env: &Env, c: &Rc<Core>) -> Rc<Value> {
        if Rc::strong_count(c) == 1 {
            return self.eval(env, c);
        }
        let key = (Rc::as_ptr(c), env.addr());
        let known = EVALUATED.with(|e| e.borrow().as_ref().map(|m| m.get(&key).map(|(.., v)| v.clone())));
        match known {
            // (not sharing)
            None => self.eval(env, c),
            Some(Some(v)) => v,
            Some(None) => {
                let v = self.eval(env, c);
                // (the term and the environment are kept with it, so that
                // their addresses are not another's while this lasts)
                EVALUATED.with(|e| e.borrow_mut().as_mut().map(|m| m.insert(key, (c.clone(), env.clone(), v.clone()))));
                v
            }
        }
    }

    /// `quote`, with what is shared in the value shared in the term: each
    /// value is read back once at each level, so the term is a graph no
    /// bigger than the value, where `quote` would spell it out as a tree.
    /// A definition that uses its argument twice, applied to one that does
    /// too, and so on, is a tree exponentially bigger at each step (the
    /// termination check normalises the bodies of a recursive group, every
    /// call of a definition inlined). Only what walks a term once for each
    /// node, however many times it is shared, should be given one.
    pub fn quote_shared(&self, l: Lvl, v: Rc<Value>) -> Rc<Core> {
        self.sharing(|| self.quote(l, v))
    }

    /// `v`, with each of the variables of a context of `l` that `env` gives
    /// a value for in its place: read back, and evaluated again in `env`,
    /// its shared parts kept shared (see [`Checker::sharing`]). Matching
    /// substitutes what it learns of a pattern's variables so, into values
    /// that may share their parts many times over (a sum of sines of sines).
    pub(super) fn substitute(&self, l: Lvl, env: &Env, v: Rc<Value>) -> Rc<Value> {
        self.sharing(|| self.eval(env, &self.quote(l, v)))
    }

    /// While `go` runs, `quote` reads each value back once at each level
    /// (see [`Checker::quote_shared`]), and `eval` evaluates each part of a
    /// term that it holds in more than one place once in each environment
    /// ([`Checker::eval_part`]), so that what is read back with its parts
    /// shared is evaluated again with them shared.
    ///
    /// Nothing changes what a value quotes or evaluates to while this runs
    /// (it takes `&self`, and no instance is being opened where one is
    /// quoted, as `Checker::opened` quotes nothing), and each value and term
    /// is kept, so that its address is not another's while this lasts; what
    /// each value forces to is kept as long, as each node of the graph
    /// forcing what is under it again would take time quadratic in it.
    pub(super) fn sharing<T>(&self, go: impl FnOnce() -> T) -> T {
        let (quoted, forced, evaluated) = (begin(&QUOTED), begin(&FORCED), begin(&EVALUATED));
        let r = go();
        if quoted {
            QUOTED.with(|q| *q.borrow_mut() = None);
        }
        if forced {
            FORCED.with(|f| *f.borrow_mut() = None);
        }
        if evaluated {
            EVALUATED.with(|e| *e.borrow_mut() = None);
        }
        r
    }

    /// `go`, with none of what [`Checker::sharing`] and [`Checker::force`]
    /// keep from around it, nor kept from it: where what a value forces to
    /// is not the same as around it ([`Checker::judging`]).
    pub(super) fn apart<T>(&self, go: impl FnOnce() -> T) -> T {
        let around = (
            QUOTED.with(|q| q.borrow_mut().take()),
            FORCED.with(|f| f.borrow_mut().take()),
            EVALUATED.with(|e| e.borrow_mut().take()),
            CONSED.with(|c| c.borrow_mut().take()),
        );
        let r = go();
        QUOTED.with(|q| *q.borrow_mut() = around.0);
        FORCED.with(|f| *f.borrow_mut() = around.1);
        EVALUATED.with(|e| *e.borrow_mut() = around.2);
        CONSED.with(|c| *c.borrow_mut() = around.3);
        r
    }

    /// Read a value back into Core.  `l` is the size of the context the
    /// result will live in.  Solved metas are expanded on the way, so quoting
    /// doubles as zonking: what comes out mentions only genuinely unsolved
    /// metas.
    pub fn quote(&self, l: Lvl, v: Rc<Value>) -> Rc<Core> {
        // (within a `sharing`, each value once at each level)
        let key = (Rc::as_ptr(&v), l);
        if let Some(known) = QUOTED.with(|q| q.borrow().as_ref().and_then(|m| m.get(&key).map(|(_, c)| c.clone()))) {
            return known;
        }
        let kept = QUOTED.with(|q| q.borrow().is_some()).then(|| v.clone());
        let quoted = self.quote_once(l, v);
        if let Some(kept) = kept {
            QUOTED.with(|q| q.borrow_mut().as_mut().map(|m| m.insert(key, (kept, quoted.clone()))));
        }
        quoted
    }

    fn quote_once(&self, l: Lvl, v: Rc<Value>) -> Rc<Core> {
        if !self.step() {
            return Rc::new(Core::Error);
        }
        let v = self.force(v);
        Rc::new(match &*v {
            Value::Type(n) => Core::Type(*n),
            Value::LitTy(b) => Core::LitTy(*b),
            Value::Lit(x) if !self.steps_for_lit(x) => Core::Error,
            Value::Lit(x) => Core::Lit(x.clone()),
            Value::Error => Core::Error,
            Value::Flex(m, sp) => return self.quote_spine(l, Rc::new(Core::Meta(*m)), sp),
            Value::Rigid(k, n, sp) => {
                return self.quote_spine(l, Rc::new(Core::Var(l - k - 1, n.clone())), sp)
            }
            Value::Opaque(u, n, sp) => {
                return self.quote_spine(l, Rc::new(Core::Opaque(*u, n.clone())), sp)
            }
            Value::Prim(p, args) => {
                return args.iter().fold(Rc::new(Core::Prim(*p)), |acc, a| {
                    Rc::new(Core::App(acc, self.quote(l, a.clone())))
                })
            }
            Value::Stuck(h, sp) => return self.quote_spine(l, self.quote(l, h.clone()), sp),
            Value::Pi { name, icit, grade, in_type, dom, cod } => Core::Pi {
                name: name.clone(),
                icit: *icit,
                grade: self.quote(l, grade.clone()),
                in_type: self.quote(l, in_type.clone()),
                dom: self.quote(l, dom.clone()),
                cod: self.quote(l + 1, self.apply(cod, vvar(l, name.clone()))),
            },
            Value::Lam(x, b) => {
                let b = self.quote(l + 1, self.apply(b, vvar(l, x.clone())));
                Core::Lam(x.clone(), b)
            }
            Value::BoxTy(g, a) => Core::BoxTy(self.quote(l, g.clone()), self.quote(l, a.clone())),
            Value::Once(a) => Core::Once(self.quote(l, a.clone())),
            Value::Grade(p) => {
                return self.poly_core(p, &mut |atom| Some(self.quote(l, atom.clone()))).expect("quoting cannot fail")
            }
            Value::Nat(n) => return self.nat_core(n, &mut |atom| Some(self.quote(l, atom.clone()))).expect("quoting cannot fail"),
            Value::GradeRange(lo, hi) => Core::GradeRange(self.quote(l, lo.clone()), self.quote(l, hi.clone())),
            Value::BoxIntro(e) => Core::BoxIntro(self.quote(l, e.clone())),
            Value::Comp(t, e) => Core::Comp(self.quote(l, t.clone()), self.quote(l, e.clone())),
            Value::Cocase(env, ms) => {
                let ms = ms.iter().map(|m| CoMethod { body: self.quote(l, self.eval(env, &m.body)), ..m.clone() }).collect();
                Core::Cocase(Rc::new(ms))
            }
            Value::Handle(env, c) => {
                let Core::Handle(body, ret, ops) = &**c else { unreachable!("a handle") };
                let part = |c: &Rc<Core>| self.quote(l, self.eval(env, c));
                let ops = ops.iter().map(|op| OpClause { body: part(&op.body), ..op.clone() }).collect();
                Core::Handle(part(body), part(ret), Rc::new(ops))
            }
            Value::Row(r) => Core::Row(
                r.labels.iter().map(|(_, a)| self.quote(l, a.clone())).collect(),
                r.tails.iter().map(|(_, a)| self.quote(l, a.clone())).collect(),
            ),
        })
    }

    /// An effect row, from effects, row variables and other rows, in any
    /// order and with any repeats.
    pub fn row(&self, items: impl Iterator<Item = Rc<Value>>) -> Rc<Value> {
        let mut row = Row::default();
        self.row_into(&mut row, items);
        row.into_value()
    }

    fn row_into(&self, row: &mut Row, items: impl Iterator<Item = Rc<Value>>) {
        for item in items {
            self.row_item(row, item);
        }
    }

    fn row_item(&self, row: &mut Row, item: Rc<Value>) {
        let item = self.force(item);
        match &*item {
            Value::Row(r) => {
                for (_, a) in r.labels.iter().chain(&r.tails) {
                    self.row_item(row, a.clone());
                }
            }
            // a variable of type `Effect` stands for a whole row
            Value::Rigid(..) | Value::Flex(..) => row.insert(self.effect_key(&item), item.clone(), true),
            _ => row.insert(self.effect_key(&item), item.clone(), false),
        }
    }

    /// A printed form of an effect, the same for two effects only if they are
    /// the same, with every solved metavariable in it expanded first: two
    /// `State ?1`s where `?1` has since been found to be `Int` are both
    /// `State Int`. A family an effect is given is what it makes of anything,
    /// whatever its variable is called, and whether it is named or written
    /// out: `E (\b -> Int)`, `E (\x -> Int)`, and `E G` where `G b = Int`.
    pub fn effect_key(&self, v: &Rc<Value>) -> String {
        self.effect_key_under(v, 0)
    }

    fn effect_key_under(&self, v: &Rc<Value>, depth: usize) -> String {
        // (more variables than are ever in scope)
        const BOUND: Lvl = 1 << 40;
        let v = self.force(v.clone());
        let x = || super::value::vvar(BOUND + depth, "x");
        match &*v {
            Value::Lam(_, body) => return format!("\\{}", self.effect_key_under(&self.apply(body, x()), depth + 1)),
            Value::Opaque(u, _, sp) if depth > 0 || self.transparent.contains_key(u) => {
                let (mut kind, sp) = self.constant_at(*u, sp).map_or((None, &sp[..]), |(kind, sp)| (Some(kind), sp));
                for e in sp {
                    let Elim::App(a) = e else { break };
                    kind = kind.and_then(|k| match &*self.force(k) {
                        Value::Pi { cod, .. } => Some(self.apply(cod, a.clone())),
                        _ => None,
                    });
                }
                if kind.is_some_and(|k| matches!(*self.force(k), Value::Pi { .. })) {
                    return format!("\\{}", self.effect_key_under(&self.vapp(v.clone(), x()), depth + 1));
                }
            }
            _ => {}
        }
        let spine = |sp: &[Elim]| -> String {
            sp.iter()
                .map(|e| match e {
                    Elim::App(a) => format!(" ({})", self.effect_key_under(a, depth)),
                    other => format!(" {other:?}"),
                })
                .collect()
        };
        // (numbers padded, so that the order of the keys, which is the
        // order a row's effects are shown in, is the numbers')
        match &*v {
            Value::Rigid(l, _, sp) => format!("v{l:020}{}", spine(sp)),
            Value::Flex(m, sp) => format!("?{m:020}{}", spine(sp)),
            Value::Opaque(u, _, sp) => format!("c{u:020}{}", spine(sp)),
            _ => super::value::atom_key(&v),
        }
    }

    /// The parts of a row: its effects and its variables.
    pub fn row_parts(&self, v: &Rc<Value>) -> Row {
        let mut row = Row::default();
        self.row_into(&mut row, std::iter::once(v.clone()));
        row
    }

    /// `b ! e`, which is `b` when `e` is empty.
    pub fn comp(&self, t: Rc<Value>, e: Rc<Value>) -> Rc<Value> {
        match &*self.force(e.clone()) {
            Value::Row(r) if r.is_empty() => t,
            _ => Rc::new(Value::Comp(t, e)),
        }
    }

    /// A type and the effects of computing it: `b ! e` taken apart, and a
    /// pure `b` with no effects.
    pub fn split_comp(&self, v: Rc<Value>) -> (Rc<Value>, Rc<Value>) {
        match &*self.force(v.clone()) {
            Value::Comp(t, e) => (t.clone(), e.clone()),
            _ => (v, super::value::empty_row()),
        }
    }

    fn quote_spine(&self, l: Lvl, head: Rc<Core>, sp: &Spine) -> Rc<Core> {
        sp.iter().fold(head, |acc, elim| {
            Rc::new(match elim {
                Elim::App(a) => Core::App(acc, self.quote(l, a.clone())),
                Elim::Unbox => Core::Unbox(acc),
                Elim::Case(env, alts) => {
                    let alts = alts.iter().map(|alt| self.quote_alt(l, env, alt)).collect();
                    Core::Case(acc, Rc::new(alts))
                }
                Elim::Proj(d, n) => Core::Proj(acc, *d, n.clone()),
            })
        })
    }

    /// Read an alternative back: run its body on fresh variables.
    fn quote_alt(&self, l: Lvl, env: &Env, alt: &CaseAlt) -> CaseAlt {
        let vars = alt.vars.iter().enumerate().map(|(i, x)| vvar(l + i, x.clone())).collect();
        let body = self.quote(l + alt.vars.len(), self.eval_under(env, vars, &alt.body));
        CaseAlt { body, ..alt.clone() }
    }

    /// `case v of alts`: take the alternative for `v`'s constructor, with its
    /// fields for the variables.  If `v` is not a constructor yet, wait.
    pub fn vcase(&self, v: Rc<Value>, env: &Env, alts: &Rc<Vec<CaseAlt>>) -> Rc<Value> {
        let v = self.force(v);
        match self.choose(&v, alts) {
            Some((alt, fields)) => self.eval_under(env, fields, &alt.body),
            // (an instance unfolds once a `case` waits on it: see `Unfold`)
            // (an instance unfolds once a `case` waits on it: see `Unfold`)
            None => match self.opened(&v, alts) {
                Some(record) => self.vcase(record, env, alts),
                None => self.stuck(v, Elim::Case(env.clone(), alts.clone())),
            },
        }
    }
}

// ---------------------------------------------------------------------------
// Grades
// ---------------------------------------------------------------------------

impl Checker {
    /// A grade value as a polynomial: the normal form if it has one, and
    /// otherwise — a variable, a meta — itself as an atom.
    pub fn to_poly(&self, v: Rc<Value>) -> Poly {
        let v = self.force(v);
        match &*v {
            Value::Grade(p) => p.clone(),
            _ => Poly::atom(v),
        }
    }

    /// Whether some atom of `p` has been solved since `p` was built.
    fn is_stale(&self, p: &Poly) -> bool {
        p.terms().any(|(atoms, _)| atoms.iter().any(|a| !Rc::ptr_eq(&self.force(a.clone()), a)))
    }

    /// Rebuild a polynomial from its atoms' current meanings.
    pub fn renormalise(&self, p: &Poly) -> Poly {
        p.terms().fold(Poly::zero(), |sum, (atoms, g)| {
            let monomial = atoms.iter().fold(Poly::constant(g), |acc, a| &acc * &self.to_poly(a.clone()));
            sum + monomial
        })
    }

    /// `lo..hi`.  Between constants it is a constant (or an error, if empty,
    /// which the elaborator has reported); otherwise it waits.
    pub fn grade_range(&self, lo: Rc<Value>, hi: Rc<Value>) -> Rc<Value> {
        let (lo, hi) = (self.to_poly(lo), self.to_poly(hi));
        match (lo.as_constant(), hi.as_constant()) {
            (Some(a), Some(b)) => match Grade::range(a, b) {
                Some(g) => Poly::constant(g).into_value(),
                None => Rc::new(Value::Error),
            },
            _ => Rc::new(Value::GradeRange(lo.into_value(), hi.into_value())),
        }
    }

    /// Read a polynomial back as a sum of products, given how to read back an
    /// atom (quoting and pattern unification's renaming differ only there).
    pub fn poly_core(
        &self,
        p: &Poly,
        atom: &mut dyn FnMut(&Rc<Value>) -> Option<Rc<Core>>,
    ) -> Option<Rc<Core>> {
        let mut sum: Option<Rc<Core>> = None;
        for (atoms, g) in self.renormalise(p).terms() {
            // a coefficient of one is left unwritten, unless it is all there is
            let mut product = (atoms.is_empty() || g != Grade::ONE).then(|| Core::grade(g));
            for a in atoms {
                let a = atom(a)?;
                product = Some(match product {
                    None => a,
                    Some(p) => Rc::new(Core::GradeMul(p, a)),
                });
            }
            let product = product.expect("a monomial with no atoms has a coefficient");
            sum = Some(match sum {
                None => product,
                Some(s) => Rc::new(Core::GradeAdd(s, product)),
            });
        }
        Some(sum.unwrap_or_else(|| Core::grade(Grade::ZERO)))
    }
}

/// What a value came to, by its address and `K`, while a memo is kept: the
/// value kept with it, so that its address is not another's meanwhile.
type Memo<K, T> = std::cell::RefCell<Option<std::collections::HashMap<(*const Value, K), (Rc<Value>, T)>>>;

/// Start keeping what a memo below keeps, unless it is already: whether this
/// is the outermost, which is to stop it.
fn begin<K, T>(memo: &'static std::thread::LocalKey<std::cell::RefCell<Option<std::collections::HashMap<K, T>>>>) -> bool {
    memo.with(|m| {
        let mut m = m.borrow_mut();
        let outermost = m.is_none();
        m.get_or_insert_with(Default::default);
        outermost
    })
}

/// What a value is made of, its parts by their [`canonical`] values: the
/// same for two values only if they are the same. A value of a kind not
/// here is only itself.
#[derive(PartialEq, Eq, Hash)]
enum Shape {
    Lit(Lit),
    LitTy(idyllic_builtins::Builtin),
    Type(usize),
    Lam(String, *const Core, *const ()),
    Rigid(Lvl, String, Vec<Part>),
    Flex(usize, Vec<Part>),
    Opaque(usize, String, Vec<Part>),
    Prim(Prim, Vec<*const Value>),
    Stuck(*const Value, Vec<Part>),
    BoxIntro(*const Value),
}

/// An elimination of a [`Shape`]'s spine.
#[derive(PartialEq, Eq, Hash)]
enum Part {
    App(*const Value),
    Unbox,
    Case(*const (), *const Vec<CaseAlt>),
    Proj(usize),
}

/// What [`Checker::consing`] keeps.
#[derive(Default)]
struct Consing {
    /// each value seen, by its address, kept with the value it is the same as
    seen: std::collections::HashMap<*const Value, (Rc<Value>, Rc<Value>)>,
    /// the first value of each shape (which holds what its shape points to)
    shapes: std::collections::HashMap<Shape, Rc<Value>>,
    /// what each term evaluated to in each environment with each list of
    /// values pushed, kept with them (see [`Checker::eval_under`])
    applied: std::collections::HashMap<(*const Core, *const (), Vec<*const Value>), (Rc<Core>, Env, Vec<Rc<Value>>, Rc<Value>)>,
}

/// The first value seen made the same way as `v`, within a
/// [`Checker::consing`]: `v` if none was.
fn canonical(v: Rc<Value>) -> Rc<Value> {
    if let Some(known) = CONSED.with(|c| c.borrow().as_ref().and_then(|c| c.seen.get(&Rc::as_ptr(&v)).map(|(_, k)| k.clone()))) {
        return known;
    }
    let part = |e: &Elim| match e {
        Elim::App(a) => Part::App(Rc::as_ptr(&canonical(a.clone()))),
        Elim::Unbox => Part::Unbox,
        Elim::Case(env, alts) => Part::Case(env.addr(), Rc::as_ptr(alts)),
        Elim::Proj(d, _) => Part::Proj(*d),
    };
    let spine = |sp: &Spine| sp.iter().map(part).collect();
    let shape = match &*v {
        Value::Lit(l) => Some(Shape::Lit(l.clone())),
        Value::LitTy(b) => Some(Shape::LitTy(*b)),
        Value::Type(n) => Some(Shape::Type(*n)),
        Value::Lam(x, cl) => Some(Shape::Lam(x.clone(), Rc::as_ptr(&cl.body), cl.env.addr())),
        Value::Rigid(l, x, sp) => Some(Shape::Rigid(*l, x.clone(), spine(sp))),
        Value::Flex(m, sp) => Some(Shape::Flex(*m, spine(sp))),
        Value::Opaque(u, x, sp) => Some(Shape::Opaque(*u, x.clone(), spine(sp))),
        Value::Prim(p, args) => Some(Shape::Prim(*p, args.iter().map(|a| Rc::as_ptr(&canonical(a.clone()))).collect())),
        Value::Stuck(h, sp) => Some(Shape::Stuck(Rc::as_ptr(&canonical(h.clone())), spine(sp))),
        Value::BoxIntro(a) => Some(Shape::BoxIntro(Rc::as_ptr(&canonical(a.clone())))),
        _ => None,
    };
    CONSED.with(|c| {
        let mut c = c.borrow_mut();
        let Some(c) = c.as_mut() else { return v };
        let same = match shape {
            Some(shape) => c.shapes.entry(shape).or_insert_with(|| v.clone()).clone(),
            None => v.clone(),
        };
        c.seen.insert(Rc::as_ptr(&v), (v, same.clone()));
        same
    })
}

thread_local! {
    /// What [`Checker::consing`] keeps, while it runs.
    static CONSED: std::cell::RefCell<Option<Consing>> = const { std::cell::RefCell::new(None) };
    /// What each value forced to with the instances being opened, while a
    /// `force` runs (see [`Checker::force`]).
    static FORCED: Memo<Vec<usize>, Rc<Value>> = const { std::cell::RefCell::new(None) };
    /// What each value quoted to at each level, while a `sharing` runs.
    static QUOTED: Memo<Lvl, Rc<Core>> = const { std::cell::RefCell::new(None) };
    /// What each part of a term held in more than one place evaluated to, in
    /// each environment, likewise, with the term and the environment kept.
    static EVALUATED: std::cell::RefCell<Option<std::collections::HashMap<(*const Core, *const ()), (Rc<Core>, Env, Rc<Value>)>>> = const { std::cell::RefCell::new(None) };
}
