//! A checker of the Cut the lowering makes: that whatever is passed is held
//! as what takes it says it is.
//!
//! Cut is typed by representations (`docs/CUT.md`), and a program where an
//! `i64` is given to a `str` is no program: the runtimes take it at its word,
//! and answer wrongly or crash.  The Cut back end refuses a word given to `any`
//! where it sees one, and checks nothing else.  This looks at every call, jump,
//! constructor, `case`, primitive and performed operation, with the
//! descriptors a call passes put for the representation variables they are
//! for.
//!
//! What a closure takes is not written where it is applied (`apply(x; k)` of
//! a `ptr`): which may be there [`crate::flow`] works out. What an array or a
//! data type's own parameter holds is for [`crate::run`], which does the same
//! as a program runs.
//!
//! # What refuses a program, and what only the tests ask
//!
//! [`check`] is for the tests, over every program of the corpora: it finds
//! what may be wrong, and three of the things it goes by may say so of Cut
//! that is right.
//!
//! - [`crate::flow`] knows every function ever put in a field, and not which
//!   is there at one call. In `f (Just g) = g 1`, where `f` is only given
//!   `Nothing` and another function has a `Just` of one that takes a string,
//!   the call in `f` never happens, and nothing it could be given fits.
//! - What a `def` gives is found the same way, from each of its ways of giving
//!   something. `mk RI = 3; mk r = abort ".."` at an `RS` is to give a string,
//!   and all that is seen to be given is a number.
//! - How a value at a representation variable is held is said by a descriptor,
//!   and is an `i64` as much as that one says. A value at `'a` given where an
//!   `i64` is wanted is right if `a` is an `Int` there, which the lowering
//!   knows and Cut does not say, but that it binds the value again.
//!
//! So a build goes by [`certain`], which asks none of these. What is left of
//! its rules can be wrong of no Cut that would run rightly where it is
//! reached:
//!
//! - *A name is bound, and as many things are given as are taken.* The
//!   runtimes have nothing to run otherwise.
//! - *A value is given where one like it is wanted*: the argument of a `def`,
//!   a primitive, an operation or a constructor, a variable bound, a field
//!   matched out, what a continuation in the same `def` is given. Both sides
//!   are written there, and are said of this one value: not of what may come
//!   from elsewhere. Each is asked only where both are of one kind that is
//!   known (`i64`, `str`, `any` ..), a `def`'s own variables being what the
//!   descriptors of this very call say, where those are written out. The two
//!   are then held in different ways, whatever the program does: a word taken
//!   for an address, or the other way. What is one way and the other at once,
//!   a pointer and `any`, or `()`, which nothing looks at, is let be (see
//!   [`goes`]).
//! - *Two fields of one representation variable are alike*, the same, of one
//!   constructor of one value.
//!
//! None of these depends on whether the place is reached: in one that is not,
//! the lowering has still said two things of one value, and types that cannot
//! both be (`Int` and `String`) are refused by the checker before that.
//!
//! # Bound again
//!
//! A value bound again, `<x | μ̃ y: i64. ..>` with `x: 'a`, is how the
//! lowering says it knows more here of what `'a` is (the alternative where
//! `b` is `True`, for the `Of b`): so that alone may change how a value is
//! said to be held, and only from or to a representation variable.

use super::*;
use std::collections::HashMap;

/// What may be wrong with `p`: nothing, for what the lowering makes, but for
/// a function that is called nowhere the program gets to (see the module's
/// docs). For the tests.
pub fn check(p: &Program) -> Vec<String> {
    let mut wrong = each_place(p);
    wrong.extend(crate::flow::check(p));
    wrong
}

/// The same, by looking at each place by itself, and not at where functions
/// go.
pub fn each_place(p: &Program) -> Vec<String> {
    looked_at(p, false)
}

/// What is certainly wrong with `p`, so that it is not to be run: see the
/// module's docs for why none of it is ever wrong of a program that is right.
pub fn certain(p: &Program) -> Vec<String> {
    looked_at(p, true)
}

fn looked_at(p: &Program, certain: bool) -> Vec<String> {
    let mut c = Checker {
        certain,
        defs: p.defs.iter().map(|d| (&d.symbol, d)).collect(),
        vals: p.vals.iter().map(|v| (&v.symbol, &v.rep)).collect(),
        ctors: p.datas.iter().flat_map(|d| d.ctors.iter().map(|(k, fields)| (d.symbol.child(k), fields.as_slice()))).collect(),
        ops: p.effects.iter().flat_map(|e| e.ops.iter().map(|o| (e.symbol.child(&o.name), o))).collect(),
        gives: HashMap::new(),
        errors: Vec::new(),
        at: None,
        descs: HashMap::new(),
    };
    // what each `def` gives its continuation, first: a jump is checked
    // against it
    for d in &p.defs {
        let mut flows = Vec::new();
        c.enter(d);
        let mut env = Scope::of(d);
        env.conts.insert(d.conts[0].clone(), Dest::Result);
        c.quiet(|c| c.statement(&d.body, &mut env, &mut flows));
        c.gives.insert(&d.symbol, flows);
    }
    for d in &p.defs {
        c.enter(d);
        let mut env = Scope::of(d);
        // (the entry's is what is printed)
        let dest = match (p.entry.as_ref() == Some(&d.symbol), p.answer) {
            (true, Answer::Str) => Dest::Known(Rep::Str),
            _ => Dest::Result,
        };
        env.conts.insert(d.conts[0].clone(), dest);
        c.statement(&d.body, &mut env, &mut Vec::new());
    }
    for v in &p.vals {
        c.at = Some(v.symbol.clone());
        c.descs.clear();
        let mut env = Scope { halt: Some(v.rep.clone()), ..Scope::default() };
        c.statement(&v.body, &mut env, &mut Vec::new());
    }
    c.errors
}

/// Where a continuation takes what it is given.
#[derive(Clone)]
enum Dest {
    /// a binder of this representation
    Known(Rep),
    /// the result of the `def` being looked at
    Result,
    /// somewhere not seen from here: what a method gives back
    Elsewhere,
}

/// What a `def` gives its continuation: something held so, or whatever
/// another gives, its representation variables being these.
#[derive(Clone, Debug)]
enum Flow {
    Rep(Rep),
    /// a pointer, made where it is given: no variable
    Made(Rep),
    Of(Symbol, HashMap<String, Rep>),
    /// something not seen from here: what a closure gives back
    Unseen,
}

#[derive(Clone, Default)]
struct Scope {
    vars: HashMap<String, Rep>,
    conts: HashMap<String, Dest>,
    halt: Option<Rep>,
}

impl Scope {
    fn of(d: &Def) -> Scope {
        Scope { vars: d.params.iter().map(|b| (b.name.clone(), b.rep.clone())).collect(), ..Scope::default() }
    }

    /// `f`, with `vars` and `conts` bound as well: each put in place, and
    /// what it hid put back once `f` is done.  The scope is not copied for
    /// it: binders nest as deep as a list literal is long, `μ̃ x.` in `μ̃ y.`
    /// for each element, and a copy at each made checking one quadratic.
    fn within<R>(&mut self, vars: Vec<(String, Rep)>, conts: Vec<(String, Dest)>, f: impl FnOnce(&mut Scope) -> R) -> R {
        let vars: Vec<(String, Option<Rep>)> = vars.into_iter().map(|(x, r)| (x.clone(), self.vars.insert(x, r))).collect();
        let conts: Vec<(String, Option<Dest>)> = conts.into_iter().map(|(k, d)| (k.clone(), self.conts.insert(k, d))).collect();
        let out = f(self);
        for (x, hid) in vars.into_iter().rev() {
            match hid {
                Some(r) => _ = self.vars.insert(x, r),
                None => _ = self.vars.remove(&x),
            }
        }
        for (k, hid) in conts.into_iter().rev() {
            match hid {
                Some(d) => _ = self.conts.insert(k, d),
                None => _ = self.conts.remove(&k),
            }
        }
        out
    }

    /// `f`, with `binders` bound as well.
    fn with<R>(&mut self, binders: &[Binder], f: impl FnOnce(&mut Scope) -> R) -> R {
        self.within(binders.iter().map(|b| (b.name.clone(), b.rep.clone())).collect(), Vec::new(), f)
    }

    /// `f`, with the continuation `k` taking what it is given as `to` says.
    fn jumping<R>(&mut self, k: &str, to: Dest, f: impl FnOnce(&mut Scope) -> R) -> R {
        self.within(Vec::new(), vec![(k.into(), to)], f)
    }
}

struct Checker<'p> {
    /// whether only what is certainly wrong is to be said
    certain: bool,
    defs: HashMap<&'p Symbol, &'p Def>,
    vals: HashMap<&'p Symbol, &'p Rep>,
    ctors: HashMap<Symbol, &'p [Rep]>,
    ops: HashMap<Symbol, &'p OpDecl>,
    gives: HashMap<&'p Symbol, Vec<Flow>>,
    errors: Vec<String>,
    at: Option<Symbol>,
    /// the representation variable each descriptor variable is for
    descs: HashMap<String, String>,
}

/// A representation that nothing here says, told by the descriptor in the
/// variable `d`: the same as another told by the same one, and no other.
fn told_by(d: &str) -> Rep {
    Rep::Var(format!("={d}"))
}

/// How a value is, for one not seen to be held any way: a jump's whose
/// result is not known.
type Held = Option<Rep>;

impl<'p> Checker<'p> {
    fn enter(&mut self, d: &Def) {
        self.at = Some(d.symbol.clone());
        self.descs = d.rep_vars.iter().map(|(a, d)| (d.clone(), a.clone())).collect();
    }

    fn quiet(&mut self, f: impl FnOnce(&mut Self)) {
        let before = self.errors.len();
        f(self);
        self.errors.truncate(before);
    }

    fn wrong(&mut self, what: String) {
        let at = self.at.as_ref().map_or(String::new(), |s| format!("in {s}: "));
        let said = format!("{at}{what}");
        if !self.errors.contains(&said) {
            self.errors.push(said);
        }
    }

    /// Whether it may be that a value held one way is held the other: not
    /// known, of one at a representation variable (see [`certain`]).
    fn may_be(&self, a: &Rep, b: &Rep) -> bool {
        self.certain && (matches!(a, Rep::Var(_)) || matches!(b, Rep::Var(_)))
    }

    /// The representation a descriptor says.
    fn described(&self, p: &Producer) -> Option<Rep> {
        match p {
            Producer::Desc(r) => Some(r.clone()),
            Producer::Var(d) => Some(self.descs.get(d).map_or_else(|| told_by(d), |a| Rep::Var(a.clone()))),
            _ => None,
        }
    }

    /// How the value `p` makes is held.
    fn producer(&mut self, p: &Producer, env: &mut Scope) -> Held {
        Some(match p {
            Producer::Var(x) => match env.vars.get(x) {
                Some(r) => r.clone(),
                None => {
                    self.wrong(format!("`{x}` is not bound"));
                    return None;
                }
            },
            Producer::Val(s) => match (self.vals.get(s), self.ctors.get(s).copied()) {
                (Some(r), _) => (*r).clone(),
                (None, Some(fields)) => {
                    if !fields.is_empty() {
                        self.wrong(format!("{s} is given nothing, and takes {}", fields.len()));
                    }
                    Rep::Ptr
                }
                (None, None) => {
                    self.wrong(format!("{s} is no value of the program's"));
                    return None;
                }
            },
            Producer::Int(_) => Rep::I64,
            Producer::Float(_) => Rep::F64,
            Producer::Str(_) => Rep::Str,
            Producer::Char(_) => Rep::Char,
            Producer::Bool(_) => Rep::Bool,
            Producer::Unit => Rep::Unit,
            Producer::Desc(_) => Rep::Desc,
            Producer::Con(k, args) => {
                let Some(fields) = self.ctors.get(k).copied() else {
                    self.wrong(format!("{k} is no constructor of the program's"));
                    return Some(Rep::Ptr);
                };
                if fields.len() != args.len() {
                    self.wrong(format!("{k} takes {}, and is given {}", fields.len(), args.len()));
                }
                // (a data type's parameter is whatever is put there, the
                // same wherever it is)
                let mut own: HashMap<&String, Rep> = HashMap::new();
                for (i, (a, want)) in args.iter().zip(fields).enumerate() {
                    let held = self.producer(a, env);
                    let what = format!("the field {i} of {k}");
                    match (want, held) {
                        (Rep::Var(v), Some(held)) if !matches!(a, Producer::Unit) => match own.get(v) {
                            Some(was) if !same_kind(was, &held) && !self.may_be(was, &held) => self.wrong(format!("{what} is `{held}`, and another of the same is `{was}`")),
                            _ => _ = own.insert(v, held),
                        },
                        (Rep::Var(_), _) => {}
                        (want, held) => self.fits(a, held, want, &what),
                    }
                }
                Rep::Ptr
            }
            Producer::Tuple(items) | Producer::Array(items) => {
                items.iter().for_each(|i| _ = self.producer(i, env));
                Rep::Ptr
            }
            Producer::Mu(..) => {
                self.wrong("a computation is where a value is wanted".into());
                return None;
            }
            Producer::Cocase(methods) => {
                for m in methods {
                    let vars = m.params.iter().map(|b| (b.name.clone(), b.rep.clone())).collect();
                    let conts = m.conts.iter().map(|k| (k.clone(), Dest::Elsewhere)).collect();
                    env.within(vars, conts, |env| self.statement(&m.body, env, &mut Vec::new()));
                }
                Rep::Ptr
            }
        })
    }

    /// Whether a value of `p`'s, held as `held`, may be given where `want`
    /// is.
    fn fits(&mut self, p: &Producer, held: Held, want: &Rep, what: &str) {
        let Some(held) = held else { return };
        self.seen_as_any(Some(p), Some(&held), want, what);
        if matches!(p, Producer::Unit) || goes(&held, want) || self.may_be(&held, want) {
            return;
        }
        self.wrong(format!("{what} is `{want}`, and is given `{held}`"));
    }

    /// A variable that is a pointer or a string, or (`p` being `None`) what a
    /// call gives that is one, given as `any` as it is. It may be a word in a
    /// copy the back end makes, where it is not reached, and then it is
    /// refused: so it goes by a call of `#any` (see `Lower::kept`).
    fn seen_as_any(&mut self, p: Option<&Producer>, held: Option<&Rep>, want: &Rep, what: &str) {
        let seen = !self.certain && *want == Rep::Any && matches!(held, Some(Rep::Ptr | Rep::Str)) && matches!(p, None | Some(Producer::Var(_)));
        if seen && !self.at.as_ref().is_some_and(keeps) {
            self.wrong(format!("{what} is `any`, and is given what may be a word where it is not reached"));
        }
    }

    /// The values `args` given to `params`: what each representation
    /// variable of theirs is, by the descriptors among them.
    fn given(&mut self, to: &str, args: &[Producer], params: &[Binder], rep_vars: &[(String, String)], env: &mut Scope) -> HashMap<String, Rep> {
        if args.len() != params.len() {
            self.wrong(format!("{to} takes {}, and is given {}", params.len(), args.len()));
        }
        let mut is = HashMap::new();
        for (a, d) in rep_vars {
            let at = params.iter().position(|b| b.name == *d);
            match at.and_then(|i| args.get(i)).and_then(|p| self.described(p)) {
                Some(r) => _ = is.insert(a.clone(), r),
                None if self.certain => {}
                None => self.wrong(format!("{to} is given no descriptor for '{a}")),
            }
        }
        for (a, b) in args.iter().zip(params) {
            let held = self.producer(a, env);
            let want = put(&b.rep, &is);
            self.fits(a, held, &want, &format!("`{}` of {to}", b.name));
        }
        is
    }

    /// A value held as `held` given to `k`.
    fn give(&mut self, p: Option<&Producer>, held: Held, k: &Consumer, env: &mut Scope, flows: &mut Vec<Flow>) {
        let unit = matches!(p, Some(Producer::Unit));
        if let (Some(p), Consumer::MuTilde(Binder { rep, .. }, _)) = (p, k) {
            self.seen_as_any(Some(p), held.as_ref(), rep, "what is bound");
        }
        if let (Some(p), Consumer::Var(j)) = (p, k) {
            if let Some(Dest::Known(want)) = env.conts.get(j).cloned() {
                self.seen_as_any(Some(p), held.as_ref(), &want, &format!("what `{j}` takes"));
            }
        }
        let check = |this: &mut Self, want: &Rep, what: &str| match (&held, unit) {
            (Some(held), false) if !goes(held, want) && !this.may_be(held, want) => this.wrong(format!("{what} is `{want}`, and is given `{held}`")),
            _ => {}
        };
        match k {
            Consumer::Var(k) => match env.conts.get(k) {
                // (one at a representation variable may be given what that
                // is known to be in the alternative it comes from)
                // (another variable, where the two were found to be one)
                Some(Dest::Known(want)) if matches!((want, &held), (Rep::Var(_), Some(h)) if *h != Rep::Any) => {}
                Some(Dest::Known(want)) => check(self, want, &format!("what `{k}` takes")),
                Some(Dest::Result) => {
                    let made = !matches!(p, None | Some(Producer::Var(_)));
                    let held = if unit { Some(Rep::Unit) } else { held.clone() };
                    flows.extend(held.map(|r| if made { Flow::Made(r) } else { Flow::Rep(r) }));
                }
                Some(Dest::Elsewhere) => {}
                // (a resumption is held, and so is a continuation never)
                None => self.wrong(format!("the continuation `{k}` is not bound")),
            },
            Consumer::Halt => {
                if let Some(want) = &env.halt {
                    check(self, want, "the value");
                }
            }
            Consumer::MuTilde(x, s) => {
                // (a variable bound again as what it is known to be here)
                let again = matches!((p, &held), (Some(Producer::Var(_)), Some(held)) if matches!(held, Rep::Var(_)) || matches!(x.rep, Rep::Var(_)));
                let opened = held == Some(Rep::Any) && x.rep != Rep::Any && !alike(&Rep::Any, &x.rep);
                if !again || opened && !matches!(x.rep, Rep::Var(_)) {
                    check(self, &x.rep, &format!("`{}`", x.name));
                }
                env.with(std::slice::from_ref(x), |env| self.statement(s, env, flows));
            }
            Consumer::Case(arms) => {
                check(self, &Rep::Ptr, "what is matched on");
                for arm in arms {
                    if let Some(k) = &arm.ctor {
                        match self.ctors.get(k).copied() {
                            None => self.wrong(format!("{k} is no constructor of the program's")),
                            Some(fields) if fields.len() != arm.fields.len() => {
                                self.wrong(format!("{k} has {} fields, and {} are bound", fields.len(), arm.fields.len()));
                            }
                            Some(fields) => {
                                let mut own: HashMap<&String, &Rep> = HashMap::new();
                                for (b, has) in arm.fields.iter().zip(fields) {
                                    match has {
                                        Rep::Var(v) => {
                                            if own.insert(v, &b.rep).is_some_and(|was| !same_kind(was, &b.rep) && !self.may_be(was, &b.rep)) {
                                                self.wrong(format!("`{}` of {k} is `{}`, and another of the same is not", b.name, b.rep));
                                            }
                                        }
                                        has if *has == b.rep || alike(has, &b.rep) || self.may_be(has, &b.rep) => {}
                                        has => self.wrong(format!("`{}` of {k} is `{}`, and the field is `{has}`", b.name, b.rep)),
                                    }
                                }
                            }
                        }
                    }
                    env.with(&arm.fields, |env| self.statement(&arm.body, env, flows));
                }
            }
            Consumer::Method(_, args, conts) => {
                check(self, &Rep::Ptr, "what is called");
                args.iter().for_each(|a| _ = self.producer(a, env));
                // (what it gives back, its own code says: see `crate::run`)
                for k in conts {
                    if matches!(k, Consumer::Var(j) if matches!(env.conts.get(j), Some(Dest::Result))) {
                        flows.push(Flow::Unseen);
                    }
                    self.give(None, None, k, env, flows);
                }
            }
        }
    }

    /// What `f` gives its continuation, its variables being `is`: each way
    /// seen, through what it ends by calling (`None` for one not seen).
    fn results(&self, f: &Symbol, is: &HashMap<String, Rep>, seen: &mut Vec<(Symbol, HashMap<String, Rep>)>) -> Vec<(Held, bool)> {
        let this = (f.clone(), is.clone());
        if seen.contains(&this) {
            return Vec::new();
        }
        seen.push(this);
        let mut out = Vec::new();
        for flow in self.gives.get(f).into_iter().flatten() {
            match flow {
                Flow::Rep(r) => out.push((Some(put(r, is)), false)),
                Flow::Made(r) => out.push((Some(put(r, is)), true)),
                Flow::Unseen => out.push((None, false)),
                Flow::Of(g, theirs) => {
                    let theirs = theirs.iter().map(|(a, r)| (a.clone(), put(r, is))).collect();
                    out.extend(self.results(g, &theirs, seen));
                }
            }
        }
        out
    }

    fn statement(&mut self, s: &Statement, env: &mut Scope, flows: &mut Vec<Flow>) {
        match s {
            Statement::At(_, s) => self.statement(s, env, flows),
            Statement::Cut(Producer::Mu(k, body), c) => {
                // where what it gives goes: straight to the one that binds it
                let dest = match c {
                    Consumer::MuTilde(x, _) => Dest::Known(x.rep.clone()),
                    Consumer::Case(_) | Consumer::Method(..) => Dest::Known(Rep::Ptr),
                    Consumer::Halt => env.halt.clone().map_or(Dest::Elsewhere, Dest::Known),
                    Consumer::Var(j) => env.conts.get(j).cloned().unwrap_or(Dest::Elsewhere),
                };
                env.jumping(k, dest, |env| self.statement(body, env, flows));
                self.give(None, None, c, env, flows);
            }
            Statement::Cut(p, c) => {
                let held = self.producer(p, env);
                self.give(Some(p), held, c, env, flows);
            }
            Statement::Let(x, p, body) => {
                let held = self.producer(p, env);
                self.fits(p, held, &x.rep, &format!("`{}`", x.name));
                env.with(std::slice::from_ref(x), |env| self.statement(body, env, flows));
            }
            Statement::Call(f, args, conts) => {
                let Some(d) = self.defs.get(f).copied() else {
                    self.wrong(format!("{f} is not a definition of the program's"));
                    return;
                };
                let is = self.given(&f.to_string(), args, &d.params, &d.rep_vars, env);
                for k in conts {
                    if matches!(k, Consumer::Var(j) if matches!(env.conts.get(j), Some(Dest::Result))) {
                        flows.push(Flow::Of(f.clone(), is.clone()));
                        continue;
                    }
                    let gives = self.results(f, &is, &mut Vec::new());
                    let as_any = gives.iter().find(|(r, made)| !made && matches!(r, Some(Rep::Ptr | Rep::Str)));
                    let as_any = as_any.and_then(|(r, _)| r.clone()).filter(|_| !keeps(f));
                    let gives: Vec<Held> = gives.into_iter().map(|(r, _)| r).collect();
                    // (what it gives may differ from one alternative of it to
                    // another, as `pick : (b : Bool) -> Of b`'s does: one of
                    // them is what is wanted, or what that is is worked out
                    // as the program runs)
                    let wants = match k {
                        Consumer::MuTilde(x, _) => Some(x.rep.clone()),
                        Consumer::Var(j) => match env.conts.get(j) {
                            Some(Dest::Known(r)) => Some(r.clone()),
                            _ => None,
                        },
                        _ => None,
                    };
                    if let Some(w) = &wants {
                        self.seen_as_any(None, as_any.as_ref(), w, &format!("what takes what {f} gives"));
                    }
                    let fits = |r: &Rep, w: &Rep| r == w || alike(r, w) || matches!(r, Rep::Var(_));
                    let held = match &wants {
                        Some(Rep::Var(_)) | None => None,
                        // (which of its ways is the one taken is not known)
                        _ if self.certain => None,
                        Some(_) if gives.contains(&None) => None,
                        Some(w) => {
                            // (`()` is what is erased, too: no sign of another)
                            let mut seen = gives.iter().flatten();
                            let first = seen.clone().find(|r| **r != Rep::Unit).or(seen.clone().next());
                            seen.find(|r| fits(r, w)).or(first).filter(|r| !matches!(r, Rep::Var(_))).cloned()
                        }
                    };
                    self.give(None, held, k, env, flows);
                }
            }
            Statement::Prim(op, args, conts) => {
                let held: Vec<Held> = args.iter().map(|a| self.producer(a, env)).collect();
                // (a test given where to go either way gives neither anything)
                let gives = self.prim(op, args, &held).map(|r| if conts.len() > 1 { Rep::Unit } else { r });
                if gives.is_none() && conts.iter().any(|k| matches!(k, Consumer::Var(j) if matches!(env.conts.get(j), Some(Dest::Result)))) {
                    flows.push(Flow::Unseen);
                }
                conts.iter().for_each(|k| self.give(None, gives.clone(), k, env, flows));
            }
            Statement::Perform(op, args, k) => {
                let Some(o) = self.ops.get(op).copied() else {
                    self.wrong(format!("{op} is no operation of the program's"));
                    return;
                };
                if o.params.len() != args.len() {
                    self.wrong(format!("{op} takes {}, and is given {}", o.params.len(), args.len()));
                }
                for (i, (a, want)) in args.iter().zip(&o.params).enumerate() {
                    let held = self.producer(a, env);
                    self.fits(a, held, want, &format!("the argument {i} of {op}"));
                }
                self.give(None, Some(o.result.clone()), k, env, flows);
            }
            Statement::Handle(h) => {
                let dest = match &h.cont {
                    Consumer::MuTilde(x, _) => Dest::Known(x.rep.clone()),
                    Consumer::Case(_) | Consumer::Method(..) => Dest::Known(Rep::Ptr),
                    Consumer::Halt => env.halt.clone().map_or(Dest::Elsewhere, Dest::Known),
                    Consumer::Var(j) => env.conts.get(j).cloned().unwrap_or(Dest::Elsewhere),
                };
                for c in &h.clauses {
                    match self.ops.get(&c.op).copied() {
                        None => self.wrong(format!("{} is no operation of the program's", c.op)),
                        Some(o) => {
                            if o.params.len() != c.params.len() {
                                self.wrong(format!("{} takes {}, and its clause {}", c.op, o.params.len(), c.params.len()));
                            }
                            for (b, has) in c.params.iter().zip(&o.params) {
                                // (an erased one is `()` to both)
                                if *has != b.rep && b.rep != Rep::Unit && !alike(has, &b.rep) && !self.may_be(has, &b.rep) {
                                    self.wrong(format!("`{}` of {} is `{}`, and is given `{has}`", b.name, c.op, b.rep));
                                }
                            }
                        }
                    }
                    let vars = c.params.iter().map(|b| (b.name.clone(), b.rep.clone())).chain([(c.resumption.clone(), Rep::Ptr)]).collect();
                    env.within(vars, vec![(c.cont.clone(), dest.clone())], |env| self.statement(&c.body, env, flows));
                }
                let (x, k, s) = &h.ret;
                env.within(vec![(x.name.clone(), x.rep.clone())], vec![(k.clone(), dest)], |env| self.statement(s, env, flows));
                env.jumping(&h.body_cont, Dest::Known(x.rep.clone()), |env| self.statement(&h.body, env, flows));
                self.give(None, None, &h.cont, env, flows);
            }
            Statement::Error(_) => {}
        }
    }

    /// What a primitive of these gives, where that does not depend on what
    /// is stored in something.
    fn prim(&mut self, op: &str, args: &[Producer], held: &[Held]) -> Held {
        let at = |i: usize| held.get(i).cloned().flatten();
        let mut want = |i: usize, r: Rep| {
            if let (Some(p), Some(h)) = (args.get(i), held.get(i)) {
                self.fits(p, h.clone(), &r, &format!("the argument {i} of `{op}`"));
            }
        };
        Some(match op {
            "if" => {
                want(0, Rep::Bool);
                Rep::Unit
            }
            "add" | "sub" | "mul" | "div" | "mod" | "bitAnd" | "bitOr" | "bitXor" | "addF" | "subF" | "mulF" | "divF" => {
                // (a big integer, a `ptr`, may meet an `i64` beside it: see
                // `lower::nats`)
                if let (Some(a), Some(b)) = (at(0), at(1)) {
                    if !(a == Rep::Ptr && b == Rep::I64) {
                        want(1, a);
                    }
                }
                return at(0);
            }
            "toBig" => {
                want(0, Rep::I64);
                Rep::Ptr
            }
            "bitNot" | "shl" | "shr" | "ushr" => return at(0),
            "eq" | "lt" | "ltF" => {
                if let (Some(a), b) = (at(0), at(1)) {
                    if !(a == Rep::Ptr && b == Some(Rep::I64)) {
                        want(1, a);
                    }
                }
                Rep::Bool
            }
            "toInt" | "floor" | "popCount" | "hash" => Rep::I64,
            "charCode" => {
                want(0, Rep::Char);
                Rep::I64
            }
            "toFloat" => Rep::F64,
            "toFloat32" => Rep::F32,
            "display" | "bytesToString" | "bytesToHex" => Rep::Str,
            "concatStrings" | "charsToString" => {
                want(0, Rep::Ptr);
                Rep::Str
            }
            "stringByteLength" => {
                want(0, Rep::Str);
                Rep::I64
            }
            "stringCompare" | "stringIndexOf" => {
                want(0, Rep::Str);
                want(1, Rep::Str);
                Rep::I64
            }
            "stringSlice" => {
                want(0, Rep::Str);
                want(1, Rep::I64);
                want(2, Rep::I64);
                Rep::Str
            }
            "stringToChars" | "stringToBytes" | "bytesFromHex" => {
                want(0, Rep::Str);
                Rep::Ptr
            }
            "arrayLen" => {
                want(0, Rep::Ptr);
                Rep::I64
            }
            "arraySet" | "arrayPush" | "arrayPop" | "arraySlice" | "arrayConcat" => {
                want(0, Rep::Ptr);
                Rep::Ptr
            }
            _ => return None,
        })
    }
}

/// Whether `f` is one that gives what it is given as `any` (see
/// `Lower::keeper`).
fn keeps(f: &Symbol) -> bool {
    f.package == "Prelude" && f.path.first().is_some_and(|s| s == "#any")
}

/// `r`, with each representation variable what `is` says it is.
fn put(r: &Rep, is: &HashMap<String, Rep>) -> Rep {
    match r {
        Rep::Var(a) => is.get(a).cloned().unwrap_or_else(|| r.clone()),
        r => r.clone(),
    }
}

/// Whether two fields of one representation variable may be these: the same,
/// or both `any`, whose words are in boxes, or `()`, which nothing looks at.
fn same_kind(a: &Rep, b: &Rep) -> bool {
    let pointer = |r: &Rep| matches!(r, Rep::Any | Rep::Ptr | Rep::Str);
    a == b || pointer(a) && pointer(b) || *a == Rep::Unit && pointer(b) || pointer(a) && *b == Rep::Unit
}

/// Whether a value held as `held` may go where `want` is. What is erased is
/// `()` to whatever takes it; and the one value of `Unit`, which nothing
/// looks at, may be held as `any`, in a box or not, where what is of its type
/// may be a pointer elsewhere: `Vect n a`, `()` or a pair. A type is nothing
/// either, where a function generic in what it is given is given one.
pub(crate) fn goes(held: &Rep, want: &Rep) -> bool {
    held == want || *held == Rep::Unit || alike(held, want) || *want == Rep::Unit && (*held == Rep::Desc || alike(held, &Rep::Any))
}

/// Whether one may be given for the other as it is: a pointer or a string is
/// `any` as it is, and what is `any` one of those where it is known to be.
fn alike(a: &Rep, b: &Rep) -> bool {
    let pointer = |r: &Rep| matches!(r, Rep::Any | Rep::Ptr | Rep::Str);
    (*a == Rep::Any && pointer(b)) || (*b == Rep::Any && pointer(a))
}
