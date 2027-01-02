//! Verification conditions of the functions marked `@extract` and what they
//! call (docs/LOW.md, "Step 3, as begun").
//!
//! Each function's body is run symbolically, once, from its parameters as
//! unknowns of their types: a machine integer is a bit vector of its width,
//! a `Bool` a Boolean, and what the logic does not follow (a buffer's
//! contents, a call's result, data) a fresh unknown of its sort, about which
//! nothing is assumed. Along the way it keeps the *path*: each test passed to
//! get there (`case holds t of Just ..`, an `if`, a guard), and what an
//! operation that stops the program otherwise leaves true after it (a `read`
//! in bounds, a divisor not zero, a `malloc` not too big). At each operation
//! with an obligation, the obligation is written as the path implying it:
//!
//! - **bounds**: `read b i`, `write b i x`, and `index`, `update` (which a
//!   proof gives already), need `i < len`, `len` what the buffer's type says
//!   its length is;
//! - **overflow** (asked for, off by default, since Idyll's arithmetic
//!   wraps): `+`, `-` and `*` at a machine width, that the exact answer fits.
//!
//! A body has no loops in it: a loop is a function that calls itself, and a
//! call is a call. So what the function may assume on entry is what every
//! call of it establishes. There is no syntax for that yet (requires and
//! ensures are an open question), so it is inferred, as Houdini does: for a
//! function only the fragment calls (a recursive definition, not marked
//! `@extract`, named nowhere else in the program), the candidates are bounds
//! on its parameters (`p >= c` and `p <= c`, for the constants it is called
//! with, and `p <= q` between parameters of a type); each candidate no call
//! site establishes, assuming the caller's own, is dropped, until none is.
//! What is left holds at every entry, by induction on the calls made, and
//! each obligation is checked assuming it. Every other function assumes
//! nothing of its parameters but their types.

use crate::smt::{mask, BvCmp, BvOp, Sort, Term};
use idyllic_builtins::{Builtin, Native, NumOp, NumTy, Prim, Width};
use idyllic_typecheck::core::{Core, Head, Note, Place};
use idyllic_typecheck::typer::{Scope, Typer};
use idyllic_typecheck::value::Value;
use idyllic_typecheck::TypeCheckResult;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// What is generated, and how.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// whether `+`, `-` and `*` at machine widths are to be shown not to
    /// overflow
    pub overflow: bool,
}

/// A type the logic follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    Bool,
    Num(NumTy),
}

impl Ty {
    pub fn sort(self) -> Sort {
        match self {
            Ty::Bool => Sort::Bool,
            Ty::Num(n) => Sort::BitVec(bits(n)),
        }
    }

    pub fn signed(self) -> bool {
        matches!(self, Ty::Num(n) if signed(n))
    }
}

fn bits(n: NumTy) -> u32 {
    match n {
        NumTy::Word(w) => w.bits(),
        _ => 64,
    }
}

fn signed(n: NumTy) -> bool {
    match n {
        NumTy::Int => true,
        NumTy::Word(w) => w.signed(),
        _ => false,
    }
}

/// What an obligation is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// an index in bounds: the operation (`read`, `write`, `index`,
    /// `update`); for `index` and `update`, a proof was given too
    Bounds(&'static str),
    /// that `op` at `ty` does not overflow
    Overflow(&'static str, NumTy),
}

impl Kind {
    pub fn describe(&self) -> String {
        match self {
            Kind::Bounds(op @ ("index" | "update")) => format!("{op} in bounds (also given by its proof)"),
            Kind::Bounds(op) => format!("{op} in bounds"),
            Kind::Overflow(op, ty) => format!("{op} at {} does not overflow", ty.name()),
        }
    }
}

/// An unknown of the logic, as the program has it: its name there, and its
/// type.
#[derive(Clone, Debug)]
pub struct Unknown {
    pub smt: String,
    /// what the program calls it (a parameter, a `let`), or `None` for a
    /// value nothing names (a call's result)
    pub name: Option<String>,
    pub ty: Ty,
    /// whether it is a parameter of the function
    pub param: bool,
}

/// One obligation: `facts` (the path, and what the function may assume)
/// imply `goal`.
#[derive(Clone, Debug)]
pub struct Obligation {
    /// the function it is in, as its name reads
    pub function: String,
    pub kind: Kind,
    /// where it was written, if a file says
    pub place: Option<Rc<Place>>,
    pub path: Vec<Term>,
    pub goal: Term,
    /// which function it is in, by its place in [`Generated::functions`]
    pub at: usize,
}

/// A call of a function of the fragment: the callee's parameters given
/// these (`None` for one the logic does not follow).
#[derive(Clone, Debug)]
pub struct CallSite {
    pub caller: usize,
    pub callee: usize,
    pub path: Vec<Term>,
    pub args: Vec<Option<Term>>,
}

/// A function of the fragment, as it was walked.
#[derive(Clone, Debug)]
pub struct Function {
    pub name: String,
    pub unique: usize,
    /// its parameters, each the unknown it is, if the logic follows it
    pub params: Vec<Option<Unknown>>,
    /// whether something other than the fragment's calls may call it, so
    /// that it may assume nothing of its parameters: marked `@extract`, not
    /// a recursive definition, or named elsewhere than in a call walked
    pub open: bool,
}

/// What the walk made.
#[derive(Clone, Debug, Default)]
pub struct Generated {
    pub functions: Vec<Function>,
    pub obligations: Vec<Obligation>,
    pub calls: Vec<CallSite>,
    /// every unknown, by its name in the logic
    pub unknowns: HashMap<String, Unknown>,
    /// what the walk could not follow, said once each
    pub notes: Vec<String>,
}

/// The verification conditions of a checked and linked program's
/// `@extract` functions, and of what they call.
pub fn generate(tc: &mut TypeCheckResult, opts: &Options) -> Result<Generated, String> {
    if tc.extracts.is_empty() {
        return Err("nothing is marked @extract".into());
    }
    let solutions = tc.meta_solutions.clone();
    let program = tc.program.as_ref().map(|p| p.zonked(&solutions));
    let recs: HashMap<usize, (usize, Rc<Core>, String, bool)> =
        tc.rec_defs.iter().map(|d| (d.unique, (d.lvl, d.core.zonked(&solutions), d.name.clone(), d.local))).collect();
    let typer = &mut tc.typer;
    let mut scope = typer.scope();
    let base = Builtin::ALL.len() + Prim::ALL.len();
    let mut tops: Vec<(String, Rc<Core>)> = Vec::new();
    let mut levels = vec![scope.clone()];
    let mut c = program.clone();
    let mut rest = None;
    while let Some(p) = c.clone() {
        let Core::Let(x, rhs, body) = &*p else {
            rest = Some(p.clone());
            break;
        };
        if tops.len() >= tc.toplevel.len() {
            rest = Some(p.clone());
            break;
        }
        scope = typer.define(&scope, x, rhs);
        levels.push(scope.clone());
        tops.push((x.clone(), rhs.clone()));
        c = Some(body.clone());
    }
    let mut w = Walker {
        typer,
        symbols: &tc.symbols,
        natives: &tc.natives,
        toplevel: &tc.toplevel,
        recs: recs.clone(),
        tops: tops.clone(),
        levels,
        base,
        index: HashMap::new(),
        queue: Vec::new(),
        out: Generated::default(),
        opts: opts.clone(),
        fresh: 0,
        named: HashMap::new(),
    };
    let marked: HashSet<usize> = tc.extracts.iter().map(|(u, _)| *u).collect();
    // what a package depending on this one may call too; if that is not
    // known, anything may be
    let public: Option<HashSet<usize>> = tc.compiled.as_ref().map(|c| {
        c.names.exports.iter().filter(|e| e.3 == idyllic_ast::Visibility::Public).map(|e| e.2).collect()
    });
    for (u, _) in tc.extracts.clone() {
        w.function(u)?;
    }
    while let Some(k) = w.queue.pop() {
        w.body(k)?;
    }
    // which of them something else may call: those marked, those not
    // recursive definitions (which a variable names, and no count of
    // references below finds), and those named other than by the calls
    // walked, anywhere in the program
    let mut named_outside: HashMap<usize, usize> = HashMap::new();
    let inside: HashSet<usize> = w.out.functions.iter().map(|f| f.unique).collect();
    for (u, (_, core, _, _)) in &recs {
        if !inside.contains(u) {
            count_opaque(core, &mut named_outside);
        }
    }
    for (k, (_, rhs)) in tops.iter().enumerate() {
        let u = tc.toplevel[k];
        // (a recursive definition's own let, which names it, is no use of it)
        if inside.contains(&u) || matches!(&*strip(rhs), Core::Opaque(o, _) if *o == u) {
            continue;
        }
        count_opaque(rhs, &mut named_outside);
    }
    if let Some(r) = &rest {
        count_opaque(r, &mut named_outside);
    }
    let mut named_inside: HashMap<usize, usize> = HashMap::new();
    for f in &w.out.functions {
        if let Some((_, core, _, _)) = recs.get(&f.unique) {
            count_opaque(core, &mut named_inside);
        } else if let Some(k) = tc.toplevel.iter().position(|t| *t == f.unique) {
            count_opaque(&tops[k].1, &mut named_inside);
        }
    }
    let mut called: HashMap<usize, usize> = HashMap::new();
    for c in &w.out.calls {
        *called.entry(w.out.functions[c.callee].unique).or_default() += 1;
    }
    if public.is_none() {
        w.out.notes.push("what other packages may call is not known: every function assumes nothing of its parameters".into());
    }
    for f in &mut w.out.functions {
        let u = f.unique;
        let outside = named_outside.get(&u).copied().unwrap_or(0);
        let not_calls = named_inside.get(&u).copied().unwrap_or(0) != called.get(&u).copied().unwrap_or(0);
        let others = public.as_ref().is_none_or(|p| p.contains(&u));
        f.open = marked.contains(&u) || others || !recs.contains_key(&u) || outside > 0 || not_calls;
    }
    Ok(w.out)
}

fn strip(c: &Rc<Core>) -> Rc<Core> {
    let mut c = c.clone();
    while let Core::Runtime(_, inner) = &*c.clone() {
        c = inner.clone();
    }
    c
}

/// How often each recursive definition is named in `c`.
fn count_opaque(c: &Core, out: &mut HashMap<usize, usize>) {
    fn go(c: &Core, out: &mut HashMap<usize, usize>) {
        match c {
            Core::Opaque(u, _) => *out.entry(*u).or_default() += 1,
            Core::Pi { grade, in_type, dom, cod, .. } => {
                go(grade, out);
                go(in_type, out);
                go(dom, out);
                go(cod, out);
            }
            Core::Lam(_, b) | Core::Once(b) | Core::BoxIntro(b) | Core::Unbox(b) | Core::Runtime(_, b) => go(b, out),
            Core::App(f, a) | Core::BoxTy(f, a) | Core::GradeAdd(f, a) | Core::GradeMul(f, a) | Core::GradeRange(f, a) | Core::Comp(f, a) => {
                go(f, out);
                go(a, out);
            }
            Core::Let(_, r, b) => {
                go(r, out);
                go(b, out);
            }
            Core::Case(s, alts) => {
                go(s, out);
                for a in alts.iter() {
                    go(&a.body, out);
                }
            }
            Core::Row(es, vs) => es.iter().chain(vs.iter()).for_each(|e| go(e, out)),
            Core::Handle(b, r, clauses) => {
                go(b, out);
                go(r, out);
                for cl in clauses.iter() {
                    go(&cl.body, out);
                }
            }
            Core::Cocase(ms) => {
                for m in ms.iter() {
                    go(&m.body, out);
                }
            }
            Core::Proj(e, ..) => go(e, out),
            _ => {}
        }
    }
    go(c, out)
}

struct Walker<'a> {
    typer: &'a mut Typer,
    symbols: &'a HashMap<usize, (String, String)>,
    natives: &'a HashMap<usize, idyllic_typecheck::natives::NativeInfo>,
    toplevel: &'a [usize],
    recs: HashMap<usize, (usize, Rc<Core>, String, bool)>,
    tops: Vec<(String, Rc<Core>)>,
    levels: Vec<Scope>,
    base: usize,
    /// each function walked, by its unique: its place among them
    index: HashMap<usize, usize>,
    queue: Vec<usize>,
    out: Generated,
    opts: Options,
    fresh: usize,
    /// each function's body, under its parameters, and the scope there
    named: HashMap<usize, (Rc<Core>, Scope)>,
}

/// What a variable of the body is, to the logic.
#[derive(Clone, Debug)]
enum Sym {
    /// a value it follows
    Val(Term, Ty),
    /// what `holds t` gives: `Just` a proof exactly where `t`
    Holds(Term),
    Unit,
    /// anything else: a buffer, data, a type, a proof
    Other,
}

/// Where the walk of one body is.
struct Frame {
    at: usize,
    /// the level the body's parameters start at
    first: usize,
    env: Vec<Sym>,
    path: Vec<Term>,
    place: Option<Rc<Place>>,
    /// whether what is walked runs (not a type, nor a proof's argument)
    ghost: bool,
}

/// `c` with its applications taken apart: the head, and its arguments in
/// order, through notes on the way (a place, a type).
fn spine(c: &Rc<Core>) -> (Rc<Core>, Vec<Rc<Core>>, Option<Rc<Place>>) {
    let mut args = Vec::new();
    let mut c = c.clone();
    let mut place = None;
    loop {
        match &*c.clone() {
            Core::App(f, a) => {
                args.push(a.clone());
                c = f.clone();
            }
            Core::Runtime(Note::At(p), inner) => {
                place.get_or_insert_with(|| p.clone());
                c = inner.clone();
            }
            Core::Runtime(Note::Has(_), inner) => c = inner.clone(),
            _ => break,
        }
    }
    args.reverse();
    (c, args, place)
}

fn unerased(c: &Rc<Core>) -> &Rc<Core> {
    match &**c {
        Core::Runtime(Note::Erased, inner) => inner,
        _ => c,
    }
}

fn is_value_builtin(b: Builtin) -> bool {
    matches!(b, Builtin::Unit | Builtin::Bool | Builtin::Int | Builtin::Char | Builtin::Str) || b.number().is_some()
}

enum VarIs {
    Local(Sym),
    Top(usize),
    Other,
}

impl Walker<'_> {
    fn symbol(&self, u: usize) -> Option<(&str, &str)> {
        self.symbols.get(&u).map(|(p, path)| (p.as_str(), path.as_str()))
    }

    fn low(&self, u: usize) -> Option<&str> {
        match self.symbol(u) {
            Some(("Std", path)) => path.strip_prefix("Low.").map(|p| p.strip_prefix("Mem.").unwrap_or(p)),
            _ => None,
        }
    }

    fn name_of(&self, u: usize) -> String {
        match self.symbol(u) {
            Some((p, path)) if p == "Std" || p == "Prelude" => format!("{path} (in {p})"),
            Some((_, path)) => path.to_string(),
            None => self.recs.get(&u).map_or_else(|| format!("#{u}"), |r| r.2.clone()),
        }
    }

    fn note(&mut self, s: String) {
        if !self.out.notes.contains(&s) {
            self.out.notes.push(s);
        }
    }

    /// The type the logic follows a value of `ty` as, if any.
    fn ty(&mut self, s: &Scope, ty: &Rc<Value>) -> Option<Ty> {
        let v = self.typer.head_of(s, ty);
        match &*v {
            Value::LitTy(Builtin::Bool) => Some(Ty::Bool),
            Value::LitTy(b) => b.number().filter(|n| !n.is_float()).map(Ty::Num),
            Value::BoxTy(_, a) => self.ty(s, a),
            _ => None,
        }
    }

    fn is_unit(&mut self, s: &Scope, ty: &Rc<Value>) -> bool {
        matches!(&*self.typer.head_of(s, ty), Value::LitTy(Builtin::Unit))
    }

    fn fresh_unknown(&mut self, hint: &str, name: Option<String>, ty: Ty, param: bool, at: usize) -> Term {
        self.fresh += 1;
        let smt = format!("f{at}.{}.{}", clean(hint), self.fresh);
        self.out.unknowns.insert(smt.clone(), Unknown { smt: smt.clone(), name, ty, param });
        Term::var(smt, ty.sort())
    }

    /// The function `u`, walked (or to be): its place among them.
    fn function(&mut self, u: usize) -> Result<usize, String> {
        if let Some(k) = self.index.get(&u) {
            return Ok(*k);
        }
        let name = self.name_of(u);
        let (lvl, core) = if let Some((lvl, core, _, local)) = self.recs.get(&u).cloned() {
            if local {
                return Err(format!("{name} is defined inside another function: a closure, which is not in the fragment"));
            }
            (lvl, core)
        } else if let Some(k) = self.toplevel.iter().position(|t| *t == u) {
            (self.base + k, self.tops[k].1.clone())
        } else {
            return Err(format!("{name} is not a function of the program's"));
        };
        let Some(at) = lvl.checked_sub(self.base).and_then(|k| self.levels.get(k)).cloned() else {
            return Err(format!("{name} is where the verifier cannot place it"));
        };
        let ty = if self.recs.contains_key(&u) {
            let head = Rc::new(Core::Opaque(u, name.clone()));
            self.typer.type_of(&at, &head).ok_or_else(|| format!("{name}: its type is not known"))?
        } else {
            let k = lvl - self.base;
            let after = self.levels[k + 1].clone();
            self.typer.var_type(&after, lvl)
        };
        let k = self.out.functions.len();
        let mut s = at;
        let mut ty = ty;
        let mut c = core;
        let mut params = Vec::new();
        loop {
            let (x, inner) = match &*c {
                Core::Runtime(Note::Binds { .. } | Note::At(_), l) => match &**l {
                    Core::Lam(x, b) => (x.clone(), b.clone()),
                    Core::Runtime(Note::At(_), _) => {
                        c = l.clone();
                        continue;
                    }
                    _ => break,
                },
                Core::Lam(x, b) => (x.clone(), b.clone()),
                _ => break,
            };
            let Some((_, _zero, dom, cod)) = self.typer.arrow(&s, &ty) else {
                return Err(format!("{name}: it takes more than its type says"));
            };
            let kind = self.typer.is_kind(&dom) || matches!(&*self.typer.head_of(&s, &dom), Value::LitTy(b) if !is_value_builtin(*b));
            // (a length at grade 0 is nothing at run time, and still a value
            // to the logic)
            let p = if kind {
                None
            } else {
                self.ty(&s, &dom).map(|t| {
                    let Term::Const(smt, _) = self.fresh_unknown(&x, Some(x.clone()), t, true, k) else { unreachable!() };
                    Unknown { smt, name: Some(x.clone()), ty: t, param: true }
                })
            };
            params.push(p);
            s = self.typer.bind_value(&s, &x, &dom);
            ty = cod;
            c = inner;
        }
        self.out.functions.push(Function { name, unique: u, params, open: true });
        self.index.insert(u, k);
        self.named.insert(u, (c, s));
        self.queue.push(k);
        Ok(k)
    }

    fn body(&mut self, k: usize) -> Result<(), String> {
        let f = self.out.functions[k].clone();
        let (body, s) = self.named[&f.unique].clone();
        let env = f
            .params
            .iter()
            .map(|p| match p {
                Some(u) => Sym::Val(Term::var(u.smt.clone(), u.ty.sort()), u.ty),
                None => Sym::Other,
            })
            .collect::<Vec<_>>();
        let first = s.len() - f.params.len();
        let mut fr = Frame { at: k, first, env, path: Vec::new(), place: None, ghost: false };
        self.exec(&mut fr, &s, &body);
        Ok(())
    }

    fn var(&self, fr: &Frame, s: &Scope, i: usize) -> VarIs {
        let lvl = s.len() - 1 - i;
        if lvl >= fr.first {
            return VarIs::Local(fr.env.get(lvl - fr.first).cloned().unwrap_or(Sym::Other));
        }
        if lvl >= self.base {
            return VarIs::Top(lvl - self.base);
        }
        VarIs::Other
    }

    /// A fresh unknown for a value of `c`'s type: what the logic does not
    /// follow of it.
    fn unknown_of(&mut self, fr: &Frame, s: &Scope, c: &Rc<Core>, hint: &str, name: Option<String>) -> Sym {
        let Some(ty) = self.typer.type_of(s, c) else { return Sym::Other };
        if self.is_unit(s, &ty) {
            return Sym::Unit;
        }
        match self.ty(s, &ty) {
            Some(t) => Sym::Val(self.fresh_unknown(hint, name, t, false, fr.at), t),
            None => Sym::Other,
        }
    }

    fn obligation(&mut self, fr: &Frame, kind: Kind, place: Option<Rc<Place>>, goal: Term) {
        if fr.ghost {
            return;
        }
        let function = self.out.functions[fr.at].name.clone();
        self.out.obligations.push(Obligation { function, kind, place: place.or_else(|| fr.place.clone()), path: fr.path.clone(), goal, at: fr.at });
    }

    /// Walk `c`: what it is to the logic, its obligations and calls noted.
    fn exec(&mut self, fr: &mut Frame, s: &Scope, c: &Rc<Core>) -> Sym {
        match &**c {
            Core::Runtime(Note::At(p), inner) => {
                let was = fr.place.replace(p.clone());
                let r = self.exec(fr, s, inner);
                fr.place = was;
                r
            }
            Core::Runtime(Note::Erased, inner) => {
                let was = std::mem::replace(&mut fr.ghost, true);
                let r = self.exec(fr, s, inner);
                fr.ghost = was;
                r
            }
            Core::Runtime(_, inner) | Core::BoxIntro(inner) | Core::Unbox(inner) => self.exec(fr, s, inner),
            Core::Lit(l) => literal(l),
            Core::Let(x, rhs, body) => {
                let v = self.exec(fr, s, rhs);
                // a value nothing names takes the let's name, for a
                // counterexample
                if let Sym::Val(Term::Const(smt, _), _) = &v {
                    if let Some(u) = self.out.unknowns.get_mut(smt) {
                        if u.name.is_none() {
                            u.name = Some(x.clone());
                        }
                    }
                }
                let s2 = self.typer.define(s, x, rhs);
                fr.env.push(v);
                let r = self.exec(fr, &s2, body);
                fr.env.pop();
                r
            }
            Core::Case(scrut, alts) => self.case(fr, s, c, scrut, alts),
            Core::Var(i, _) => match self.var(fr, s, *i) {
                VarIs::Local(v) => v,
                VarIs::Top(_) => self.call(fr, s, c),
                VarIs::Other => self.unknown_of(fr, s, c, "v", None),
            },
            Core::App(..) | Core::Opaque(..) | Core::Prim(_) => self.call(fr, s, c),
            Core::Lam(..) => {
                self.note("a function made as a value (a closure) is not followed".into());
                Sym::Other
            }
            _ => Sym::Other,
        }
    }

    fn case(&mut self, fr: &mut Frame, s: &Scope, whole: &Rc<Core>, scrut: &Rc<Core>, alts: &Rc<Vec<idyllic_typecheck::core::CaseAlt>>) -> Sym {
        if alts.iter().all(|a| matches!(a.head, Head::Bool(_))) {
            let cond = match self.exec(fr, s, scrut) {
                Sym::Val(t, Ty::Bool) => t,
                _ => self.fresh_unknown("test", None, Ty::Bool, false, fr.at),
            };
            let mut results = Vec::new();
            for a in alts.iter() {
                let Head::Bool(v) = a.head else { continue };
                let sb = self.typer.bool_scope(s, scrut, v);
                let t = if v { cond.clone() } else { Term::not(cond.clone()) };
                // (what the branch finds holds in it, and not after it)
                let before = fr.path.len();
                fr.path.push(t);
                let r = self.exec(fr, &sb, &a.body);
                fr.path.truncate(before);
                results.push((v, r));
            }
            return self.join(fr, s, whole, &cond, results);
        }
        // `case holds t of { Just ok -> ..; Nothing -> .. }`
        let held = match &*strip(scrut) {
            Core::Var(i, _) => match self.var(fr, s, *i) {
                VarIs::Local(Sym::Holds(t)) => Some(t),
                _ => None,
            },
            _ => None,
        };
        let held = match held {
            Some(t) => Some(t),
            None => match self.exec(fr, s, scrut) {
                Sym::Holds(t) => Some(t),
                _ => None,
            },
        };
        let mut results = Vec::new();
        for a in alts.iter() {
            let inner = self.typer.alt_scope(s, scrut, a);
            let n = inner.len() - s.len();
            let which = match (&held, a.head) {
                (Some(_), Head::Con(u)) => match self.symbol(u) {
                    Some(("Prelude", "Maybe.Just")) => Some(true),
                    Some(("Prelude", "Maybe.Nothing")) => Some(false),
                    _ => None,
                },
                _ => None,
            };
            let before = fr.path.len();
            if let (Some(t), Some(v)) = (&held, which) {
                fr.path.push(if v { t.clone() } else { Term::not(t.clone()) });
            }
            for _ in 0..n {
                fr.env.push(Sym::Other);
            }
            let r = self.exec(fr, &inner, &a.body);
            for _ in 0..n {
                fr.env.pop();
            }
            fr.path.truncate(before);
            if let Some(v) = which {
                results.push((v, r));
            }
        }
        match held {
            Some(t) if results.len() == 2 => self.join(fr, s, whole, &t, results),
            _ => self.unknown_of(fr, s, whole, "case", None),
        }
    }

    /// What a test's two branches give, as one: `ite`, where both give a
    /// value of one type.
    fn join(&mut self, fr: &Frame, s: &Scope, whole: &Rc<Core>, cond: &Term, results: Vec<(bool, Sym)>) -> Sym {
        let get = |v: bool| results.iter().find(|(w, _)| *w == v).map(|(_, r)| r.clone());
        match (get(true), get(false)) {
            (Some(Sym::Val(a, t)), Some(Sym::Val(b, u))) if t == u => Sym::Val(Term::ite(cond.clone(), a, b), t),
            (Some(r), None) | (None, Some(r)) => r,
            (Some(Sym::Unit), Some(Sym::Unit)) => Sym::Unit,
            _ => self.unknown_of(fr, s, whole, "case", None),
        }
    }

    fn head_unique(&self, fr: &Frame, s: &Scope, head: &Rc<Core>) -> Option<usize> {
        match &**head {
            Core::Opaque(u, _) => Some(*u),
            Core::Var(i, _) => match self.var(fr, s, *i) {
                VarIs::Top(k) => Some(self.toplevel[k]),
                _ => None,
            },
            _ => None,
        }
    }

    /// The values of `args`, walked in order.
    fn values(&mut self, fr: &mut Frame, s: &Scope, args: &[Rc<Core>]) -> Vec<Sym> {
        args.iter().map(|a| self.exec(fr, s, a)).collect()
    }

    fn call(&mut self, fr: &mut Frame, s: &Scope, c: &Rc<Core>) -> Sym {
        let (head, args, place) = spine(c);
        let place = place.or_else(|| fr.place.clone());
        match &*head {
            Core::Prim(p) => return self.prim(fr, s, c, *p, &args, place),
            Core::Var(i, _) => {
                if let VarIs::Local(_) = self.var(fr, s, *i) {
                    self.note("a function given as a value (a closure) is not followed".into());
                    let _ = self.values(fr, s, &args);
                    return self.unknown_of(fr, s, c, "r", None);
                }
            }
            _ => {}
        }
        let Some(u) = self.head_unique(fr, s, &head) else {
            let _ = self.values(fr, s, &args);
            return self.unknown_of(fr, s, c, "r", None);
        };
        if let Some(n) = self.natives.get(&u).cloned() {
            if let Native::Num(op, ty) = n.native {
                if args.len() == n.params + op.arity() {
                    let vals = self.values(fr, s, &args[n.params..]);
                    return self.num(fr, s, c, op, ty, &vals, place);
                }
            }
            let _ = self.values(fr, s, &args);
            return self.unknown_of(fr, s, c, "r", None);
        }
        if let Some(name) = self.low(u).map(str::to_string) {
            if let Some(r) = self.low_op(fr, s, c, &name, &args, place.clone()) {
                return r;
            }
        }
        match self.symbol(u) {
            Some(("Prelude", "holds")) if args.len() == 1 => {
                return match self.exec(fr, s, &args[0]) {
                    Sym::Val(t, Ty::Bool) => Sym::Holds(t),
                    _ => Sym::Holds(self.fresh_unknown("test", None, Ty::Bool, false, fr.at)),
                };
            }
            Some(("Prelude", "otherwise")) if args.is_empty() => return Sym::Val(Term::True, Ty::Bool),
            Some(("Prelude", "not")) if args.len() == 1 => {
                if let Sym::Val(t, Ty::Bool) = self.exec(fr, s, &args[0]) {
                    return Sym::Val(Term::not(t), Ty::Bool);
                }
                return self.unknown_of(fr, s, c, "r", None);
            }
            _ => {}
        }
        if let Some(r) = self.method(fr, s, c, u, &args, place.clone()) {
            return r;
        }
        self.user_call(fr, s, c, u, &args)
    }

    /// A call of a function of the program's: noted, for what its callee
    /// may assume; its result an unknown.
    fn user_call(&mut self, fr: &mut Frame, s: &Scope, c: &Rc<Core>, u: usize, args: &[Rc<Core>]) -> Sym {
        let vals = self.values(fr, s, args);
        if fr.ghost {
            return self.unknown_of(fr, s, c, "r", None);
        }
        let callee = match self.function(u) {
            Ok(k) => k,
            Err(why) => {
                self.note(why);
                return self.unknown_of(fr, s, c, "r", None);
            }
        };
        let n = self.out.functions[callee].params.len();
        if vals.len() == n {
            let args = vals
                .into_iter()
                .map(|v| match v {
                    Sym::Val(t, _) => Some(t),
                    _ => None,
                })
                .collect();
            self.out.calls.push(CallSite { caller: fr.at, callee, path: fr.path.clone(), args });
        }
        let hint = self.out.functions[callee].name.clone();
        self.unknown_of(fr, s, c, &hint, None)
    }

    fn prim(&mut self, fr: &mut Frame, s: &Scope, c: &Rc<Core>, p: Prim, args: &[Rc<Core>], place: Option<Rc<Place>>) -> Sym {
        let op = match p {
            Prim::IntAdd => NumOp::Add,
            Prim::IntSub => NumOp::Sub,
            Prim::IntMul => NumOp::Mul,
            Prim::IntDiv => NumOp::Div,
            Prim::IntMod => NumOp::Mod,
            Prim::IntLt => NumOp::Lt,
            Prim::IntEq => NumOp::Eq,
            Prim::StrAppend => {
                let _ = self.values(fr, s, args);
                return Sym::Other;
            }
        };
        let vals = self.values(fr, s, args);
        if vals.len() != 2 {
            return Sym::Other;
        }
        self.num(fr, s, c, op, NumTy::Int, &vals, place)
    }

    /// `op` at `ty`, on `vals`.
    #[allow(clippy::too_many_arguments)]
    fn num(&mut self, fr: &mut Frame, s: &Scope, c: &Rc<Core>, op: NumOp, ty: NumTy, vals: &[Sym], place: Option<Rc<Place>>) -> Sym {
        if ty.is_float() {
            return self.unknown_of(fr, s, c, "r", None);
        }
        let w = bits(ty);
        let sg = signed(ty);
        let me = Ty::Num(ty);
        let term = |i: usize| match vals.get(i) {
            Some(Sym::Val(t, _)) => Some(t.clone()),
            _ => None,
        };
        let (Some(a), b) = (term(0), term(1)) else { return self.unknown_of(fr, s, c, "r", None) };
        let bin = |op: BvOp, b: Option<Term>| b.map(|b| Sym::Val(Term::bv_bin(op, a.clone(), b), me));
        let r = match op {
            NumOp::Add | NumOp::Sub | NumOp::Mul => {
                let Some(b) = b.clone() else { return self.unknown_of(fr, s, c, "r", None) };
                let (bop, name) = match op {
                    NumOp::Add => (BvOp::Add, "+"),
                    NumOp::Sub => (BvOp::Sub, "-"),
                    _ => (BvOp::Mul, "*"),
                };
                if self.opts.overflow {
                    let goal = no_overflow(bop, w, sg, &a, &b);
                    self.obligation(fr, Kind::Overflow(name, ty), place, goal);
                }
                Some(Sym::Val(Term::bv_bin(bop, a.clone(), b), me))
            }
            NumOp::Div | NumOp::Mod => {
                let Some(b) = b.clone() else { return self.unknown_of(fr, s, c, "r", None) };
                let bop = match (op, sg) {
                    (NumOp::Div, false) => BvOp::Udiv,
                    (NumOp::Div, true) => BvOp::Sdiv,
                    (_, false) => BvOp::Urem,
                    (_, true) => BvOp::Srem,
                };
                // past a division by zero the program has stopped
                if !fr.ghost {
                    fr.path.push(Term::not(Term::eq(b.clone(), Term::bv(w, 0))));
                }
                Some(Sym::Val(Term::bv_bin(bop, a.clone(), b), me))
            }
            NumOp::Eq => b.map(|b| Sym::Val(Term::eq(a.clone(), b), Ty::Bool)),
            NumOp::Lt => b.map(|b| Sym::Val(Term::bv_cmp(if sg { BvCmp::Slt } else { BvCmp::Ult }, a.clone(), b), Ty::Bool)),
            NumOp::ToInt => Some(Sym::Val(resize(&a, w, sg, 64), Ty::Num(NumTy::Int))),
            NumOp::FromInt => Some(Sym::Val(resize(&a, 64, true, w), me)),
            NumOp::BitAnd => bin(BvOp::And, b),
            NumOp::BitOr => bin(BvOp::Or, b),
            NumOp::BitXor => bin(BvOp::Xor, b),
            NumOp::BitNot => Some(Sym::Val(Term::BvNot(Box::new(a.clone())), me)),
            NumOp::Shl | NumOp::Shr | NumOp::Ushr => b.and_then(|b| {
                // the amount, an Int, taken modulo the width
                let Ok(Sort::BitVec(bw)) = b.sort() else { return None };
                let amount = Term::bv_bin(BvOp::And, resize(&b, bw, false, w), Term::bv(w, u128::from(w - 1)));
                let bop = match op {
                    NumOp::Shl => BvOp::Shl,
                    NumOp::Shr if sg => BvOp::Ashr,
                    _ => BvOp::Lshr,
                };
                Some(Sym::Val(Term::bv_bin(bop, a.clone(), amount), me))
            }),
            _ => None,
        };
        r.unwrap_or_else(|| self.unknown_of(fr, s, c, "r", None))
    }

    /// A trait's method at a machine integer type (or `Bool`'s `==`), or a
    /// conversion between them. `None` if `u` is none.
    fn method(&mut self, fr: &mut Frame, s: &Scope, c: &Rc<Core>, u: usize, args: &[Rc<Core>], place: Option<Rc<Place>>) -> Option<Sym> {
        let (package, path) = self.symbol(u).map(|(p, q)| (p.to_string(), q.to_string()))?;
        let name = match package.as_str() {
            "Prelude" => path.as_str(),
            "Std" => path.strip_prefix("Num.Bits.")?,
            _ => return None,
        };
        let to = |n: &str| -> Option<NumTy> {
            let t = n.strip_prefix("to")?;
            if t == "Int64" || t == "Int" {
                return Some(NumTy::Int);
            }
            Width::ALL.into_iter().find(|w| w.name() == t).map(NumTy::Word)
        };
        let ops: &[(&str, NumOp, usize)] = &[
            ("==", NumOp::Eq, 2),
            ("<", NumOp::Lt, 2),
            ("+", NumOp::Add, 2),
            ("-", NumOp::Sub, 2),
            ("*", NumOp::Mul, 2),
            ("/", NumOp::Div, 2),
            ("%", NumOp::Mod, 2),
            ("fromInt", NumOp::FromInt, 1),
            ("bitAnd", NumOp::BitAnd, 2),
            ("bitOr", NumOp::BitOr, 2),
            ("bitXor", NumOp::BitXor, 2),
            ("bitNot", NumOp::BitNot, 1),
            ("shl", NumOp::Shl, 2),
            ("shr", NumOp::Shr, 2),
            ("ushr", NumOp::Ushr, 2),
        ];
        let compare = ["!=", ">", "<=", ">="];
        let known = ops.iter().any(|(n, _, _)| *n == name) || compare.contains(&name) || name == "toInt" || to(name).is_some();
        if !known || args.len() < 2 {
            return None;
        }
        self.typer.type_of(s, unerased(&args[0])).filter(|t| self.typer.is_kind(t))?;
        let v = self.typer.eval_type(s, unerased(&args[0]));
        let ty = self.ty(s, &v)?;
        let rest = &args[2..];
        let vals = self.values(fr, s, rest);
        let Ty::Num(n) = ty else {
            // Bool's == and !=
            return match (name, vals.as_slice()) {
                ("==", [Sym::Val(a, _), Sym::Val(b, _)]) => Some(Sym::Val(Term::eq(a.clone(), b.clone()), Ty::Bool)),
                ("!=", [Sym::Val(a, _), Sym::Val(b, _)]) => Some(Sym::Val(Term::not(Term::eq(a.clone(), b.clone())), Ty::Bool)),
                _ => Some(self.unknown_of(fr, s, c, "r", None)),
            };
        };
        if let Some((_, op, arity)) = ops.iter().find(|(o, _, _)| *o == name) {
            if vals.len() != *arity {
                return Some(self.unknown_of(fr, s, c, "r", None));
            }
            return Some(self.num(fr, s, c, *op, n, &vals, place));
        }
        let w = bits(n);
        let sg = signed(n);
        let (a, b) = match vals.as_slice() {
            [Sym::Val(a, _)] => (a.clone(), None),
            [Sym::Val(a, _), Sym::Val(b, _)] => (a.clone(), Some(b.clone())),
            _ => return Some(self.unknown_of(fr, s, c, "r", None)),
        };
        let lt = |x: Term, y: Term| Term::bv_cmp(if sg { BvCmp::Slt } else { BvCmp::Ult }, x, y);
        let le = |x: Term, y: Term| Term::bv_cmp(if sg { BvCmp::Sle } else { BvCmp::Ule }, x, y);
        Some(match (name, b) {
            ("!=", Some(b)) => Sym::Val(Term::not(Term::eq(a, b)), Ty::Bool),
            (">", Some(b)) => Sym::Val(lt(b, a), Ty::Bool),
            ("<=", Some(b)) => Sym::Val(le(a, b), Ty::Bool),
            (">=", Some(b)) => Sym::Val(le(b, a), Ty::Bool),
            ("toInt", None) => Sym::Val(resize(&a, w, sg, 64), Ty::Num(NumTy::Int)),
            (t, None) if to(t).is_some() => {
                let target = to(t).expect("a conversion");
                Sym::Val(resize(&a, w, sg, bits(target)), Ty::Num(target))
            }
            _ => self.unknown_of(fr, s, c, "r", None),
        })
    }

    /// One of `Std.Low`'s operations. `None` if it is a function to walk as
    /// any other.
    fn low_op(&mut self, fr: &mut Frame, s: &Scope, c: &Rc<Core>, name: &str, args: &[Rc<Core>], place: Option<Rc<Place>>) -> Option<Sym> {
        let u32t = Ty::Num(NumTy::Word(Width::U32));
        match name {
            // read {a} {len} dict b i, write .. b i x, index .. b i ok,
            // update .. b i ok x
            "index" | "update" | "read" | "write" => {
                let proved = name == "index" || name == "update";
                let writes = name == "update" || name == "write";
                if args.len() != 5 + usize::from(proved) + usize::from(writes) {
                    return None;
                }
                let len = self.ghost(fr, s, unerased(&args[1]));
                let _ = self.exec(fr, s, &args[3]);
                let i = self.exec(fr, s, &args[4]);
                if writes {
                    let _ = self.exec(fr, s, &args[5 + usize::from(proved)]);
                }
                let term = |v: Sym, me: &mut Self, hint: &str| match v {
                    Sym::Val(t, _) => t,
                    _ => me.fresh_unknown(hint, None, u32t, false, fr.at),
                };
                let len = term(len, self, "len");
                let i = term(i, self, "i");
                let goal = Term::bv_cmp(BvCmp::Ult, i, len);
                let kind = match name {
                    "index" => "index",
                    "update" => "update",
                    "read" => "read",
                    _ => "write",
                };
                self.obligation(fr, Kind::Bounds(kind), place, goal.clone());
                // past an index out of bounds, the program has stopped (and
                // a proved one was never out)
                if !fr.ghost {
                    fr.path.push(goal);
                }
                Some(if writes { Sym::Unit } else { self.unknown_of(fr, s, c, "x", None) })
            }
            "length" if args.len() == 3 => Some(self.ghost(fr, s, unerased(&args[1]))),
            "malloc" | "alloca" if args.len() == 4 => {
                let _ = self.exec(fr, s, &args[2]);
                if let Sym::Val(n, _) = self.exec(fr, s, &args[3]) {
                    // past a buffer too big, the program has stopped
                    if !fr.ghost {
                        fr.path.push(Term::bv_cmp(BvCmp::Ule, n, Term::bv(32, 1 << 24)));
                    }
                }
                Some(Sym::Other)
            }
            "free" if args.len() == 3 => {
                let _ = self.exec(fr, s, &args[2]);
                Some(Sym::Unit)
            }
            "pushFrame" | "popFrame" => Some(Sym::Unit),
            "withFrame" => {
                let body = args.last()?;
                let lam = match &**body {
                    Core::Runtime(Note::Binds { .. }, l) => l,
                    _ => body,
                };
                let Core::Lam(x, inner) = &**lam else { return None };
                let s2 = self.typer.bind_value(s, x, &Rc::new(Value::LitTy(Builtin::Unit)));
                fr.env.push(Sym::Unit);
                let r = self.exec(fr, &s2, inner);
                fr.env.pop();
                Some(r)
            }
            _ => None,
        }
    }

    /// What `c` is, walked as a ghost: a length, a proof's argument,
    /// nothing at run time.
    fn ghost(&mut self, fr: &mut Frame, s: &Scope, c: &Rc<Core>) -> Sym {
        let was = std::mem::replace(&mut fr.ghost, true);
        let r = self.exec(fr, s, c);
        fr.ghost = was;
        r
    }
}

/// `x`, `from` bits wide (signed or not), as `to` bits: its low bits, or
/// extended.
fn resize(x: &Term, from: u32, signed: bool, to: u32) -> Term {
    match from.cmp(&to) {
        std::cmp::Ordering::Equal => x.clone(),
        std::cmp::Ordering::Greater => Term::extract(to - 1, 0, x.clone()),
        std::cmp::Ordering::Less if signed => Term::sext(to - from, x.clone()),
        std::cmp::Ordering::Less => Term::zext(to - from, x.clone()),
    }
}

/// That `a op b`, `w` bits wide, is the exact answer: computed wider, it is
/// the same.
fn no_overflow(op: BvOp, w: u32, signed: bool, a: &Term, b: &Term) -> Term {
    let by = if op == BvOp::Mul { w } else { 1 };
    let ext = |t: &Term| if signed { Term::sext(by, t.clone()) } else { Term::zext(by, t.clone()) };
    let wide = Term::bv_bin(op, ext(a), ext(b));
    let narrow = Term::bv_bin(op, a.clone(), b.clone());
    Term::eq(ext(&narrow), wide)
}

fn literal(l: &idyllic_ast::Lit) -> Sym {
    use idyllic_ast::Lit;
    match l {
        Lit::Unit => Sym::Unit,
        Lit::Bool(b) => Sym::Val(Term::bool(*b), Ty::Bool),
        Lit::Int(n) => Sym::Val(Term::bv(64, *n as u64 as u128), Ty::Num(NumTy::Int)),
        Lit::Word(w, bits) => Sym::Val(Term::bv(w.bits(), u128::from(*bits) & mask(w.bits())), Ty::Num(NumTy::Word(*w))),
        _ => Sym::Other,
    }
}

fn clean(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    if t.is_empty() {
        "v".into()
    } else {
        t
    }
}
