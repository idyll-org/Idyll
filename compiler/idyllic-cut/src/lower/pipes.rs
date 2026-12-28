//! The prelude's pipes, `x |> f` and `f <| x`, lowered as the call `f x`
//! they are.
//!
//! Both are functions of the prelude's, and checked as any function is, so
//! that what is said of a pipeline's types is what is said of the functions'.
//! But lowered as they are, each stage would be a call of `|>` that is given
//! the stage as a closure: `xs |> filter p` makes an object of `filter p`
//! and calls `|>` with it, where `filter p xs` calls `filter`. So before the
//! program is lowered, a pipe given all it takes (its four erased arguments,
//! then `x` and `f`) is made the application `f x`, and `filter p` given
//! `xs` is the one call it would have been written as. Only the prelude's
//! pipes are, by their uniques, whatever the program calls its own; and
//! only where they are given all they take: `(|> f)` alone is still the
//! prelude's function.
//!
//! `f <| x` computes `f` and then `x`, as `f x` does. `x |> f` computes `x`
//! first, which `f x` would not: so where both may do something, `x` is
//! bound first, `let y = x in f y`. Where either only makes a value (a
//! variable, a function, a function of the program's given fewer values
//! than it takes), nothing tells the two orders apart, and it is `f x`.
//!
//! That `let` puts a variable before those `f` binds, and a function defined
//! in `f` finds what it is defined under by its level ([`RecDef::lvl`]): so
//! what is called there is a copy of it, defined under `y` too
//! ([`Pipes::under`]).

use super::*;
use std::cell::{Cell, RefCell};

/// Where the uniques of the copies made here start: above any the program
/// has, and below those of [`COPIES`].
const UNDER: usize = COPIES >> 1;

/// What the rewriting needs to know of the program.
struct Pipes<'a> {
    /// the level of the prelude's `|>`, and of its `<|`, where each is a
    /// top-level definition the program has
    forward: Option<usize>,
    backward: Option<usize>,
    /// the levels the top-level definitions start at
    base: usize,
    /// how many parameters each top-level definition takes before it does
    /// anything, by its place among them
    lets: Vec<usize>,
    /// the same, of each recursive definition, by its unique
    recs: RefCell<HashMap<usize, usize>>,
    /// the local recursive definitions, by their uniques
    local: RefCell<HashMap<usize, RecDef>>,
    /// the copies made, in order, with what each is of and the level the
    /// variable more is at; and by those
    copies: RefCell<Vec<(usize, usize, usize)>>,
    copied: RefCell<HashMap<(usize, usize), usize>>,
    next: Cell<usize>,
    ctors: &'a HashMap<usize, idyllic_typecheck::CtorInfo>,
}

/// The program, pruned, with every application of the prelude's `|>` or
/// `<|` to all it takes made the application it is (see the module's
/// documentation), and the recursive definitions that are live: so too in
/// those, and pruned again, since what only pipes used is used no more.
pub(super) fn direct(tc: &mut TypeCheckResult, program: Rc<Core>, live: HashSet<usize>) -> (Rc<Core>, HashSet<usize>) {
    let base = Builtin::COUNT + Prim::ALL.len();
    let level = |name: &str| {
        let i = tc.toplevel.iter().position(|u| tc.symbols.get(u).is_some_and(|(p, path)| p == "Prelude" && path == name))?;
        Some(base + i)
    };
    let (forward, backward) = (level("|>"), level("<|"));
    if forward.is_none() && backward.is_none() {
        return (program, live);
    }
    let mut lets = Vec::new();
    let mut c = &program;
    while let (Core::Let(_, rhs, body), true) = (&**c, lets.len() < tc.toplevel.len()) {
        lets.push(parameters(rhs));
        c = body;
    }
    let recs: HashMap<usize, usize> = tc.rec_defs.iter().map(|d| (d.unique, parameters(&d.core))).collect();
    let local = tc.rec_defs.iter().filter(|d| d.local).map(|d| (d.unique, d.clone())).collect();
    // (a program lowered twice has the first time's)
    let next = tc.rec_defs.iter().map(|d| d.unique + 1).max().unwrap_or(0).max(UNDER);
    let pipes = Pipes {
        forward,
        backward,
        base,
        lets,
        recs: RefCell::new(recs),
        local: RefCell::new(local),
        copies: RefCell::default(),
        copied: RefCell::default(),
        next: Cell::new(next),
        ctors: &tc.ctors,
    };
    // (each top-level definition sees those before it, and what is after
    // them sees them all: past those, a level is a variable of its own)
    // (a program that pipes nothing, as most do, is left as it is, rather
    // than made again)
    let n = tc.toplevel.len();
    if !pipes.lets_pipe(&program, base, n) && !tc.rec_defs.iter().any(|d| live.contains(&d.unique) && pipes.pipes(&d.core, d.lvl, top(d))) {
        return (program, live);
    }
    let rec_defs: Vec<Option<Rc<Core>>> =
        tc.rec_defs.iter().map(|d| live.contains(&d.unique).then(|| pipes.rewrite(&d.core, d.lvl, top(d)))).collect();
    // (after those: they are left rewritten, copies and all, and the program
    // is not, so that lowered again its copies come after theirs, as here)
    let program = pipes.lets_rewritten(&program, base, n);
    let (copies, mut local) = (pipes.copies.into_inner(), pipes.local.into_inner());
    for (d, core) in tc.rec_defs.iter_mut().zip(rec_defs) {
        if let Some(core) = core {
            d.core = core;
        }
    }
    for (copy, of, level) in copies {
        let d = local.remove(&copy).expect("a copy that was made");
        tc.typer.declare_copy(of, copy, d.lvl - 1, |l| if l < level { l } else { l + 1 });
        tc.rec_defs.push(d);
    }
    idyllic_typecheck::prune::prune_program(tc, &program)
}

/// Where the variables of the top-level definition `d` is, or is in, start.
fn top(d: &RecDef) -> usize {
    d.from.min(d.lvl)
}

/// How many lambdas `c` is, one inside the next, before anything else: how
/// many values a definition of it is given before giving one is computing
/// anything.
fn parameters(c: &Rc<Core>) -> usize {
    let mut c = c;
    let mut n = 0;
    loop {
        match &**c {
            Core::Runtime(Note::Binds { .. } | Note::At(_), inner) => c = inner,
            Core::Lam(_, body) => {
                (c, n) = (body, n + 1);
            }
            _ => return n,
        }
    }
}

impl Pipes<'_> {
    /// The program's top-level definitions from the `depth`th, `left` of
    /// them, and what comes after them, rewritten.
    fn lets_rewritten(&self, c: &Rc<Core>, depth: usize, left: usize) -> Rc<Core> {
        match &**c {
            Core::Let(x, rhs, body) if left > 0 => {
                Rc::new(Core::Let(x.clone(), self.rewrite(rhs, depth, depth), self.lets_rewritten(body, depth + 1, left - 1)))
            }
            _ => self.rewrite(c, depth, depth),
        }
    }

    /// Whether the top-level definitions from the `depth`th, `left` of them,
    /// or what comes after them, pipe anything (see [`Pipes::pipes`]).
    fn lets_pipe(&self, c: &Rc<Core>, depth: usize, left: usize) -> bool {
        match &**c {
            Core::Let(_, rhs, body) if left > 0 => self.pipes(rhs, depth, depth) || self.lets_pipe(body, depth + 1, left - 1),
            _ => self.pipes(c, depth, depth),
        }
    }

    /// Whether `c`, as [`Pipes::rewrite`] takes it, has a pipe given all it
    /// takes anywhere in it: the same walk, making nothing.
    fn pipes(&self, c: &Rc<Core>, depth: usize, top: usize) -> bool {
        if let Core::App(..) = &**c {
            let (head, args) = spine(c);
            if args.len() >= 6 && Self::top_level(head, depth, top).is_some_and(|at| self.is_pipe(at)) {
                return true;
            }
        }
        let go = |c: &Rc<Core>, d: usize| self.pipes(c, d, top);
        match &**c {
            _ if unrun(c) => false,
            Core::Runtime(_, a) => go(a, depth),
            Core::Lam(_, b) => go(b, depth + 1),
            Core::Let(_, e, b) => go(e, depth) || go(b, depth + 1),
            Core::Case(s, alts) => go(s, depth) || alts.iter().any(|a| go(&a.body, depth + a.vars.len())),
            // (the rest bind nothing their parts see)
            _ => {
                let mut found = false;
                c.each_child(&mut |k| found = found || go(k, depth));
                found
            }
        }
    }

    /// Whether the top-level definition at `at` is one of the pipes.
    fn is_pipe(&self, at: usize) -> bool {
        Some(at) == self.forward || Some(at) == self.backward
    }

    /// `c`, in a context `depth` long whose first `top` levels are the
    /// builtins, the primitives and top-level definitions, with its pipes
    /// made applications.
    fn rewrite(&self, c: &Rc<Core>, depth: usize, top: usize) -> Rc<Core> {
        c.transform(depth, &|c, d| match &**c {
            _ if unrun(c) => Some(c.clone()),
            // (and of a note, only what it is on: the type it may hold is
            // only a type)
            Core::Runtime(n, a) => Some(Rc::new(Core::Runtime(n.clone(), self.rewrite(a, d, top)))),
            _ => self.piped(c, d, top),
        })
    }

    /// The top-level definition `head` is, by its level, if it is one.
    fn top_level(head: &Core, depth: usize, top: usize) -> Option<usize> {
        let Core::Var(i, _) = head else { return None };
        depth.checked_sub(i + 1).filter(|at| *at < top)
    }

    /// `c` made the application it is, if it is a pipe given all it takes,
    /// with what is in it rewritten too.
    fn piped(&self, c: &Rc<Core>, depth: usize, top: usize) -> Option<Rc<Core>> {
        let Core::App(..) = &**c else { return None };
        let (head, args) = spine(c);
        let at = Self::top_level(head, depth, top)?;
        // (the erased type, grade and effect, then the two that are values,
        // then whatever what the pipe gives is given)
        if args.len() < 6 || !self.is_pipe(at) {
            return None;
        }
        let args: Vec<Rc<Core>> = args.iter().map(|a| self.rewrite(a, depth, top)).collect();
        let (x, f) = if Some(at) == self.forward { (&args[4], &args[5]) } else { (&args[5], &args[4]) };
        let rest = &args[6..];
        // (where `f` was written is no step of its own once it is called
        // here: the call is where the pipe was)
        let f = f.unplaced();
        let apply = |f: Rc<Core>, a: &Rc<Core>| Rc::new(Core::App(f, a.clone()));
        if Some(at) == self.backward || self.value(x) || self.only_makes(f, depth, top) {
            return Some(rest.iter().fold(apply(f.clone(), x), apply));
        }
        let rest: Vec<Rc<Core>> = rest.iter().map(|a| self.under(&shifted(a, 1), depth)).collect();
        let call = apply(self.under(&shifted(f, 1), depth), &Rc::new(Core::Var(0, "x".into())));
        Some(Rc::new(Core::Let("x".into(), x.clone(), rest.iter().fold(call, apply))))
    }

    /// `c`, which there is a variable more before now, at `level`, with a copy
    /// of each recursive definition that is in it, defined after that: one is
    /// if there are more variables than `level` where it is defined.
    fn under(&self, c: &Rc<Core>, level: usize) -> Rc<Core> {
        c.transform(0, &|c, _| {
            let Core::Opaque(u, x) = &**c else { return None };
            let within = self.local.borrow().get(u).is_some_and(|d| d.lvl > level);
            within.then(|| Rc::new(Core::Opaque(self.copy(*u, level), x.clone())))
        })
    }

    /// The copy of the recursive definition `u` that has a variable more
    /// before it, at `level`, its pipes made applications.
    fn copy(&self, u: usize, level: usize) -> usize {
        if let Some(copy) = self.copied.borrow().get(&(u, level)) {
            return *copy;
        }
        let copy = self.next.replace(self.next.get() + 1);
        // (there before what is in it is looked at, as it may call itself)
        self.copied.borrow_mut().insert((u, level), copy);
        self.copies.borrow_mut().push((copy, u, level));
        let d = self.local.borrow()[&u].clone();
        let takes = self.recs.borrow()[&u];
        self.recs.borrow_mut().insert(copy, takes);
        let own = d.lvl - level;
        // (a copy's are already)
        let core = if u < UNDER { self.rewrite(&d.core, d.lvl, top(&d)) } else { d.core.clone() };
        let core = self.under(&shifted_under(&core, 1, own), level);
        let ty = d.ty.as_ref().map(|ty| shifted_under(ty, 1, own));
        self.local.borrow_mut().insert(copy, RecDef { unique: copy, lvl: d.lvl + 1, core, ty, ..d });
        copy
    }

    /// Whether computing `c` does nothing but make a value.
    fn value(&self, c: &Core) -> bool {
        c.is_pure_value(&|u| self.ctors.contains_key(&u))
    }

    /// Whether computing `f` does nothing but make a value: it is one, or a
    /// definition given values, fewer than it takes before it computes.
    fn only_makes(&self, f: &Rc<Core>, depth: usize, top: usize) -> bool {
        if self.value(f) {
            return true;
        }
        let (head, args) = spine(f);
        let takes = match &**head {
            Core::Var(..) => Self::top_level(head, depth, top).and_then(|at| at.checked_sub(self.base)).and_then(|j| self.lets.get(j).copied()),
            Core::Opaque(u, _) => self.recs.borrow().get(u).copied(),
            _ => None,
        };
        takes.is_some_and(|n| args.len() < n) && args.iter().all(|a| self.value(a))
    }
}

/// Whether `c` is never run: a type, or what is erased. A pipe in it is
/// left as it is, for the types to read, since nothing is lowered of it.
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
