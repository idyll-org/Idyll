//! Calls of small functions of a trait, at an instance that is known, made
//! the calls they come to: `toUInt8 k`, of an `Int` `k`, is `uint8FromInt k`.
//!
//! `toUInt8 : Integer a => a -> UInt8` is given the `Integer` of what it
//! converts, a record with the records of all that trait's superclasses in
//! it, and only reads one method off it. The checker makes a method of a
//! known instance what the instance gives for it (`Checker::specialize`),
//! but not a function that calls one, whose instance is its caller's to say.
//! So before the program is lowered, a call that gives a *wrapper* an
//! instance is made the wrapper's body, and each method read off the
//! instance what the instance gives, if that leaves the instance with
//! nothing to do. If anything of it is left, the call stays as it was
//! written.
//!
//! A wrapper is a definition whose body, past its parameters, only applies
//! things: it has no `case`, `let` or function of its own. So is a method
//! that an instance writes out. An instance is looked into only if making
//! its record would compute nothing, so that nothing is lost, or done twice,
//! by not making it. And what a wrapper is given is computed when it would
//! have been: each argument that computes is one the body uses once, in the
//! order they are given, and before it calls anything. A variable or a
//! literal may be used as often as the body likes. What a call comes to is
//! no more than [`LARGEST`] applications, or it stays as it was written.

use super::*;
use std::cell::{Cell, RefCell};

/// How many functions, wrappers and methods read off a record alike, are
/// looked into for one call: `toUInt8 k` takes four, and two that call each
/// other would never end.
const STEPS: usize = 200;

/// The most applications a call may come to.
const LARGEST: usize = 24;

/// What the rewriting needs to know of the program.
struct Wrappers<'a> {
    /// the level the top-level definitions start at, and each of them
    base: usize,
    lets: Vec<Rc<Core>>,
    recs: HashMap<usize, &'a RecDef>,
    ctors: &'a HashMap<usize, idyllic_typecheck::CtorInfo>,
    natives: &'a HashMap<usize, NativeInfo>,
    /// each recursive definition asked of so far, and whether it is an
    /// instance (see [`Wrappers::instance`]), `false` while it is looked at
    instances: RefCell<HashMap<usize, bool>>,
    /// how many steps are left for the call being looked at
    steps: Cell<usize>,
}

/// The program, pruned, with each call of a wrapper at a known instance made
/// what it comes to (see the module's documentation), and the recursive
/// definitions that are live: so too in those, and pruned again, since an
/// instance only such calls used is used no more.
pub(super) fn unwrapped(tc: &mut TypeCheckResult, program: Rc<Core>, live: HashSet<usize>) -> (Rc<Core>, HashSet<usize>) {
    let base = Builtin::COUNT + Prim::ALL.len();
    let n = tc.toplevel.len();
    let mut lets = Vec::new();
    let mut c = &program;
    while let (Core::Let(_, rhs, body), true) = (&**c, lets.len() < n) {
        lets.push(rhs.clone());
        c = body;
    }
    let recs = tc.rec_defs.iter().filter(|d| live.contains(&d.unique)).map(|d| (d.unique, d)).collect();
    let wrappers = Wrappers { base, lets, recs, ctors: &tc.ctors, natives: &tc.natives, instances: RefCell::default(), steps: Cell::new(0) };
    // (each top-level definition sees those before it, and what is after
    // them sees them all: past those, a level is a variable of its own)
    let top = |d: &RecDef| d.from.min(d.lvl);
    let changed = Cell::new(false);
    let rewritten = wrappers.lets_rewritten(&program, base, n, &changed);
    let rec_defs: Vec<Option<Rc<Core>>> =
        tc.rec_defs.iter().map(|d| live.contains(&d.unique).then(|| wrappers.rewrite(&d.core, d.lvl, top(d), &changed))).collect();
    // (a program with none, as most are, is left as it is)
    if !changed.get() {
        return (program, live);
    }
    for (d, core) in tc.rec_defs.iter_mut().zip(rec_defs) {
        if let Some(core) = core {
            d.core = core;
        }
    }
    idyllic_typecheck::prune::prune_program(tc, &rewritten)
}

impl Wrappers<'_> {
    /// The program's top-level definitions from the `depth`th, `left` of
    /// them, and what comes after them, rewritten.
    fn lets_rewritten(&self, c: &Rc<Core>, depth: usize, left: usize, changed: &Cell<bool>) -> Rc<Core> {
        match &**c {
            Core::Let(x, rhs, body) if left > 0 => {
                let rhs = self.rewrite(rhs, depth, depth, changed);
                Rc::new(Core::Let(x.clone(), rhs, self.lets_rewritten(body, depth + 1, left - 1, changed)))
            }
            _ => self.rewrite(c, depth, depth, changed),
        }
    }

    /// `c`, in a context `depth` long whose first `top` levels are the
    /// builtins, the primitives and top-level definitions, rewritten; and
    /// `changed` set, if that made anything of it.
    fn rewrite(&self, c: &Rc<Core>, depth: usize, top: usize, changed: &Cell<bool>) -> Rc<Core> {
        c.transform(depth, &|c, d| match &**c {
            _ if unrun(c) => Some(c.clone()),
            // (and of a note, only what it is on: the type it may hold is
            // only a type)
            Core::Runtime(n, a) => Some(Rc::new(Core::Runtime(n.clone(), self.rewrite(a, d, top, changed)))),
            Core::App(..) => {
                let (head, args) = spine(c);
                if !args.iter().any(|a| self.instance(a).is_some()) {
                    return None;
                }
                let args: Vec<Rc<Core>> = args.iter().map(|a| self.rewrite(a, d, top, changed)).collect();
                self.steps.set(STEPS);
                match self.called(head, &args, d, top) {
                    Some(made) => {
                        changed.set(true);
                        Some(made)
                    }
                    None => Some(applied(self.rewrite(head, d, top, changed), &args)),
                }
            }
            _ => None,
        })
    }

    /// The instance that `c` is, if it is one with no parameters: its
    /// record's fields, after its type parameters, and the level it is
    /// defined at. Each field is a name, a literal or a function, or
    /// another such, so that nothing is computed to make it.
    fn instance(&self, c: &Rc<Core>) -> Option<(Vec<&Rc<Core>>, usize)> {
        let Core::Opaque(u, _) = &**c.unplaced() else { return None };
        let d = self.recs.get(u).filter(|d| !d.local)?;
        let (head, fields) = spine(d.core.unplaced());
        let Core::Opaque(ctor, _) = &**head.unplaced() else { return None };
        let info = self.ctors.get(ctor)?;
        if info.fields == 0 || fields.len() != info.params + info.fields {
            return None;
        }
        let known = self.instances.borrow().get(u).copied();
        let made = known.unwrap_or_else(|| {
            self.instances.borrow_mut().insert(*u, false);
            let made = fields.iter().all(|f| lambda(f.unplaced()).is_some() || self.costs_nothing(f));
            self.instances.borrow_mut().insert(*u, made);
            made
        });
        made.then_some((fields, d.lvl))
    }

    /// What `head` is defined as, a top-level definition or a function that
    /// is what is called, and the level it is defined at.
    fn definition(&self, head: &Rc<Core>, depth: usize, top: usize) -> Option<(Rc<Core>, usize)> {
        match &**head.unplaced() {
            Core::Var(i, _) => {
                let at = depth.checked_sub(i + 1).filter(|at| *at < top)?;
                Some((self.lets.get(at.checked_sub(self.base)?)?.clone(), at))
            }
            Core::Opaque(u, _) => self.recs.get(u).filter(|d| !d.local).map(|d| (d.core.clone(), d.lvl)),
            _ if lambda(head.unplaced()).is_some() => Some((head.unplaced().clone(), depth)),
            _ => None,
        }
    }

    /// `head` given `args`, in a context `depth` long, as what it comes to
    /// if it is a wrapper given an instance, or a function an instance gave
    /// for a method; `None` if an instance is left in it, or it is neither.
    fn called(&self, head: &Rc<Core>, args: &[Rc<Core>], depth: usize, top: usize) -> Option<Rc<Core>> {
        self.steps.set(self.steps.get().checked_sub(1)?);
        let (core, lvl) = self.definition(head, depth, top)?;
        let (mut body, mut n) = (core.unplaced().clone(), 0);
        while let Some((_, _, _, inner)) = lambda(&body) {
            (body, n) = (inner.unplaced().clone(), n + 1);
        }
        if n == 0 || args.len() < n {
            return None;
        }
        let (given, rest) = args.split_at(n);
        // a method, or a superclass, read off the record
        if let Core::Case(of, alts) = &*body {
            let (Core::Var(of, _), [alt]) = (&**of.unplaced(), &alts[..]) else { return None };
            let (fields, at) = self.instance(given.get(n.checked_sub(of + 1)?)?)?;
            let Core::Var(field, _) = &**alt.body.unplaced() else { return None };
            if alt.vars.len() != fields.len() {
                return None;
            }
            let field = fields[fields.len().checked_sub(field + 1)?].unplaced();
            // (a function defined inside the instance stays where it is)
            let mut within = field.clone();
            while let Some((_, _, _, inner)) = lambda(&within) {
                within = inner.unplaced().clone();
            }
            if !self.only_applies(&within) {
                return None;
            }
            return self.settled(&moved(field, at, depth, &[]), rest, depth, top);
        }
        if !self.only_applies(&body) {
            return None;
        }
        // the instances and types put in, and the rest still the parameters,
        // so that what they are given, which is as it should be, is not
        // looked into
        let known: Vec<Rc<Core>> = given
            .iter()
            .enumerate()
            .map(|(i, a)| match unrun(a) || self.instance(a).is_some() {
                true => shifted(a, n),
                false => Rc::new(Core::Var(n - 1 - i, "x".into())),
            })
            .collect();
        let made = self.settled(&moved(&body, lvl, depth + n, &known), &[], depth + n, top)?;
        if applications(&made) > LARGEST || !self.in_order(&made, given, depth + n, top) {
            return None;
        }
        self.settled_head(moved(&made, depth, depth, given), rest, depth, top)
    }

    /// `c`, of a wrapper's body, given `rest`, with each call in it that is
    /// given an instance made what it comes to: `None` if one is not.
    fn settled(&self, c: &Rc<Core>, rest: &[Rc<Core>], depth: usize, top: usize) -> Option<Rc<Core>> {
        let (head, args) = spine(c.unplaced());
        let argument = |a: &Rc<Core>| match &**a.unplaced() {
            Core::App(..) => self.settled(a, &[], depth, top),
            _ => Some(a.clone()),
        };
        let args = args.into_iter().map(argument).chain(rest.iter().map(|a| Some(a.clone()))).collect::<Option<Vec<_>>>()?;
        if args.iter().any(|a| self.instance(a).is_some()) {
            return self.called(head, &args, depth, top);
        }
        self.settled_head(head.unplaced().clone(), &args, depth, top)
    }

    /// `f` given `args`, where `f` is settled: what it comes to, if it is a
    /// function an instance wrote out, or something else applied.
    fn settled_head(&self, f: Rc<Core>, args: &[Rc<Core>], depth: usize, top: usize) -> Option<Rc<Core>> {
        match lambda(&f).is_some() && !args.is_empty() {
            true => self.called(&f, args, depth, top),
            false => Some(applied(f, args)),
        }
    }

    /// Whether `body` does nothing but apply what it names to what it names,
    /// none of that a function defined inside it, which stays where it is.
    fn only_applies(&self, body: &Rc<Core>) -> bool {
        match &**body {
            _ if unrun(body) => true,
            Core::Runtime(Note::At(_), inner) => self.only_applies(inner),
            Core::Opaque(u, _) => self.recs.get(u).is_none_or(|d| !d.local),
            Core::Var(..) | Core::Prim(_) | Core::Lit(_) => true,
            Core::App(f, a) => self.only_applies(f) && self.only_applies(a),
            _ => false,
        }
    }

    /// Whether `made`, in a context whose last variables stand for `given`,
    /// computes what computes among them when a call given them would: each
    /// once, in order, and before it calls anything.
    fn in_order(&self, made: &Rc<Core>, given: &[Rc<Core>], depth: usize, top: usize) -> bool {
        let mut left = (0..given.len()).filter(|&i| !self.costs_nothing(&given[i]));
        let mut next = left.next();
        let (mut called, mut kept) = (false, true);
        self.meets(made, given.len(), depth, top, &mut |met| match met {
            Some(i) if self.costs_nothing(&given[i]) => {}
            Some(i) => {
                kept &= !called && next == Some(i);
                next = left.next();
            }
            None => called = true,
        });
        kept && next.is_none()
    }

    /// Tell `f` each of the context's last `n` variables that `c` uses, and
    /// (`None`) each time it has called something, in the order it does.
    fn meets(&self, c: &Rc<Core>, n: usize, depth: usize, top: usize, f: &mut dyn FnMut(Option<usize>)) {
        match &**c {
            _ if unrun(c) => {}
            Core::Runtime(Note::At(_), inner) => self.meets(inner, n, depth, top, f),
            Core::Var(i, _) if *i < n => f(Some(n - i - 1)),
            Core::App(..) => {
                let (head, args) = spine(c);
                self.meets(head, n, depth, top, f);
                // (given more than it takes, it is called with what it
                // takes, before the rest is computed; and one that is not
                // known, with each)
                let takes = self.takes(head, depth, top).unwrap_or(1);
                for (i, a) in args.iter().enumerate() {
                    self.meets(a, n, depth, top, f);
                    if i + 1 >= takes || i + 1 == args.len() {
                        f(None)
                    }
                }
            }
            // (one that is no function is computed where it is named)
            _ if !self.costs_nothing(c) => f(None),
            _ => {}
        }
    }

    /// How many arguments, erased ones too, `head` is given before it does
    /// anything, if that is known.
    fn takes(&self, head: &Rc<Core>, depth: usize, top: usize) -> Option<usize> {
        match &**head.unplaced() {
            Core::Opaque(u, _) if self.ctors.contains_key(u) => Some(usize::MAX),
            Core::Opaque(u, _) if self.natives.contains_key(u) => self.natives.get(u).map(|i| i.params + i.native.arity() + i.native.proofs()),
            Core::Prim(p) => Some(p.arity()),
            _ => {
                let (core, _) = self.definition(head, depth, top)?;
                let (mut c, mut n) = (core.unplaced().clone(), 0);
                while let Some((_, _, _, inner)) = lambda(&c) {
                    (c, n) = (inner.unplaced().clone(), n + 1);
                }
                Some(n)
            }
        }
    }

    /// Whether computing `a` is nothing, so that it may be written as often
    /// as it is used, or not at all.
    fn costs_nothing(&self, a: &Rc<Core>) -> bool {
        match &**a.unplaced() {
            Core::Var(..) | Core::Lit(_) | Core::Prim(_) => true,
            // (a recursive definition that is no function is computed where
            // it is named)
            Core::Opaque(u, _) => match self.recs.get(u) {
                Some(d) => !d.local && (lambda(d.core.unplaced()).is_some() || self.instance(a).is_some()),
                None => true,
            },
            _ => unrun(a),
        }
    }
}

/// `c`, defined at level `from` under a binder for each of `given`, as it is
/// in a context `to` long, where each is what is given for it.
fn moved(c: &Rc<Core>, from: usize, to: usize, given: &[Rc<Core>]) -> Rc<Core> {
    let n = given.len();
    c.transform(0, &|c, d| match &**c {
        // one of its own
        Core::Var(i, _) if *i < d => None,
        // (what is erased is used only where that is said of it already)
        Core::Var(i, _) if i - d < n => match &*given[n - 1 - (i - d)] {
            Core::Runtime(Note::Erased, a) => Some(shifted(a, d)),
            _ => Some(shifted(&given[n - 1 - (i - d)], d)),
        },
        // a definition before it, which is at the same level there
        Core::Var(i, x) => {
            let level = (from + n + d).checked_sub(i + 1)?;
            Some(Rc::new(Core::Var((to + d).checked_sub(level + 1)?, x.clone())))
        }
        _ => None,
    })
}

/// How many applications `c` is made of, in what is run of it.
fn applications(c: &Rc<Core>) -> usize {
    if unrun(c) {
        return 0;
    }
    let mut n = usize::from(matches!(&**c, Core::App(..)));
    c.each_child(&mut |k| n += applications(k));
    n
}

/// `f` applied to `args`.
fn applied(f: Rc<Core>, args: &[Rc<Core>]) -> Rc<Core> {
    args.iter().fold(f, |f, a| Rc::new(Core::App(f, a.clone())))
}

/// Whether `c` is never run: a type, or what is erased.
fn unrun(c: &Core) -> bool {
    matches!(c, Core::Runtime(Note::Erased, _) | Core::Pi { .. } | Core::BoxTy(..) | Core::Comp(..) | Core::Row(..))
}

/// The function an application applies, and what it is given, in order.
fn spine(c: &Rc<Core>) -> (&Rc<Core>, Vec<&Rc<Core>>) {
    let mut head = c;
    let mut args = Vec::new();
    while let Core::App(f, a) = &**head {
        args.push(a);
        head = f;
    }
    args.reverse();
    (head, args)
}
