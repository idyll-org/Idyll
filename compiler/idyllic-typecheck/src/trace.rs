//! What a definition computes, for [`super::termination`] to look at: its
//! body normalised, and with it whatever running it would compute and then
//! throw away.
//!
//! Whether a recursion ends is judged on normal forms, so that a call made
//! through a local definition is seen with what it is given.  But a normal
//! form is what a term comes to, not what is done to get there.  `f n = let
//! u = f n in 3` is `3`, and never ends: a program is strict, and computes
//! `u` first.  So what normalising drops is kept beside it: what a `let`
//! names, what a function is given, and what a `case` looks at, each where it
//! is computed, under the tests that are around it there.
//!
//! What is dropped is found by going through the term as the program does,
//! with the values of its variables (an abstract interpretation of it, with
//! the checker's evaluator for the values):
//!
//! * a function that is named, or given to another, computes nothing yet.
//!   Where it is applied is where its body is gone through, with what it is
//!   given; and where nothing is known of what becomes of it (it is a
//!   result, a field, or given to what is not known), it is gone through with
//!   nothing known of its argument;
//! * an argument that is erased, a type or a proof, is never computed;
//! * of a `case` on what is known, only the alternative taken is;
//! * a function nothing is known of the use of may make itself again when it is
//!   gone through, as a method does of an instance it makes its own with. The
//!   same one has nothing more to say; and one that is made otherwise every
//!   time, for ever, is not gone through to its end, and is taken to call what
//!   is watched with anything.
//!
//! The result is the term normalised and the rest, as a row: [`Core::Row`] is
//! a list of terms, and stands for nothing else here.

use super::core::{CaseAlt, Core, Lvl, Note};
use super::value::{vvar, Elim, Env, Value};
use super::{Checker, MetaEntry};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// How many times over a function is gone through inside itself, made
/// otherwise each time.
const MOST_AROUND: usize = 3;

/// Deeper than any context.
const DEEP: Lvl = 1 << 30;

/// What is being gone through: the definitions whose calls matter, and the
/// environment they are in, whose values can name none of them.
pub(super) struct Trace<'a> {
    chk: &'a Checker,
    watched: &'a HashSet<usize>,
    /// whether a term is a function, or an instance, a record of them, whose
    /// computing is all in using it
    function: &'a dyn Fn(&Rc<Core>) -> bool,
    /// whether a definition is an instance
    instance: &'a dyn Fn(usize) -> bool,
    outside: Vec<Rc<Value>>,
    /// what is known of functions looked in already, by where they are: they
    /// are kept, so that nothing else comes to be there
    looked: RefCell<HashMap<*const Value, (Rc<Value>, bool)>>,
    /// the functions being gone through with nothing known of their use, each
    /// inside the one before
    escaping: RefCell<Vec<Rc<Value>>>,
    /// the same of what metavariables were solved with
    solved: RefCell<HashMap<usize, bool>>,
}

impl<'a> Trace<'a> {
    pub fn new(chk: &'a Checker, env: &Env, watched: &'a HashSet<usize>, function: &'a dyn Fn(&Rc<Core>) -> bool, instance: &'a dyn Fn(usize) -> bool) -> Trace<'a> {
        let mut outside: Vec<Rc<Value>> = env.iter().collect();
        outside.reverse();
        Trace { chk, watched, function, instance, outside, looked: RefCell::default(), escaping: RefCell::default(), solved: RefCell::default() }
    }

    /// What computing `c`, and giving what it comes to `args`, comes to; and
    /// what doing so throws away.
    pub fn computed(&self, env: &Env, lvl: Lvl, c: &Rc<Core>, args: Vec<Rc<Value>>) -> Rc<Core> {
        let whole = args.iter().fold(self.chk.eval(env, c), |f, a| self.chk.vapp(self.chk.force(f), a.clone()));
        let seen = self.chk.quote(lvl, whole.clone());
        let mut out = Vec::new();
        self.dropped(env, lvl, c, args, &mut out);
        self.escapes(lvl, &whole, &mut out);
        out = out.iter().filter_map(|d| unseen(d, &seen)).collect();
        out.insert(0, seen);
        match out.len() {
            1 => out.remove(0),
            _ => Rc::new(Core::Row(out, Vec::new())),
        }
    }

    /// What making a record with these fields computes: what those that are
    /// not functions do.
    pub fn making(&self, env: &Env, lvl: Lvl, fields: &[Rc<Core>]) -> Rc<Core> {
        let mut out = Vec::new();
        fields.iter().for_each(|f| self.strict(env, lvl, f, &mut out));
        Rc::new(Core::Row(out, Vec::new()))
    }

    fn names(&self, c: &Rc<Core>) -> bool {
        names(c, self.watched)
    }

    /// Whether computing a term could have anything to do with what is
    /// watched: it names that, or a variable in it is of something that does.
    fn live(&self, env: &Env, c: &Rc<Core>) -> bool {
        let n = std::cell::OnceCell::new();
        has(c, &|c, d| match c {
            Core::Opaque(u, _) => self.watched.contains(u),
            Core::Meta(m) => self.solved(*m),
            Core::Var(i, _) if *i >= d => {
                let Some(v) = env.get(i - d) else { return false };
                let l = n.get_or_init(|| env.len()) - (i - d) - 1;
                !self.outside.get(l).is_some_and(|o| Rc::ptr_eq(o, &v)) && self.concerned(&v)
            }
            _ => false,
        })
    }

    /// The same of what a metavariable was solved with: an argument that was
    /// left out is computed as one that was written is.  (It is a function of
    /// the variables where it is, which are what it is given.)
    fn solved(&self, m: usize) -> bool {
        if let Some(known) = self.solved.borrow().get(&m) {
            return *known;
        }
        // (one in itself says nothing more)
        self.solved.borrow_mut().insert(m, false);
        let found = match &self.chk.metas[m] {
            MetaEntry::Solved(v, _) => self.concerned(v),
            MetaEntry::Unsolved(_) => false,
        };
        self.solved.borrow_mut().insert(m, found);
        found
    }

    /// The same of a value: whether a function in it, or it, names that.
    fn concerned(&self, v: &Rc<Value>) -> bool {
        let within = |sp: &[Elim]| {
            sp.iter().any(|e| match e {
                Elim::App(a) => self.concerned(a),
                Elim::Unbox => false,
                Elim::Case(env, alts) => alts.iter().any(|a| self.live(&under(env, a), &a.body)),
            })
        };
        let solved;
        let v = match &**v {
            Value::Flex(..) => {
                solved = self.chk.force(v.clone());
                &solved
            }
            _ => v,
        };
        match &**v {
            Value::Lam(_, cl) => {
                if let Some((_, known)) = self.looked.borrow().get(&Rc::as_ptr(v)) {
                    return *known;
                }
                let found = self.live(&cl.env.push(vvar(0, "_")), &cl.body);
                self.looked.borrow_mut().insert(Rc::as_ptr(v), (v.clone(), found));
                found
            }
            Value::Opaque(u, _, sp) => self.watched.contains(u) || within(sp),
            Value::Rigid(_, _, sp) | Value::Flex(_, sp) => within(sp),
            Value::Stuck(h, sp) => self.concerned(h) || within(sp),
            Value::Prim(_, args) => args.iter().any(|a| self.concerned(a)),
            Value::BoxIntro(a) => self.concerned(a),
            Value::Handle(env, c) => self.live(env, c),
            _ => false,
        }
    }

    /// Something computed whose value is for something else to use: kept
    /// itself, if it names what is watched, and what it throws away.
    fn strict(&self, env: &Env, lvl: Lvl, c: &Rc<Core>, out: &mut Vec<Rc<Core>>) {
        if !self.live(env, c) || matches!(&**peeled(c), Core::Lam(..)) {
            return;
        }
        let v = self.chk.force(self.chk.eval(env, c));
        if !matches!(*v, Value::Lam(..)) {
            out.extend(self.made(&self.chk.quote(lvl, v)));
        }
        self.dropped(env, lvl, c, Vec::new(), out);
    }

    /// What making a value does, `c` being that: a function in it is run
    /// where it is used, and so is an instance (a record of them).
    fn made(&self, c: &Rc<Core>) -> Option<Rc<Core>> {
        if !self.names(c) {
            return None;
        }
        match &**c {
            Core::Lam(..) => None,
            Core::Runtime(_, inner) | Core::BoxIntro(inner) => self.made(inner),
            Core::Case(scrutinee, alts) => {
                let alts = alts.iter().map(|a| CaseAlt { body: self.made(&a.body).unwrap_or_else(|| Rc::new(Core::Row(Vec::new(), Vec::new()))), ..a.clone() });
                Some(Rc::new(Core::Case(scrutinee.clone(), Rc::new(alts.collect()))))
            }
            Core::App(..) | Core::Opaque(..) => {
                let (head, args) = super::termination::spine(c);
                match &**head {
                    Core::Opaque(u, _) if self.chk.ctors.contains_key(u) => {
                        let parts: Vec<Rc<Core>> = args.iter().filter_map(|a| self.made(a)).collect();
                        (!parts.is_empty()).then(|| Rc::new(Core::Row(parts, Vec::new())))
                    }
                    Core::Opaque(u, _) if (self.instance)(*u) => Some(Rc::new(Core::Unbox(c.clone()))),
                    _ if (self.function)(c) => None,
                    _ => Some(c.clone()),
                }
            }
            _ => Some(c.clone()),
        }
    }

    /// What computing `c`, and giving what it comes to `args`, throws away.
    fn dropped(&self, env: &Env, lvl: Lvl, c: &Rc<Core>, mut args: Vec<Rc<Value>>, out: &mut Vec<Rc<Core>>) {
        match &**c {
            Core::Runtime(Note::Erased, _) => {}
            Core::Runtime(Note::Forced, inner) => match &**inner {
                Core::Case(scrutinee, alts) => self.choice(env, lvl, (scrutinee, alts), args, out),
                _ => self.dropped(env, lvl, inner, args, out),
            },
            Core::Runtime(_, inner) => self.dropped(env, lvl, inner, args, out),
            Core::BoxIntro(inner) => self.dropped(env, lvl, inner, Vec::new(), out),
            Core::Unbox(inner) => {
                self.dropped(env, lvl, inner, Vec::new(), out);
                self.run(lvl, self.chk.eval(env, c), args, out);
            }
            Core::Let(_, e, body) => {
                self.strict(env, lvl, e, out);
                self.dropped(&env.push(self.chk.eval(env, e)), lvl, body, args, out);
            }
            Core::Lam(_, body) => {
                if !args.is_empty() {
                    let first = args.remove(0);
                    self.dropped(&env.push(first), lvl, body, args, out);
                }
            }
            Core::App(..) => {
                let (mut head, mut given) = (c, Vec::new());
                while let Core::App(f, a) = &**head {
                    given.push(a);
                    head = f;
                }
                given.reverse();
                given.iter().for_each(|a| self.strict(env, lvl, a, out));
                let mut all: Vec<Rc<Value>> = given.iter().map(|a| self.chk.eval(env, a)).collect();
                all.append(&mut args);
                self.dropped(env, lvl, head, all, out);
            }
            Core::Case(scrutinee, alts) => {
                self.strict(env, lvl, scrutinee, out);
                self.choice(env, lvl, (scrutinee, alts), args, out);
            }
            Core::Handle(body, ret, ops) => {
                for part in std::iter::once(body).chain([ret]).chain(ops.iter().map(|op| &op.body)) {
                    self.strict(env, lvl, part, out);
                    self.escapes(lvl, &self.chk.eval(env, part), out);
                }
            }
            Core::Var(..) | Core::Opaque(..) | Core::Prim(_) | Core::Meta(_) if !args.is_empty() => {
                self.run(lvl, self.chk.eval(env, c), args, out);
            }
            _ => {}
        }
    }

    /// The alternative a `case` takes, or each of them where it waits.
    fn choice(&self, env: &Env, lvl: Lvl, (scrutinee, alts): (&Rc<Core>, &Rc<Vec<CaseAlt>>), args: Vec<Rc<Value>>, out: &mut Vec<Rc<Core>>) {
        let v = self.chk.force(self.chk.eval(env, scrutinee));
        if let Some((alt, fields)) = self.chk.choose(&v, alts) {
            let env = fields.into_iter().fold(env.clone(), |env, f| env.push(f));
            return self.dropped(&env, lvl, &alt.body, args, out);
        }
        self.alternatives(env, lvl, (self.chk.quote(lvl, v), alts), out, &|env, lvl, body, out| {
            self.dropped(env, lvl, body, args.clone(), out);
        });
    }

    /// A value given `args`: what doing what it does throws away.
    fn run(&self, lvl: Lvl, f: Rc<Value>, mut args: Vec<Rc<Value>>, out: &mut Vec<Rc<Core>>) {
        if args.is_empty() {
            return;
        }
        let f = self.chk.force(f);
        let Value::Lam(_, cl) = &*f else {
            // (a recursive definition that computes, given this, does what it
            // does; one that waits is there to be seen, with what it is given)
            if let (Value::Opaque(u, _, sp), true) = (&*f, args.iter().any(|a| self.concerned(a))) {
                let mut all: Vec<Elim> = sp.to_vec();
                all.extend(args.iter().cloned().map(Elim::App));
                if let Some((env, body, n)) = self.chk.unfolds(*u, &all) {
                    let rest = args.split_off(args.len().min(n.saturating_sub(sp.len())));
                    return self.dropped(&env, lvl, &body, rest, out);
                }
            }
            return args.iter().for_each(|a| self.escapes(lvl, a, out));
        };
        // (one that has nothing to do with what is watched, and is given
        // nothing that does, a library's, is not gone through)
        if !self.concerned(&f) && !args.iter().any(|a| self.concerned(a)) {
            return;
        }
        let first = args.remove(0);
        self.dropped(&cl.env.push(first), lvl, &cl.body, args, out);
    }

    /// A value nothing is known of the use of: whatever a function in it
    /// throws away, given anything.
    fn escapes(&self, lvl: Lvl, v: &Rc<Value>, out: &mut Vec<Rc<Core>>) {
        let v = self.chk.force(v.clone());
        if !self.concerned(&v) {
            return;
        }
        match &*v {
            Value::Lam(x, cl) => {
                let body = |v: &Rc<Value>| matches!(&**v, Value::Lam(_, c) if Rc::ptr_eq(&c.body, &cl.body));
                let around: Vec<Rc<Value>> = self.escaping.borrow().iter().filter(|o| body(o)).cloned().collect();
                if around.iter().any(|o| self.same(o, &v)) {
                    return;
                }
                if around.len() >= MOST_AROUND {
                    out.extend(self.watched.iter().map(|u| Rc::new(Core::Opaque(*u, "_".into()))));
                    return;
                }
                self.escaping.borrow_mut().push(v.clone());
                let mut inner = Vec::new();
                let arg = vvar(lvl, x.clone());
                self.dropped(&cl.env.push(arg.clone()), lvl + 1, &cl.body, Vec::new(), &mut inner);
                let whole = self.chk.vapp(v.clone(), arg);
                self.escapes(lvl + 1, &whole, &mut inner);
                self.escaping.borrow_mut().pop();
                if !inner.is_empty() {
                    let seen = self.chk.quote(lvl + 1, whole);
                    inner = inner.iter().filter_map(|d| unseen(d, &seen)).collect();
                }
                if !inner.is_empty() {
                    out.push(Rc::new(Core::Lam(x.clone(), Rc::new(Core::Row(inner, Vec::new())))));
                }
            }
            Value::BoxIntro(a) => self.escapes(lvl, a, out),
            Value::Handle(env, c) => self.dropped(env, lvl, c, Vec::new(), out),
            Value::Prim(_, args) => args.iter().for_each(|a| self.escapes(lvl, a, out)),
            Value::Opaque(u, x, sp) => self.waiting(lvl, Rc::new(Value::Opaque(*u, x.clone(), Vec::new())), sp, out),
            Value::Rigid(l, x, sp) => self.waiting(lvl, Rc::new(Value::Rigid(*l, x.clone(), Vec::new())), sp, out),
            Value::Stuck(head, sp) => {
                self.escapes(lvl, head, out);
                self.waiting(lvl, head.clone(), sp, out);
            }
            _ => {}
        }
    }

    /// Whether two values are made of the same things: functions are the same
    /// where they are written at one place with the same around them, which
    /// says that they throw the same away too.
    fn same(&self, a: &Rc<Value>, b: &Rc<Value>) -> bool {
        let spines = |a: &[Elim], b: &[Elim]| {
            a.len() == b.len()
                && a.iter().zip(b).all(|(a, b)| match (a, b) {
                    (Elim::App(a), Elim::App(b)) => self.same(a, b),
                    (Elim::Unbox, Elim::Unbox) => true,
                    (Elim::Case(e, x), Elim::Case(f, y)) => Rc::ptr_eq(x, y) && x.iter().all(|a| self.same_around(&a.body, a.vars.len(), e, f)),
                    _ => false,
                })
        };
        if Rc::ptr_eq(a, b) {
            return true;
        }
        match (&**a, &**b) {
            (Value::Lam(_, f), Value::Lam(_, g)) => Rc::ptr_eq(&f.body, &g.body) && self.same_around(&f.body, 1, &f.env, &g.env),
            (Value::Opaque(u, _, x), Value::Opaque(v, _, y)) => u == v && spines(x, y),
            (Value::Rigid(u, _, x), Value::Rigid(v, _, y)) => u == v && spines(x, y),
            (Value::Stuck(h, x), Value::Stuck(i, y)) => self.same(h, i) && spines(x, y),
            (Value::Prim(p, x), Value::Prim(q, y)) => p == q && x.len() == y.len() && x.iter().zip(y).all(|(a, b)| self.same(a, b)),
            (Value::BoxIntro(a), Value::BoxIntro(b)) => self.same(a, b),
            (Value::Lit(a), Value::Lit(b)) => a == b,
            (Value::Handle(e, a), Value::Handle(f, b)) => Rc::ptr_eq(a, b) && self.same_around(a, 0, e, f),
            // (a type computes nothing)
            (Value::LitTy(_) | Value::Type(_) | Value::Pi { .. } | Value::BoxTy(..) | Value::Row(_) | Value::Comp(..) | Value::Grade(_), _) => {
                self.chk.quote(DEEP, a.clone()) == self.chk.quote(DEEP, b.clone())
            }
            _ => false,
        }
    }

    /// Whether what a term uses of what is around it, past `n` variables of
    /// its own, is the same in two environments.
    fn same_around(&self, c: &Rc<Core>, n: usize, a: &Env, b: &Env) -> bool {
        let used = RefCell::new(HashSet::new());
        c.transform(0, &|c, d| {
            if let Core::Var(i, _) = &**c {
                used.borrow_mut().extend(i.checked_sub(d + n));
            }
            None
        });
        used.into_inner().into_iter().all(|i| match (a.get(i), b.get(i)) {
            (Some(a), Some(b)) => self.same(&a, &b),
            (None, None) => true,
            _ => false,
        })
    }

    /// The same of what is done to something that is not known: what it is
    /// given, and what each alternative of a `case` on it comes to.
    fn waiting(&self, lvl: Lvl, mut head: Rc<Value>, sp: &[Elim], out: &mut Vec<Rc<Core>>) {
        for (i, elim) in sp.iter().enumerate() {
            match elim {
                Elim::App(a) => self.escapes(lvl, a, out),
                Elim::Unbox => {}
                Elim::Case(env, alts) => {
                    return self.alternatives(env, lvl, (self.chk.quote(lvl, head), alts), out, &|env, lvl, body, out| {
                        self.escapes(lvl, &self.chk.apply_spine(self.chk.eval(env, body), &sp[i + 1..]), out);
                    });
                }
            }
            head = self.chk.apply_spine(head, std::slice::from_ref(elim));
        }
    }

    /// What `each` finds in the alternatives of a `case` that waits, under
    /// it.
    fn alternatives(
        &self,
        env: &Env,
        lvl: Lvl,
        (scrutinee, alts): (Rc<Core>, &Rc<Vec<CaseAlt>>),
        out: &mut Vec<Rc<Core>>,
        each: &dyn Fn(&Env, Lvl, &Rc<Core>, &mut Vec<Rc<Core>>),
    ) {
        let mut any = false;
        let alts: Vec<CaseAlt> = alts
            .iter()
            .map(|alt| {
                let n = alt.vars.len();
                let env = alt.vars.iter().enumerate().fold(env.clone(), |env, (i, x)| env.push(vvar(lvl + i, x.clone())));
                let mut found = Vec::new();
                each(&env, lvl + n, &alt.body, &mut found);
                any |= !found.is_empty();
                CaseAlt { body: Rc::new(Core::Row(found, Vec::new())), ..alt.clone() }
            })
            .collect();
        if any {
            out.push(Rc::new(Core::Case(scrutinee, Rc::new(alts))));
        }
    }
}

/// Whether a term names one of these definitions, anywhere it is computed.
pub(super) fn names(c: &Rc<Core>, watched: &HashSet<usize>) -> bool {
    has(c, &|c, _| matches!(c, Core::Opaque(u, _) if watched.contains(u)))
}

/// What there is of `dropped` that is not in `seen` to be looked at already:
/// computed there too, under no test that it is not under here.  (What a
/// function is given is computed, and is in what it comes to more often than
/// not: `1 + f n` is given `f n`.)
fn unseen(dropped: &Rc<Core>, seen: &Rc<Core>) -> Option<Rc<Core>> {
    if let Core::Row(parts, _) = &**dropped {
        let parts: Vec<Rc<Core>> = parts.iter().filter_map(|d| unseen(d, seen)).collect();
        return (!parts.is_empty()).then(|| Rc::new(Core::Row(parts, Vec::new())));
    }
    let mut at = vec![seen];
    while let Some(c) = at.pop() {
        if c == dropped {
            return None;
        }
        match (&**c, &**dropped) {
            (Core::Case(s, alts), Core::Case(tested, parts)) if s == tested && alts.len() == parts.len() => {
                let left: Vec<Option<Rc<Core>>> = parts.iter().zip(alts.iter()).map(|(d, a)| unseen(&d.body, &a.body)).collect();
                if left.iter().all(Option::is_none) {
                    return None;
                }
                let nothing = || Rc::new(Core::Row(Vec::new(), Vec::new()));
                let alts = parts.iter().zip(left).map(|(d, body)| CaseAlt { body: body.unwrap_or_else(nothing), ..d.clone() });
                return Some(Rc::new(Core::Case(s.clone(), Rc::new(alts.collect()))));
            }
            _ => {}
        }
        match &**c {
            Core::App(f, a) => at.extend([f, a]),
            Core::Case(s, _) => at.push(s),
            Core::Runtime(Note::Erased, _) => {}
            Core::Runtime(_, a) | Core::BoxIntro(a) | Core::Unbox(a) => at.push(a),
            _ => {}
        }
    }
    Some(dropped.clone())
}

/// The environment of an alternative, its variables variables.
fn under(env: &Env, alt: &CaseAlt) -> Env {
    alt.vars.iter().fold(env.clone(), |env, x| env.push(vvar(0, x.clone())))
}

/// Whether anything in a term, under so many binders, is so.
fn has(c: &Rc<Core>, is: &dyn Fn(&Core, usize) -> bool) -> bool {
    let found = std::cell::Cell::new(false);
    c.transform(0, &|c, d| {
        // (what is erased is never computed)
        if found.get() || matches!(&**c, Core::Runtime(Note::Erased, _)) {
            return Some(c.clone());
        }
        found.set(is(c, d));
        found.get().then(|| c.clone())
    });
    found.get()
}

fn peeled(mut c: &Rc<Core>) -> &Rc<Core> {
    while let Core::Runtime(_, inner) = &**c {
        c = inner;
    }
    c
}
