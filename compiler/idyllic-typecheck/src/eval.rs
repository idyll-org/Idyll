//! Normalisation by evaluation.
//!
//! These would be plain functions in a calculus without metavariables.  They
//! are methods on the checker because solving a meta must retroactively
//! change what every value that mentions it *means*: a [`Value::Flex`] whose
//! meta has since been solved is no longer stuck.  [`Checker::force`] is what
//! makes that visible, and every place that inspects a value's head goes
//! through it first.

use super::core::{CaseAlt, Core, Lvl, OpClause};
use super::value::{vvar, Closure, Elim, Env, Poly, Row, Spine, Value};
use super::{Checker, MetaEntry};
use idyllic_ast::Lit;
use idyllic_builtins::{IntResult, Prim};
use crate::grade::Grade;
use std::rc::Rc;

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
    /// a value forces to (it takes `&self`), so what each value forced to is
    /// kept until the outermost one returns, and each shared part is forced
    /// once.
    pub fn force(&self, v: Rc<Value>) -> Rc<Value> {
        if !matches!(&*v, Value::Prim(..) | Value::Stuck(..) | Value::Opaque(..)) {
            return self.force_head(v, true);
        }
        let key = Rc::as_ptr(&v);
        let outermost = FORCED.with(|f| {
            let mut f = f.borrow_mut();
            let outermost = f.is_none();
            f.get_or_insert_with(Default::default);
            outermost
        });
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
                    _ => self.apply_spine(h.clone(), sp),
                },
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
                Value::Opaque(u, _, sp) if unfold && self.transparent.contains_key(u) => match self.unfold(*u, sp) {
                    Some(unfolded) => unfolded,
                    None => return v,
                },
                // a definition named before its value was known (the
                // prelude's, in a dependency's exported right-hand side)
                Value::Opaque(u, _, sp) if unfold && self.globals.contains_key(u) => self.apply_spine(self.globals[u].clone(), sp),
                _ => return v,
            };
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
        let args: Vec<Rc<Value>> = args.iter().map(|a| self.force(a.clone())).collect();
        let args: Vec<&Value> = args.iter().map(|a| &**a).collect();
        match (p, args.as_slice()) {
            (Prim::StrAppend, [Value::Lit(Lit::Str(a)), Value::Lit(Lit::Str(b))]) => {
                Some(Rc::new(Value::Lit(Lit::Str(format!("{a}{b}")))))
            }
            // (by zero it is stuck: an error at run time, not a value)
            (p, [Value::Lit(Lit::Int(a)), Value::Lit(Lit::Int(b))]) => Some(Rc::new(Value::Lit(match p.on_ints(*a, *b)? {
                IntResult::Int(n) => Lit::Int(n),
                IntResult::Bool(t) => Lit::Bool(t),
            }))),
            _ => None,
        }
    }

    /// Instantiate a closure.
    pub fn apply(&self, cl: &Closure, v: Rc<Value>) -> Rc<Value> {
        self.eval(&cl.env.push(v), &cl.body)
    }

    pub fn vapp(&self, f: Rc<Value>, a: Rc<Value>) -> Rc<Value> {
        match &*f {
            Value::Lam(_, cl) => self.apply(cl, a),
            Value::Prim(p, args) if args.len() < p.arity() => {
                let mut args = args.clone();
                args.push(a);
                self.reduce_prim(*p, &args).unwrap_or_else(|| Rc::new(Value::Prim(*p, args)))
            }
            _ => self.stuck(f, Elim::App(a)),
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
            _ => Value::Error,
        })
    }

    pub fn apply_spine(&self, head: Rc<Value>, sp: &[Elim]) -> Rc<Value> {
        sp.iter().fold(head, |acc, elim| match elim {
            Elim::App(a) => self.vapp(acc, a.clone()),
            Elim::Unbox => self.vunbox(acc),
            Elim::Case(env, alts) => self.vcase(acc, env, alts),
        })
    }

    /// Evaluate a Core term in an environment.  Total: eliminating a value of
    /// the wrong shape yields [`Value::Error`] rather than panicking, because
    /// the checker keeps going after reporting an error.
    pub fn eval(&self, env: &Env, c: &Core) -> Rc<Value> {
        match c {
            Core::Type(n) => Rc::new(Value::Type(*n)),
            Core::LitTy(b) => Rc::new(Value::LitTy(*b)),
            Core::Lit(l) => Rc::new(Value::Lit(l.clone())),
            Core::Prim(p) => Rc::new(Value::Prim(*p, Vec::new())),
            Core::Error => Rc::new(Value::Error),
            Core::Var(i, _) => env.get(*i).unwrap_or_else(|| Rc::new(Value::Error)),
            // another package's transparent definition is what it is
            Core::Opaque(u, n) => match self.globals.get(u) {
                Some(v) => v.clone(),
                None => Rc::new(Value::Opaque(*u, n.clone(), Vec::new())),
            },
            Core::Meta(m) => match &self.metas[*m] {
                MetaEntry::Solved(sol, _) => sol.clone(),
                MetaEntry::Unsolved(_) => Rc::new(Value::Flex(*m, Vec::new())),
            },
            Core::Pi { name, icit, grade, in_type, dom, cod } => Rc::new(Value::Pi {
                name: name.clone(),
                icit: *icit,
                grade: self.eval(env, grade),
                in_type: self.eval(env, in_type),
                dom: self.eval(env, dom),
                cod: Closure { env: env.clone(), body: cod.clone() },
            }),
            Core::Lam(x, b) => {
                Rc::new(Value::Lam(x.clone(), Closure { env: env.clone(), body: b.clone() }))
            }
            Core::App(f, a) => {
                let f = self.eval(env, f);
                let a = self.eval(env, a);
                self.vapp(f, a)
            }
            Core::BoxTy(g, a) => Rc::new(Value::BoxTy(self.eval(env, g), self.eval(env, a))),
            Core::GradeLit(g) => Poly::constant(*g).into_value(),
            Core::GradeAdd(a, b) => (self.to_poly(self.eval(env, a)) + self.to_poly(self.eval(env, b))).into_value(),
            Core::GradeMul(a, b) => (&self.to_poly(self.eval(env, a)) * &self.to_poly(self.eval(env, b))).into_value(),
            Core::GradeRange(a, b) => self.grade_range(self.eval(env, a), self.eval(env, b)),
            Core::BoxIntro(e) => Rc::new(Value::BoxIntro(self.eval(env, e))),
            Core::Unbox(e) => self.vunbox(self.eval(env, e)),
            Core::Runtime(_, inner) => self.eval(env, inner),
            Core::Comp(t, e) => self.comp(self.eval(env, t), self.eval(env, e)),
            Core::Row(labels, tails) => self.row(labels.iter().chain(tails).map(|c| self.eval(env, c))),
            Core::Handle(..) => Rc::new(Value::Handle(env.clone(), Rc::new(c.clone()))),
            Core::Case(scrutinee, alts) => self.vcase(self.eval(env, scrutinee), env, alts),
            Core::Let(_, e, body) => {
                let e = self.eval(env, e);
                self.eval(&env.push(e), body)
            }
        }
    }

    /// Read a value back into Core.  `l` is the size of the context the
    /// result will live in.  Solved metas are expanded on the way, so quoting
    /// doubles as zonking: what comes out mentions only genuinely unsolved
    /// metas.
    pub fn quote(&self, l: Lvl, v: Rc<Value>) -> Rc<Core> {
        let v = self.force(v);
        Rc::new(match &*v {
            Value::Type(n) => Core::Type(*n),
            Value::LitTy(b) => Core::LitTy(*b),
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
            Value::Grade(p) => {
                return self.poly_core(p, &mut |atom| Some(self.quote(l, atom.clone()))).expect("quoting cannot fail")
            }
            Value::GradeRange(lo, hi) => Core::GradeRange(self.quote(l, lo.clone()), self.quote(l, hi.clone())),
            Value::BoxIntro(e) => Core::BoxIntro(self.quote(l, e.clone())),
            Value::Comp(t, e) => Core::Comp(self.quote(l, t.clone()), self.quote(l, e.clone())),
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
    /// So too what else has a term of its own in it, a function's type or a
    /// `case` that waits: it is what that comes to on variables of its own.
    pub fn effect_key(&self, v: &Rc<Value>) -> String {
        // (a row met while another's is made is among the variables of that)
        self.effect_key_under(v, UNDER.with(|u| u.get()))
    }

    fn effect_key_under(&self, v: &Rc<Value>, depth: usize) -> String {
        with_own(depth, || self.effect_key_at(v, depth))
    }

    fn effect_key_at(&self, v: &Rc<Value>, depth: usize) -> String {
        // (more variables than are ever in scope)
        const BOUND: Lvl = 1 << 40;
        let v = self.force(v.clone());
        let x = || super::value::vvar(BOUND + depth, "x");
        let key = |a: &Rc<Value>| self.effect_key_under(a, depth);
        match &*v {
            Value::Lam(_, body) => {
                let body = with_own(depth + 1, || self.apply(body, x()));
                return format!("\\{}", self.effect_key_under(&body, depth + 1));
            }
            Value::Opaque(u, _, sp) if depth > 0 || self.transparent.contains_key(u) => {
                let mut kind = self.constants.get(u).cloned();
                for e in sp.iter() {
                    let Elim::App(a) = e else { break };
                    kind = kind.and_then(|k| match &*self.force(k) {
                        Value::Pi { cod, .. } => Some(self.apply(cod, a.clone())),
                        _ => None,
                    });
                }
                if kind.is_some_and(|k| matches!(*self.force(k), Value::Pi { .. })) {
                    let body = with_own(depth + 1, || self.vapp(v.clone(), x()));
                    return format!("\\{}", self.effect_key_under(&body, depth + 1));
                }
            }
            _ => {}
        }
        // `c`, under `vars` variables of its own and those of `env`
        let under = |env: &Env, vars: usize, c: &Rc<Core>| {
            let env = (0..vars).fold(env.clone(), |env, i| env.push(super::value::vvar(BOUND + depth + i, "x")));
            self.effect_key_under(&with_own(depth + vars, || self.eval(&env, c)), depth + vars)
        };
        let spine = |sp: &[Elim]| -> String {
            sp.iter()
                .map(|e| match e {
                    Elim::App(a) => format!(" ({})", key(a)),
                    Elim::Unbox => " unbox".to_string(),
                    Elim::Case(env, alts) => {
                        let alts: Vec<String> =
                            alts.iter().map(|a| format!("{:?} {}", a.head, under(env, a.vars.len(), &a.body))).collect();
                        format!(" case {{{}}}", alts.join("; "))
                    }
                })
                .collect()
        };
        // (numbers padded, so that the order of the keys, which is the
        // order a row's effects are shown in, is the numbers')
        match &*v {
            Value::Rigid(l, _, sp) => format!("v{l:020}{}", spine(sp)),
            Value::Flex(m, sp) => format!("?{m:020}{}", spine(sp)),
            Value::Opaque(u, _, sp) => format!("c{u:020}{}", spine(sp)),
            Value::Stuck(h, sp) => format!("({}){}", key(h), spine(sp)),
            Value::Pi { icit, grade, in_type, dom, cod, .. } => {
                format!("({icit:?} [{}, {}] {} -> {})", key(grade), key(in_type), key(dom), under(&cod.env, 1, &cod.body))
            }
            Value::BoxTy(g, a) => format!("{} [{}]", key(a), key(g)),
            Value::BoxIntro(a) => format!("[{}]", key(a)),
            Value::Comp(t, e) => format!("({} ! {})", key(t), key(e)),
            Value::Row(r) => {
                let sorted = |part: &[(String, Rc<Value>)]| {
                    let mut keys: Vec<String> = part.iter().map(|(_, a)| key(a)).collect();
                    keys.sort();
                    keys.join(",")
                };
                format!("{{{}|{}}}", sorted(&r.labels), sorted(&r.tails))
            }
            Value::Prim(p, args) => format!("{}{}", p.name(), args.iter().map(|a| format!(" ({})", key(a))).collect::<String>()),
            Value::GradeRange(lo, hi) => format!("({}..{})", key(lo), key(hi)),
            Value::Grade(p) => {
                let product = |(atoms, g): (&[Rc<Value>], Grade)| {
                    let mut keys: Vec<String> = atoms.iter().map(key).collect();
                    keys.sort();
                    format!("{g}*{}", keys.join("*"))
                };
                let mut terms: Vec<String> = p.terms().map(product).collect();
                terms.sort();
                format!("({})", terms.join("+"))
            }
            Value::Handle(env, c) => {
                let Core::Handle(body, ret, ops) = &**c else { unreachable!("a handle") };
                let ops: Vec<String> = ops.iter().map(|op| format!("{} {}", op.op, under(env, 0, &op.body))).collect();
                format!("handle {{{}; {}; {}}}", under(env, 0, body), under(env, 0, ret), ops.join("; "))
            }
            Value::Lam(..) | Value::Type(_) | Value::LitTy(_) | Value::Lit(_) | Value::Error => super::value::atom_key(&v),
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
            })
        })
    }

    /// Read an alternative back: run its body on fresh variables.
    fn quote_alt(&self, l: Lvl, env: &Env, alt: &CaseAlt) -> CaseAlt {
        let mut inner = env.clone();
        for (i, x) in alt.vars.iter().enumerate() {
            inner = inner.push(vvar(l + i, x.clone()));
        }
        let body = self.quote(l + alt.vars.len(), self.eval(&inner, &alt.body));
        CaseAlt { body, ..alt.clone() }
    }

    /// `case v of alts`: take the alternative for `v`'s constructor, with its
    /// fields for the variables.  If `v` is not a constructor yet, wait.
    pub fn vcase(&self, v: Rc<Value>, env: &Env, alts: &Rc<Vec<CaseAlt>>) -> Rc<Value> {
        let v = self.force(v);
        match self.choose(&v, alts) {
            Some((alt, fields)) => {
                let inner = fields.into_iter().fold(env.clone(), |e, f| e.push(f));
                self.eval(&inner, &alt.body)
            }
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

/// `act`, for an effect's key, where it has `depth` variables of its own.
fn with_own<T>(depth: usize, act: impl FnOnce() -> T) -> T {
    let before = UNDER.with(|u| u.replace(depth));
    let done = act();
    UNDER.with(|u| u.set(before));
    done
}

thread_local! {
    /// How many variables of its own the effect whose key is being made has
    /// around here (see [`Checker::effect_key`]).
    static UNDER: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// What each value forced to, while a `force` runs (see [`Checker::force`]).
    static FORCED: std::cell::RefCell<Option<std::collections::HashMap<*const Value, (Rc<Value>, Rc<Value>)>>> = const { std::cell::RefCell::new(None) };
}
