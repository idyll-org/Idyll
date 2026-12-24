//! Termination checking, and what it buys: recursive definitions that
//! compute in types.
//!
//! A recursive definition is an opaque constant while its group is being
//! checked, as it always used to be.  Once the group is checked, its
//! elaborated case trees are examined, as Agda does, with the size-change
//! principle of Lee, Jones & Ben-Amram: each recursive call is summarised
//! by how its arguments relate to the caller's parameters — *smaller* (a
//! variable some split took out of the parameter), *the same*, or *unknown*
//! — and a group terminates if every way round a loop of calls, composed
//! with itself until nothing new appears, makes some parameter smaller.
//! That covers structural recursion on any argument, mutual recursion, and
//! lexicographic orders like Ackermann's.
//!
//! A recursion on an `Int` has no constructor to take apart, so it is seen
//! to end by a measure instead, where a test bounds it: each `Int` parameter
//! `n` has three, each a parameter of its own to the size-change test (see
//! [`Slot`]). Counting down, `f (n - 1)` under a test that `n` is above a
//! number (`if n <= 0 then .. else`, `| n > 0`) makes `n` smaller; counting
//! up, `f (i + 1)` under a test that `i` is below a number, or below another
//! parameter `n` passed on as it is (`if i < n then`), makes `n - i` smaller.
//! Up and down are measures apart: a loop that counts down and then up
//! again does not end. `f 0 = ..; f n = f (n - 1)` is not seen to end, as it
//! does not for a negative `n`.
//!
//! An `Int` wraps: one past the largest is the smallest. So a step counts
//! only where it cannot go past the end before the test stops it. Counting
//! down by `k` under a test that `n` is above `c`, `c` (or `c + 1`, where
//! the test is strict) less `k` must be an `Int`; counting up to a number,
//! the same the other way. Counting up to another parameter, which may be
//! the largest `Int`, the step must be `1` and the test strict, `i < n`:
//! `i + 2` from the largest less one, or `i + 1` from the largest where
//! `i <= n`, goes round.
//!
//! A definition by copatterns, or one that builds a `cocase`, need not end
//! at all: it must be *productive*, each observation of what it gives
//! answered in finitely many steps (docs/CODATA.md, Phase C). So each
//! definition has one more slot, how many more times what it gives is
//! observed, which a call made under a destructor that does not observe it,
//! `(nats n).Tail = nats (n + 1)`, makes smaller, and one observed as often
//! as it is under destructors, `bad.Head = bad.Head`, leaves the same (see
//! [`Walk::credit`]). A loop each of whose ways round makes that smaller is
//! productive, and one that mixes it with arguments getting smaller is too.
//!
//! The composed calls could be as many as there are summaries, so few are
//! kept ([`terminates`]). What an argument is says which of the caller's
//! parameters it came from, and there is one at most, so a summary is a
//! source for each of the callee's parameters, and one composes with another
//! in a step for each. Only a parameter that can go round a loop of calls
//! smaller than it came counts. And of two ways from one definition to
//! another, one that says less of every parameter is the only one looked at:
//! whatever ends with it does with the other.
//!
//! A group that terminates becomes **transparent**: its members unfold when
//! applied to enough arguments, so `S n + m` computes to `S (n + m)` inside a
//! type.  They unfold only when that makes progress — when the case tree
//! can choose its way down to a right-hand side.  A call whose case tree is
//! stuck on a variable stays a call, `n + m`, rather than becoming the
//! stuck `case` it would unfold to, which conversion checking could not see
//! the end of.
//!
//! A group's calls are looked for in its bodies normal, with metavariables
//! solved and definitions put in place, so that a call made through a local
//! function, or through one given to another, is seen.  Not all the way
//! normal, though.  A recursive definition already seen to end is not
//! unfolded there given data made of literals alone ([`Checker::judging`]):
//! nothing it computes from that can be a call, and what it computes may be
//! a picture, worked out a pixel at a time.  And a definition put in place
//! shares what it is given, which a few of them one inside another would
//! copy exponentially many times ([`Checker::quote_shared`]); and one
//! called in more than one place with arguments made the same way, `h1 x +
//! h1 (x + 1)` in each of a chain of them, is evaluated once for each
//! ([`Checker::consing`]), not once for each way down the chain.
//!
//! A group that does not terminate stays opaque, and nothing is reported:
//! it still runs, it just cannot compute in a type.  (Divergence as an
//! effect, phase 2 of the roadmap, is what will give that a name.)  Only
//! top-level groups are made transparent: one nested under a binder is
//! identified by its binding site, so its instances could not be told apart.

use super::core::{CaseAlt, Core, Head, Lvl};
use super::instances::{Around, Made, Methods};
use super::value::{Elim, Env, Spine, Value};
use super::{BinderInfo, Checker, Ctx};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// A recursive definition that may unfold.
#[derive(Clone)]
pub(super) struct Unfold {
    /// the environment it was defined in
    env: Env,
    /// how many arguments it takes before it can compute
    arity: usize,
    /// its body under those arguments' lambdas: the case tree
    body: Rc<Core>,
    /// only where a `case` waits on it: an instance, which a projection of
    /// one of its fields looks into (`Elem (List Int)` is `Int`), but which
    /// a type otherwise shows by its name
    pub(super) on_case: bool,
}

impl Unfold {
    /// How many arguments it takes, its case tree under them, and whether
    /// it unfolds only where a `case` waits on it.
    pub(super) fn shape(&self) -> (usize, &Rc<Core>, bool) {
        (self.arity, &self.body, self.on_case)
    }

    /// One another package compiled: its case tree is closed, so it needs no
    /// environment.
    pub(super) fn closed(arity: usize, body: Rc<Core>, on_case: bool) -> Unfold {
        Unfold { env: Env::empty(), arity, body, on_case }
    }

    /// The case tree, under its parameters, closed for another package to
    /// unfold: as it was written, `solutions` in the place of its
    /// metavariables and constants in the place of the top-level definitions
    /// there.  Not what it computes to: it unfolds itself now, and one that
    /// is no `case` at its head, `f x = 1 + (case x of N a b -> f a; ..)`,
    /// would do so for ever.
    pub(super) fn export(&self, chk: &Checker, ctx: &Ctx, solutions: &[Option<Rc<Core>>]) -> (usize, Rc<Core>) {
        let top = self.env.len();
        (self.arity, chk.close_at(ctx, top + self.arity, top, &self.body.zonked(solutions)))
    }
}

thread_local! {
    /// What has been found to be data, while a group's calls are being
    /// looked for (see [`Checker::judging`]).
    static JUDGING: std::cell::RefCell<Option<Judging>> = const { std::cell::RefCell::new(None) };
}

/// The values found to be data, or not, while a group's calls are looked
/// for, each kept with its answer, so that its address is not another's
/// while this lasts.
#[derive(Default)]
struct Judging {
    data: HashMap<*const Value, (Rc<Value>, bool)>,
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
                super::MetaEntry::Solved(sol, _) => self.data(chk, &sol.clone()),
                super::MetaEntry::Unsolved(_) => false,
            },
            _ => false,
        };
        self.data.insert(at, (v.clone(), answer));
        answer
    }
}

/// How a call's argument relates to one of the caller's parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Rel {
    Unknown,
    Same,
    Smaller,
}

impl Rel {
    /// Through a call and then another.
    fn then(self, next: Rel) -> Rel {
        match (self, next) {
            (Rel::Unknown, _) | (_, Rel::Unknown) => Rel::Unknown,
            (Rel::Same, Rel::Same) => Rel::Same,
            _ => Rel::Smaller,
        }
    }
}

/// A call's summary: for each of the callee's parameters, the caller's
/// parameter its argument came from, and how it relates to it. Each
/// "parameter" is a [`Slot`].
pub(super) type Summary = Vec<Option<(usize, Rel)>>;

/// A call: from which member of the group, to which, and its summary.
pub(super) type Call = (usize, usize, Summary);

/// What a member of a group is to a walk.
#[derive(Clone, Copy, Debug)]
pub(super) enum Place {
    /// the definition of that number
    Definition(usize),
    /// an instance, each of its methods a definition (see
    /// [`super::instances`])
    Instance,
}

/// What the size-change test compares, of a definition of `n` parameters:
/// the parameters themselves, and with measures (see the module docs) each
/// one counted down, each counted up to a number, and each counted up to
/// another, `Gap(q, p)` being `q - p`; and how many more times what it gives
/// is observed, `Obs` (see [`Walk::credit`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Param(usize),
    Down(usize),
    Up(usize),
    Gap(usize, usize),
    Obs,
}

/// The most parameters a definition may have for its gaps to be measured:
/// there are as many as pairs of them.
const MOST_GAPS: usize = 12;

/// How many slots a definition of `n` parameters has: those of its
/// parameters, and the one of its observations, last.
fn slots(n: usize) -> usize {
    measured(n) + 1
}

/// How many of them are its parameters' and their measures'.
fn measured(n: usize) -> usize {
    if n <= MOST_GAPS { 3 * n + n * n } else { 3 * n }
}

fn slot(i: usize, n: usize) -> Slot {
    match () {
        _ if i < n => Slot::Param(i),
        _ if i < 2 * n => Slot::Down(i - n),
        _ if i < 3 * n => Slot::Up(i - 2 * n),
        _ if i < measured(n) => Slot::Gap((i - 3 * n) / n, (i - 3 * n) % n),
        _ => Slot::Obs,
    }
}

/// Which slot of a definition of `n` parameters `s` is, if it has it.
fn place(s: Slot, n: usize) -> Option<usize> {
    match s {
        Slot::Param(p) => Some(p),
        Slot::Down(p) => Some(n + p),
        Slot::Up(p) => Some(2 * n + p),
        Slot::Gap(q, p) => (n <= MOST_GAPS).then_some(3 * n + q * n + p),
        Slot::Obs => Some(measured(n)),
    }
}

/// A variable, or a number, in a comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Atom {
    Var(Lvl),
    Lit(i64),
}

/// What a branch knows, of a test it is under: `lo < hi` (`strict`), or
/// `lo <= hi`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Fact {
    lo: Atom,
    hi: Atom,
    strict: bool,
}

/// How a recursive group's termination came out: whether it ends, and if
/// not, how one of its calls counts with nothing to stop it.
pub(super) struct Ends {
    pub(super) ends: bool,
    pub(super) counted: Counted,
    /// whether there is something in it still to be found, which may yet
    /// be a call
    pub(super) unknown: bool,
    /// whether it is only seen to with each method of its instances a
    /// definition of its own (see [`super::instances`]), which says nothing
    /// of whether to unfold them
    pub(super) by_method: bool,
}

/// Whether a call of a group that is not seen to end counts an `Int` with no
/// test to stop it, and which way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counted {
    No,
    /// `f 0 = ..; f n = f (n - 1)`
    Down,
    /// `f n = f (n + 1)`
    Up,
    /// by a step that a test stops, but not before it may go past the
    /// largest or the smallest `Int`, and round: `if i < n then f (i + 2) n`
    Past,
    /// either, where the call is in a definition local to another of the
    /// loop, so that a test in that is not known where the call is
    Apart,
    /// none, but it is a definition by copatterns, or builds a `cocase`, and
    /// a call of it is observed as many times as it is under destructors,
    /// or more: `bad.Head = bad.Head`
    Observed,
}

/// One call and then another.
fn compose(first: &Summary, then: &Summary) -> Summary {
    then.iter()
        .map(|from| {
            let (middle, r2) = (*from)?;
            let (source, r1) = first[middle]?;
            Some((source, r1.then(r2)))
        })
        .collect()
}

impl Checker {
    /// After a recursive group has been checked: whether every loop of calls
    /// in it makes something smaller.  If so, and it is not inside a
    /// function, its members unfold from now on.
    pub(super) fn check_termination(&mut self, ctx: &Ctx, members: &[(usize, Rc<Core>)]) -> Ends {
        let ended = self.ends(ctx, members);
        // only a group with no enclosing variables (see the module docs); a
        // definition with effects is not one, since it is not a parameter.
        // And only what is all there: what is still to be found in it might
        // be a call of it
        if ended.ends && !ended.unknown && !ended.by_method && !ctx.binders.iter().any(|b| b.info == BinderInfo::Bound) {
            for (u, core) in members {
                let (arity, body) = lambdas_of(core);
                self.transparent.insert(*u, Unfold { env: ctx.env.clone(), arity, body: body.clone(), on_case: false });
                self.unfoldings += 1;
            }
        }
        ended
    }

    /// Whether every loop of calls among `members`, defined in `ctx`, makes
    /// something smaller.
    pub(super) fn ends(&self, ctx: &Ctx, members: &[(usize, Rc<Core>)]) -> Ends {
        // with metavariables solved and definitions inlined, so that calls
        // made through them are seen; what is shared kept so, as inlined
        // it may be exponentially many times over, and each call of one
        // made once of the same arguments (see the module docs)
        let bodies: Vec<Rc<Core>> = self.judging(|| {
            self.sharing(|| self.consing(|| members.iter().map(|(_, core)| self.quote(ctx.lvl, self.eval(&ctx.env, core))).collect()))
        });
        let unknown = bodies.iter().any(|b| super::elab::unknown_in(b));
        let group: Vec<(usize, &Rc<Core>, usize)> =
            members.iter().zip(&bodies).map(|((u, core), body)| (*u, body, lambdas_of(core).0)).collect();
        let ended = self.all_end(ctx.lvl, &group);
        let ended = match ended.ends {
            true => ended,
            false => self.end_by_method(ctx, &group, &HashMap::new()).unwrap_or(ended),
        };
        Ends { unknown, ..ended }
    }

    /// While `go` runs, bodies being made normal to look for the calls in
    /// them: a recursive definition that terminates does not unfold given
    /// data made of literals alone ([`Judging::data`]).  What it would
    /// unfold to is data too, the same on every call, and calls nothing but
    /// what it names, none of which is defined after it; but it may be a
    /// picture, built a pixel at a time while checking.  So it is left a
    /// call.  Where a test or a step is a number it computes, which says how
    /// many times round a recursion goes, it is worked out after all
    /// ([`Walk::number`]).  What values force to differs here, so nothing
    /// kept of that around it is used, nor kept after it ([`Checker::apart`]).
    pub(super) fn judging<T>(&self, go: impl FnOnce() -> T) -> T {
        let around = JUDGING.with(|j| j.borrow_mut().replace(Judging::default()));
        let out = self.apart(go);
        JUDGING.with(|j| *j.borrow_mut() = around);
        out
    }

    /// Whether a recursive definition that terminates, given `sp`, may
    /// unfold: always, but given data (see [`Checker::judging`]).  One that
    /// is given nothing, an instance, is not data being computed.
    pub(super) fn may_unfold(&self, sp: &Spine) -> bool {
        JUDGING.with(|j| match j.borrow_mut().as_mut() {
            None => true,
            Some(judging) => sp.is_empty() || !sp.iter().all(|e| matches!(e, Elim::App(a) if judging.data(self, a))),
        })
    }

    /// The same of their bodies, normal in a context of `base`, each with how
    /// many arguments it takes. They may share their parts (see
    /// [`Checker::quote_shared`]).
    pub(super) fn all_end(&self, base: Lvl, group: &[(usize, &Rc<Core>, usize)]) -> Ends {
        let index = group.iter().enumerate().map(|(i, (u, ..))| (*u, Place::Definition(i))).collect();
        let parts: Vec<(usize, Rc<Core>, bool)> = group
            .iter()
            .map(|(_, body, arity)| {
                let (n, inner) = lambdas(body, *arity);
                (n, inner.clone(), false)
            })
            .collect();
        self.judge(base, &parts, &index, None)
    }

    /// The test, of definitions each of so many parameters, with what is
    /// under them and whether what it calls is not looked at; `index` says
    /// what each member of the group is.
    pub(super) fn judge(&self, base: Lvl, parts: &[(usize, Rc<Core>, bool)], index: &HashMap<usize, Place>, by: Option<&Methods>) -> Ends {
        let arities: Vec<usize> = parts.iter().map(|(n, ..)| *n).collect();
        let mut calls: HashSet<Call> = HashSet::new();
        let mut counted = Counted::No;
        let mut corecursive = false;
        let mut mentions = HashMap::new();
        let closed = std::cell::RefCell::new(HashMap::new());
        for (f, (n, inner, vouched)) in parts.iter().enumerate() {
            let n = *n;
            if *vouched {
                continue;
            }
            let mut walk = Walk {
                base,
                origin: (0..n).map(|p| Some((p, Rel::Same))).collect(),
                splits: Vec::new(),
                facts: Vec::new(),
                counted,
                index,
                arities: &arities,
                from: f,
                calls: &mut calls,
                mentions: &mut mentions,
                walked: HashSet::new(),
                chk: self,
                closed: &closed,
                credit: Some(0),
                corecursive,
                by,
                made: by.map_or_else(Vec::new, |_| Walk::parameters_made(n)),
                around: Around::Unknown,
            };
            walk.term(inner, base + n);
            counted = walk.counted;
            corecursive = walk.corecursive;
        }
        let sizes: Vec<usize> = arities.iter().map(|&n| slots(n)).collect();
        if by.is_some() && std::env::var("IEDBG").is_ok() { for c in &calls { eprintln!("  call {c:?}"); } } // DBG
        let ends = terminates(&calls.into_iter().collect::<Vec<_>>(), &sizes);
        let counted = match counted {
            _ if ends => Counted::No,
            Counted::No | Counted::Up if corecursive => Counted::Observed,
            counted => counted,
        };
        Ends { ends, counted, unknown: false, by_method: by.is_some() }
    }

    /// The instances of a recursive group checked at the top level that do
    /// not unfold already (one that refers to itself, through a default
    /// method, does not terminate as a definition): each unfolds where a
    /// `case` reads a type or a superclass off it, so that a field of a
    /// known instance computes in a type (see [`Unfold::on_case`]).
    pub(super) fn unfold_instances(&mut self, ctx: &Ctx, members: &[(usize, Rc<Core>)]) {
        if ctx.binders.iter().any(|b| b.info == BinderInfo::Bound) {
            return;
        }
        for (u, core) in members {
            if self.hints.contains(u) && !self.transparent.contains_key(u) {
                let (arity, body) = lambdas_of(core);
                self.transparent.insert(*u, Unfold { env: ctx.env.clone(), arity, body: body.clone(), on_case: true });
                self.unfoldings += 1;
            }
        }
    }

    /// A transparent definition applied to `sp`, if its case tree can choose
    /// a right-hand side.
    pub(super) fn unfold(&self, u: usize, sp: &Spine) -> Option<Rc<Value>> {
        let f = self.transparent.get(&u)?;
        if sp.len() < f.arity || (f.on_case && !matches!(sp.get(f.arity), Some(Elim::Case(..)))) {
            return None;
        }
        let mut env = f.env.clone();
        for elim in &sp[..f.arity] {
            let Elim::App(a) = elim else { return None };
            env = env.push(a.clone());
        }
        self.eval_tree_on(&env, &f.body, &sp[f.arity..])
    }

    /// [`Checker::eval_tree`], then the rest of the spine applied; but a
    /// result split, a `cocase`, the case tree of a definition by
    /// copatterns, goes on only into the method a projection next in the
    /// spine chooses, given the arguments after it: so such a definition
    /// unfolds only under enough projections, as in Agda (docs/CODATA.md).
    fn eval_tree_on(&self, env: &Env, c: &Core, rest: &[Elim]) -> Option<Rc<Value>> {
        match c {
            Core::Runtime(_, inner) => self.eval_tree_on(env, inner, rest),
            Core::Let(_, e, body) if self.tree_has_cocase(body) => self.eval_tree_on(&env.push(self.eval(env, e)), body, rest),
            Core::Case(scrutinee, alts) if alts.iter().any(|a| self.tree_has_cocase(&a.body)) => {
                let v = self.force(self.eval(env, scrutinee));
                let (alt, fields) = self.choose(&v, alts)?;
                let inner = fields.into_iter().fold(env.clone(), |e, f| e.push(f));
                self.eval_tree_on(&inner, &alt.body, rest)
            }
            Core::Cocase(ms) => {
                let (Elim::Proj(d, _), after) = rest.split_first()? else { return None };
                let m = ms.iter().find(|m| m.dtor == *d)?;
                self.method_on(env, &m.body, after)
            }
            _ => Some(self.apply_spine(self.eval_tree(env, c)?, rest)),
        }
    }

    /// A method of a result split, given what is applied to it: its
    /// lambdas take the arguments there are, and its case tree goes on.
    fn method_on(&self, env: &Env, c: &Core, rest: &[Elim]) -> Option<Rc<Value>> {
        match (c, rest.split_first()) {
            (Core::Runtime(_, inner), _) => self.method_on(env, inner, rest),
            (Core::Lam(_, body), Some((Elim::App(a), after))) => self.method_on(&env.push(a.clone()), body, after),
            (Core::Lam(..), _) => Some(self.apply_spine(self.eval(env, c), rest)),
            _ => self.eval_tree_on(env, c, rest),
        }
    }

    /// Whether a case tree splits on its result somewhere: whether
    /// [`Checker::eval_tree_on`] has more to do than [`Checker::eval_tree`].
    fn tree_has_cocase(&self, c: &Core) -> bool {
        match c {
            Core::Cocase(_) => true,
            Core::Runtime(_, inner) | Core::Let(_, _, inner) => self.tree_has_cocase(inner),
            Core::Case(_, alts) => alts.iter().any(|a| self.tree_has_cocase(&a.body)),
            _ => false,
        }
    }

    /// A transparent definition applied to `sp`, unfolded even where its
    /// case tree cannot choose, its `case`s left waiting: `Elem c @{d}` at a
    /// dictionary `d` the context binds is `case d of Container _ e .. -> e`,
    /// a type a variable's field holds, which the typer reads a
    /// representation off.
    pub(super) fn unfold_stuck(&self, u: usize, sp: &Spine) -> Option<Rc<Value>> {
        let f = self.transparent.get(&u)?;
        if sp.len() < f.arity {
            return None;
        }
        let mut env = f.env.clone();
        for elim in &sp[..f.arity] {
            let Elim::App(a) = elim else { return None };
            env = env.push(a.clone());
        }
        let v = self.eval(&env, &f.body);
        Some(self.force(self.apply_spine(v, &sp[f.arity..])))
    }

    /// An instance a `case` waits on, unfolded (see [`Unfold::on_case`]):
    /// when the case reads a field a type may compute with, a type or a
    /// superclass (a method stays a call of the instance's).
    pub(super) fn opened(&self, v: &Rc<Value>, alts: &[CaseAlt]) -> Option<Rc<Value>> {
        let Value::Opaque(u, _, sp) = &**v else { return None };
        let [alt] = alts else { return None };
        let Head::Con(ctor) = alt.head else { return None };
        let mut body = &alt.body;
        while let Core::Runtime(_, inner) = &**body {
            body = inner;
        }
        let Core::Var(k, _) = &**body else { return None };
        let field = alt.vars.len().checked_sub(k + 1)?;
        if !self.ctors.get(&ctor).is_some_and(|c| c.opens.get(field) == Some(&true)) {
            return None;
        }
        let f = self.transparent.get(u).filter(|f| f.on_case && sp.len() >= f.arity)?;
        if self.opening.borrow().contains(u) {
            return None;
        }
        let mut env = f.env.clone();
        for elim in &sp[..f.arity] {
            let Elim::App(a) = elim else { return None };
            env = env.push(a.clone());
        }
        self.opening.borrow_mut().push(*u);
        let record = self.eval_tree(&env, &f.body);
        self.opening.borrow_mut().retain(|o| o != u);
        Some(self.force(self.apply_spine(record?, &sp[f.arity..])))
    }

    /// Evaluate a case tree, or give up where it cannot choose.
    fn eval_tree(&self, env: &Env, c: &Core) -> Option<Rc<Value>> {
        match c {
            Core::Runtime(_, inner) => self.eval_tree(env, inner),
            Core::Let(_, e, body) => self.eval_tree(&env.push(self.eval(env, e)), body),
            Core::Case(scrutinee, alts) => {
                let v = self.force(self.eval(env, scrutinee));
                // (an instance a field is read off: what it is)
                let v = match self.choose(&v, alts) {
                    None => self.opened(&v, alts).unwrap_or(v),
                    Some(_) => v,
                };
                let (alt, fields) = self.choose(&v, alts)?;
                let inner = fields.into_iter().fold(env.clone(), |e, f| e.push(f));
                self.eval_tree(&inner, &alt.body)
            }
            _ => Some(self.eval(env, c)),
        }
    }

    /// The alternative for a value, and the values its variables stand for.
    pub(super) fn choose<'a>(&self, v: &Value, alts: &'a [CaseAlt]) -> Option<(&'a CaseAlt, Vec<Rc<Value>>)> {
        match v {
            Value::Lit(idyllic_ast::Lit::Bool(b)) => {
                alts.iter().find(|a| a.head == super::core::Head::Bool(*b)).map(|a| (a, Vec::new()))
            }
            Value::Nat(_) => {
                let (u, _, sp) = self.ctor_view(&Rc::new(v.clone()))?;
                let alt = alts.iter().find(|a| a.head == super::core::Head::Con(u))?;
                let fields: Option<Vec<Rc<Value>>> = sp
                    .iter()
                    .map(|e| match e {
                        Elim::App(f) => Some(f.clone()),
                        _ => None,
                    })
                    .collect();
                let fields = fields?;
                (fields.len() == alt.vars.len()).then_some((alt, fields))
            }
            Value::Opaque(u, _, sp) => {
                let alt = alts.iter().find(|a| a.head == super::core::Head::Con(*u))?;
                // the constructor's arguments, all of them
                let args: Option<Vec<Rc<Value>>> = sp[sp.len().checked_sub(alt.vars.len())?..]
                    .iter()
                    .map(|e| match e {
                        Elim::App(f) => Some(f.clone()),
                        _ => None,
                    })
                    .collect();
                Some((alt, args?))
            }
            _ => None,
        }
    }
}

/// Whether a term under `depth` binders has nothing in it from outside
/// them, no variable and no metavariable: whether it computes the same
/// wherever it is.  Each answer is kept in `known`, by the term's address
/// (it may share its parts).
fn closed(c: &Core, depth: usize, known: &mut HashMap<(*const Core, usize), bool>) -> bool {
    let at = (c as *const Core, depth);
    if let Some(&answer) = known.get(&at) {
        return answer;
    }
    let answer = match c {
        Core::Var(i, _) => *i < depth,
        Core::Meta(_) => false,
        Core::Lam(_, b) => closed(b, depth + 1, known),
        Core::Let(_, e, b) => closed(e, depth, known) && closed(b, depth + 1, known),
        Core::Pi { grade, in_type, dom, cod, .. } => {
            [grade, in_type, dom].into_iter().all(|p| closed(p, depth, known)) && closed(cod, depth + 1, known)
        }
        Core::Case(s, alts) => closed(s, depth, known) && alts.iter().all(|a| closed(&a.body, depth + a.vars.len(), known)),
        _ => {
            let mut all = true;
            c.each_child(&mut |p| all = all && closed(p, depth, known));
            all
        }
    };
    known.insert(at, answer);
    answer
}

/// Up to `most` of the lambdas a term starts with: how many, and what is
/// under them.
pub(super) fn lambdas(mut c: &Rc<Core>, most: usize) -> (usize, &Rc<Core>) {
    let mut n = 0;
    while let (true, Core::Lam(_, body)) = (n < most, &**c) {
        n += 1;
        c = body;
    }
    (n, c)
}

/// How many arguments a recursive definition takes before its case tree.
pub(super) fn arity(core: &Rc<Core>) -> usize {
    lambdas_of(core).0
}

/// How many lambdas an elaborated term starts with, looking through the
/// notes elaboration leaves on them, and what is under them.
fn lambdas_of(mut c: &Rc<Core>) -> (usize, &Rc<Core>) {
    let mut n = 0;
    loop {
        match &**c {
            Core::Lam(_, body) => {
                n += 1;
                c = body;
            }
            Core::Runtime(_, inner) if matches!(**inner, Core::Lam(..)) => c = inner,
            _ => return (n, c),
        }
    }
}

/// Where a variable came from: which of the definition's parameters, and
/// how it relates to it.
pub(super) type Origin = Option<(usize, Rel)>;

/// Collecting a definition's calls to its group.
pub(super) struct Walk<'a> {
    /// the level of the definition's first parameter
    pub(super) base: Lvl,
    /// for each variable from `base` on: which parameter it came out of,
    /// and whether it is smaller than it
    origin: Vec<Origin>,
    /// the splits around here: the constructor, the levels its arguments
    /// were bound at, and where the variable split came from.  That
    /// constructor applied to those variables is the variable again, so
    /// `ack (S m) n` passes `ack`'s own first argument back.
    splits: Vec<(usize, Vec<Lvl>, Origin)>,
    /// what the tests around here say, each once
    facts: Vec<Fact>,
    /// whether a call counts with no test to stop it
    counted: Counted,
    pub(super) index: &'a HashMap<usize, Place>,
    pub(super) arities: &'a [usize],
    pub(super) from: usize,
    pub(super) calls: &'a mut HashSet<Call>,
    /// whether a term mentions a member of the group, by its address: one
    /// that does not has no call in it to walk to
    mentions: &'a mut HashMap<*const Core, bool>,
    /// the terms walked already, each with what was known there: a term
    /// walked again where the same is known finds the same calls
    walked: HashSet<(*const Core, Lvl, Known)>,
    pub(super) chk: &'a Checker,
    /// which terms have nothing in them from outside (see [`closed`])
    closed: &'a std::cell::RefCell<HashMap<(*const Core, usize), bool>>,
    /// Where what a term gives is what the definition gives, or a part of
    /// it a destructor's method gives, or a constructor's field (docs/CODATA.md,
    /// productivity): how many destructors more it is under than observe
    /// it. A call there is observed that many times fewer than what the
    /// definition gives is, and so is made only that many observations
    /// later: a call under a destructor it is not observed by, `(nats
    /// n).Tail = nats (n + 1)`, is a round that makes the observations still
    /// to be made of it fewer, the `Obs` slot smaller, and a definition each
    /// of whose rounds does that gives each observation of it in finitely
    /// many steps. `None` where it is not what the definition gives: in an
    /// argument to a function, which may observe it as often as it likes,
    /// or a `case`'s scrutinee.
    credit: Option<i64>,
    /// whether it builds a `cocase` where what it gives is the definition's
    corecursive: bool,
    /// the instances of the group, where each of their methods is a
    /// definition of its own (see [`super::instances`]); and then, of each
    /// variable from `base` on, what it is made of, and what the term walked
    /// is called with, if it is a function given to something
    pub(super) by: Option<&'a Methods<'a>>,
    pub(super) made: Vec<Made>,
    pub(super) around: Around,
}

/// What a walk knows at a term, besides the term: its `origin`, `splits` and
/// `facts`, its `credit`, and its `made` and `around`.
type Known = (Vec<Origin>, Vec<(usize, Vec<Lvl>, Origin)>, Vec<Fact>, Option<i64>, Vec<Made>, Around);

impl Walk<'_> {
    pub(super) fn origin_of(&self, c: &Core, lvl: Lvl) -> Origin {
        if let Core::Var(i, _) = c {
            let at = (lvl - i - 1).checked_sub(self.base)?;
            return self.origin.get(at).copied().flatten();
        }
        // a split variable, put back together
        let mut args = Vec::new();
        let mut head = c;
        while let Core::App(f, a) = head {
            args.push(&**a);
            head = f;
        }
        let Core::Opaque(u, _) = head else { return None };
        args.reverse();
        self.splits.iter().rev().find_map(|(c, vars, origin)| {
            let same = c == u
                && args.len() == vars.len()
                && args.iter().zip(vars).all(|(a, v)| matches!(a, Core::Var(i, _) if lvl - i - 1 == *v));
            same.then_some(*origin).flatten()
        })
    }

    /// The parameter a variable is, as it is.
    fn param(&self, c: &Core, lvl: Lvl) -> Option<usize> {
        match c {
            Core::Runtime(_, inner) => self.param(inner, lvl),
            Core::Var(..) => match self.origin_of(c, lvl) {
                Some((p, Rel::Same)) => Some(p),
                _ => None,
            },
            _ => None,
        }
    }

    /// A parameter plus or minus a number: which, and by how much.
    fn stepped(&self, c: &Core, lvl: Lvl) -> Option<(usize, i64)> {
        let Core::App(f, b) = c else {
            return match c {
                Core::Runtime(_, inner) => self.stepped(inner, lvl),
                _ => None,
            };
        };
        let Core::App(op, a) = &**f else { return None };
        let number = |c: &Core| self.number(c).filter(|k| *k >= 1);
        match &**op {
            Core::Prim(idyllic_builtins::Prim::IntSub) => Some((self.param(a, lvl)?, -number(b)?)),
            Core::Prim(idyllic_builtins::Prim::IntAdd) => match (self.param(a, lvl), number(b), number(a), self.param(b, lvl)) {
                (Some(p), Some(k), ..) | (.., Some(k), Some(p)) => Some((p, k)),
                _ => None,
            },
            _ => None,
        }
    }

    /// The parameter a fact's variable is, as it is.
    fn fact_param(&self, a: Atom) -> Option<usize> {
        match a {
            Atom::Var(l) => match self.origin.get(l.checked_sub(self.base)?) {
                Some(Some((p, Rel::Same))) => Some(*p),
                _ => None,
            },
            Atom::Lit(_) => None,
        }
    }

    /// A variable or a number, in a comparison.
    fn atom(&self, c: &Core, lvl: Lvl) -> Option<Atom> {
        match c {
            Core::Runtime(_, inner) => self.atom(inner, lvl),
            Core::Var(i, _) => Some(Atom::Var(lvl - i - 1)),
            _ => self.number(c).map(Atom::Lit),
        }
    }

    /// Whether a term has nothing in it from outside: no variable, no
    /// metavariable (see [`closed`]).
    fn is_closed(&self, c: &Core) -> bool {
        closed(c, 0, &mut self.closed.borrow_mut())
    }

    /// The alternative a `case` on a term with nothing in it from outside
    /// takes, if it computes to one (see [`Checker::judging`]).
    fn chosen<'c>(&self, scrutinee: &Core, alts: &'c [CaseAlt]) -> Option<(&'c CaseAlt, Vec<Rc<Value>>)> {
        if !matches!(scrutinee, Core::App(..)) || !self.is_closed(scrutinee) {
            return None;
        }
        let v = self.chk.sharing(|| self.chk.force(self.chk.eval(&Env::empty(), scrutinee)));
        self.chk.choose(&v, alts)
    }

    /// The number a term is: one written, or one that a term with nothing
    /// in it from outside computes, which was left a call (see
    /// [`Checker::judging`]).
    fn number(&self, c: &Core) -> Option<i64> {
        let computed = match c {
            Core::Lit(idyllic_ast::Lit::Int(k)) => return Some(*k),
            Core::Runtime(_, inner) => return self.number(inner),
            Core::App(..) if self.is_closed(c) => self.chk.sharing(|| self.chk.force(self.chk.eval(&Env::empty(), c))),
            _ => return None,
        };
        match &*computed {
            Value::Lit(idyllic_ast::Lit::Int(k)) => Some(*k),
            _ => None,
        }
    }

    /// What a test says where it is true, and where it is false: `a < b`,
    /// or else `b <= a`; `not t` (a `case` of `t` giving the other `Bool`)
    /// the other way round.
    fn condition(&self, c: &Core, lvl: Lvl) -> Option<(Fact, Fact)> {
        match c {
            Core::Runtime(_, inner) => self.condition(inner, lvl),
            Core::App(f, b) => match &**f {
                Core::App(op, a) if matches!(**op, Core::Prim(idyllic_builtins::Prim::IntLt)) => {
                    let (a, b) = (self.atom(a, lvl)?, self.atom(b, lvl)?);
                    Some((Fact { lo: a, hi: b, strict: true }, Fact { lo: b, hi: a, strict: false }))
                }
                _ => None,
            },
            Core::Case(scrutinee, alts) => {
                let (yes, no) = self.condition(scrutinee, lvl)?;
                let gives = |b: bool| {
                    alts.iter().find(|a| a.head == super::core::Head::Bool(b)).and_then(|a| match &*a.body {
                        Core::Lit(idyllic_ast::Lit::Bool(v)) => Some(*v),
                        _ => None,
                    })
                };
                match (gives(true)?, gives(false)?) {
                    (true, false) => Some((yes, no)),
                    (false, true) => Some((no, yes)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Whether a test around here says `p` is above a number.
    fn below(&self, p: usize) -> bool {
        self.facts.iter().any(|f| matches!(f.lo, Atom::Lit(_)) && self.fact_param(f.hi) == Some(p))
    }

    /// Whether one says it is above a number far enough from the smallest
    /// `Int` that `p` less `k` is not past it.
    fn below_by(&self, p: usize, k: i64) -> bool {
        self.facts.iter().any(|f| match f.lo {
            Atom::Lit(c) if self.fact_param(f.hi) == Some(p) => {
                // (none is above the largest: there, nothing is called)
                let least = if f.strict { c.checked_add(1) } else { Some(c) };
                least.is_none_or(|m| m.checked_sub(k).is_some())
            }
            _ => false,
        })
    }

    /// Whether one says it is below a number.
    fn above(&self, p: usize) -> bool {
        self.facts.iter().any(|f| self.fact_param(f.lo) == Some(p) && matches!(f.hi, Atom::Lit(_)))
    }

    /// Whether one says it is below a number far enough from the largest
    /// `Int` that `p` plus `k` is not past it.
    fn above_by(&self, p: usize, k: i64) -> bool {
        self.facts.iter().any(|f| match f.hi {
            Atom::Lit(c) if self.fact_param(f.lo) == Some(p) => {
                let most = if f.strict { c.checked_sub(1) } else { Some(c) };
                most.is_none_or(|m| m.checked_add(k).is_some())
            }
            _ => false,
        })
    }

    /// Whether one says it is below another parameter.
    fn under_param(&self, p: usize) -> bool {
        self.facts.iter().any(|f| self.fact_param(f.lo) == Some(p) && self.fact_param(f.hi).is_some())
    }

    /// Whether one says, strictly, that it is below the parameter `q`, or
    /// below some other if there is none, so that `p` plus `k` is not past
    /// the largest `Int`, whatever that parameter is: where `k` is `1`.
    fn under_param_by(&self, p: usize, q: Option<usize>, k: i64) -> bool {
        k == 1
            && self.facts.iter().any(|f| {
                let hi = self.fact_param(f.hi);
                f.strict && self.fact_param(f.lo) == Some(p) && if q.is_some() { hi == q } else { hi.is_some() }
            })
    }

    /// The summary of a call of a definition of `m` parameters with `args`
    /// (one of them `None` is not known).
    pub(super) fn summary(&mut self, m: usize, args: &[Option<&Core>], lvl: Lvl) -> Summary {
        let n = self.arities[self.from];
        let args: Vec<Option<&Core>> = (0..m).map(|j| args.get(j).copied().flatten()).collect();
        let origins: Vec<Origin> = (0..m).map(|j| args[j].and_then(|a| self.origin_of(a, lvl))).collect();
        let params: Vec<Option<usize>> = (0..m).map(|j| args[j].and_then(|a| self.param(a, lvl))).collect();
        let steps: Vec<Option<(usize, i64)>> = (0..m).map(|j| args[j].and_then(|a| self.stepped(a, lvl))).collect();
        for &(p, k) in steps.iter().flatten() {
            if k < 0 && !self.below(p) {
                self.counted = Counted::Down;
            } else if k > 0 && !self.above(p) && !self.under_param(p) && self.counted == Counted::No {
                self.counted = Counted::Up;
            } else if self.counted == Counted::No {
                let bounded = if k < 0 {
                    self.below_by(p, -k)
                } else {
                    self.above_by(p, k) || self.under_param_by(p, None, k)
                };
                if !bounded {
                    self.counted = Counted::Past;
                }
            }
        }
        let from = |s: Slot, rel: Rel| place(s, n).map(|i| (i, rel));
        (0..slots(m))
            .map(|c| match slot(c, m) {
                Slot::Param(j) => origins[j],
                Slot::Down(j) => match (params[j], steps[j]) {
                    (Some(p), _) => from(Slot::Down(p), Rel::Same),
                    (_, Some((p, k))) if k < 0 && self.below_by(p, -k) => from(Slot::Down(p), Rel::Smaller),
                    _ => None,
                },
                Slot::Up(j) => match (params[j], steps[j]) {
                    (Some(p), _) => from(Slot::Up(p), Rel::Same),
                    (_, Some((p, k))) if k > 0 && self.above_by(p, k) => from(Slot::Up(p), Rel::Smaller),
                    _ => None,
                },
                Slot::Gap(jq, jp) => match (params[jq]?, params[jp], steps[jp]) {
                    (q, Some(p), _) if p != q => from(Slot::Gap(q, p), Rel::Same),
                    (q, _, Some((p, k))) if p != q && self.under_param_by(p, Some(q), k) => from(Slot::Gap(q, p), Rel::Smaller),
                    _ => None,
                },
                Slot::Obs => match self.credit {
                    Some(0) => from(Slot::Obs, Rel::Same),
                    Some(k) if k > 0 => from(Slot::Obs, Rel::Smaller),
                    _ => None,
                },
            })
            .map(|s| s.filter(|(_, rel)| *rel != Rel::Unknown))
            .collect()
    }

    fn under(&mut self, n: usize, origin: Origin, made: Made, body: &Core, lvl: Lvl) {
        self.origin.extend(std::iter::repeat_n(origin, n));
        if self.by.is_some() {
            self.made.extend(std::iter::repeat_n(made, n));
        }
        self.term(body, lvl + n);
        self.origin.truncate(self.origin.len() - n);
        self.made.truncate(self.origin.len());
    }

    /// Whether a term mentions a member of the group, as only such a term
    /// can have a call of one in it.
    fn mentions_member(&mut self, c: &Core) -> bool {
        if let Some(&known) = self.mentions.get(&(c as *const Core)) {
            return known;
        }
        let mentions = match c {
            Core::Opaque(u, _) => self.index.contains_key(u),
            _ => {
                let mut any = false;
                c.each_child(&mut |k| any = any || self.mentions_member(k));
                any
            }
        };
        self.mentions.insert(c, mentions);
        mentions
    }

    /// The calls in a term, at `lvl`. Its parts may be shared, a term of
    /// a graph exponentially smaller than the tree it spells out (see
    /// [`Checker::quote_shared`]), so what cannot have a call in it is not
    /// gone into, and no term is walked twice with the same known of it: it
    /// would find the same calls, and count as it did (`counted` moves only
    /// away from `No`, and to `Down` from anything).
    ///
    /// What the tests around a term say is known of it whatever order they
    /// came in, and however many times one said it (only whether one did is
    /// asked): a part held by each branch of a test of a parameter, a test
    /// inside another, would otherwise be walked again for each way down,
    /// exponentially many times.
    fn term(&mut self, c: &Core, lvl: Lvl) {
        let credit = self.credit;
        self.term_here(c, lvl);
        self.credit = credit;
    }

    /// [`Walk::term`], at `credit`.
    pub(super) fn term_at(&mut self, credit: Option<i64>, c: &Core, lvl: Lvl) {
        let around = std::mem::replace(&mut self.credit, credit);
        self.term_here(c, lvl);
        self.credit = around;
    }

    /// [`Walk::term`], of what is no function the one walked is called with.
    fn term_apart(&mut self, c: &Core, lvl: Lvl) {
        let around = std::mem::take(&mut self.around);
        self.term_at(None, c, lvl);
        self.around = around;
    }

    fn term_here(&mut self, c: &Core, lvl: Lvl) {
        if !self.mentions_member(c) {
            return;
        }
        let mut facts = self.facts.clone();
        facts.sort_unstable();
        let known = (self.origin.clone(), self.splits.clone(), facts, self.credit, self.made.clone(), self.around.clone());
        if !self.walked.insert((c, lvl, known)) {
            return;
        }
        let credit = self.credit;
        if self.instance_term(c, lvl) {
            return;
        }
        match c {
            // (what a function gives, given its argument, is what it gives)
            Core::Lam(_, body) => {
                let (made, rest) = self.around.applied();
                let around = std::mem::replace(&mut self.around, rest);
                self.under(1, None, made, body, lvl);
                self.around = around;
            }
            Core::Pi { grade, in_type, dom, cod, .. } => {
                self.credit = None;
                self.term(grade, lvl);
                self.term(in_type, lvl);
                self.term(dom, lvl);
                self.under(1, None, None, cod, lvl);
            }
            Core::Let(_, e, body) => {
                self.term_apart(e, lvl);
                let o = self.origin_of(e, lvl);
                let made = self.let_made(e, lvl);
                self.under(1, o, made, body, lvl);
            }
            // what comes out of a split is smaller than what went in; and a
            // branch of a test knows what the test said
            Core::Case(scrutinee, alts) => {
                // (one on what is the same wherever it is, left a call, goes
                // the one way it goes: see `Checker::judging`)
                if !self.mentions_member(scrutinee) {
                    if let Some((alt, _)) = self.chosen(scrutinee, alts) {
                        return self.under(alt.vars.len(), None, None, &alt.body, lvl);
                    }
                }
                self.term_apart(scrutinee, lvl);
                let fields = self.fields_made(scrutinee, lvl);
                let whole = self.origin_of(scrutinee, lvl);
                let o = whole.map(|(p, _)| (p, Rel::Smaller));
                let test = self.condition(scrutinee, lvl);
                for alt in alts.iter() {
                    if let super::core::Head::Con(c) = alt.head {
                        self.splits.push((c, (lvl..lvl + alt.vars.len()).collect(), whole));
                    }
                    let fact = match (alt.head, test) {
                        (super::core::Head::Bool(true), Some((yes, _))) => Some(yes),
                        (super::core::Head::Bool(false), Some((_, no))) => Some(no),
                        _ => None,
                    }
                    .filter(|f| !self.facts.contains(f));
                    self.facts.extend(fact);
                    self.under(alt.vars.len(), o, fields.clone(), &alt.body, lvl);
                    if fact.is_some() {
                        self.facts.pop();
                    }
                    if let super::core::Head::Con(_) = alt.head {
                        self.splits.pop();
                    }
                }
            }
            Core::App(..) | Core::Opaque(..) => {
                let mut args = Vec::new();
                let mut head = c;
                while let Core::App(f, a) = head {
                    args.push(&**a);
                    head = f;
                }
                args.reverse();
                // (a constructor's fields are what it gives; what a function
                // applied gives is what its body does, but what it is given
                // it may observe as often as it likes)
                let mut given = None;
                if let Core::Opaque(u, _) = head {
                    if let Some(&Place::Definition(to)) = self.index.get(u) {
                        let mut summary = self.summary(self.arities[to], &args.iter().map(|a| Some(*a)).collect::<Vec<_>>(), lvl);
                        self.claim_arguments(to, &args, lvl, &mut summary);
                        self.calls.insert((self.from, to, summary));
                    } else if self.chk.ctors.contains_key(u) {
                        given = credit;
                    }
                } else {
                    self.term(head, lvl);
                }
                let called = self.given_to(head, &args, lvl);
                for (a, called) in args.into_iter().zip(called) {
                    let around = std::mem::replace(&mut self.around, called);
                    self.term_at(given, a, lvl);
                    self.around = around;
                }
            }
            Core::Row(labels, tails) => {
                self.credit = None;
                labels.iter().chain(tails).for_each(|c| self.term(c, lvl));
            }
            Core::Handle(body, ret, ops) => {
                self.credit = None;
                self.term(body, lvl);
                self.term(ret, lvl);
                ops.iter().for_each(|op| self.term(&op.body, lvl));
            }
            Core::BoxTy(a, b) | Core::Comp(a, b) | Core::GradeAdd(a, b) | Core::GradeMul(a, b) | Core::GradeRange(a, b) => {
                self.credit = None;
                self.term(a, lvl);
                self.term(b, lvl);
            }
            Core::BoxIntro(a) | Core::Unbox(a) => self.term_at(None, a, lvl),
            Core::Runtime(_, a) => self.term(a, lvl),
            // what is observed is observed once more than what that gives
            Core::Proj(a, ..) => self.term_at(credit.map(|k| k - 1), a, lvl),
            // a call in a method is made when the method is observed: once
            // more than what the `cocase` gives is
            Core::Cocase(ms) => {
                self.corecursive |= credit.is_some();
                let inside = credit.map(|k| k + 1);
                ms.iter().for_each(|m| self.term_at(inside, &m.body, lvl));
            }
            Core::Type(_)
            | Core::LitTy(_)
            | Core::Lit(_)
            | Core::Prim(_)
            | Core::Var(..)
            | Core::Meta(_)
            | Core::GradeLit(_)
            | Core::Error => {}
        }
    }
}

/// The size-change test: close the calls under composition, and look at every
/// way from a definition to itself.  Gone round and round, each must make some
/// parameter smaller. `sizes` are how many slots each definition has.
///
/// A way round for ever that ends is one some parameter goes round for ever,
/// smaller again and again: so it comes to stay among slots each of which it
/// can reach from each, one of them smaller. The others, and what goes between
/// two such lots of slots, say nothing and are left out. Of two ways between
/// the same definitions, one that says less of every slot is kept alone: what
/// comes before and after does as well by the other.
fn terminates(calls: &[Call], sizes: &[usize]) -> bool {
    // the slots of all of them, and which go round smaller
    let starts: Vec<usize> = sizes.iter().scan(0, |at, n| Some(std::mem::replace(at, *at + n))).collect();
    let links = || {
        calls.iter().flat_map(|(f, g, m)| {
            m.iter().enumerate().filter_map(|(k, from)| from.map(|(i, rel)| (starts[*f] + i, starts[*g] + k, rel)))
        })
    };
    let mut next = vec![Vec::new(); sizes.iter().sum()];
    links().for_each(|(i, k, _)| next[i].push(k));
    let mut lot = vec![0; next.len()];
    for (c, members) in super::positivity::strongly_connected(&next).into_iter().enumerate() {
        members.into_iter().for_each(|i| lot[i] = c);
    }
    let shrinks: HashSet<usize> = links().filter(|(i, k, rel)| lot[*i] == lot[*k] && *rel == Rel::Smaller).map(|(i, ..)| lot[i]).collect();
    // each definition's slots that count, numbered again
    let kept: Vec<Vec<usize>> =
        starts.iter().zip(sizes).map(|(at, n)| (0..*n).filter(|i| shrinks.contains(&lot[at + i])).collect()).collect();
    let calls: HashSet<Call> = calls
        .iter()
        .map(|(f, g, m)| {
            let narrow = |k: &usize| {
                let (i, rel) = m[*k]?;
                let to = kept[*f].binary_search(&i).ok()?;
                (lot[starts[*f] + i] == lot[starts[*g] + k]).then_some((to, rel))
            };
            (*f, *g, kept[*g].iter().map(narrow).collect())
        })
        .collect();

    // (`a` says no more than `b`)
    let says_less = |a: &Summary, b: &Summary| {
        a.iter().zip(b).all(|(x, y)| match (x, y) {
            (None, _) => true,
            (Some((i, r)), Some((j, s))) => i == j && r <= s,
            _ => false,
        })
    };
    let mut ways: HashMap<(usize, usize), Vec<Rc<Summary>>> = HashMap::new();
    let mut fresh: Vec<(usize, usize, Rc<Summary>)> = Vec::new();
    let mut found = |f: usize, g: usize, m: Summary, fresh: &mut Vec<(usize, usize, Rc<Summary>)>| {
        let known = ways.entry((f, g)).or_default();
        if known.iter().any(|k| says_less(k, &m)) {
            return true;
        }
        if f == g && !shrinks_round(&m) {
            return false;
        }
        known.retain(|k| !says_less(&m, k));
        let m = Rc::new(m);
        known.push(m.clone());
        fresh.push((f, g, m));
        true
    };
    for (f, g, m) in &calls {
        if !found(*f, *g, m.clone(), &mut fresh) {
            return false;
        }
    }
    while let Some((f, g, m)) = fresh.pop() {
        // (dropped since, for one that says less: nothing else has it)
        if Rc::strong_count(&m) == 1 {
            continue;
        }
        for (_, h, then) in calls.iter().filter(|(g2, ..)| *g2 == g) {
            if !found(f, *h, compose(&m, then), &mut fresh) {
                return false;
            }
        }
    }
    true
}

/// Whether some slot, gone round a way from a definition to itself again and
/// again, comes back to itself smaller.
fn shrinks_round(m: &Summary) -> bool {
    (0..m.len()).any(|start| {
        let (mut at, mut smaller) = (start, false);
        for _ in 0..m.len() {
            let Some((from, rel)) = m[at] else { return false };
            smaller |= rel == Rel::Smaller;
            at = from;
            if at == start {
                return smaller;
            }
        }
        false
    })
}
