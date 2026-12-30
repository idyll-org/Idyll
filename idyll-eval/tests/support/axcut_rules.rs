//! The rules of the specification's chapter 17 (`spec/17-axcut.md`), written
//! a second time, from the chapter and not from the back end, so that what
//! Glade and Silo are handed can be held to them.
//!
//! * [`well_formed`] is §17.4: the static rules (AX-WF-*, AX-Rep-*), over a
//!   program of AxCut as the shared back end lowers it (`cut::lower::executable`,
//!   which both runtimes call).
//! * [`linear`] is §17.7: the ownership rules (AX-L-*), over what Silo's
//!   linearization (`silo_llvm::linear::program`) makes of that program.
//!
//! Each answers the rules a program breaks, one line each, named by rule, so
//! that a test can say which rule and where. Neither runs anything: §17.6,
//! the machine, is held by running `axcut::machine` (`tests/machines.rs`).

use axcut::{Block, Extern, Label, Name, Program, Rep, Statement, NO_DESC};
use silo_llvm::linear::{LBlock, L};
use std::collections::{HashMap, HashSet};

/// What a rule found wrong: the rule, and where.
pub type Broken = Vec<String>;

/// How many values an `extern` takes (§17.3.5), where the operation says.
fn takes(op: &Extern) -> Option<usize> {
    Some(match op {
        Extern::Lit(_) => 0,
        Extern::Prim(p) => p.arity(),
        Extern::PrimK(p, _) | Extern::BranchPrimK(p, _) => p.arity().checked_sub(1)?,
        Extern::Branch => 1,
        Extern::BranchPrim(p) => p.arity(),
        Extern::Record(labels) => labels.len(),
        Extern::Select(..) => 1,
        Extern::Extend(..) => 2,
        Extern::Array => return None,
        Extern::Native(..) => 1,
        Extern::Field(_) => 1,
    })
}

/// The statement a block's body is when it only hands control over (§17.4,
/// "a transfer"): a `jump` or an `invoke`, past marks.
fn is_transfer(s: &Statement) -> bool {
    match s {
        Statement::Mark(_, inner) => is_transfer(inner),
        Statement::Jump(_) | Statement::Invoke(..) => true,
        _ => false,
    }
}

struct Wf<'p> {
    p: &'p Program,
    params: HashMap<Label, usize>,
    bound: HashSet<Name>,
    broken: Broken,
    at: String,
}

impl Wf<'_> {
    fn fail(&mut self, rule: &str, why: String) {
        self.broken.push(format!("{rule}: in {}: {why}", self.at));
    }

    fn bind(&mut self, n: Name) {
        self.bound.insert(n);
        if self.p.reps.is_empty() {
            return;
        }
        match self.p.reps.get(&n) {
            None => self.fail("AX-Rep-Known", format!("{n:?} has no representation")),
            Some(Rep::Unknown) => self.fail("AX-Rep-Known", format!("{n:?} is represented as unknown")),
            Some(_) => {}
        }
    }

    /// AX-Rep-Desc: in an environment that is not handed straight over, a
    /// name of a variable's representation has its descriptor beside it.
    fn described(&mut self, env: &[Name], what: &str) {
        for n in env {
            if let Some(Rep::Var(d)) = self.p.reps.get(n) {
                if *d != NO_DESC && !env.iter().any(|m| m.0 == *d) {
                    self.fail("AX-Rep-Desc", format!("{what}: {n:?} is of variable {d}, whose descriptor is not in the environment"));
                } else if *d == NO_DESC {
                    self.fail("AX-Rep-Desc", format!("{what}: {n:?} is of a variable nothing describes"));
                }
            }
        }
    }

    fn within(&mut self, xs: &[Name], env: &[Name], rule: &str, what: &str) {
        for x in xs {
            if !env.contains(x) {
                self.fail(rule, format!("{what} names {x:?}, which is not in the environment"));
            }
        }
    }

    /// AX-WF-Block: the parameters are the environment, each a name once.
    fn block(&mut self, b: &Block, what: &str) {
        let mut seen = HashSet::new();
        for x in &b.params {
            if !seen.insert(*x) {
                self.fail("AX-WF-Block", format!("{what}: {x:?} is a parameter twice"));
            }
            self.bind(*x);
        }
        if !is_transfer(&b.body) {
            self.described(&b.params, what);
        }
        self.stmt(&b.body, &b.params);
    }

    fn stmt(&mut self, s: &Statement, env: &[Name]) {
        match s {
            Statement::Mark(_, inner) => self.stmt(inner, env),
            Statement::Error(_) => {}
            Statement::Substitute(sel, b) => {
                self.within(sel, env, "AX-WF-Subst", "a substitute");
                if sel.len() != b.params.len() {
                    self.fail("AX-WF-Subst", format!("a substitute of {} names into {} parameters", sel.len(), b.params.len()));
                }
                self.block(b, "a substitute's block");
            }
            Statement::Jump(l) => match self.params.get(l) {
                None => self.fail("AX-WF-Jump", format!("a jump to {l:?}, which no definition is")),
                Some(&n) if n != env.len() => {
                    self.fail("AX-WF-Jump", format!("a jump to {l:?}, of {n} parameters, with {} in the environment", env.len()))
                }
                Some(_) => {}
            },
            Statement::Let { name, tag, ctor, fields, rest } => {
                self.within(fields, env, "AX-WF-Let", "a let");
                if let Some(t) = self.p.tags.get(ctor) {
                    if t != tag {
                        self.fail("AX-WF-Let", format!("{ctor} is tag {t}, and is built as {tag}"));
                    }
                }
                if env.contains(name) {
                    self.fail("AX-WF-Let", format!("a let binds {name:?}, which the environment has already"));
                }
                self.bind(*name);
                let env2 = cons(*name, env);
                self.described(&env2, "after a let");
                self.stmt(rest, &env2);
            }
            Statement::New { name, captures, methods, rest } => {
                self.within(captures, env, "AX-WF-New", "a new");
                for (i, m) in methods.iter().enumerate() {
                    if m.params.len() < captures.len() {
                        self.fail("AX-WF-New", format!("method #{i} has {} parameters for {} captures", m.params.len(), captures.len()));
                    }
                    self.block(m, &format!("method #{i}"));
                }
                if env.contains(name) {
                    self.fail("AX-WF-New", format!("a new binds {name:?}, which the environment has already"));
                }
                self.bind(*name);
                let env2 = cons(*name, env);
                self.described(&env2, "after a new");
                self.stmt(rest, &env2);
            }
            Statement::Switch { scrutinee, arms, default } => {
                self.within(&[*scrutinee], env, "AX-WF-Switch", "a switch");
                let mut tags = HashSet::new();
                for (t, b) in arms {
                    if !tags.insert(*t) {
                        self.fail("AX-WF-Switch", format!("two arms for tag {t}"));
                    }
                    if b.params.len() < env.len() {
                        self.fail("AX-WF-Switch", format!("the arm for tag {t} has {} parameters, fewer than the environment's {}", b.params.len(), env.len()));
                    }
                    self.block(b, &format!("the arm for tag {t}"));
                }
                if default.params.len() != env.len() {
                    self.fail("AX-WF-Switch", format!("the default has {} parameters, and the environment {}", default.params.len(), env.len()));
                }
                self.block(default, "a switch's default");
            }
            Statement::Invoke(f, _) => self.within(&[*f], env, "AX-WF-Invoke", "an invoke"),
            Statement::Extern { op, args, blocks } => {
                self.within(args, env, "AX-WF-Extern", "an extern");
                if let Some(n) = takes(op) {
                    if n != args.len() {
                        self.fail("AX-WF-Extern", format!("{op:?} takes {n} values, and is given {}", args.len()));
                    }
                }
                let (count, extra) = if op.is_branch() { (2, 0) } else { (1, 1) };
                if blocks.len() != count {
                    self.fail("AX-WF-Extern", format!("{op:?} has {} continuations, and takes {count}", blocks.len()));
                }
                for (i, b) in blocks.iter().enumerate() {
                    if b.params.len() != env.len() + extra {
                        self.fail(
                            "AX-WF-Extern",
                            format!("{op:?}'s continuation #{i} has {} parameters, for an environment of {} and {extra} results", b.params.len(), env.len()),
                        );
                    }
                    self.block(b, &format!("{op:?}'s continuation #{i}"));
                }
            }
        }
    }
}

fn cons(n: Name, env: &[Name]) -> Vec<Name> {
    let mut v = vec![n];
    v.extend_from_slice(env);
    v
}

/// §17.4: the rules program `p` breaks.
pub fn well_formed(p: &Program) -> Broken {
    let mut params = HashMap::new();
    let mut broken = Vec::new();
    for d in &p.defs {
        if params.insert(d.label, d.block.params.len()).is_some() {
            broken.push(format!("AX-WF-Prog: two definitions are labelled {:?}", d.label));
        }
    }
    match p.entry.and_then(|l| p.block(l)) {
        None if p.exports.is_empty() => broken.push("AX-WF-Prog: no entry, and no export".into()),
        Some(b) if b.params.len() != 1 => broken.push(format!("AX-WF-Prog: the entry takes {} parameters, not 1", b.params.len())),
        _ => {}
    }
    for x in &p.exports {
        if !params.contains_key(&x.label) {
            broken.push(format!("AX-WF-Prog: export {} is of {:?}, which no definition is", x.name, x.label));
        }
    }
    let mut wf = Wf { p, params, bound: HashSet::new(), broken, at: String::new() };
    for d in &p.defs {
        wf.at = format!("{} ({:?})", d.name, d.label);
        wf.block(&d.block, "its block");
    }
    // AX-Tab: the tables speak of names the program binds.
    for (set, which) in [(&p.frames, "frames"), (&p.returns, "returns"), (&p.continuations, "continuations")] {
        for n in set {
            if !wf.bound.contains(n) {
                wf.broken.push(format!("AX-Tab: {which} names {n:?}, which nothing binds"));
            }
        }
    }
    wf.broken
}

/// The names whose sharing and erasing count (§17.7.2): of a reference's
/// representation, a variable's, or none written.
fn counted(p: &Program, n: Name) -> bool {
    matches!(p.reps.get(&n), Some(Rep::Ref | Rep::Var(_)) | None)
}

/// What one path through a linear block owns and borrows (§17.7.3).
#[derive(Clone, Default)]
struct Own {
    /// Ω: each counted name owned, with how many references to it are owned.
    owned: HashMap<Name, usize>,
    /// B: the names that may be read without being owned.
    borrowed: HashSet<Name>,
    /// The names in scope at all, counted or not.
    scope: HashSet<Name>,
}

struct Lin<'p> {
    p: &'p Program,
    /// Each block's parameters, and whether each is borrowed (§17.7.4).
    flags: HashMap<Label, Vec<bool>>,
    broken: Broken,
    at: String,
}

impl Lin<'_> {
    fn fail(&mut self, rule: &str, why: String) {
        self.broken.push(format!("{rule}: in {}: {why}", self.at));
    }

    fn give(&self, o: &mut Own, n: Name) {
        o.scope.insert(n);
        if counted(self.p, n) {
            *o.owned.entry(n).or_insert(0) += 1;
        }
    }

    /// May `n` be read here?
    fn readable(&mut self, o: &Own, n: Name, rule: &str, what: &str) {
        if !o.scope.contains(&n) && !silo_llvm::linear::is_token(n) {
            self.fail(rule, format!("{what} reads {n:?}, which is not in scope"));
        } else if counted(self.p, n) && !o.owned.contains_key(&n) && !o.borrowed.contains(&n) {
            self.fail(rule, format!("{what} reads {n:?}, which is neither owned nor borrowed"));
        }
    }

    /// Consume one owned reference to `n`.
    fn take(&mut self, o: &mut Own, n: Name, rule: &str, what: &str) {
        if !counted(self.p, n) {
            if !o.scope.contains(&n) {
                self.fail(rule, format!("{what} consumes {n:?}, which is not in scope"));
            }
            return;
        }
        match o.owned.get_mut(&n) {
            Some(c) if *c > 1 => *c -= 1,
            Some(_) => {
                o.owned.remove(&n);
            }
            None if o.borrowed.contains(&n) => self.fail(rule, format!("{what} consumes {n:?}, which is borrowed and not shared first")),
            None => self.fail(rule, format!("{what} consumes {n:?}, which is not owned")),
        }
    }

    /// AX-L-End: nothing owned is left when control leaves.
    fn ends(&mut self, o: &Own, what: &str) {
        let mut left: Vec<String> = o.owned.iter().map(|(n, c)| format!("{n:?}×{c}")).collect();
        if !left.is_empty() {
            left.sort();
            self.fail("AX-L-End", format!("{what} leaves owned, and so never erased: {}", left.join(", ")));
        }
    }

    fn block(&mut self, b: &LBlock, mut o: Own, what: &str) {
        for (i, x) in b.params.iter().enumerate() {
            o.scope.insert(*x);
            if b.borrows(i) {
                o.borrowed.insert(*x);
            } else if counted(self.p, *x) {
                *o.owned.entry(*x).or_insert(0) += 1;
            }
        }
        self.l(&b.body, o, what);
    }

    fn l(&mut self, l: &L, mut o: Own, what: &str) {
        match l {
            L::Share(x, rest) => {
                self.readable(&o, *x, "AX-L-Share", "a share");
                if counted(self.p, *x) {
                    *o.owned.entry(*x).or_insert(0) += 1;
                }
                self.l(rest, o, what);
            }
            L::Erase(x, rest) => {
                self.take(&mut o, *x, "AX-L-Erase", "an erase");
                self.l(rest, o, what);
            }
            L::Rename(binds, rest) => {
                // At once, for every pair: each `to` is now what its `from`
                // was, owned as it was owned (one reference each, where a
                // name is renamed twice after a share), borrowed as it was
                // borrowed; and the `from`s are gone.
                let mut moved = Vec::new();
                for (to, from) in binds {
                    self.readable(&o, *from, "AX-L-Rename", "a rename");
                    if o.owned.contains_key(from) {
                        self.take(&mut o, *from, "AX-L-Rename", "a rename");
                        moved.push((*to, true, false));
                    } else {
                        moved.push((*to, false, o.borrowed.contains(from)));
                    }
                }
                for (_, from) in binds {
                    o.scope.remove(from);
                }
                for (to, owned, borrowed) in moved {
                    o.scope.insert(to);
                    if owned {
                        *o.owned.entry(to).or_insert(0) += 1;
                    }
                    if borrowed {
                        o.borrowed.insert(to);
                    }
                }
                self.l(rest, o, what);
            }
            L::Let { name, fields, reuse, rest, .. } => {
                for f in fields {
                    self.take(&mut o, *f, "AX-L-Let", "a let");
                }
                if let Some(t) = reuse {
                    self.take_token(&mut o, *t, "AX-L-Let");
                }
                self.give(&mut o, *name);
                self.l(rest, o, what);
            }
            L::Switch { scrutinee, arms, default, keep_default } => {
                self.readable(&o, *scrutinee, "AX-L-Switch", "a switch");
                let borrowed = !o.owned.contains_key(scrutinee) && counted(self.p, *scrutinee);
                for arm in arms {
                    let mut a = o.clone();
                    if arm.keep || borrowed {
                        if borrowed && !arm.keep {
                            self.fail("AX-L-Switch", format!("an arm consumes {scrutinee:?}, which is borrowed"));
                        }
                        for f in &arm.fields {
                            a.scope.insert(*f);
                            a.borrowed.insert(*f);
                        }
                    } else {
                        self.take(&mut a, *scrutinee, "AX-L-Switch", "an arm");
                        for f in &arm.fields {
                            self.give(&mut a, *f);
                        }
                    }
                    if let Some(t) = arm.reuse {
                        if arm.keep {
                            self.fail("AX-L-Switch", format!("an arm that keeps {scrutinee:?} binds a token"));
                        }
                        a.scope.insert(t);
                        *a.owned.entry(t).or_insert(0) += 1;
                    }
                    self.l(&arm.body, a, what);
                }
                let mut d = o;
                if !keep_default {
                    self.take(&mut d, *scrutinee, "AX-L-Switch", "a default");
                }
                self.l(default, d, what);
            }
            L::Clean(t, rest) => {
                self.take_token(&mut o, *t, "AX-L-Clean");
                self.l(rest, o, what);
            }
            L::DropReuse { name, token, rest, .. } => {
                self.take(&mut o, *name, "AX-L-DropReuse", "a drop-reuse");
                o.scope.insert(*token);
                *o.owned.entry(*token).or_insert(0) += 1;
                self.l(rest, o, what);
            }
            L::New { name, captures, methods, frame, rest } => {
                // AX-L-New: the captures move into the object -- but for what a
                // frame's method borrows (its flags), which stays where it is.
                let lent: Vec<bool> = match methods.first() {
                    Some(m) if *frame => (0..captures.len()).map(|i| m.borrows(i)).collect(),
                    _ => vec![false; captures.len()],
                };
                for (c, lend) in captures.iter().zip(&lent) {
                    if *lend {
                        self.readable(&o, *c, "AX-L-New", "a frame's loan");
                    } else {
                        self.take(&mut o, *c, "AX-L-New", "a new");
                    }
                }
                // A token may be carried into a frame's method (AX-L-Token).
                let tokens: Vec<Name> = o.owned.keys().copied().filter(|n| silo_llvm::linear::is_token(*n)).collect();
                for (i, m) in methods.iter().enumerate() {
                    let mut inner = Own::default();
                    if *frame {
                        for t in &tokens {
                            if free_in(&m.body, *t) {
                                inner.scope.insert(*t);
                                inner.owned.insert(*t, 1);
                            }
                        }
                    }
                    self.block(m, inner, &format!("{what}, method #{i} of {name:?}"));
                }
                if *frame {
                    for t in &tokens {
                        if methods.iter().any(|m| free_in(&m.body, *t)) {
                            o.owned.remove(t);
                        }
                    }
                }
                // A frame that borrows what the jump after reads keeps it
                // alive for it: borrowed from here on.
                for (c, lend) in captures.iter().zip(&lent) {
                    if !*lend && *frame && !o.owned.contains_key(c) {
                        o.borrowed.insert(*c);
                    }
                }
                self.give(&mut o, *name);
                self.l(rest, o, what);
            }
            L::Invoke { target, args, .. } => {
                self.take(&mut o, *target, "AX-L-Invoke", "an invoke");
                for a in args {
                    self.take(&mut o, *a, "AX-L-Invoke", "an invoke");
                }
                self.ends(&o, &format!("{what}: an invoke"));
            }
            L::Jump { label, args } => {
                let flags = self.flags.get(label).cloned();
                match &flags {
                    None => self.fail("AX-L-Jump", format!("a jump to {label:?}, which is not a block of the linear program")),
                    Some(f) if f.len() != args.len() => {
                        self.fail("AX-L-Jump", format!("a jump to {label:?} of {} parameters with {} arguments", f.len(), args.len()))
                    }
                    _ => {}
                }
                for (i, a) in args.iter().enumerate() {
                    let borrows = flags.as_ref().and_then(|f| f.get(i)).copied().unwrap_or(false);
                    if borrows {
                        self.readable(&o, *a, "AX-L-Jump", "a jump to a borrowing parameter");
                    } else {
                        self.take(&mut o, *a, "AX-L-Jump", "a jump");
                    }
                }
                self.ends(&o, &format!("{what}: a jump to {label:?}"));
            }
            L::Extern { op, args, blocks } => {
                for a in args {
                    self.readable(&o, *a, "AX-L-Extern", "a primitive");
                }
                if let Some(i) = silo_llvm::emit::consumes(op) {
                    if let Some(a) = args.get(i) {
                        self.take(&mut o, *a, "AX-L-Extern", "a primitive that consumes");
                    }
                }
                for (results, body) in blocks {
                    let mut b = o.clone();
                    for r in results {
                        self.give(&mut b, *r);
                    }
                    self.l(body, b, what);
                }
            }
            L::Error(_) => {}
        }
    }

    fn take_token(&mut self, o: &mut Own, t: Name, rule: &str) {
        if !silo_llvm::linear::is_token(t) {
            self.fail(rule, format!("{t:?} is used as a reuse token, and is not one"));
        }
        if o.owned.remove(&t).is_none() {
            self.fail(rule, format!("token {t:?} is used and is not held"));
        }
    }
}

/// Whether `n` is used in `l` (and not bound there first).
fn free_in(l: &L, n: Name) -> bool {
    silo_llvm::linear::free(l).contains(&n)
}

/// Every block `l` jumps to, its methods' included.
fn jumps(l: &L, out: &mut Vec<Label>) {
    match l {
        L::Share(_, r) | L::Erase(_, r) | L::Rename(_, r) | L::Clean(_, r) => jumps(r, out),
        L::Let { rest, .. } | L::DropReuse { rest, .. } => jumps(rest, out),
        L::Switch { arms, default, .. } => {
            for a in arms {
                jumps(&a.body, out);
            }
            jumps(default, out);
        }
        L::New { methods, rest, .. } => {
            for m in methods {
                jumps(&m.body, out);
            }
            jumps(rest, out);
        }
        L::Jump { label, .. } => out.push(*label),
        L::Extern { blocks, .. } => {
            for (_, b) in blocks {
                jumps(b, out);
            }
        }
        L::Invoke { .. } | L::Error(_) => {}
    }
}

/// §17.7: the rules Silo's linearization of `p`, `blocks`, breaks, in the
/// blocks that can run: `roots` (the entry, the exports) and what they jump
/// to (AX-L-Reach: a block nothing reaches is compiled and never entered).
pub fn linear(p: &Program, blocks: &[(usize, Label, LBlock)], roots: &[Label]) -> Broken {
    let flags = blocks.iter().map(|(_, l, b)| (*l, b.borrowed.clone())).collect();
    let at: HashMap<Label, usize> = blocks.iter().enumerate().map(|(k, (_, l, _))| (*l, k)).collect();
    let mut reached = HashSet::new();
    let mut todo: Vec<Label> = roots.to_vec();
    while let Some(l) = todo.pop() {
        if !reached.insert(l) {
            continue;
        }
        if let Some(&k) = at.get(&l) {
            jumps(&blocks[k].2.body, &mut todo);
        }
    }
    let mut lin = Lin { p, flags, broken: Vec::new(), at: String::new() };
    for (i, label, b) in blocks {
        if !reached.contains(label) {
            continue;
        }
        lin.at = format!("{} ({label:?})", p.defs[*i].name);
        lin.block(b, Own::default(), "its block");
    }
    lin.broken
}
