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
//! A natural number has no end to wrap past, but `0 - 1` is `0` again, so
//! `f (i - 1)` is smaller than `i` only where a test says `i` is not zero.
//! What a test says is computed: of a variable of a type of natural numbers
//! (a parameter's, from its lambda's note, or what a successor holds), it is
//! tried at `0`, `1`, ... in turn, and where it gives one answer for each up
//! to `k`, the other answer's branch knows the variable is at least `k`
//! ([`Walk::nat_floors`]). Then an argument computed with the variable `k`
//! more than a new one, that comes to the new one plus less than `k`, is
//! smaller than it ([`Walk::nat_smaller`]): `S y - 1` is `y`. Nothing is
//! trusted: whatever `==` and `-` are, they are computed.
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
//! ([`Checker::consing`]), not once for each way down the chain. What is run
//! and thrown away is kept there, and so is what a recursion inside another
//! definition calls of what is around it (see [`super::judging`]).
//!
//! A group not seen to end by that is looked at with what it calls gone into:
//! `map size kids`, and an instance's methods (see [`super::follow`]). One
//! that only then is seen to end stays opaque.
//!
//! A group that does not terminate stays opaque, and nothing is reported:
//! it still runs, it just cannot compute in a type.  (Divergence as an
//! effect, phase 2 of the roadmap, is what will give that a name.)  Only
//! top-level groups are made transparent: one nested under a binder is
//! identified by its binding site, so its instances could not be told apart.

use super::core::{CaseAlt, Core, Head, Lvl, Note};
use super::follow::Graph;
use super::judging::{after_term, Group};
use super::value::{Elim, Env, NatSum, Spine, Value};
use super::{Checker, Ctx};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use idyllic_builtins::Native;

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
type Summary = Vec<Option<(usize, Rel)>>;

/// A call: from which member of the group, to which, and its summary.
type Call = (usize, usize, Summary);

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
pub(super) fn slots(n: usize) -> usize {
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
    /// whether it is only seen to with what it calls gone into (see
    /// [`super::follow`]), which says nothing of whether it may unfold in a
    /// type
    pub(super) followed: bool,
}

/// Whether a call of a group that is not seen to end counts an `Int` with no
/// test to stop it, and which way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Counted {
    #[default]
    No,
    /// `f 0 = ..; f n = f (n - 1)`
    Down,
    /// `f n = f (n + 1)`
    Up,
    /// a natural number counted down, `f n = f (n - 1)`, with no test
    /// around the call that it is not zero
    NatDown,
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
        // only a group with nothing unknown around it (see the module docs),
        // and only what is all there: what is still to be found in it might
        // be a call of it
        if ended.ends && !ended.unknown && !ended.followed && !self.is_inside(ctx) {
            for (u, core) in members {
                let (arity, body) = lambdas_of(core);
                self.transparent.insert(*u, Unfold { env: ctx.env.clone(), arity, body: body.clone(), on_case: false });
                self.unfoldings += 1;
            }
        }
        ended
    }

    /// Whether something the types do not know is around what is defined in
    /// `ctx`, other than at the top level, so that there may be more than one
    /// of it (see [`super::around`]).
    fn is_inside(&self, ctx: &Ctx) -> bool {
        ctx.binders.iter().skip(self.local_from).any(|b| b.info.unknown())
    }

    /// Whether every loop of calls among `members`, defined in `ctx`, makes
    /// something smaller.
    pub(super) fn ends(&self, ctx: &Ctx, members: &[(usize, Rc<Core>)]) -> Ends {
        // with metavariables solved and definitions inlined, so that calls
        // made through them are seen; what is shared kept so, as inlined
        // it may be exponentially many times over, and each call of one
        // made once of the same arguments (see the module docs)
        let written: Vec<(usize, Rc<Core>)> = members.iter().map(|(u, core)| (*u, self.by_own_arguments(members, core))).collect();
        let judged = Group::of(ctx, &written, &written);
        let bodies: Vec<Rc<Core>> = self.judging(judged.clone(), || {
            self.sharing(|| self.consing(|| written.iter().map(|(_, core)| self.quote(ctx.lvl, self.eval(&ctx.env, core))).collect()))
        });
        let unknown = bodies.iter().any(|b| super::elab::unknown_in(b));
        let group: Vec<(usize, &Rc<Core>, usize)> =
            members.iter().zip(&bodies).map(|((u, core), body)| (*u, body, lambdas_of(core).0)).collect();
        let nats: Vec<Vec<Option<usize>>> = members.iter().map(|(_, core)| self.nat_params(core)).collect();
        let ended = self.all_end(ctx.lvl, &group, &nats);
        let followed = !ended.ends && self.follow(ctx, judged, &written);
        Ends { ends: ended.ends || followed, unknown, followed, ..ended }
    }

    /// Of a definition's parameters, as its lambdas' notes say their types:
    /// the data type of natural numbers each is of, if it is of one.
    pub(super) fn nat_params(&self, core: &Rc<Core>) -> Vec<Option<usize>> {
        let mut out = Vec::new();
        let mut c = core;
        loop {
            match &**c {
                Core::Runtime(Note::Binds { ty, .. }, inner) if matches!(**inner, Core::Lam(..)) => {
                    let Core::Lam(_, body) = &**inner else { break };
                    let nat = ty.as_deref().and_then(|t| match bare(t) {
                        Core::Opaque(d, _) => self.nat_zero_succ(*d).map(|_| *d),
                        _ => None,
                    });
                    out.push(nat);
                    c = body;
                }
                Core::Runtime(_, inner) if matches!(**inner, Core::Lam(..)) => c = inner,
                Core::Lam(_, body) => {
                    out.push(None);
                    c = body;
                }
                _ => break,
            }
        }
        out
    }

    /// The same of their bodies, normal in a context of `base`, each with how
    /// many arguments it takes. They may share their parts (see
    /// [`Checker::quote_shared`]).
    pub(super) fn all_end(&self, base: Lvl, group: &[(usize, &Rc<Core>, usize)], nats: &[Vec<Option<usize>>]) -> Ends {
        let index: HashMap<usize, usize> = group.iter().enumerate().map(|(i, (u, ..))| (*u, i)).collect();
        let arities: Vec<usize> = group.iter().map(|(.., n)| *n).collect();
        let mut found = Found::default();
        for (f, (_, body, _)) in group.iter().enumerate() {
            let (n, inner) = lambdas(body, arities[f]);
            let known = nats.get(f).map_or(&[][..], |k| &k[..]);
            Walk::of(self, base, (f, n), Callees::Group(&index, &arities), &mut found).knowing(known).term(inner, base + n);
        }
        let Found { calls, counted, corecursive, .. } = found;
        let sizes: Vec<usize> = arities.iter().map(|&n| slots(n)).collect();
        let ends = terminates(calls, &sizes, &|_| true);
        let counted = match counted {
            _ if ends => Counted::No,
            Counted::No | Counted::Up if corecursive => Counted::Observed,
            counted => counted,
        };
        Ends { ends, counted, unknown: false, followed: false }
    }

    /// The instances of a recursive group checked at the top level that do
    /// not unfold already (one that refers to itself, through a default
    /// method, does not terminate as a definition): each unfolds where a
    /// `case` reads a type or a superclass off it, so that a field of a
    /// known instance computes in a type (see [`Unfold::on_case`]).
    pub(super) fn unfold_instances(&mut self, ctx: &Ctx, members: &[(usize, Rc<Core>)]) {
        if self.is_inside(ctx) {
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
        if let Some(v) = self.unfold_counted(u, sp) {
            return Some(v);
        }
        let f = self.transparent.get(&u)?;
        if sp.len() < f.arity || (f.on_case && !matches!(sp.get(f.arity), Some(Elim::Case(..)))) {
            return None;
        }
        let mut env = f.env.clone();
        for elim in &sp[..f.arity] {
            let Elim::App(a) = elim else { return None };
            env = env.push(a.clone());
        }
        let then = self.eval_tree_on(&env, &f.body, &sp[f.arity..])?;
        if !self.judged.get() {
            return Some(then);
        }
        // (what it is given is run before it, though the equation chosen
        // throws it away, or what that gives does)
        Some(sp.iter().rev().fold(then, |then, e| match e {
            Elim::App(a) => self.kept_first(a.clone(), then),
            _ => then,
        }))
    }

    /// A definition that need not count (see [`counting`](super::counting)),
    /// applied to natural numbers that are numbers, worked out in one step:
    /// `plus 1000000 m` is `m` and a million, and not a million unfoldings.
    /// `None` where it is not one, or is given what is not a number, which
    /// it is unfolded as it is written for.
    fn unfold_counted(&self, u: usize, sp: &Spine) -> Option<Rc<Value>> {
        use super::counting::{Fast, Step};
        let f = self.transparent.get(&u)?;
        // (where what it is given is run before it, as it is written)
        if self.judged.get() {
            return None;
        }
        if f.on_case || sp.len() < f.arity {
            return None;
        }
        let fast = self.counted_shape(u)?;
        let args = sp[..f.arity]
            .iter()
            .map(|e| match e {
                Elim::App(a) => Some(a.clone()),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        let rest = &sp[f.arity..];
        let number = |v: &Rc<Value>| match &*self.force(v.clone()) {
            Value::Nat(n) if n.atoms.is_empty() => Some((n.data, n.constant)),
            _ => None,
        };
        let call = |given: Vec<Rc<Value>>| self.unfold(u, &given.into_iter().map(Elim::App).collect::<Spine>());
        let more = |data: usize, v: Rc<Value>, by: u128| -> Option<Rc<Value>> {
            let mut n = self.to_nat(data, v);
            n.constant = n.constant.checked_add(by)?;
            Some(n.into_value())
        };
        let v = match fast {
            Fast::Down { split, step } => {
                let (data, n) = number(&args[split])?;
                if n == 0 {
                    return None;
                }
                let mut given = args.clone();
                given[split] = NatSum::number(data, 0).into_value();
                let base = call(given)?;
                match step {
                    Step::Succ(c) => more(data, base, n.checked_mul(u128::from(c))?)?,
                    Step::Plus(j) => {
                        let other = self.to_nat(data, args[j].clone());
                        let mut times = NatSum::number(data, other.constant.checked_mul(n)?);
                        for (key, a, k) in other.atoms {
                            times.add_atom(key, a, k.checked_mul(n)?);
                        }
                        self.nat_add(self.to_nat(data, base), times).into_value()
                    }
                    Step::Int(c) => match &*self.force(base) {
                        // (as `Int`s add, wrapping: `n` as its low 64 bits)
                        Value::Lit(idyllic_ast::Lit::Int(b)) => Rc::new(Value::Lit(idyllic_ast::Lit::Int(b.wrapping_add((n as u64 as i64).wrapping_mul(c))))),
                        _ => return None,
                    },
                    Step::Boxed(_) => return None,
                }
            }
            Fast::Both { wrap } => {
                let ((d, a), (e, b)) = (number(&args[0])?, number(&args[1])?);
                let k = a.min(b);
                if k == 0 {
                    return None;
                }
                let base = call(vec![NatSum::number(d, a - k).into_value(), NatSum::number(e, b - k).into_value()])?;
                match wrap {
                    0 => base,
                    w => more(d, base, k.checked_mul(u128::from(w))?)?,
                }
            }
        };
        Some(self.apply_spine(v, rest))
    }

    /// What a transparent definition is to [`counting`](super::counting),
    /// worked out once.
    fn counted_shape(&self, u: usize) -> Option<super::counting::Fast> {
        use super::counting::{self, Asked};
        use super::nats::NatRole;
        if let Some(known) = self.counted.borrow().get(&u) {
            return *known;
        }
        let f = self.transparent.get(&u)?;
        let nat = |c: usize| match self.nat_role(c) {
            NatRole::Zero(d) => Some((d, false)),
            NatRole::Succ(d) => Some((d, true)),
            _ => None,
        };
        let plus = |p: usize| matches!(self.nat_role(p), NatRole::Plus(_));
        // (in the successor's alternative: its field, the parameters, then
        // what it was defined in)
        let arity = f.arity;
        let int_add = |i: usize| {
            i.checked_sub(1 + arity)
                .and_then(|i| f.env.get(i, self))
                .is_some_and(|v| matches!(&*v, Value::Prim(idyllic_builtins::Prim::IntAdd, args) if args.is_empty()))
        };
        let asked = Asked { nat: &nat, plus: &plus, int_add: &int_add };
        let fast = counting::recognise(u, f.arity, &f.body, &asked);
        self.counted.borrow_mut().insert(u, fast);
        fast
    }

    /// [`Checker::eval_tree`], then the rest of the spine applied; but a
    /// result split, a `cocase`, the case tree of a definition by
    /// copatterns, goes on only into the method a projection next in the
    /// spine chooses, given the arguments after it: so such a definition
    /// unfolds only under enough projections, as in Agda (docs/CODATA.md).
    fn eval_tree_on(&self, env: &Env, c: &Core, rest: &[Elim]) -> Option<Rc<Value>> {
        match c {
            Core::Runtime(_, inner) => self.eval_tree_on(env, inner, rest),
            Core::Let(_, e, body) if self.tree_has_cocase(body) => {
                let e = self.eval(env, e);
                self.eval_tree_on(&env.push(e.clone()), body, rest).map(|then| self.kept_first(e, then))
            }
            Core::Case(scrutinee, alts) if alts.iter().any(|a| self.tree_has_cocase(&a.body)) => {
                let scrutinee = self.eval(env, scrutinee);
                let v = self.force(scrutinee.clone());
                let (alt, fields) = self.choose(&v, alts)?;
                let inner = fields.into_iter().fold(env.clone(), |e, f| e.push(f));
                self.eval_tree_on(&inner, &alt.body, rest).map(|then| self.kept_first(scrutinee, then))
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
            Core::Let(_, e, body) => {
                let e = self.eval(env, e);
                self.eval_tree(&env.push(e.clone()), body).map(|then| self.kept_first(e, then))
            }
            Core::Case(scrutinee, alts) => {
                let scrutinee = self.eval(env, scrutinee);
                let v = self.force(scrutinee.clone());
                // (an instance a field is read off: what it is)
                let v = match self.choose(&v, alts) {
                    None => self.opened(&v, alts).unwrap_or(v),
                    Some(_) => v,
                };
                let (alt, fields) = self.choose(&v, alts)?;
                let inner = fields.into_iter().fold(env.clone(), |e, f| e.push(f));
                self.eval_tree(&inner, &alt.body).map(|then| self.kept_first(scrutinee, then))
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
fn lambdas(mut c: &Rc<Core>, most: usize) -> (usize, &Rc<Core>) {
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
pub(super) fn lambdas_of(mut c: &Rc<Core>) -> (usize, &Rc<Core>) {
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
type Origin = Option<(usize, Rel)>;

/// What the walks of a group's bodies find.
#[derive(Default)]
pub(super) struct Found {
    pub(super) calls: HashSet<Call>,
    /// whether there was one that no node was made for (see [`super::follow`])
    pub(super) lost: bool,
    /// whether a call counts with no test to stop it
    counted: Counted,
    /// whether one builds a `cocase` where what it gives is the definition's
    corecursive: bool,
    /// whether a term mentions a member of the group, by its address: one
    /// that does not has no call in it to walk to
    mentions: HashMap<*const Core, bool>,
    /// which terms have nothing in them from outside (see [`closed`])
    closed: std::cell::RefCell<HashMap<(*const Core, usize), bool>>,
}

/// What a call may be of.
#[derive(Clone, Copy)]
pub(super) enum Callees<'a> {
    /// the members of the group, by their uniques, each with how many
    /// parameters it has
    Group(&'a HashMap<usize, usize>, &'a [usize]),
    /// those, and what they call, gone into
    Followed(&'a std::cell::RefCell<Graph<'a>>),
}

/// Collecting a definition's calls to its group.
pub(super) struct Walk<'a, 'f> {
    /// the level of the definition's first parameter
    pub(super) base: Lvl,
    /// how many it has
    params: usize,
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
    /// what they say of natural numbers: that the variable at a level, of
    /// the data type of natural numbers, is at least a number (see
    /// [`Walk::nat_floors`])
    nat_facts: Vec<NatFact>,
    /// for each variable from `base` on, as `origin`: the data type of
    /// natural numbers it is of, where that is known (a parameter's, from
    /// its type; what a successor holds, from the successor)
    nat_of: Vec<Option<usize>>,
    pub(super) callees: Callees<'a>,
    pub(super) from: usize,
    pub(super) found: &'f mut Found,
    /// the terms walked already, each with what was known there: a term
    /// walked again where the same is known finds the same calls
    walked: HashSet<(*const Core, Lvl, Known)>,
    chk: &'a Checker,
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
    pub(super) credit: Option<i64>,
}

/// What a walk knows at a term, besides the term: its `origin`, `splits` and
/// `facts`, and its `credit`.
type Known = (Vec<Origin>, Vec<(usize, Vec<Lvl>, Origin)>, Vec<Fact>, Vec<NatFact>, Option<i64>);

/// That the variable at a level, of the natural numbers of a data type, is
/// at least a number: `(level, data, least)`.
type NatFact = (Lvl, usize, u128);

/// How far up a test of a natural number is tried, one number after
/// another, to see where it stops giving the same answer: `i < 4` says, where
/// it is false, that `i` is at least 4, and no further is looked.
const NAT_TRIES: u128 = 4;

/// How many methods [`Walk::methods_of_instances`] puts in place in one term,
/// at most: one may be another's default, but never round for ever.
const METHOD_FUEL: usize = 32;

impl<'a, 'f> Walk<'a, 'f> {
    /// Of the definition `from`, of `n` parameters, the first at `base`.
    pub(super) fn of(chk: &'a Checker, base: Lvl, (from, n): (usize, usize), callees: Callees<'a>, found: &'f mut Found) -> Walk<'a, 'f> {
        Walk {
            base,
            params: n,
            origin: (0..n).map(|p| Some((p, Rel::Same))).collect(),
            splits: Vec::new(),
            facts: Vec::new(),
            nat_facts: Vec::new(),
            nat_of: vec![None; n],
            callees,
            from,
            found,
            walked: HashSet::new(),
            chk,
            credit: Some(0),
        }
    }

    /// The same, knowing which of the parameters are natural numbers, and
    /// of which data type.
    pub(super) fn knowing(mut self, nats: &[Option<usize>]) -> Self {
        for (slot, nat) in self.nat_of.iter_mut().zip(nats) {
            *slot = *nat;
        }
        self
    }

    fn origin_of(&self, c: &Core, lvl: Lvl) -> Origin {
        // (what comes after something is what it would be without it)
        let c = settled(c);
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
        .or_else(|| self.made_of_pieces(*u, &args, lvl))
    }

    /// Data made of pieces of one parameter, and of constants, is no deeper
    /// than that was: `(a, b)`, out of `Node a b`. (How deep a constructor
    /// is, is one more than the deepest of what it has.)
    fn made_of_pieces(&self, u: usize, args: &[&Core], lvl: Lvl) -> Origin {
        let info = self.chk.ctors.get(&u).filter(|i| args.len() == i.params + i.fields)?;
        let constant = |c: &Core| match super::follow::spine(c) {
            (Core::Opaque(u, _), args) => self.chk.ctors.get(u).is_some_and(|i| i.fields == 0 && args.len() == i.params),
            _ => false,
        };
        let mut pieces = args[info.params..].iter().filter(|c| !constant(c)).map(|c| self.origin_of(c, lvl));
        let of = pieces.next()?.filter(|(_, rel)| *rel == Rel::Smaller);
        let (p, _) = of.filter(|_| pieces.all(|piece| piece == of))?;
        Some((p, Rel::Same))
    }

    /// The parameter a variable is, as it is.
    fn param(&self, c: &Core, lvl: Lvl) -> Option<usize> {
        match settled(c) {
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
        let c = settled(c);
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
        match settled(c) {
            Core::Runtime(_, inner) => self.atom(inner, lvl),
            Core::Var(i, _) => Some(Atom::Var(lvl - i - 1)),
            _ => self.number(c).map(Atom::Lit),
        }
    }

    /// Whether a term has nothing in it from outside: no variable, no
    /// metavariable (see [`closed`]).
    fn is_closed(&self, c: &Core) -> bool {
        closed(c, 0, &mut self.found.closed.borrow_mut())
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
        let c = settled(c);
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
        match settled(c) {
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

    /// The environment of a term under `lvl` binders, each variable standing
    /// for itself, but the one at `at`, which stands for `v`.
    fn env_with(&self, lvl: Lvl, at: Option<(Lvl, Rc<Value>)>) -> Env {
        (0..lvl).fold(Env::empty(), |env, l| match &at {
            Some((a, v)) if *a == l => env.push(v.clone()),
            _ => env.push(super::value::vvar(l, "_")),
        })
    }

    /// What a test computes to where the variable at `at` is `v`: `True` or
    /// `False`, or `None` where it does not come to one.
    fn tried(&self, test: &Core, lvl: Lvl, at: Option<(Lvl, Rc<Value>)>) -> Option<bool> {
        let env = self.env_with(lvl, at);
        match &*self.chk.sharing(|| self.resolved(self.chk.eval(&env, test))) {
            Value::Lit(idyllic_ast::Lit::Bool(b)) => Some(*b),
            _ => None,
        }
    }

    /// The variables known to be natural numbers, by level, each with its
    /// data type.
    fn nat_levels(&self, below: Lvl) -> Vec<(Lvl, usize)> {
        let base = self.base;
        self.nat_of.iter().enumerate().filter_map(|(i, d)| Some((base + i, (*d)?))).filter(|(l, _)| *l < below).collect()
    }

    /// A term with each call of a trait's method at an instance that is a
    /// record written out, `(==) @Nat @instance`, made the field of that
    /// record, `equal`: what running it does. (A method stays a call where
    /// it is evaluated in a type, see [`Checker::opened`], so a test of a
    /// natural number written with `==` would compute to nothing there.)
    fn methods_of_instances(&self, c: &Core) -> Rc<Core> {
        // (a copy of the top alone: what is under it is shared)
        self.methods_in(&Rc::new(c.clone()), &mut METHOD_FUEL.clone(), &mut HashMap::new())
    }

    /// [`Walk::methods_of_instances`], each shared part once, by its address,
    /// and what has none left as it was.
    fn methods_in(&self, c: &Rc<Core>, fuel: &mut usize, done: &mut HashMap<*const Core, Rc<Core>>) -> Rc<Core> {
        if let Some(d) = done.get(&Rc::as_ptr(c)) {
            return d.clone();
        }
        let out = self.methods_here(c, fuel, done);
        done.insert(Rc::as_ptr(c), out.clone());
        out
    }

    fn methods_here(&self, c: &Rc<Core>, fuel: &mut usize, done: &mut HashMap<*const Core, Rc<Core>>) -> Rc<Core> {
        if *fuel > 0 {
            let (head, args) = super::follow::spine(c);
            if let Core::Opaque(m, _) = head {
                if let Some(k) = self.chk.method_field(*m) {
                    let n = self.chk.definition(*m).map_or(0, |d| lambdas_of(&d.core).0);
                    if let Some(field) = args.get(n.wrapping_sub(1)).filter(|_| n > 0).and_then(|dict| self.instance_field(dict, k)) {
                        *fuel -= 1;
                        let applied = args[n..].iter().fold(field, |f, a| Rc::new(Core::App(f, a.clone())));
                        return self.methods_in(&applied, fuel, done);
                    }
                }
            }
        }
        match &**c {
            Core::App(g, a) => {
                let (g2, a2) = (self.methods_in(g, fuel, done), self.methods_in(a, fuel, done));
                if Rc::ptr_eq(g, &g2) && Rc::ptr_eq(a, &a2) { c.clone() } else { Rc::new(Core::App(g2, a2)) }
            }
            Core::Runtime(note, inner) => {
                let i2 = self.methods_in(inner, fuel, done);
                if Rc::ptr_eq(inner, &i2) { c.clone() } else { Rc::new(Core::Runtime(note.clone(), i2)) }
            }
            Core::Case(scrutinee, alts) => {
                let s2 = self.methods_in(scrutinee, fuel, done);
                let bodies: Vec<Rc<Core>> = alts.iter().map(|a| self.methods_in(&a.body, fuel, done)).collect();
                if Rc::ptr_eq(scrutinee, &s2) && alts.iter().zip(&bodies).all(|(a, b)| Rc::ptr_eq(&a.body, b)) {
                    return c.clone();
                }
                let alts = alts.iter().zip(bodies).map(|(a, body)| CaseAlt { body, ..a.clone() }).collect();
                Rc::new(Core::Case(s2, Rc::new(alts)))
            }
            _ => c.clone(),
        }
    }

    /// A value forced, and where it is a call of a trait's method at an
    /// instance that is a record written out, that method of it, applied
    /// (see [`Walk::methods_of_instances`]): as a default method of the
    /// instance's is, which calls another of the trait's methods at it.
    fn resolved(&self, v: Rc<Value>) -> Rc<Value> {
        let mut v = self.chk.force(v);
        for _ in 0..METHOD_FUEL {
            let Value::Opaque(m, _, sp) = &*v else { break };
            let Some(k) = self.chk.method_field(*m) else { break };
            let n = self.chk.definition(*m).map_or(0, |d| lambdas_of(&d.core).0);
            let Some(Elim::App(dict)) = sp.get(n.wrapping_sub(1)).filter(|_| n > 0) else { break };
            let Value::Opaque(inst, _, isp) = &*self.chk.force(dict.clone()) else { break };
            let Some(field) = self.instance_field_of(*inst, k).filter(|_| isp.is_empty()) else { break };
            let method = self.chk.eval(&Env::empty(), &field);
            v = self.chk.force(self.chk.apply_spine(method, &sp[n..]));
        }
        v
    }

    /// The field `k` of an instance given as a constant whose definition is
    /// a record written out, with nothing from around it.
    fn instance_field(&self, dict: &Core, k: usize) -> Option<Rc<Core>> {
        let Core::Opaque(inst, _) = bare(dict) else { return None };
        self.instance_field_of(*inst, k)
    }

    fn instance_field_of(&self, inst: usize, k: usize) -> Option<Rc<Core>> {
        let d = self.chk.definition(inst).filter(|d| d.local == 0 && d.around.is_empty() && d.arity == 0)?;
        let (head, args) = super::follow::spine(&d.core);
        let Core::Opaque(ctor, _) = head else { return None };
        let info = self.chk.ctors.get(ctor).filter(|i| self.chk.traits.contains(&i.data) && args.len() == i.params + i.fields)?;
        args.get(info.params + k).cloned()
    }

    /// The least a test around here says the variable at `l`, of the
    /// natural numbers `data`, is.
    fn nat_floor(&self, l: Lvl, data: usize) -> u128 {
        self.nat_facts.iter().filter(|(v, d, _)| *v == l && *d == data).map(|(.., k)| *k).max().unwrap_or(0)
    }

    /// What a test says of a natural number, on the branch where it gives
    /// one `Bool` or the other: whatever the test is, it is tried with the
    /// variable at each number from the least known, `0` at first, and
    /// where it gives the same answer for each up to `k` (or for
    /// [`NAT_TRIES`] of them), the variable is at least `k` where it gives the
    /// other. So `i == 0` says `i` is at least 1 where it is `False`, and
    /// `i > 0` says so where it is `True`, as do `not (i == 0)`, `isZero i`
    /// and any test of a definition of the program's own that is seen to end:
    /// nothing is trusted, it is computed. One that gives the same however
    /// the variable is says nothing of it.
    fn nat_floors(&self, test: &Core, lvl: Lvl) -> Vec<(NatFact, bool)> {
        let levels = self.nat_levels(lvl);
        if levels.is_empty() {
            return Vec::new();
        }
        let test = &*self.methods_of_instances(test);
        if self.tried(test, lvl, None).is_some() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (l, data) in levels {
            let from = self.nat_floor(l, data);
            let at = |k: u128| Some((l, NatSum::number(data, k).into_value()));
            let Some(first) = self.tried(test, lvl, at(from)) else { continue };
            let mut k = from + 1;
            while k < from + NAT_TRIES && self.tried(test, lvl, at(k)) == Some(first) {
                k += 1;
            }
            out.push(((l, data, k), !first));
        }
        out
    }

    /// `a` with the variable at `l`, of the natural numbers `data`, made
    /// `k` more than a new variable: whether it is that variable plus less
    /// than `k`, and so smaller than the variable at `l` was.
    fn less_than_given(&self, a: &Core, lvl: Lvl, (l, data, k): NatFact) -> bool {
        let fresh = super::value::vvar(lvl, "_");
        let mut given = self.chk.to_nat(data, fresh);
        given.constant = k;
        let env = self.env_with(lvl, Some((l, given.into_value())));
        let a = self.methods_of_instances(a);
        let got = self.chk.to_nat(data, self.chk.sharing(|| self.resolved(self.chk.eval(&env, &a))));
        let [(_, atom, 1)] = &got.atoms[..] else { return false };
        got.constant < k && matches!(&*self.chk.force(atom.clone()), Value::Rigid(v, _, sp) if *v == lvl && sp.is_empty())
    }

    /// Of an argument that is no variable split out of a parameter: whether
    /// it is a natural number less than one that is, where a test around
    /// here says that one is at least a number: `i - 1` where `i == 0` is
    /// `False`. It is computed with that one that number more than a new
    /// variable, `S k` for `i`, and it is smaller if what it comes to is
    /// that variable plus less: `S k - 1` is `k`. (Whatever `-` is: it is
    /// computed, not trusted.)
    fn nat_smaller(&self, a: &Core, lvl: Lvl) -> Origin {
        if self.nat_facts.is_empty() || self.is_closed(a) {
            return None;
        }
        self.nat_facts.iter().filter(|(.., k)| *k >= 1).find_map(|&(l, data, k)| {
            let (p, _) = self.origin.get(l.checked_sub(self.base)?).copied().flatten()?;
            self.less_than_given(a, lvl, (l, data, k)).then_some((p, Rel::Smaller))
        })
    }

    /// Whether an argument is a natural number counted down from a variable
    /// a parameter is, or is a piece of: one less than it, where it is the
    /// successor of something (see [`Walk::nat_smaller`]). What a test that it
    /// is not zero would have made smaller.
    fn nat_decrement(&self, a: &Core, lvl: Lvl) -> bool {
        if self.is_closed(a) || matches!(settled(a), Core::Var(..)) {
            return false;
        }
        let known = |l: Lvl| self.origin.get(l - self.base).copied().flatten().is_some();
        self.nat_levels(lvl).into_iter().any(|(l, data)| known(l) && self.less_than_given(a, lvl, (l, data, 1)))
    }

    /// The summary of a call of a definition of `m` parameters with `args`.
    pub(super) fn summary(&mut self, m: usize, args: &[Option<&Core>], lvl: Lvl) -> Summary {
        let n = self.params;
        let origins: Vec<Origin> = (0..m).map(|j| args.get(j).copied().flatten().and_then(|a| self.origin_of(a, lvl))).collect();
        let params: Vec<Option<usize>> = (0..m).map(|j| args.get(j).copied().flatten().and_then(|a| self.param(a, lvl))).collect();
        let steps: Vec<Option<(usize, i64)>> = (0..m).map(|j| args.get(j).copied().flatten().and_then(|a| self.stepped(a, lvl))).collect();
        for &(p, k) in steps.iter().flatten() {
            if k < 0 && !self.below(p) {
                self.found.counted = Counted::Down;
            } else if k > 0 && !self.above(p) && !self.under_param(p) && self.found.counted == Counted::No {
                self.found.counted = Counted::Up;
            } else if self.found.counted == Counted::No {
                let bounded = if k < 0 {
                    self.below_by(p, -k)
                } else {
                    self.above_by(p, k) || self.under_param_by(p, None, k)
                };
                if !bounded {
                    self.found.counted = Counted::Past;
                }
            }
        }
        if self.found.counted == Counted::No
            && (0..m).any(|j| origins[j].is_none() && args.get(j).copied().flatten().is_some_and(|a| self.nat_decrement(a, lvl)))
        {
            // (that one is smaller than it came, where it is, is looked for
            // below; one that is not counts down with nothing to stop it)
            let smaller = (0..m).any(|j| origins[j].is_none() && args.get(j).copied().flatten().and_then(|a| self.nat_smaller(a, lvl)).is_some());
            if !smaller {
                self.found.counted = Counted::NatDown;
            }
        }
        let from = |s: Slot, rel: Rel| place(s, n).map(|i| (i, rel));
        (0..slots(m))
            .map(|c| match slot(c, m) {
                Slot::Param(j) => origins[j].or_else(|| args.get(j).copied().flatten().and_then(|a| self.nat_smaller(a, lvl))),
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

    fn under(&mut self, n: usize, origin: Origin, body: &Core, lvl: Lvl) {
        self.under_nat(n, origin, None, body, lvl);
    }

    /// The same, the variables of a data type of natural numbers, if `nat`.
    fn under_nat(&mut self, n: usize, origin: Origin, nat: Option<usize>, body: &Core, lvl: Lvl) {
        self.origin.extend(std::iter::repeat_n(origin, n));
        self.nat_of.extend(std::iter::repeat_n(nat, n));
        self.term(body, lvl + n);
        self.origin.truncate(self.origin.len() - n);
        self.nat_of.truncate(self.nat_of.len() - n);
    }

    /// Whether a term mentions a member of the group, as only such a term
    /// can have a call of one in it.
    pub(super) fn mentions_member(&mut self, c: &Core) -> bool {
        if let Some(&known) = self.found.mentions.get(&(c as *const Core)) {
            return known;
        }
        let mentions = match c {
            Core::Opaque(u, _) => match self.callees {
                Callees::Group(index, _) => index.contains_key(u),
                Callees::Followed(graph) => graph.borrow().is_member(*u),
            },
            _ => {
                let mut any = false;
                c.each_child(&mut |k| any = any || self.mentions_member(k));
                any
            }
        };
        self.found.mentions.insert(c, mentions);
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
    pub(super) fn term(&mut self, c: &Core, lvl: Lvl) {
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

    fn term_here(&mut self, c: &Core, lvl: Lvl) {
        if !self.mentions_member(c) {
            return;
        }
        let mut facts = self.facts.clone();
        facts.sort_unstable();
        let mut nat_facts = self.nat_facts.clone();
        nat_facts.sort_unstable();
        let known = (self.origin.clone(), self.splits.clone(), facts, nat_facts, self.credit);
        if !self.walked.insert((c, lvl, known)) {
            return;
        }
        let credit = self.credit;
        // what is run first gives nothing: it is run as often as what it is
        // beside is observed, or less
        if let Some((v, then)) = after_term(c) {
            match self.callees {
                Callees::Followed(graph) => self.thrown_away(graph, v, lvl),
                Callees::Group(..) => self.term(v, lvl),
            }
            return self.term(then, lvl);
        }
        if let Callees::Followed(graph) = self.callees {
            if self.followed(graph, c, lvl) {
                return;
            }
        }
        match c {
            // (what a function gives, given its argument, is what it gives)
            Core::Lam(_, body) => self.under(1, None, body, lvl),
            Core::Pi { grade, in_type, dom, cod, .. } => {
                self.credit = None;
                self.term(grade, lvl);
                self.term(in_type, lvl);
                self.term(dom, lvl);
                self.under(1, None, cod, lvl);
            }
            Core::Let(_, e, body) => {
                self.term_at(None, e, lvl);
                let o = self.origin_of(e, lvl);
                self.under(1, o, body, lvl);
            }
            // what comes out of a split is smaller than what went in; and a
            // branch of a test knows what the test said
            Core::Case(scrutinee, alts) => {
                // (one on what is the same wherever it is, left a call, goes
                // the one way it goes: see `Checker::judging`)
                if !self.mentions_member(scrutinee) {
                    if let Some((alt, _)) = self.chosen(scrutinee, alts) {
                        return self.under(alt.vars.len(), None, &alt.body, lvl);
                    }
                }
                self.term_at(None, scrutinee, lvl);
                let whole = self.origin_of(scrutinee, lvl);
                let o = whole.map(|(p, _)| (p, Rel::Smaller));
                let test = self.condition(scrutinee, lvl);
                let nat_tests = if alts.iter().any(|a| matches!(a.head, super::core::Head::Bool(_))) {
                    self.nat_floors(scrutinee, lvl)
                } else {
                    Vec::new()
                };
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
                    let before = self.nat_facts.len();
                    if let super::core::Head::Bool(b) = alt.head {
                        self.nat_facts.extend(nat_tests.iter().filter(|(.., on)| *on == b).map(|(f, _)| *f));
                    }
                    // (what a successor holds is of its type)
                    let nat = match alt.head {
                        super::core::Head::Con(c) if alt.vars.len() == 1 => match self.chk.nat_role(c) {
                            super::nats::NatRole::Succ(d) => Some(d),
                            _ => None,
                        },
                        _ => None,
                    };
                    self.under_nat(alt.vars.len(), o, nat, &alt.body, lvl);
                    self.nat_facts.truncate(before);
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
                // (a thunk is a `cocase` with one destructor, `force`: what
                // `delay`'s function gives is observed once more than the
                // thunk, and what `force` is given once more than what it
                // gives)
                if let Core::Opaque(u, _) = head {
                    let native = self.chk.natives.get(u).map(|n| n.native);
                    match (native, args.last().map(|f| bare(f))) {
                        (Some(Native::ThunkDelay), Some(Core::Lam(_, body))) if args.len() == 2 => {
                            self.term(args[0], lvl);
                            self.found.corecursive |= credit.is_some();
                            self.credit = credit.map(|k| k + 1);
                            self.under(1, None, body, lvl);
                            self.credit = credit;
                            return;
                        }
                        (Some(Native::ThunkForce), Some(t)) if args.len() == 2 => {
                            self.term(args[0], lvl);
                            return self.term_at(credit.map(|k| k - 1), t, lvl);
                        }
                        _ => {}
                    }
                }
                if let Core::Opaque(u, _) = head {
                    let member = match self.callees {
                        Callees::Group(index, arities) => index.get(u).map(|&to| (to, arities[to])),
                        Callees::Followed(_) => None,
                    };
                    if let Some((to, m)) = member {
                        let summary = self.summary(m, &args.iter().map(|a| Some(*a)).collect::<Vec<_>>(), lvl);
                        self.found.calls.insert((self.from, to, summary));
                    } else if self.chk.ctors.contains_key(u) {
                        given = credit;
                    }
                } else {
                    self.term(head, lvl);
                }
                for a in args {
                    self.term_at(given, a, lvl);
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
            Core::Once(a) => {
                self.credit = None;
                self.term(a, lvl);
            }
            Core::Runtime(_, a) => self.term(a, lvl),
            // what is observed is observed once more than what that gives
            Core::Proj(a, ..) => self.term_at(credit.map(|k| k - 1), a, lvl),
            // a call in a method is made when the method is observed: once
            // more than what the `cocase` gives is
            Core::Cocase(ms) => {
                self.found.corecursive |= credit.is_some();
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

/// A term without the notes on it, which mean nothing here.
fn bare(mut c: &Core) -> &Core {
    while let Core::Runtime(Note::Binds { .. } | Note::At(_), inner) = c {
        c = inner;
    }
    c
}

/// A term without what is run before it (see [`super::judging`]).
fn settled(mut c: &Core) -> &Core {
    while let Some((_, then)) = after_term(c) {
        c = then;
    }
    c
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
///
/// Only the ways round of the definitions `judged` are looked at: of others
/// it is known that they end, but for what they call of those.
pub(super) fn terminates(calls: HashSet<Call>, sizes: &[usize], judged: &dyn Fn(usize) -> bool) -> bool {
    // (no way round goes from one lot of definitions to another)
    let mut called = vec![Vec::new(); sizes.len()];
    calls.iter().for_each(|(f, g, _)| called[*f].push(*g));
    let mut round = vec![0; sizes.len()];
    for (c, members) in super::positivity::strongly_connected(&called).into_iter().enumerate() {
        members.into_iter().for_each(|f| round[f] = c);
    }
    let calls: Vec<Call> = calls.into_iter().filter(|(f, g, _)| round[*f] == round[*g]).collect();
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
        if f == g && judged(f) && !shrinks_round(&m) {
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
