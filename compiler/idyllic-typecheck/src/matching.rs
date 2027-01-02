//! The match compiler: equations and `case` alternatives, elaborated to case
//! trees, with dependent matching.
//!
//! This follows Cockx & Abel, *Elaborating Dependent (Co)pattern Matching*
//! (ICFP 2018), without copatterns.  A definition by equations is a list of
//! *problems*, one per equation: patterns waiting to be matched against the
//! arguments.  The first problem decides what happens next:
//!
//! * while it has patterns left over, the goal must be a function type, and
//!   its argument is bound, for every problem's next pattern to be matched
//!   against (**intro**);
//! * once each of its patterns is either a variable (a name for what it is
//!   matched against) or a constructor or literal that agrees with what it is
//!   matched against, it has won: its right-hand side is checked, with its
//!   names bound (**done**);
//! * a constructor that disagrees means the equation does not apply here,
//!   and it is dropped;
//! * a constructor or literal matched against a *variable* is where the tree
//!   branches (**split**).  For each constructor of the variable's type,
//!   the constructor's arguments become new variables, and the variable is
//!   unified with the constructor applied to them — and the type's indices
//!   with the constructor's.
//!
//! That unification is what makes matching dependent.  Its variables are the
//! context's: solving one *refines* the context, defining the variable as
//! its solution everywhere, in the goal and in the types of other variables
//! alike.  Matching `xs : Vec n a` against `Cons x rest` defines `n` as
//! `S m` for a new `m`, so the goal `Vec (n + k) a` becomes `Vec (S m + k) a`.
//! Where unification finds two different constructors, the case cannot
//! happen, and needs no alternative: `head : Vec (S n) a -> a` has no `Nil`
//! case to write.  Where it finds neither agreement nor disagreement (two
//! stuck function calls, say), that is reported.
//!
//! A variable split on is used once, like any scrutinee, and the variables
//! a constructor's arguments become have that argument's grade: the fields
//! of a data type are linear, its erased arguments erased.  A name in a
//! pattern is another name for the variable it matched, not a new variable,
//! so its uses are that variable's.
//!
//! When no problem is left for some branch, that case is missing, and is
//! reported as a pattern, unless one of its variables has a type none of
//! whose constructors it can be: then the case cannot happen, and a `case`
//! with no alternatives disposes of it, as Agda's absurd patterns do.  An
//! equation that no branch ever reaches is reported as unreachable if one
//! before it won where it was still in the running, and as impossible if
//! none did: then no value matches it at all.  Axiom K holds: a variable may
//! be unified with itself, and that is simply dropped.
//!
//! **Copatterns** (docs/CODATA.md) are the rest of Cockx & Abel's paper: an
//! equation `(f p).D q = e` has the patterns `p`, `.D` and `q`, and where
//! the first problem's next one is a projection `.D`, the goal must be a
//! codata type, and the tree splits on its *result* (**result split**): a
//! `cocase` with a method for each destructor, under which each problem
//! whose next pattern names that destructor goes on, against what the
//! destructor gives. A destructor no problem names is reported missing. A
//! `cocase` term is a function of no arguments by such equations.

use super::core::{CaseAlt, CoMethod, Core, Head, Lvl, Note};
use super::value::{vvar, Closure, Elim, Env, NatSum, Poly, VTy, Value};
use super::{BinderInfo, Checker, Ctx, TypeErrorKind, Usage};
use crate::grade::Grade;
use idyllic_ast::{Icit, Lit};
use idyllic_builtins::{Builtin, Prim};
use idyllic_hir::{self as hir, NodeId, PatKind, TermKind};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

/// What a pattern is matched against.
#[derive(Clone)]
enum Target {
    /// A slot of the context, by level: an argument, or a constructor's
    /// argument that matching bound.
    Slot(Lvl),
    /// A part of a value that unification worked out, with its type: the
    /// `k` in `S k`, when a variable was found to be `S (S j)`.  A name
    /// bound to one is erased: it is known only to the types.
    Value(Rc<Value>, VTy),
}

/// One equation (or alternative) on its way through the match compiler.
#[derive(Clone)]
struct Problem<'a> {
    clause: &'a hir::Clause,
    /// its position among its siblings
    index: usize,
    /// patterns for arguments not bound yet
    pending: &'a [hir::Pattern],
    /// patterns and what they are matched against, not yet settled
    constraints: Vec<(&'a hir::Pattern, Target)>,
    /// names, settled: the pattern they come from, and what they name
    bindings: Vec<(NodeId, &'a hir::Ident, Target)>,
    /// dot patterns, to check once the case is known
    dots: Vec<(&'a hir::Term, Target)>,
    /// the slot each of the clause's own patterns was matched against, in
    /// their order: what the equations under a `with` match theirs against
    tops: Vec<Lvl>,
}

impl<'a> Problem<'a> {
    fn new(clause: &'a hir::Clause, index: usize, pending: &'a [hir::Pattern], constraints: Vec<(&'a hir::Pattern, Target)>) -> Self {
        let tops = constraints.iter().filter_map(|(_, t)| match t {
            Target::Slot(k) => Some(*k),
            Target::Value(..) => None,
        });
        let tops = tops.collect();
        Problem { clause, index, pending, constraints, bindings: Vec::new(), dots: Vec::new(), tops }
    }
}

/// What one match elaboration has found out along the way.
struct Matcher {
    /// the `case` or the function, for errors about the whole
    node: NodeId,
    /// which clauses some case reaches
    used: Vec<bool>,
    /// which clauses were still in the running where another won: one
    /// that never was, and is never reached, matches no value at all
    shadowed: Vec<bool>,
    /// the cases no clause covers, as patterns
    missing: Vec<String>,
    /// the slots of what is matched, in order, to describe a case by
    args: Vec<Lvl>,
    /// and their types, as they were before any matching
    arg_types: Vec<VTy>,
    /// the slots matching bound that no pattern named
    unnamed: std::collections::HashSet<Lvl>,
    /// the signature's names for the implicit binders no pattern takes
    quantified: Vec<hir::Ident>,
    /// The case just looked at is one the checker disposed of itself, as
    /// nothing can be it: how it uses its variables is not for the equations
    /// to answer for.
    absurd: bool,
    /// Something was wrong, and has been reported.  Coverage and usage then
    /// say nothing: the missing cases would be the ones the error hid.
    failed: bool,
}

/// What [`Checker::leave_effects`] calls an alternative.
const ALTERNATIVE: &str = "an alternative of this";

/// What to do with the first problem.
enum Step {
    /// every pattern settled: this is the case
    Done,
    /// a constructor disagrees: not this equation
    Fails,
    /// a constructor or literal waits on the variable in this slot
    Split(Lvl, Split),
    /// an error, reported
    Failed,
}

enum Split {
    /// into the constructors of its type (a data type, or `Bool`)
    Con,
    /// on whether it is this number
    Lit(Lit),
}

/// The result of unifying a constructor's indices with a variable's.
enum Unified {
    /// possible; the context with what was learned, and the substitution
    /// that learned it (none if nothing was), as an environment
    Refined(Ctx, Option<Env>),
    /// not possible: two different constructors
    Absurd,
    /// cannot tell
    Stuck(Rc<Value>, Rc<Value>),
}

/// A constructor's arguments, bound as new variables for one alternative:
/// each one's slot, usage key, name and grade.
type Telescope = Vec<(Lvl, usize, String, Rc<Value>)>;

impl Checker {
    /// A function defined by equations, against its type.
    pub(super) fn elab_match(&mut self, ctx: &Ctx, nid: NodeId, clauses: &[hir::Clause], goal: VTy) -> (Rc<Core>, Usage) {
        let unfolded = self.unfold_match_patterns(ctx, clauses);
        let (clauses, set_aside) = match &unfolded {
            Some((cs, bad)) => (&cs[..], bad.clone()),
            None => (clauses, vec![false; clauses.len()]),
        };
        // (an implicit pattern, `{p}`, is for an argument written nowhere,
        // so does not count)
        let arity = clauses.first().map_or(0, |c| explicit_patterns(&c.pats));
        let mut problems = Vec::new();
        for (index, clause) in clauses.iter().enumerate() {
            let given = explicit_patterns(&clause.pats);
            if set_aside[index] {
                continue;
            }
            if given == arity {
                problems.push(Problem::new(clause, index, &clause.pats, Vec::new()));
            } else {
                self.error(clause.id, TypeErrorKind::ClauseArity { expected: arity, given });
            }
        }
        // without the equation that was dropped, coverage would be wrong
        let failed = problems.len() < clauses.len();
        self.run_match(ctx, nid, clauses, problems, goal, Vec::new(), failed)
    }

    /// A function defined by equations, with no signature: its type is
    /// worked out from them, starting from nothing but how many arguments
    /// it takes.
    pub(super) fn infer_match(&mut self, ctx: &Ctx, nid: NodeId, clauses: &[hir::Clause]) -> (Rc<Core>, VTy, Usage) {
        let arity = clauses.first().map_or(0, |c| explicit_patterns(&c.pats));
        let mut under = ctx.clone();
        let mut doms = Vec::new();
        for _ in 0..arity {
            let d = self.fresh_meta(&under, nid, "the type of this argument");
            let dv = self.eval(&under.env, &d);
            doms.push(d);
            under = under.bind(None, "x", dv);
        }
        let cod = self.fresh_meta(&under, nid, "the result type of this function");
        let effects = self.fresh_meta(&under, nid, "the effects of this function");
        let row = (self.metas.len() - 1, under.bound_levels().count());
        let cod = Rc::new(Core::Comp(cod, effects));
        // (unnamed: an argument matched against a pattern has no name of
        // its own, and the result type does not mention it)
        let ty = doms.into_iter().rev().fold(cod, |acc, dom| {
            Rc::new(Core::Pi {
                name: "_".into(),
                icit: Icit::Explicit,
                grade: Core::grade(Grade::DEFAULT),
                in_type: Core::grade(Grade::DEFAULT_IN_TYPE),
                dom,
                cod: acc,
            })
        });
        let ty = self.eval(&ctx.env, &ty);
        let (core, usage) = self.elab_match(ctx, nid, clauses, ty.clone());
        // (all of it checked, what nothing was added to has none)
        self.close_meta(row.0, row.1);
        (core, ty, usage)
    }

    /// `case scrutinee of clauses`, against `expected` if there is one.
    ///
    /// A variable is matched where it is, so the match refines it: in each
    /// alternative, the variable *is* that alternative's constructor, in the
    /// goal and everywhere else.  Anything else is bound to a variable of
    /// its own first, which nothing else mentions.
    pub(super) fn case_of(
        &mut self,
        ctx: &Ctx,
        nid: NodeId,
        scrutinee: &hir::Term,
        clauses: &[hir::Clause],
        expected: Option<VTy>,
    ) -> (Rc<Core>, VTy, Usage) {
        let unfolded = self.unfold_match_patterns(ctx, clauses);
        let (clauses, set_aside) = match &unfolded {
            Some((cs, bad)) => (&cs[..], bad.clone()),
            None => (clauses, vec![false; clauses.len()]),
        };
        let (s_c, s_ty, mut s_usage) = self.infer(ctx, scrutinee);
        let (s_c, s_ty) = self.insert(ctx, scrutinee.id, s_c, s_ty, &mut s_usage);
        // (what a thunk holds is what is matched: no variable, then, to
        // split in place)
        let (s_c, s_ty, held) = match self.thunk_of(&s_ty) {
            Some(inner) => match self.forced(ctx, s_c.clone(), &inner) {
                Some(forced) => {
                    self.thunked.insert(scrutinee.id, false);
                    (forced, inner, true)
                }
                None => (s_c, s_ty, false),
            },
            None => (s_c, s_ty, false),
        };
        if matches!(*self.force(s_ty.clone()), Value::Error) {
            return (Rc::new(Core::Error), Rc::new(Value::Error), Usage::unknown());
        }
        let goal = match expected {
            Some(ty) => ty,
            None => {
                let c = self.fresh_meta(ctx, nid, "the type of this case");
                self.eval(&ctx.env, &c)
            }
        };
        let failed = set_aside.contains(&true);
        let problems = |slot: Lvl| -> Vec<Problem<'_>> {
            clauses
                .iter()
                .enumerate()
                .filter(|(i, _)| !set_aside[*i])
                .map(|(i, c)| Problem::new(c, i, &[], c.pats.iter().map(|p| (p, Target::Slot(slot))).collect()))
                .collect()
        };
        // `if 1 then ..`: say so about the condition, once
        let bool_pattern =
            |c: &hir::Clause| matches!(c.pats.first().map(|p| &peel(p).kind), Some(PatKind::Lit(Lit::Bool(_))));
        if clauses.iter().any(bool_pattern) {
            let want = Rc::new(Value::LitTy(Builtin::Bool));
            if !self.unify(ctx.lvl, s_ty.clone(), want.clone()) {
                let (expected, actual) = (self.quote(ctx.lvl, want), self.quote(ctx.lvl, s_ty));
                self.error_in(ctx, scrutinee.id, TypeErrorKind::Mismatch { expected, actual });
                self.abandon(&goal);
                return (Rc::new(Core::Error), Rc::new(Value::Error), Usage::unknown());
            }
        }
        // `\(a, b) -> ..`, `let (a, b) = f x in ..`: with nothing yet to say
        // what is matched, it is of the data type of the constructor its
        // patterns start with, its parameters to be worked out; and so is
        // a part of it that nothing has said, `case (a, b) of (Just x, y)`
        // where `a` and `b` are a lambda's, each clause saying what it can
        for first in clauses.iter().filter_map(|c| c.pats.first().filter(|p| matches!(peel(p).kind, PatKind::Con(..)))) {
            self.refine_to_pattern(ctx, nid, &s_ty, first);
        }
        // (a top-level definition with effects is no variable to refine: to
        // look at it has them)
        let variable = match &scrutinee.kind {
            TermKind::Var(x) if !held && self.effects_of(&s_usage).is_none() => ctx.bound_slot(x),
            _ => None,
        };
        match variable {
            // its use is the split's, if there is one
            Some(k) => {
                let (core, usage) = self.run_match(ctx, nid, clauses, problems(k), goal.clone(), vec![k], failed);
                (core, goal, usage)
            }
            None => {
                let key = self.fresh_key();
                // a value with nothing inside (a truth value, a number, an
                // enumeration's) is looked at once, which is all a match
                // does with it; one with fields, where a binder that says
                // nothing may be used as often as wanted, has the tightest
                // grade its fields' uses allow, as a parameter that says
                // none does: `case k () of (x, rest) -> ..` resumes `k`
                // once. (In a linear module, or of a linear type, the
                // fields have the default grade, and say so where they are
                // used too often.)
                let inferred = !self.fieldless(&s_ty) && self.default_grade() == Grade::ANY && !self.is_linear(&s_ty);
                let (grade, meta) = if self.fieldless(&s_ty) {
                    (Some(Poly::constant(Grade::ONE).into_value()), None)
                } else if inferred {
                    let (c, v) = self.inferred_grade(ctx, nid, "the matched value");
                    let Core::Meta(m) = &*c else { unreachable!("an inferred grade is a meta") };
                    (Some(v), Some(*m))
                } else {
                    (None, None)
                };
                let ctx2 = ctx.bind_keyed(key, "_", s_ty, grade);
                let (core, mut usage) =
                    self.run_match(&ctx2, nid, clauses, problems(ctx.lvl), goal.clone(), vec![ctx.lvl], failed);
                self.leave_matched(&ctx2, nid, key, clauses.iter().filter_map(|c| c.pats.first()), &usage);
                self.leave_effects(&ctx2, ctx.lvl, nid, ALTERNATIVE, &mut usage);
                // what the scrutinee uses, as often as its variable is used
                let mut n = usage.take(Some(key));
                if let Some(m) = meta {
                    let used = (!usage.is_unknown()).then_some(&n);
                    self.settle_grade(m, used, false);
                    n = self.renormalise(&n);
                }
                (Rc::new(Core::Let("_".into(), s_c, core)), goal, usage + s_usage.scale(&n))
            }
        }
    }

    /// What is matched against `pat`, of type `ty`, where nothing else has
    /// said what that is (`\(a, (b, c)) -> ..`): of the data type of the
    /// constructor the pattern is, its parameters to be worked out, and so
    /// on into its fields' patterns. Only for a data type with no indices,
    /// whose every value any of its constructors may be, and a constructor
    /// that is not one of several meanings of its name; anything else is
    /// left for matching to say.
    fn refine_to_pattern(&mut self, ctx: &Ctx, nid: NodeId, ty: &VTy, pat: &hir::Pattern) {
        let pat = peel(pat);
        let PatKind::Con(c, args) = &pat.kind else { return };
        if self.overloads.contains_key(&pat.id) {
            return;
        }
        let Some(info) = c.unique.and_then(|u| self.ctors.get(&u)).cloned() else { return };
        let Some(ctor_ty) = c.unique.and_then(|u| self.constants.get(&u)).cloned() else { return };
        // the data type's kind: its parameters, and then `Type`
        let Some(mut kind) = self.constants.get(&info.data).cloned() else { return };
        for _ in 0..info.params {
            let Value::Pi { cod, .. } = &*self.force(kind.clone()) else { return };
            kind = self.apply(cod, Rc::new(Value::Error));
        }
        if !matches!(&*self.force(kind), Value::Type(_)) {
            return;
        }
        // its parameters: new metavariables where nothing says what is
        // matched, which its type is then; otherwise what that type says
        let params: Vec<Rc<Value>> = match &*self.force(ty.clone()) {
            Value::Flex(..) => (0..info.params)
                .map(|_| {
                    let m = self.fresh_meta(ctx, nid, "a parameter of the type matched");
                    self.eval(&ctx.env, &m)
                })
                .collect(),
            Value::Opaque(d, _, sp) if *d == info.data && sp.len() == info.params => {
                let mut params = Vec::new();
                for e in sp.iter() {
                    let Elim::App(v) = e else { return };
                    params.push(v.clone());
                }
                params
            }
            _ => return,
        };
        // the constructor's type at those: its fields' types, and its result,
        // which, with no indices, mentions no field
        let mut at = ctor_ty;
        for p in &params {
            let Value::Pi { cod, .. } = &*self.force(at.clone()) else { return };
            at = self.apply(cod, p.clone());
        }
        let mut fields = Vec::new();
        for _ in 0..info.fields {
            let Value::Pi { dom, cod, .. } = &*self.force(at.clone()) else { return };
            fields.push(dom.clone());
            at = self.apply(cod, Rc::new(Value::Error));
        }
        let result = match &*self.force(at.clone()) {
            Value::Comp(b, _) => b.clone(),
            _ => at,
        };
        if !matches!(&*self.force(result.clone()), Value::Opaque(d, _, _) if *d == info.data) {
            return;
        }
        if matches!(&*self.force(ty.clone()), Value::Flex(..)) && !self.unify(ctx.lvl, ty.clone(), result) {
            return;
        }
        if args.len() == fields.len() {
            for (arg, field) in args.iter().zip(fields) {
                self.refine_to_pattern(ctx, nid, &field, arg);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_match(
        &mut self,
        ctx: &Ctx,
        nid: NodeId,
        clauses: &[hir::Clause],
        problems: Vec<Problem<'_>>,
        goal: VTy,
        args: Vec<Lvl>,
        failed: bool,
    ) -> (Rc<Core>, Usage) {
        let arg_types = args.iter().map(|&k| ctx.slot_ty(k).clone()).collect();
        let mut m = Matcher {
            node: nid,
            used: vec![false; clauses.len()],
            shadowed: vec![false; clauses.len()],
            missing: Vec::new(),
            args,
            arg_types,
            unnamed: Default::default(),
            quantified: std::mem::take(&mut self.quantified),
            absurd: false,
            failed,
        };
        let (core, usage) = self.tree(&mut m, ctx, problems, goal.clone());
        if m.failed {
            self.abandon(&goal);
            return (core, Usage::unknown());
        }
        if !m.missing.is_empty() {
            self.error(nid, TypeErrorKind::MissingCases(std::mem::take(&mut m.missing)));
        }
        for ((clause, used), shadowed) in clauses.iter().zip(&m.used).zip(&m.shadowed) {
            if !used && !matches!(clause.rhs, hir::Rhs::Impossible) && self.plausible(ctx, &m, clause) {
                // covered by the clauses before it, or matching nothing at
                // all: then it is a case that cannot happen, and says so
                let kind = if *shadowed { TypeErrorKind::UnreachableClause } else { TypeErrorKind::ImpossibleClause };
                self.error(clause.id, kind);
            }
        }
        (core, usage)
    }

    fn tree(&mut self, m: &mut Matcher, ctx: &Ctx, mut problems: Vec<Problem<'_>>, goal: VTy) -> (Rc<Core>, Usage) {
        loop {
            let Some(first) = problems.first_mut() else {
                // a value of a codata type with no destructors is the
                // `cocase` with no methods, Agda's absurd copattern: there is
                // nothing to say of it
                if let Value::Opaque(d, _, _) = &*self.force(goal.clone()) {
                    if self.codatas.get(d).is_some_and(Vec::is_empty) {
                        let ty = self.quote(ctx.lvl, goal.clone());
                        return (Rc::new(Core::Runtime(Note::Has(ty), Rc::new(Core::Cocase(Rc::new(Vec::new()))))), Usage::none());
                    }
                }
                // no equation is left for this case, which is fine if it
                // cannot happen: an argument of a type none of whose
                // constructors it can be, as `LTE (S n) Z` (Agda's absurd
                // pattern, found for you)
                if let Some(found) = self.empty_split(m, ctx) {
                    m.absurd = true;
                    return found;
                }
                let case = self.describe(ctx, &m.args);
                if !m.missing.contains(&case) {
                    m.missing.push(case);
                }
                return (Rc::new(Core::Error), Usage::unknown());
            };
            if !first.pending.is_empty() {
                // `.D` next: split on the result, once the implicit
                // arguments before it are bound
                let projection = matches!(first.pending[0].kind, PatKind::Proj(_));
                let implicit = matches!(&*self.force(goal.clone()), Value::Pi { icit: Icit::Implicit | Icit::Auto, .. });
                if projection && !implicit {
                    return self.result_split(m, ctx, problems, goal);
                }
                return self.intro(m, ctx, problems, goal);
            }
            match self.simplify(ctx, first) {
                Step::Done => return self.leaf(m, ctx, problems, goal),
                Step::Split(k, how) => return self.split(m, ctx, problems, goal, k, how),
                Step::Fails => {
                    problems.remove(0);
                }
                Step::Failed => {
                    m.failed = true;
                    problems.remove(0);
                }
            }
        }
    }

    /// Bind the next argument, for every problem's next pattern.
    fn intro(&mut self, m: &mut Matcher, ctx: &Ctx, mut problems: Vec<Problem<'_>>, goal: VTy) -> (Rc<Core>, Usage) {
        let goal = self.force(goal);
        match &*goal {
            Value::Pi { name, icit, grade, dom, cod, .. } => {
                let lvl = ctx.lvl;
                // an implicit binder no pattern takes, which the signature
                // names: bound as that name
                let taken = problems.iter().any(|p| p.pending.first().and_then(|q| takes(q, *icit)).is_some());
                let quantified = match m.quantified.iter().position(|x| x.text == *name) {
                    Some(i) if *icit != Icit::Explicit && !taken => Some(m.quantified.remove(i)),
                    _ => None,
                };
                let key = quantified.as_ref().and_then(|x| x.unique).unwrap_or_else(|| self.fresh_key());
                // named after the first equation to name it (an implicit
                // argument may have no pattern)
                let named = problems.iter().find_map(|p| match p.pending.first().and_then(|q| takes(q, *icit)).map(|q| &q.kind) {
                    Some(PatKind::Var(x) | PatKind::As(x, _)) => Some(x.text.clone()),
                    _ => None,
                });
                if named.is_none() && name == "_" {
                    m.unnamed.insert(ctx.lvl);
                }
                let hint = named.unwrap_or_else(|| if name != "_" { name.clone() } else { "x".to_string() });
                let ctx2 = match &quantified {
                    Some(x) => ctx.bind(Some(x), &hint, dom.clone()).graded(grade),
                    None => ctx.bind_keyed(key, &hint, dom.clone(), Some(grade.clone())),
                };
                // an auto argument is one a search inside may find
                let ctx2 = if *icit == Icit::Auto { ctx2.auto_bound() } else { ctx2 };
                let ty = self.quote(ctx.lvl, dom.clone());
                // a clause's next pattern, if it is for this binder: an
                // explicit one for an explicit argument, `{p}` for an
                // implicit one and `@{p}` for an auto one (and one in braces
                // where an explicit argument is, misplaced)
                for p in &mut problems {
                    let Some((pat, rest)) = p.pending.split_first() else { continue };
                    if matches!(pat.kind, PatKind::Proj(_)) {
                        if *icit == Icit::Explicit {
                            self.error(pat.id, TypeErrorKind::MixedCopatterns);
                            m.failed = true;
                        }
                        continue;
                    }
                    let q = match takes(pat, *icit) {
                        Some(q) => q,
                        None if *icit == Icit::Explicit => {
                            self.error(pat.id, TypeErrorKind::MisplacedImplicitPattern);
                            m.failed = true;
                            let PatKind::Implicit(_, q) = &pat.kind else { unreachable!("only an implicit pattern is not taken") };
                            q
                        }
                        None => continue,
                    };
                    p.pending = rest;
                    self.record(pat.id, ty.clone());
                    p.constraints.push((q, Target::Slot(lvl)));
                    p.tops.push(lvl);
                }
                if *icit == Icit::Explicit || taken {
                    m.args.push(lvl);
                    m.arg_types.push(dom.clone());
                }
                let (cod, effects) = self.split_comp(self.apply(cod, vvar(lvl, hint.clone())));
                let (body, mut usage) = self.tree(m, &ctx2, problems, cod);
                // after an error, what was used is anyone's guess
                if m.failed {
                    usage = Usage::unknown();
                }
                // (held while they run, whose effects are taken next)
                if !usage.is_unknown() {
                    self.note_held(&ctx2, m.node, Some(&hint), dom, &usage);
                }
                // what the equations do is what calling the function does
                let div = self.says_div(&effects);
                self.close_effects(&ctx2, m.node, &mut usage, effects);
                self.leave_key(&ctx2, m.node, (Some(key), &hint), grade.clone(), &mut usage, false);
                let lam = self.lam(ctx, hint, grade, dom, body);
                if div {
                    self.note_div_part(&lam, super::elab::DivPart::Lambda);
                }
                (lam, usage)
            }
            // not known to be a function yet: make it one
            Value::Flex(..) => {
                let dom_c = self.fresh_meta(ctx, m.node, "the type of this argument");
                let dom = self.eval(&ctx.env, &dom_c);
                let ctx_arg = ctx.bind(None, "x", dom.clone());
                let cod_c = self.fresh_meta(&ctx_arg, m.node, "the result type of this function");
                let effects = self.fresh_meta(&ctx_arg, m.node, "the effects of this function");
                let row = (self.metas.len() - 1, ctx_arg.bound_levels().count());
                let cod_c = Rc::new(Core::Comp(cod_c, effects));
                let pi = Rc::new(Value::Pi {
                    name: "x".into(),
                    icit: Icit::Explicit,
                    grade: Poly::constant(Grade::DEFAULT).into_value(),
                    in_type: Poly::constant(Grade::DEFAULT_IN_TYPE).into_value(),
                    dom,
                    cod: Closure { env: ctx.env.clone(), body: cod_c },
                });
                if self.unify(ctx.lvl, goal.clone(), pi.clone()) {
                    let done = self.intro(m, ctx, problems, pi);
                    self.close_meta(row.0, row.1);
                    return done;
                }
                self.too_many_patterns(m, ctx, &problems, goal)
            }
            Value::Error => {
                m.failed = true;
                (Rc::new(Core::Error), Usage::unknown())
            }
            _ => self.too_many_patterns(m, ctx, &problems, goal),
        }
    }

    /// Split on the result: the first problem's next pattern is a
    /// copattern, `.D`, so what is defined is of a codata type, and is a
    /// `cocase` with a method for each of its destructors, in the order they
    /// are declared. Under each, the problems whose next pattern names it go
    /// on, against what it gives; a destructor that none names is missing.
    /// The methods are counted as a `case`'s alternatives are, joined, as
    /// only one of them runs each time the value is observed.
    fn result_split(&mut self, m: &mut Matcher, ctx: &Ctx, mut problems: Vec<Problem<'_>>, goal: VTy) -> (Rc<Core>, Usage) {
        let fail = |m: &mut Matcher| {
            m.failed = true;
            (Rc::new(Core::Error), Usage::unknown())
        };
        // (a `cocase` whose type is to be inferred is of one with no effects
        // of its own: what its methods do is up to their destructors' types)
        let (goal, _) = self.split_comp(goal);
        // the codata type, and its parameters; worked out from the
        // destructor named, if nothing says yet
        let named = |c: &Checker, p: &Problem<'_>| match &p.pending.first().map(|q| &q.kind) {
            Some(PatKind::Proj(d)) => d.unique.and_then(|u| c.dtors.get(&u)).map(|i| (i.data, i.data_name.clone(), i.params)),
            _ => None,
        };
        if let Value::Flex(..) = &*self.force(goal.clone()) {
            if let Some((data, data_name, params)) = named(self, &problems[0]) {
                let mut ty = Rc::new(Core::Opaque(data, data_name));
                for _ in 0..params {
                    let p = self.fresh_meta(ctx, m.node, "a parameter of the codata type");
                    ty = Rc::new(Core::App(ty, p));
                }
                let ty = self.eval(&ctx.env, &ty);
                if !self.unify(ctx.lvl, goal.clone(), ty) {
                    let q = self.quote(ctx.lvl, goal.clone());
                    self.error(problems[0].pending[0].id, TypeErrorKind::NotCodata(q));
                    return fail(m);
                }
            }
        }
        let forced = self.force(goal.clone());
        let (data, params) = match &*forced {
            Value::Opaque(d, _, sp) if self.codatas.contains_key(d) => {
                let params: Option<Vec<Rc<Value>>> = sp
                    .iter()
                    .map(|e| match e {
                        Elim::App(a) => Some(a.clone()),
                        _ => None,
                    })
                    .collect();
                match params {
                    Some(params) => (*d, params),
                    None => return fail(m),
                }
            }
            Value::Error => return fail(m),
            _ => {
                let q = self.quote(ctx.lvl, goal.clone());
                self.error(problems[0].pending[0].id, TypeErrorKind::NotCodata(q));
                return fail(m);
            }
        };
        let dtors = self.codatas[&data].clone();
        // each problem's destructor, by its position among the type's: the
        // one the renamer found, or the type's of that name
        let mut groups: Vec<Vec<Problem<'_>>> = vec![Vec::new(); dtors.len()];
        for mut p in problems.drain(..) {
            let Some((pat, rest)) = p.pending.split_first() else {
                self.error(p.clause.id, TypeErrorKind::MixedCopatterns);
                m.failed = true;
                continue;
            };
            let PatKind::Proj(d) = &pat.kind else {
                self.error(pat.id, TypeErrorKind::MixedCopatterns);
                m.failed = true;
                continue;
            };
            let by_unique = d.unique.and_then(|u| dtors.iter().position(|x| *x == u));
            let by_name = || dtors.iter().position(|x| self.dtors.get(x).is_some_and(|i| i.name == d.text));
            let Some(i) = by_unique.or_else(by_name) else {
                // (one the renamer found nothing for, it has said so of)
                if d.unique.is_some() {
                    let q = self.quote(ctx.lvl, goal.clone());
                    self.error(pat.id, TypeErrorKind::NoSuchDestructor { dtor: d.text.clone(), data: q });
                }
                m.failed = true;
                continue;
            };
            p.pending = rest;
            groups[i].push(p);
        }
        let mut methods: Vec<CoMethod> = Vec::new();
        let mut div = Vec::new();
        let mut parts: Vec<Usage> = Vec::new();
        let mut missing = Vec::new();
        for (dtor, mut group) in dtors.iter().copied().zip(groups) {
            let name = self.dtors[&dtor].name.clone();
            if group.is_empty() {
                missing.push(name);
                continue;
            }
            // what the destructor gives: its type at the parameters, and at
            // the value itself, which is the `cocase` so far (so a later
            // destructor's type may read an earlier one off it, as a
            // record's later field does)
            let mut ty = self.constants.get(&dtor).cloned().unwrap_or_else(|| Rc::new(Value::Error));
            for p in &params {
                ty = match &*self.force(ty) {
                    Value::Pi { cod, .. } => self.apply(cod, p.clone()),
                    _ => Rc::new(Value::Error),
                };
            }
            let itself = Rc::new(Value::Cocase(ctx.env.clone(), Rc::new(methods.clone())));
            let ty = match &*self.force(ty) {
                Value::Pi { cod, .. } => self.apply(cod, itself),
                _ => Rc::new(Value::Error),
            };
            let (ty, effects) = self.split_comp(ty);
            // every equation for it takes as many arguments
            let arity = explicit_patterns(group[0].pending);
            group.retain(|p| {
                let given = explicit_patterns(p.pending);
                if given != arity {
                    self.error(p.clause.id, TypeErrorKind::ClauseArity { expected: arity, given });
                    m.failed = true;
                }
                given == arity
            });
            let (args, arg_types) = (m.args.len(), m.arg_types.len());
            let (body, mut usage) = self.tree(m, ctx, group, ty.clone());
            m.args.truncate(args);
            m.arg_types.truncate(arg_types);
            if m.failed {
                usage = Usage::unknown();
            }
            // what observing it does is what its type says; and where that
            // says `! Div`, what the method does after its own lambdas need
            // not be seen to end (see `Checker::without_div_parts`)
            let lambdas = super::termination::arity(&body);
            if (lambdas == 0 && self.says_div(&effects)) || self.declares_div(ctx.lvl, ty.clone(), lambdas) {
                div.push((dtor, lambdas));
            }
            self.close_effects(ctx, m.node, &mut usage, effects);
            if !std::mem::take(&mut m.absurd) {
                parts.push(usage);
            }
            methods.push(CoMethod { dtor, name, body });
        }
        if !missing.is_empty() {
            let at = m.node;
            self.error(at, TypeErrorKind::MissingDestructors(missing));
            m.failed = true;
        }
        let usage = parts.into_iter().reduce(|a, b| self.join_usage(m.node, a, b)).unwrap_or_else(Usage::none);
        // observed any number of times, it may hold nothing to be used once
        // (`linear.rs`, *Call-once functions*)
        if let Some(holds) = self.once_holds(ctx, &usage, None) {
            self.error(m.node, TypeErrorKind::CalledOnce { holds: Some(holds) });
        }
        // (noted with its type, which nothing in it says, for whoever runs it
        // to know how what its methods give is held)
        let ty = self.quote(ctx.lvl, goal);
        let cocase = Rc::new(Core::Cocase(Rc::new(methods)));
        if !div.is_empty() {
            self.note_div_part(&cocase, super::elab::DivPart::Methods(div));
        }
        (Rc::new(Core::Runtime(Note::Has(ty), cocase)), usage)
    }

    fn too_many_patterns(&mut self, m: &mut Matcher, ctx: &Ctx, problems: &[Problem<'_>], goal: VTy) -> (Rc<Core>, Usage) {
        let ty = self.quote(ctx.lvl, goal);
        let pat = &problems[0].pending[0];
        let kind = match pat.kind {
            PatKind::Implicit(..) => TypeErrorKind::MisplacedImplicitPattern,
            _ => TypeErrorKind::TooManyPatterns(ty),
        };
        self.error(pat.id, kind);
        m.failed = true;
        (Rc::new(Core::Error), Usage::unknown())
    }

    /// Settle what can be settled of a problem's patterns, left to right,
    /// until one waits on a variable or disagrees.
    fn simplify<'a>(&mut self, ctx: &Ctx, p: &mut Problem<'a>) -> Step {
        // each step settles the first constraint, or replaces it with what
        // it comes to, so the first is always the one to look at
        let i = 0;
        while i < p.constraints.len() {
            let (pat, target) = p.constraints[i].clone();
            match &pat.kind {
                PatKind::Proj(_) => {
                    self.error(pat.id, TypeErrorKind::MisplacedCopattern);
                    return Step::Failed;
                }
                PatKind::Var(x) => {
                    p.bindings.push((pat.id, x, target));
                    p.constraints.remove(i);
                }
                PatKind::Wild => {
                    p.constraints.remove(i);
                }
                PatKind::As(x, q) => {
                    p.bindings.push((pat.id, x, target.clone()));
                    p.constraints[i] = (q, target);
                }
                // (an implicit pattern meets an implicit binder in `intro`:
                // one here is where no implicit argument is)
                PatKind::Implicit(..) => {
                    self.error(pat.id, TypeErrorKind::MisplacedImplicitPattern);
                    return Step::Failed;
                }
                PatKind::Dot(e) => {
                    p.dots.push((e, target));
                    p.constraints.remove(i);
                }
                PatKind::Lit(lit) => {
                    let ty = self.target_type(ctx, &target);
                    // a number is read at the type of what it is matched
                    // against, as it is anywhere else (see `literals`)
                    let read = match &*self.force(ty.clone()) {
                        Value::LitTy(b) if super::literals::reads_as(lit, *b) => {
                            let read = self.read_number(pat.id, lit, *b);
                            // a number its type cannot hold, `300` at `Int8`:
                            // reported (by `read_number`), and the equation
                            // set aside, as one with a pattern of the wrong
                            // type is; matched as the number it wraps to, it
                            // would be split on for ever, no clause ever
                            // wanting that number as written
                            if !super::literals::same_number(lit, &read) {
                                return Step::Failed;
                            }
                            read
                        }
                        _ => lit.clone(),
                    };
                    let lit = &read;
                    let want = Rc::new(Value::LitTy(super::core::lit_builtin(lit)));
                    if !self.unify(ctx.lvl, ty.clone(), want.clone()) {
                        let (expected, actual) = (self.quote(ctx.lvl, ty), self.quote(ctx.lvl, want));
                        self.error_in(ctx, pat.id, TypeErrorKind::Mismatch { expected, actual });
                        return Step::Failed;
                    }
                    if let Lit::Unit = lit {
                        p.constraints.remove(i);
                        continue;
                    }
                    let v = self.force(self.target_value(ctx, &target));
                    match &*v {
                        Value::Lit(l) if l == lit => {
                            p.constraints.remove(i);
                        }
                        Value::Lit(_) => return Step::Fails,
                        Value::Rigid(k, _, sp) if sp.is_empty() => {
                            let how = match lit {
                                Lit::Bool(_) => Split::Con,
                                _ => Split::Lit(lit.clone()),
                            };
                            return Step::Split(*k, how);
                        }
                        _ => return self.cannot_split(ctx, pat, v),
                    }
                }
                PatKind::Con(..) | PatKind::SeqNil | PatKind::SeqCons(_) => {
                    let (cu, args): (usize, &'a [hir::Pattern]) = match &pat.kind {
                        // the renamer reported an unknown name already
                        PatKind::Con(c, args) => {
                            // a name with several meanings: the one of the
                            // type matched against
                            let ty = self.target_type(ctx, &target);
                            match self.pattern_ctor(ctx, pat, c, &ty) {
                                Some(cu) => (cu, args),
                                None => return Step::Failed,
                            }
                        }
                        // `#[p, q]`: taken apart with the constructors of
                        // what it is matched against
                        _ => {
                            let ty = self.target_type(ctx, &target);
                            let Some((nil, cons)) = self.seq_pattern_ctors(ctx, pat.id, ty.clone()) else {
                                let ty = self.force(ty);
                                if !matches!(*ty, Value::Error) {
                                    let ty = self.quote(ctx.lvl, ty);
                                    self.error(pat.id, TypeErrorKind::NotASequence(ty));
                                }
                                return Step::Failed;
                            };
                            match &pat.kind {
                                PatKind::SeqCons(parts) => (cons, parts),
                                _ => (nil, &[]),
                            }
                        }
                    };
                    let Some(info) = self.ctors.get(&cu).cloned() else {
                        let PatKind::Con(c, _) = &pat.kind else { unreachable!("a sequence's constructors are declared") };
                        self.error(pat.id, TypeErrorKind::NotAConstructor(c.text.clone()));
                        return Step::Failed;
                    };
                    let ty = self.force(self.target_type(ctx, &target));
                    match &*ty {
                        Value::Opaque(d, _, _) if *d == info.data => {}
                        Value::Error => return Step::Failed,
                        _ => {
                            let data = self.quote(ctx.lvl, ty.clone());
                            self.error(pat.id, TypeErrorKind::NotAConstructorOf { ctor: info.name.clone(), data });
                            return Step::Failed;
                        }
                    }
                    if args.len() != info.fields {
                        let kind = TypeErrorKind::WrongFieldCount { ctor: info.name.clone(), expected: info.fields, given: args.len() };
                        self.error(pat.id, kind);
                        return Step::Failed;
                    }
                    let v = self.force(self.target_value(ctx, &target));
                    match (self.ctor_view(&v), &*v) {
                        (Some((c2, _, sp)), _) => {
                            if c2 != cu {
                                return Step::Fails;
                            }
                            let fields = self.field_targets(ctx, &target, cu, &sp);
                            p.constraints.splice(i..=i, args.iter().zip(fields));
                        }
                        (None, Value::Rigid(k, _, sp)) if sp.is_empty() => return Step::Split(*k, Split::Con),
                        _ => return self.cannot_split(ctx, pat, v),
                    }
                }
            }
        }
        Step::Done
    }

    /// Whether a clause no case reached at least makes sense, as far as its
    /// outermost patterns go: a constructor of some other type is an error,
    /// not merely an unreachable clause.
    fn plausible(&mut self, ctx: &Ctx, m: &Matcher, clause: &hir::Clause) -> bool {
        if clause.pats.len() != m.arg_types.len() {
            return true;
        }
        // (each argument's type is in the context of the arguments before
        // it, as long as the level it is bound at, not in `ctx`)
        for ((pat, ty), &at) in clause.pats.iter().zip(&m.arg_types).zip(&m.args) {
            let pat = peel(pat);
            let PatKind::Con(c, _) = &pat.kind else { continue };
            let Some(u) = self.pattern_ctor(ctx, pat, c, ty) else { return false };
            let Some(info) = self.ctors.get(&u) else {
                self.error(pat.id, TypeErrorKind::NotAConstructor(c.text.clone()));
                return false;
            };
            let ty = self.force(ty.clone());
            if !matches!(&*ty, Value::Opaque(d, _, _) if *d == info.data) {
                let data = self.quote(at, ty);
                self.error(pat.id, TypeErrorKind::NotAConstructorOf { ctor: c.text.clone(), data });
                return false;
            }
        }
        true
    }

    fn cannot_split(&mut self, ctx: &Ctx, pat: &hir::Pattern, v: Rc<Value>) -> Step {
        if !matches!(*v, Value::Error) {
            let q = self.quote(ctx.lvl, v);
            self.error(pat.id, TypeErrorKind::CannotSplit(q));
        }
        Step::Failed
    }

    /// What the explicit fields of a constructor value are, to match its
    /// patterns' fields against: the slots a split bound for them, if it was
    /// a split that made it this constructor; otherwise its arguments.
    fn field_targets(&self, ctx: &Ctx, target: &Target, c: usize, sp: &[Elim]) -> Vec<Target> {
        let info = &self.ctors[&c];
        if let Target::Slot(k) = target {
            if let Some((c2, slots)) = ctx.splits.get(k) {
                if *c2 == c {
                    return slots[info.params..].iter().map(|&l| Target::Slot(l)).collect();
                }
            }
        }
        let mut cty = self.constants[&c].clone();
        let mut out = Vec::new();
        for (i, elim) in sp.iter().enumerate() {
            let Elim::App(arg) = elim else { break };
            let forced = self.force(cty);
            let Value::Pi { dom, cod, .. } = &*forced else { break };
            if i >= info.params {
                out.push(match &*self.force(arg.clone()) {
                    Value::Rigid(l, _, sp) if sp.is_empty() => Target::Slot(*l),
                    _ => Target::Value(arg.clone(), dom.clone()),
                });
            }
            cty = self.apply(cod, arg.clone());
        }
        out
    }

    fn target_value(&self, ctx: &Ctx, t: &Target) -> Rc<Value> {
        match t {
            Target::Slot(k) => ctx.value(self, *k),
            Target::Value(v, _) => v.clone(),
        }
    }

    fn target_type(&self, ctx: &Ctx, t: &Target) -> VTy {
        match t {
            Target::Slot(k) => ctx.slot_ty(*k).clone(),
            Target::Value(_, ty) => ty.clone(),
        }
    }

    /// The first problem has won: check its right-hand side, with its names
    /// bound.
    fn leaf(&mut self, m: &mut Matcher, ctx: &Ctx, mut problems: Vec<Problem<'_>>, goal: VTy) -> (Rc<Core>, Usage) {
        let p = problems.remove(0);
        m.used[p.index] = true;
        for q in &problems {
            m.shadowed[q.index] = m.shadowed[q.index] || self.may_match(ctx, q);
        }
        if let hir::Rhs::Impossible = p.clause.rhs {
            if let Some(found) = self.empty_split(m, ctx) {
                return found;
            }
            self.error(p.clause.id, TypeErrorKind::NotImpossible);
            m.failed = true;
            return (Rc::new(Core::Error), Usage::unknown());
        }
        let mut inner = ctx.clone();
        let mut lets = Vec::new();
        for (id, x, target) in &p.bindings {
            let ty = self.target_type(&inner, target);
            let quoted = self.quote(inner.lvl, ty.clone());
            self.record(*id, quoted);
            match target {
                Target::Slot(k) => inner.alias(x, *k),
                // known only to the types, and so erased
                Target::Value(v, ty) => {
                    let core = Rc::new(Core::Runtime(Note::Erased, self.quote(inner.lvl, v.clone())));
                    lets.push((*x, core));
                    inner = inner.define(x, ty.clone(), v.clone());
                }
            }
        }
        for (e, target) in &p.dots {
            let ty = self.target_type(&inner, target);
            // never run, and so it must be pure
            let (e_c, not_run) = self.check(&inner, e, ty);
            if !self.pure(&inner, e.id, &not_run) {
                continue;
            }
            let given = self.eval(&inner.env, &e_c);
            let expected = self.target_value(&inner, target);
            if !self.unify(inner.lvl, expected.clone(), given.clone()) {
                let (expected, given) = (self.quote(inner.lvl, expected), self.quote(inner.lvl, given));
                self.error(e.id, TypeErrorKind::DotMismatch { expected, given });
            }
        }
        let (body, mut usage) = match &p.clause.rhs {
            hir::Rhs::Plain(e) => {
                let (body, usage) = self.check(&inner, e, goal.clone());
                (self.placed(inner.lvl, e.id, body, &goal), usage)
            }
            hir::Rhs::Guarded(gs) => self.guards(m, &inner, gs, problems, goal),
            hir::Rhs::With(e, clauses) => {
                let mut args = p.tops.clone();
                args.retain(|k| m.args.contains(k));
                self.with_of(&inner, p.clause, &p.tops, args, e, clauses, goal)
            }
            hir::Rhs::Impossible => unreachable!("handled above"),
        };
        let zero = Poly::constant(Grade::ZERO).into_value();
        for (x, _) in lets.iter().rev() {
            self.leave_binder(&inner, p.clause.id, x, zero.clone(), &mut usage, false);
        }
        let core = lets.into_iter().rev().fold(body, |acc, (x, c)| Rc::new(Core::Let(x.text.clone(), c, acc)));
        (core, usage)
    }

    /// `f ps with e`, and the equations under it: `e` is checked where `f
    /// ps`'s names are bound, and the goal has each occurrence of it made a
    /// new variable, `w`, which those equations match against, each having
    /// matched what `f ps` matched (in `tops`, the slot of each of `ps`)
    /// first. Matching `w` refines the context as matching anything does: a
    /// view, whose indices say what the variables it was made of are, tells
    /// the checker what they are (docs/VIEWS.md). Their cases are covered
    /// among themselves, as a `case`'s are: none falls through to the
    /// equations after `f ps`.
    #[allow(clippy::too_many_arguments)]
    fn with_of(
        &mut self,
        ctx: &Ctx,
        parent: &hir::Clause,
        tops: &[Lvl],
        mut args: Vec<Lvl>,
        scrutinee: &hir::Term,
        clauses: &[hir::Clause],
        goal: VTy,
    ) -> (Rc<Core>, Usage) {
        let unfolded = self.unfold_match_patterns(ctx, clauses);
        let (clauses, set_aside) = match &unfolded {
            Some((cs, bad)) => (&cs[..], bad.clone()),
            None => (clauses, vec![false; clauses.len()]),
        };
        let (s_c, s_ty, s_usage) = self.infer(ctx, scrutinee);
        let mut s_usage = s_usage;
        let (s_c, s_ty) = self.insert(ctx, scrutinee.id, s_c, s_ty, &mut s_usage);
        if matches!(*self.force(s_ty.clone()), Value::Error) {
            self.abandon(&goal);
            return (Rc::new(Core::Error), Usage::unknown());
        }
        // a variable is matched where it is, as a `case` matches one: what
        // its equations learn of it, everything that mentions it learns
        let variable = match &scrutinee.kind {
            TermKind::Var(x) if self.effects_of(&s_usage).is_none() => ctx.bound_slot(x),
            _ => None,
        };
        if let Some(k) = variable {
            let (problems, failed) = self.with_problems(parent, tops, k, clauses, &set_aside);
            args.push(k);
            return self.run_match(ctx, scrutinee.id, clauses, problems, goal, args, failed);
        }
        // the goal, with what is matched made the new variable wherever it
        // is written
        let e_core = self.quote(ctx.lvl, self.eval(&ctx.env, &s_c));
        let goal_core = abstract_over(&self.quote(ctx.lvl, goal.clone()), &e_core);
        let key = self.fresh_key();
        // graded as a `case`'s scrutinee is (see `case_of`)
        let inferred = !self.fieldless(&s_ty) && self.default_grade() == Grade::ANY && !self.is_linear(&s_ty);
        let (grade, meta) = if self.fieldless(&s_ty) {
            (Some(Poly::constant(Grade::ONE).into_value()), None)
        } else if inferred {
            let (c, v) = self.inferred_grade(ctx, scrutinee.id, "what `with` matches");
            let Core::Meta(m) = &*c else { unreachable!("an inferred grade is a meta") };
            (Some(v), Some(*m))
        } else {
            (None, None)
        };
        let w = ctx.lvl;
        let ctx2 = ctx.bind_keyed(key, "_", s_ty, grade);
        let goal2 = self.eval(&ctx2.env, &goal_core);
        let (problems, failed) = self.with_problems(parent, tops, w, clauses, &set_aside);
        args.push(w);
        let (core, mut usage) = self.run_match(&ctx2, scrutinee.id, clauses, problems, goal2, args, failed);
        self.leave_matched(&ctx2, scrutinee.id, key, clauses.iter().filter_map(|c| c.pats.last()), &usage);
        self.leave_effects(&ctx2, ctx.lvl, scrutinee.id, ALTERNATIVE, &mut usage);
        // what `e` uses, as often as `w` is used
        let mut n = usage.take(Some(key));
        if let Some(m) = meta {
            let used = (!usage.is_unknown()).then_some(&n);
            self.settle_grade(m, used, false);
            n = self.renormalise(&n);
        }
        (Rc::new(Core::Let("_".into(), s_c, core)), usage + s_usage.scale(&n))
    }

    /// The equations under a `with`, as problems: each one's patterns
    /// against those of the equation above, `parent`, in order (an implicit
    /// one, `{p}`, against an implicit pattern of `parent`'s, which it may
    /// leave out), and then its last against what `with` matches, in slot
    /// `w`. And whether one was set aside, for having the wrong number.
    fn with_problems<'a>(
        &mut self,
        parent: &hir::Clause,
        tops: &[Lvl],
        w: Lvl,
        clauses: &'a [hir::Clause],
        set_aside: &[bool],
    ) -> (Vec<Problem<'a>>, bool) {
        let mut problems = Vec::new();
        let mut failed = set_aside.contains(&true);
        for (index, clause) in clauses.iter().enumerate() {
            if set_aside[index] {
                continue;
            }
            let Some((last, own)) = clause.pats.split_last() else { continue };
            let mut constraints = Vec::new();
            let mut given = own.iter().peekable();
            let mut ok = true;
            for (q, &k) in parent.pats.iter().zip(tops) {
                match &q.kind {
                    PatKind::Implicit(icit, _) => {
                        if let Some(PatKind::Implicit(i2, inner)) = given.peek().map(|p| &p.kind) {
                            if i2 == icit {
                                constraints.push((&**inner, Target::Slot(k)));
                                given.next();
                            }
                        }
                    }
                    _ => match given.next() {
                        Some(p) if matches!(p.kind, PatKind::Implicit(..)) => {
                            self.error(p.id, TypeErrorKind::MisplacedImplicitPattern);
                            ok = false;
                        }
                        Some(p) => constraints.push((p, Target::Slot(k))),
                        None => ok = false,
                    },
                }
            }
            if given.next().is_some() || !ok {
                if ok || own.len() < explicit_patterns(&parent.pats) {
                    let given = explicit_patterns(own) + 1;
                    self.error(clause.id, TypeErrorKind::ClauseArity { expected: explicit_patterns(&parent.pats) + 1, given });
                }
                failed = true;
                continue;
            }
            constraints.push((last, Target::Slot(w)));
            let mut problem = Problem::new(clause, index, &[], constraints);
            problem.tops = tops.iter().copied().chain([w]).collect();
            problems.push(problem);
        }
        (problems, failed)
    }

    /// Whether some value of this case matches what is left of a problem:
    /// as [`Self::simplify`] would find, but with nothing reported, the
    /// equation being one that may never be looked at.
    fn may_match(&mut self, ctx: &Ctx, p: &Problem<'_>) -> bool {
        let mut left: Vec<(&hir::Pattern, Target)> = p.constraints.clone();
        while let Some((pat, target)) = left.pop() {
            let (c, args) = match &pat.kind {
                PatKind::As(_, q) => {
                    left.push((q, target));
                    continue;
                }
                PatKind::Lit(lit) => match &*self.force(self.target_value(ctx, &target)) {
                    Value::Lit(l) if !super::literals::same_number(lit, l) => return false,
                    _ => continue,
                },
                PatKind::Con(c, args) => (c, args),
                _ => continue,
            };
            let named = self.pattern_unique(pat, c);
            let Some((u, info)) = named.and_then(|u| Some((u, self.ctors.get(&u)?.clone()))) else { continue };
            let v = self.force(self.target_value(ctx, &target));
            let view = self.ctor_view(&v);
            match (&view, &*v) {
                (Some((c2, _, _)), _) if *c2 != u => return false,
                (Some((_, _, sp)), _) => left.extend(args.iter().zip(self.field_targets(ctx, &target, u, sp))),
                (None, Value::Rigid(k, _, sp)) if sp.is_empty() => {
                    let of = self.force(ctx.slot_ty(*k).clone());
                    if !matches!(&*of, Value::Opaque(d, _, _) if *d == info.data) {
                        continue;
                    }
                    let (inner, delta, unified) = self.instantiate(ctx, *k, u, &vec![None; self.ctor_arity(u)]);
                    let Unified::Refined(mut ctx2, sigma) = unified else {
                        match unified {
                            Unified::Absurd => return false,
                            _ => continue,
                        }
                    };
                    // what is left, where the variable is this constructor
                    ctx2.splits.insert(*k, (u, delta.iter().map(|(l, ..)| *l).collect()));
                    left.push((pat, target));
                    let rest = Problem { constraints: left, ..p.clone() };
                    return match self.resubst_problems(inner.lvl, &sigma, vec![rest]).pop() {
                        Some(rest) => self.may_match(&ctx2, &rest),
                        None => true,
                    };
                }
                _ => continue,
            }
        }
        true
    }

    /// `| g = e | ..`: the first guard that holds, and if none does, the
    /// clauses after this one.
    fn guards(
        &mut self,
        m: &mut Matcher,
        ctx: &Ctx,
        gs: &[(hir::Term, hir::Term)],
        rest: Vec<Problem<'_>>,
        goal: VTy,
    ) -> (Rc<Core>, Usage) {
        let Some(((g, e), more)) = gs.split_first() else { return self.tree(m, ctx, rest, goal) };
        let (g_c, g_usage) = self.check(ctx, g, Rc::new(Value::LitTy(Builtin::Bool)));
        let (e_c, e_usage) = self.check(ctx, e, goal.clone());
        let e_c = self.placed(ctx.lvl, e.id, e_c, &goal);
        // `otherwise`: nothing after it is needed
        if matches!(*self.force(self.eval(&ctx.env, &g_c)), Value::Lit(Lit::Bool(true))) {
            return (e_c, g_usage + e_usage);
        }
        let (f_c, f_usage) = self.guards(m, ctx, more, rest, goal);
        let absurd = std::mem::take(&mut m.absurd);
        let alts = vec![
            CaseAlt { head: Head::Bool(true), name: "True".into(), vars: Vec::new(), body: e_c },
            CaseAlt { head: Head::Bool(false), name: "False".into(), vars: Vec::new(), body: f_c },
        ];
        let either = if absurd { e_usage } else { self.join_usage(m.node, e_usage, f_usage) };
        (Rc::new(Core::Case(g_c, Rc::new(alts))), g_usage + either)
    }

    /// Branch on the variable in slot `k`.
    fn split(
        &mut self,
        m: &mut Matcher,
        ctx: &Ctx,
        problems: Vec<Problem<'_>>,
        goal: VTy,
        k: Lvl,
        how: Split,
    ) -> (Rc<Core>, Usage) {
        let scrutinee = Rc::new(Core::Var(ctx.lvl - k - 1, ctx.slot_name(k).clone()));
        let used = self.split_use(ctx, k);
        let mut forced = false;
        let mut differs = false;
        let whole = goal.clone();
        let mut alts = Vec::new();
        // the alternatives' usages, joined once they are all known
        let mut parts: Vec<Usage> = Vec::new();
        let mut join = |u: Usage| parts.push(u);
        match how {
            Split::Lit(lit) => {
                // a character is compared by its code point, and a string by
                // `stringCompare`, which is 0 for the same string
                let (scrutinee, against) = match &lit {
                    Lit::Str(_) => match self.native_unique(idyllic_builtins::Native::StringCompare) {
                        Some(u) => (
                            Rc::new(Core::App(
                                Rc::new(Core::App(Rc::new(Core::Opaque(u, "stringCompare".into())), scrutinee)),
                                Rc::new(Core::Lit(lit.clone())),
                            )),
                            Lit::Int(0),
                        ),
                        None => (scrutinee, lit.clone()),
                    },
                    Lit::Char(c) => match self.native_unique(idyllic_builtins::Native::CharCode) {
                        Some(u) => (
                            Rc::new(Core::App(Rc::new(Core::Opaque(u, "charCode".into())), scrutinee)),
                            Lit::Int(i64::from(u32::from(*c))),
                        ),
                        None => (scrutinee, lit.clone()),
                    },
                    _ => (scrutinee, lit.clone()),
                };
                // a sized integer or a float by its type's own equality
                let eq = match super::core::lit_builtin(&lit).number() {
                    Some(n @ (idyllic_builtins::NumTy::Word(_) | idyllic_builtins::NumTy::Float | idyllic_builtins::NumTy::Float32)) => {
                        let native = idyllic_builtins::Native::Num(idyllic_builtins::NumOp::Eq, n);
                        self.native_unique(native).map(|u| Rc::new(Core::Opaque(u, native.name().into())))
                    }
                    _ => None,
                };
                let test = Rc::new(Core::App(
                    Rc::new(Core::App(eq.unwrap_or_else(|| Rc::new(Core::Prim(Prim::IntEq))), scrutinee)),
                    Rc::new(Core::Lit(against)),
                ));
                let is = Rc::new(Value::Lit(lit.clone()));
                let (yes, yes_usage) = match self.unify_indices(ctx, vec![(ctx.value(self, k), is)]) {
                    Unified::Refined(ctx2, sigma) => {
                        let goal2 = self.refine_goal(ctx.lvl, &sigma, &goal);
                        differs = self.refined(ctx.lvl, &goal, &goal2);
                        let ps = self.resubst_problems(ctx.lvl, &sigma, problems.clone());
                        self.tree(m, &ctx2, ps, goal2)
                    }
                    Unified::Absurd | Unified::Stuck(..) => (Rc::new(Core::Error), Usage::unknown()),
                };
                let no_yes = std::mem::take(&mut m.absurd);
                // the clauses that wanted this number here are out
                let rest = problems.into_iter().filter(|p| !self.wants_literal(ctx, p, k, &lit)).collect();
                let (no, no_usage) = self.tree(m, ctx, rest, goal);
                let alts = vec![
                    CaseAlt { head: Head::Bool(true), name: "True".into(), vars: Vec::new(), body: yes },
                    CaseAlt { head: Head::Bool(false), name: "False".into(), vars: Vec::new(), body: no },
                ];
                let both = match (no_yes, m.absurd) {
                    (true, _) => no_usage,
                    (_, true) => yes_usage,
                    _ => self.join_usage(m.node, yes_usage, no_usage),
                };
                m.absurd = no_yes && m.absurd;
                return (self.case_at(ctx, Rc::new(Core::Case(test, Rc::new(alts))), differs.then_some(whole)), used + both);
            }
            Split::Con => {
                let ty = self.force(ctx.slot_ty(k).clone());
                match &*ty {
                    Value::LitTy(Builtin::Bool) => {
                        for b in [true, false] {
                            let is = Rc::new(Value::Lit(Lit::Bool(b)));
                            let Unified::Refined(ctx2, sigma) = self.unify_indices(ctx, vec![(ctx.value(self, k), is)]) else {
                                continue;
                            };
                            let goal2 = self.refine_goal(ctx.lvl, &sigma, &goal);
                            differs = differs || self.refined(ctx.lvl, &goal, &goal2);
                            let ps = self.resubst_problems(ctx.lvl, &sigma, problems.clone());
                            let (body, u) = self.tree(m, &ctx2, ps, goal2);
                            if !std::mem::take(&mut m.absurd) {
                                join(u);
                            }
                            let name = if b { "True" } else { "False" }.to_string();
                            alts.push(CaseAlt { head: Head::Bool(b), name, vars: Vec::new(), body });
                        }
                    }
                    Value::Opaque(d, _, _) if self.whole_data(*d).is_some() => {
                        let mut cases = Vec::new();
                        for c in self.whole_data(*d).unwrap_or_default() {
                            let hints = |i: usize| self.field_hint(ctx, &problems, k, c, i);
                            let hints: Vec<Option<String>> = (0..self.ctor_arity(c)).map(hints).collect();
                            cases.push((c, self.instantiate(ctx, k, c, &hints)));
                        }
                        // An erased value can be matched on when its type
                        // leaves it one constructor it could be (or none):
                        // then there is nothing to look at.  That it really
                        // is that constructor rests on it having been made
                        // by pure, and so total, code, which is what the
                        // effect system sees to for everything erased.
                        let possible = cases.iter().filter(|(_, (_, _, u))| !matches!(u, Unified::Absurd)).count();
                        if possible <= 1 && self.erased_slot(ctx, k) {
                            forced = true;
                        }
                        for (c, (inner, delta, unified)) in cases {
                            match unified {
                                Unified::Absurd => {}
                                Unified::Stuck(a, b) => {
                                    let (lhs, rhs) = (self.quote(inner.lvl, a), self.quote(inner.lvl, b));
                                    let at = problems.first().map_or(m.node, |p| p.clause.id);
                                    self.error(at, TypeErrorKind::IndexUnificationStuck { lhs, rhs });
                                    m.failed = true;
                                }
                                Unified::Refined(mut ctx2, sigma) => {
                                    ctx2.splits.insert(k, (c, delta.iter().map(|(l, ..)| *l).collect()));
                                    let goal2 = self.refine_goal(inner.lvl, &sigma, &goal);
                                    differs = differs || self.refined(inner.lvl, &goal, &goal2) || self.tells(ctx.lvl, inner.lvl, k, &sigma);
                                    let ps = self.resubst_problems(inner.lvl, &sigma, problems.clone());
                                    let (body, mut u) = self.tree(m, &ctx2, ps, goal2);
                                    let absurd = std::mem::take(&mut m.absurd);
                                    if m.failed {
                                        u = Usage::unknown();
                                    }
                                    self.leave_effects(&ctx2, ctx.lvl, m.node, ALTERNATIVE, &mut u);
                                    let whole = (!m.unnamed.contains(&k)).then(|| ctx.slot_name(k).clone());
                                    for (lvl, key, hint, grade) in delta.iter().rev().filter(|_| !absurd) {
                                        // a field that is a type (an associated type) is
                                        // read off as often as wanted: a type has nothing at
                                        // run time but its descriptor, kept all the same
                                        if matches!(*self.force(ctx2.slot_ty(*lvl).clone()), Value::Type(_)) {
                                            u.take(Some(*key));
                                            continue;
                                        }
                                        self.leave_field(&ctx2, m.node, (*key, hint), grade.clone(), &mut u, whole.clone());
                                    }
                                    if !absurd {
                                        join(u);
                                    }
                                    let vars = delta.iter().map(|(_, _, hint, _)| hint.clone()).collect();
                                    alts.push(CaseAlt { head: Head::Con(c), name: self.ctors[&c].name.clone(), vars, body });
                                }
                            }
                        }
                    }
                    Value::Error => {
                        m.failed = true;
                        return (Rc::new(Core::Error), Usage::unknown());
                    }
                    _ => {
                        let q = self.quote(ctx.lvl, ty.clone());
                        let at = problems.first().map_or(m.node, |p| p.clause.id);
                        self.error(at, TypeErrorKind::NotADataType(q));
                        m.failed = true;
                        return (Rc::new(Core::Error), Usage::unknown());
                    }
                }
            }
        }
        // (nothing it could be is left, where there was something)
        m.absurd = parts.is_empty() && !alts.is_empty();
        let usage = parts.into_iter().reduce(|a, b| self.join_usage(m.node, a, b));
        let case = Rc::new(Core::Case(scrutinee, Rc::new(alts)));
        let (case, usage) = match forced {
            true => (Rc::new(Core::Runtime(Note::Forced, case)), usage.unwrap_or_else(Usage::none)),
            false => (case, used + usage.unwrap_or_else(Usage::none)),
        };
        (self.case_at(ctx, case, differs.then_some(whole)), usage)
    }

    /// Whether what an alternative is to be, `refined`, is another type than
    /// the `case` it is of is, `goal`, both in a context of `lvl` variables.
    fn refined(&self, lvl: Lvl, goal: &VTy, refined: &VTy) -> bool {
        !matches!(**goal, Value::LitTy(_)) && self.quote(lvl, goal.clone()) != self.quote(lvl, refined.clone())
    }

    /// Whether matching on the variable at `k`, one of `outer`, tells what
    /// another of those is, as a `Rep a` being `RI` says that `a` is `Int`:
    /// what an alternative gives is of the type of the `case` by that, and may
    /// be an `a` itself.
    fn tells(&self, outer: Lvl, lvl: Lvl, k: Lvl, sigma: &Option<Env>) -> bool {
        let Some(env) = sigma else { return false };
        debug_assert!(outer <= lvl, "the variables outside are among those inside");
        // `j` is `lvl - j - 1` out: from `outer - 1` down, walked once
        let mut j = outer;
        for v in env.outer(lvl - outer).iter(self).take(outer) {
            j -= 1;
            if j != k && !matches!(&*v, Value::Rigid(x, _, sp) if *x == j && sp.is_empty()) {
                return true;
            }
        }
        // (and those it has nothing for)
        (0..j).any(|j| j != k)
    }

    /// `case`, noted to be of type `goal` if its alternatives are of others,
    /// or are by what is known in them alone.
    fn case_at(&self, ctx: &Ctx, case: Rc<Core>, goal: Option<VTy>) -> Rc<Core> {
        match goal {
            Some(goal) => Rc::new(Core::Runtime(Note::Has(self.quote(ctx.lvl, goal)), case)),
            None => case,
        }
    }

    /// Leaving the variable that stood for what was matched, `key`, where
    /// what was matched is no variable itself: of a linear type, it is used
    /// at most once (see [`super::linear`]), and a pattern that names all
    /// of it, `m -> ..` or `p@(m, n) -> ..`, holds it as any binder does.
    /// (Its uses are charged to what was matched, as a `let`'s are.)
    fn leave_matched<'a>(&mut self, ctx: &Ctx, node: NodeId, key: usize, mut pats: impl Iterator<Item = &'a hir::Pattern>, usage: &Usage) {
        // (only what names all of it can use it more than the match does)
        let named = pats.find_map(|p| if let PatKind::Var(x) | PatKind::As(x, _) = &p.kind { Some(x.text.clone()) } else { None });
        let Some(name) = named.filter(|_| !usage.is_unknown()) else { return };
        let Some(l) = ctx.binders.iter().rposition(|b| b.key == Some(key)) else { return };
        let ty = ctx.slot_ty(l).clone();
        self.note_held(ctx, node, Some(&name), &ty, usage);
        let used = usage.clone().take(Some(key));
        self.linear_usage(ctx, node, &name, &ty, &used);
    }

    /// Leaving the variable a constructor's argument became: as with any
    /// binder, but a complaint says where its grade came from.
    fn leave_field(
        &mut self,
        ctx: &Ctx,
        node: NodeId,
        (key, name): (usize, &str),
        allowed: Rc<Value>,
        usage: &mut Usage,
        whole: Option<String>,
    ) {
        let used = usage.take(Some(key));
        let ty = ctx.binders.iter().rposition(|b| b.key == Some(key)).filter(|_| !usage.is_unknown()).map(|l| ctx.slot_ty(l).clone());
        if let Some(ty) = &ty {
            // (not held where an operation may be resumed again: see `linear`)
            self.note_held(ctx, node, Some(name), ty, usage);
            // a value of a linear type is used at most once, whatever the
            // grade of what it came out of (see [`super::linear`])
            if self.linear_usage(ctx, node, name, ty, &used) {
                return;
            }
        }
        if usage.is_unknown() || self.fits_or_waits(ctx, node, name, &used, allowed.clone(), Some(whole.clone())) {
            return;
        }
        let used = self.quote(ctx.lvl, used.into_value());
        let allowed = self.quote(ctx.lvl, allowed);
        let kind = TypeErrorKind::FieldUsage { name: name.to_string(), used, allowed, whole };
        self.error(node, kind);
    }

    /// How often a slot may be used, if known; otherwise as an unannotated
    /// binder may be (as often as wanted, or once in a linear module), but
    /// once for a value of a linear type (see [`super::linear`]).
    fn slot_grade(&mut self, ctx: &Ctx, k: Lvl) -> Rc<Value> {
        if let Some(g) = &ctx.binders[k].grade {
            return g.clone();
        }
        let ty = ctx.slot_ty(k).clone();
        let g = if self.is_linear(&ty) { Grade::ONE } else { self.default_grade() };
        Poly::constant(g).into_value()
    }

    /// Whether no value of a type has fields: a literal's type, or a data
    /// type whose constructors take none.
    fn fieldless(&self, ty: &VTy) -> bool {
        match &*self.force(ty.clone()) {
            Value::LitTy(_) => true,
            Value::Opaque(d, _, _) => self.whole_data(*d).is_some_and(|cs| cs.iter().all(|c| self.ctors[c].fields == 0)),
            _ => false,
        }
    }

    /// Whether a slot is erased: its grade is known to be `0`.
    fn erased_slot(&mut self, ctx: &Ctx, k: Lvl) -> bool {
        let g = self.slot_grade(ctx, k);
        self.to_poly(g).as_constant().is_some_and(|g| g.is_zero())
    }

    /// What splitting slot `k` uses of it: all of it, since its fields come
    /// out with its grade.  Except that a value that is not there at run
    /// time (grade `0`) cannot be looked at, and looking is a use.
    fn split_use(&mut self, ctx: &Ctx, k: Lvl) -> Usage {
        let Some(key) = ctx.binders[k].key else { return Usage::none() };
        let grade = self.slot_grade(ctx, k);
        let grade = self.to_poly(grade);
        match grade.as_constant() {
            Some(g) if g.is_zero() => Usage::var(key),
            _ => Usage::var(key).scale(&grade),
        }
    }

    /// The constructors of a data type, once all of them are declared. A type
    /// in its own kind, or in another's declared with it, or in one of its
    /// constructors', has none that can be matched on: nothing is said yet of
    /// what values it has, so nor that it has none.
    fn whole_data(&self, d: usize) -> Option<Vec<usize>> {
        self.datas.get(&d).filter(|cs| cs.iter().all(|c| self.ctors.contains_key(c))).cloned()
    }

    fn ctor_arity(&self, c: usize) -> usize {
        let info = &self.ctors[&c];
        info.params + info.fields
    }

    /// Bind the arguments of constructor `c` as new variables, and unify
    /// the variable in slot `k` with `c` applied to them, indices and all.
    fn instantiate(&mut self, ctx: &Ctx, k: Lvl, c: usize, hints: &[Option<String>]) -> (Ctx, Telescope, Unified) {
        let mut cty = self.constants[&c].clone();
        // the fields of a value have its grade; but a value of a linear type
        // is used once only for its fields of linear types, the rest being
        // copied out of it as often as wanted (see [`super::linear`])
        let whole = self.slot_grade(ctx, k);
        let slot_ty = ctx.slot_ty(k).clone();
        let linear_slot = self.is_linear(&slot_ty) && self.constant(&whole).is_some_and(|g| !g.is_zero());
        let mut inner = ctx.clone();
        let mut delta = Vec::new();
        // each field's declared grade, and whether it was taken at the
        // default for not being of a linear type (as declared)
        let mut declared = Vec::new();
        for hint in hints {
            let forced = self.force(cty.clone());
            let Value::Pi { name, grade, dom, cod, .. } = &*forced else { break };
            let hint = hint.clone().unwrap_or_else(|| if name == "_" { "x".to_string() } else { name.clone() });
            let key = self.fresh_key();
            let lvl = inner.lvl;
            let (grade, dom) = (grade.clone(), dom.clone());
            let loosened = linear_slot && !self.is_linear(&dom);
            declared.push((grade.clone(), loosened));
            let whole = if loosened { Poly::constant(self.default_grade()).into_value() } else { whole.clone() };
            let grade = (&self.to_poly(grade) * &self.to_poly(whole)).into_value();
            inner = inner.bind_keyed(key, &hint, dom.clone(), Some(grade.clone()));
            delta.push((lvl, key, hint.clone(), grade));
            cty = self.apply(cod, vvar(lvl, hint));
        }
        let ty = self.force(ctx.slot_ty(k).clone());
        let (Value::Opaque(_, _, indices), Value::Opaque(_, _, result)) = (&*ty, &*self.force(cty)) else {
            return (inner, delta, Unified::Absurd);
        };
        let args = |sp: &[Elim]| -> Vec<Rc<Value>> {
            sp.iter()
                .filter_map(|e| match e {
                    Elim::App(a) => Some(a.clone()),
                    _ => None,
                })
                .collect()
        };
        let mut eqs: Vec<(Rc<Value>, Rc<Value>)> = args(indices).into_iter().zip(args(result)).collect();
        let spine = delta.iter().map(|(l, _, hint, _)| Elim::App(vvar(*l, hint.clone()))).collect();
        let name = self.ctors[&c].name.clone();
        eqs.push((ctx.value(self, k), Rc::new(Value::Opaque(c, name, spine))));
        let mut unified = self.unify_indices(&inner, eqs);
        // a field declared of a type parameter's type (`Just : a -> Maybe a`)
        // is of a linear type once what is matched says what `a` is: then it
        // is used at most once (exactly once, in a linear module), as any
        // binder of a linear type is, and what it is taken apart into with it
        let once = if self.linear { Grade::ONE } else { super::linear::at_most_once() };
        if let Unified::Refined(ctx2, _) = &mut unified {
            for ((lvl, _, _, grade), (declared, loosened)) in delta.iter_mut().zip(declared) {
                if loosened && self.is_linear(&ctx2.slot_ty(*lvl).clone()) {
                    let g = (&self.to_poly(declared) * &Poly::constant(once)).into_value();
                    ctx2.binders[*lvl].grade = Some(g.clone());
                    *grade = g;
                }
            }
        }
        (inner, delta, unified)
    }

    /// A name for the `i`th argument of constructor `c`, from the first
    /// pattern that names it.
    fn field_hint(&self, ctx: &Ctx, problems: &[Problem<'_>], k: Lvl, c: usize, i: usize) -> Option<String> {
        let params = self.ctors[&c].params;
        problems.iter().flat_map(|p| &p.constraints).find_map(|(pat, target)| {
            if !self.targets_slot(ctx, target, k) {
                return None;
            }
            let pat = peel(pat);
            let PatKind::Con(c2, args) = &pat.kind else { return None };
            if self.pattern_unique(pat, c2) != Some(c) || i < params {
                return None;
            }
            match &peel(args.get(i - params)?).kind {
                PatKind::Var(x) => Some(x.text.clone()),
                _ => None,
            }
        })
    }

    fn targets_slot(&self, ctx: &Ctx, target: &Target, k: Lvl) -> bool {
        matches!(&*self.force(self.target_value(ctx, target)), Value::Rigid(l, _, sp) if *l == k && sp.is_empty())
    }

    /// Whether a problem needs slot `k` to be this number.
    fn wants_literal(&self, ctx: &Ctx, p: &Problem<'_>, k: Lvl, lit: &Lit) -> bool {
        p.constraints
            .iter()
            .any(|(pat, target)| matches!(&peel(pat).kind, PatKind::Lit(l) if super::literals::same_number(l, lit)) && self.targets_slot(ctx, target, k))
    }

    /// For `impossible`: a variable of a type none of whose constructors
    /// can be what it is, which a case with no alternatives disposes of.
    fn empty_split(&mut self, m: &Matcher, ctx: &Ctx) -> Option<(Rc<Core>, Usage)> {
        let start = m.args.first().copied().unwrap_or(ctx.lvl);
        for k in (start..ctx.lvl).rev() {
            if !ctx.binders[k].info.unknown() {
                continue;
            }
            let Value::Opaque(d, _, _) = &*self.force(ctx.slot_ty(k).clone()) else { continue };
            let Some(ctors) = self.whole_data(*d) else { continue };
            let empty = ctors.into_iter().all(|c| {
                let hints = vec![None; self.ctor_arity(c)];
                matches!(self.instantiate(ctx, k, c, &hints).2, Unified::Absurd)
            });
            if empty {
                let scrutinee = Rc::new(Core::Var(ctx.lvl - k - 1, ctx.slot_name(k).clone()));
                let case = Rc::new(Core::Case(scrutinee, Rc::new(Vec::new())));
                // on an erased value, not even looked at (see `split`)
                return Some(match self.erased_slot(ctx, k) {
                    true => (Rc::new(Core::Runtime(Note::Forced, case)), Usage::none()),
                    false => (case, self.split_use(ctx, k)),
                });
            }
        }
        None
    }

    // -----------------------------------------------------------------------
    // Describing cases
    // -----------------------------------------------------------------------

    /// A case, as the patterns that would match it.
    fn describe(&self, ctx: &Ctx, args: &[Lvl]) -> String {
        let nested = args.len() > 1;
        args.iter().map(|&l| self.show_pattern(ctx.value(self, l), nested)).collect::<Vec<_>>().join(" ")
    }

    fn show_pattern(&self, v: Rc<Value>, nested: bool) -> String {
        let v = self.force(v);
        let view = self.ctor_view(&v);
        match (&view, &*v) {
            (Some((c, name, sp)), _) => {
                let params = self.ctors[c].params;
                let args: Vec<String> = sp
                    .iter()
                    .skip(params)
                    .filter_map(|e| match e {
                        Elim::App(a) => Some(self.show_pattern(a.clone(), true)),
                        _ => None,
                    })
                    .collect();
                if args.is_empty() {
                    return name.clone();
                }
                let shown = if name.starts_with(':') && args.len() == 2 {
                    format!("{} {name} {}", args[0], args[1])
                } else {
                    format!("{name} {}", args.join(" "))
                };
                if nested {
                    format!("({shown})")
                } else {
                    shown
                }
            }
            (_, Value::Lit(l)) => l.to_string(),
            _ => "_".to_string(),
        }
    }

    // -----------------------------------------------------------------------
    // Unifying indices
    // -----------------------------------------------------------------------

    /// Solve equations between values for the context's variables.  Unlike
    /// [`Checker::unify`], which solves metavariables and holds variables
    /// fixed, this treats every bound variable of the context as unknown:
    /// matching is how they become known.
    fn unify_indices(&mut self, ctx: &Ctx, eqs: Vec<(Rc<Value>, Rc<Value>)>) -> Unified {
        let l = ctx.lvl;
        let mut sigma: HashMap<Lvl, Rc<Value>> = HashMap::new();
        let mut work: VecDeque<(Rc<Value>, Rc<Value>)> = eqs.into();
        while let Some((a, b)) = work.pop_front() {
            let a = self.force(self.apply_sigma(ctx, &sigma, a));
            let b = self.force(self.apply_sigma(ctx, &sigma, b));
            let var = |v: &Value| match v {
                Value::Rigid(x, _, sp) if sp.is_empty() && ctx.binders[*x].info.unknown() => Some(*x),
                _ => None,
            };
            match (var(&a), var(&b)) {
                (Some(x), Some(y)) if x == y => continue,
                // two variables: keep the older one, the one more likely
                // to have been named
                (Some(x), Some(y)) => {
                    let (x, t) = if x > y { (x, b) } else { (y, a) };
                    self.assign(ctx, &mut sigma, x, t);
                    continue;
                }
                (Some(x), None) | (None, Some(x)) => {
                    let t = if var(&a).is_some() { b.clone() } else { a.clone() };
                    match self.occurs(l, x, &t) {
                        None => {
                            self.assign(ctx, &mut sigma, x, t);
                            continue;
                        }
                        // `n = S n`
                        Some(true) => return Unified::Absurd,
                        Some(false) => return Unified::Stuck(a, b),
                    }
                }
                (None, None) => {}
            }
            let is_ctor = |c: &usize| self.ctors.contains_key(c);
            // Natural numbers, as sums (see `nats`): what both have is taken
            // away. `0 = n + 1` has no solution; `0 = n + m` has one, each
            // atom `0`; a variable that is all one side has left is what the
            // other has, `n + 1 = k + 1` giving `n = k`. Nothing else is
            // solved: `n + m = k + j` may hold in many ways.
            if let (Value::Nat(n), _) | (_, Value::Nat(n)) = (&*a, &*b) {
                let data = n.data;
                let (p, q) = (self.to_nat(data, a.clone()), self.to_nat(data, b.clone()));
                let (mut p, mut q) = (self.renat(&p), self.renat(&q));
                NatSum::cancel(&mut p, &mut q);
                if p.is_zero() && q.is_zero() {
                    continue;
                }
                let is_var = |v: &Rc<Value>| var(&self.force(v.clone())).is_some();
                if p.is_zero() || q.is_zero() {
                    let rest = if p.is_zero() { &q } else { &p };
                    if rest.constant > 0 {
                        return Unified::Absurd;
                    }
                    if rest.atoms.iter().all(|(_, x, _)| is_var(x)) {
                        for (_, x, _) in &rest.atoms {
                            work.push_back((x.clone(), Rc::new(Value::Nat(NatSum::number(data, 0)))));
                        }
                        continue;
                    }
                } else if let Some(x) = p.lone_atom().filter(|x| is_var(x)) {
                    work.push_back((x.clone(), q.into_value()));
                    continue;
                } else if let Some(y) = q.lone_atom().filter(|y| is_var(y)) {
                    work.push_back((p.into_value(), y.clone()));
                    continue;
                }
                if !self.unify(l, a.clone(), b.clone()) {
                    return Unified::Stuck(a, b);
                }
                continue;
            }
            match (&*a, &*b) {
                (Value::Opaque(c1, _, s1), Value::Opaque(c2, _, s2)) if is_ctor(c1) && is_ctor(c2) => {
                    if c1 != c2 {
                        return Unified::Absurd;
                    }
                    for pair in s1.iter().zip(s2) {
                        if let (Elim::App(x), Elim::App(y)) = pair {
                            work.push_back((x.clone(), y.clone()));
                        }
                    }
                }
                (Value::Lit(x), Value::Lit(y)) => {
                    if x != y {
                        return Unified::Absurd;
                    }
                }
                _ => {
                    if !self.unify(l, a.clone(), b.clone()) {
                        return Unified::Stuck(a, b);
                    }
                }
            }
        }
        if sigma.is_empty() {
            return Unified::Refined(ctx.clone(), None);
        }
        let env = self.sigma_env(ctx, &sigma);
        Unified::Refined(self.refine(ctx, &sigma, &env), Some(env))
    }

    /// Whether variable `x` occurs in `t`: not at all (`None`), under
    /// constructors only (`Some(true)`, so `x = t` has no solution), or
    /// somewhere else (`Some(false)`, so there is no telling).
    fn occurs(&self, l: Lvl, x: Lvl, t: &Rc<Value>) -> Option<bool> {
        if !self.sharing(|| mentions(&self.quote(l, t.clone()), l - x - 1)) {
            return None;
        }
        Some(self.rigidly_in(x, t))
    }

    fn rigidly_in(&self, x: Lvl, t: &Rc<Value>) -> bool {
        match &*self.force(t.clone()) {
            Value::Rigid(y, _, sp) => *y == x && sp.is_empty(),
            // `x = x + 1` has no solution, but `x = x + y` has, `y = 0`
            Value::Nat(n) => {
                n.constant > 0 && n.atoms.iter().any(|(_, a, _)| self.rigidly_in(x, a))
            }
            Value::Opaque(c, _, sp) if self.ctors.contains_key(c) => {
                sp.iter().any(|e| matches!(e, Elim::App(a) if self.rigidly_in(x, a)))
            }
            _ => false,
        }
    }

    /// Add `x := t` to a substitution, keeping it idempotent: no solution
    /// mentions a solved variable.
    fn assign(&self, ctx: &Ctx, sigma: &mut HashMap<Lvl, Rc<Value>>, x: Lvl, t: Rc<Value>) {
        let single = self.sigma_env(ctx, &HashMap::from([(x, t.clone())]));
        for s in sigma.values_mut() {
            *s = self.substitute(ctx.lvl, &single, s.clone());
        }
        sigma.insert(x, t);
    }

    /// A substitution as an environment: each solved variable's solution,
    /// every other variable itself.
    fn sigma_env(&self, ctx: &Ctx, sigma: &HashMap<Lvl, Rc<Value>>) -> Env {
        // (the variables before the first solved one are themselves)
        let first = sigma.keys().copied().min().unwrap_or(ctx.lvl).min(ctx.lvl);
        (first..ctx.lvl).fold(ctx.vars.outer(ctx.lvl - first), |env, k| {
            env.push(sigma.get(&k).cloned().unwrap_or_else(|| vvar(k, ctx.slot_name(k).clone())))
        })
    }

    fn apply_sigma(&self, ctx: &Ctx, sigma: &HashMap<Lvl, Rc<Value>>, v: Rc<Value>) -> Rc<Value> {
        if sigma.is_empty() {
            return v;
        }
        self.substitute(ctx.lvl, &self.sigma_env(ctx, sigma), v)
    }

    /// The goal, in a case that has learned `sigma`.  A goal that is still a
    /// bare metavariable is the result type of a `case` (or a function) with
    /// no annotation, and is left as it is: it is applied to the variables
    /// matched on, and refining them would leave it applied to
    /// constructors, where it could not be solved.  So an unannotated match
    /// has a result type that does not depend on what is matched, which is
    /// all that could be inferred anyway.
    fn refine_goal(&self, l: Lvl, sigma: &Option<Env>, goal: &VTy) -> VTy {
        match &*self.force(goal.clone()) {
            Value::Flex(..) => goal.clone(),
            _ => self.resubst(l, sigma, goal.clone()),
        }
    }

    /// A result type left unsolved by a match that failed: an error, so
    /// that it is not reported again as unsolved.
    pub(super) fn abandon(&mut self, ty: &VTy) {
        if let Value::Flex(m, _) = &*self.force(ty.clone()) {
            if let super::MetaEntry::Unsolved(info) = &self.metas[*m] {
                self.set_solved(*m, Rc::new(Value::Error), info.clone());
            }
        }
    }

    /// Apply a substitution to a value of a context `l` slots long.
    fn resubst(&self, l: Lvl, sigma: &Option<Env>, v: Rc<Value>) -> Rc<Value> {
        match sigma {
            None => v,
            Some(env) => self.substitute(l, env, v),
        }
    }

    fn resubst_problems<'a>(&self, l: Lvl, sigma: &Option<Env>, problems: Vec<Problem<'a>>) -> Vec<Problem<'a>> {
        if sigma.is_none() {
            return problems;
        }
        let target = |t: Target| match t {
            Target::Slot(k) => Target::Slot(k),
            Target::Value(v, ty) => Target::Value(self.resubst(l, sigma, v), self.resubst(l, sigma, ty)),
        };
        problems
            .into_iter()
            .map(|p| Problem {
                constraints: p.constraints.into_iter().map(|(pat, t)| (pat, target(t))).collect(),
                bindings: p.bindings.into_iter().map(|(id, x, t)| (id, x, target(t))).collect(),
                dots: p.dots.into_iter().map(|(e, t)| (e, target(t))).collect(),
                ..p
            })
            .collect()
    }

    /// The context, having learned `sigma`: each solved variable defined as
    /// its solution, and every value and type that could mention one
    /// brought up to date.  A slot's value and type can only mention the
    /// slots before it, so those before the first solved one stay as they
    /// are — which spares the (closed) top-level definitions: the new
    /// environment shares them as they are, not even forced. A `let`'s slot
    /// is its term again, still to be worked out ([`Env::push_delayed`]).
    /// What changes of a slot here, its type and whether it is defined, is kept in step in the context's indexes (`types`,
    /// `bound`: see [`Ctx`]).
    fn refine(&self, ctx: &Ctx, sigma: &HashMap<Lvl, Rc<Value>>, env: &Env) -> Ctx {
        let first = sigma.keys().copied().min().unwrap_or(ctx.lvl);
        let l = ctx.lvl;
        let first = first.min(l);
        // (a slot a `let` defined is its term again ([`Binder::def`]), of
        // the values before it, which share what they have in common: read
        // back, it would be spelled out whole; and it is pushed still to be
        // worked out, as a `let` the elaborator has not worked out yet is,
        // worked out in the refined environment if it is asked for)
        let old: Vec<Result<Rc<Value>, Rc<Core>>> = (first..l)
            .map(|k| match ctx.binders[k].def.clone().or_else(|| ctx.env.delayed_at(l - k - 1)) {
                Some(term) => Err(term),
                None => Ok(ctx.env.get(l - k - 1, self).expect("a slot of this context")),
            })
            .collect();
        let mut next = ctx.clone();
        let mut new_env = ctx.env.outer(l - first);
        // (each value shares parts with those before it, which are read back
        // once for them all)
        self.sharing(|| {
            for (k, v) in (first..).zip(old) {
                new_env = match v {
                    Ok(v) => new_env.push(self.substitute(l, env, v)),
                    Err(term) => new_env.push_delayed(term),
                };
                next.types[k].1 = self.substitute(l, env, ctx.slot_ty(k).clone());
                if sigma.contains_key(&k) {
                    next.binders[k].info = BinderInfo::Defined;
                }
            }
        });
        next.bound.retain(|k| !sigma.contains_key(k));
        next.env = new_env;
        next
    }
}

/// `t`, a term of some context, as a term of that context with one more
/// variable, the last: wherever `t` has `e` (a term of the same context), it
/// has that variable instead. What a `with` matches is abstracted from the
/// goal so.
fn abstract_over(t: &Rc<Core>, e: &Rc<Core>) -> Rc<Core> {
    let shifted = std::cell::RefCell::new(Vec::<Rc<Core>>::new());
    let at = |d: usize| -> Rc<Core> {
        let mut cache = shifted.borrow_mut();
        while cache.len() <= d {
            let by = cache.len();
            cache.push(e.transform(0, &|c, dep| match &**c {
                Core::Var(i, x) if *i >= dep => Some(Rc::new(Core::Var(i + by, x.clone()))),
                _ => None,
            }));
        }
        cache[d].clone()
    };
    t.transform(0, &|c, d| {
        if **c == *at(d) {
            return Some(Rc::new(Core::Var(d, "w".into())));
        }
        match &**c {
            Core::Var(i, x) if *i >= d => Some(Rc::new(Core::Var(i + 1, x.clone()))),
            _ => None,
        }
    })
}

/// The pattern under any as-patterns.
fn peel(mut p: &hir::Pattern) -> &hir::Pattern {
    while let PatKind::As(_, q) = &p.kind {
        p = q;
    }
    p
}

/// Whether a Core term mentions the variable with de Bruijn index `i`.
pub(super) fn mentions(c: &Core, i: usize) -> bool {
    mentions_in(c, i, &mut HashMap::new())
}

/// `mentions`, each answer for a part the term holds in more than one place
/// kept in `known`, so that it is looked at once (a term read back with
/// its parts shared, by `Checker::sharing`, is a graph that spells a far
/// larger tree).
fn mentions_in(c: &Core, i: usize, known: &mut HashMap<(*const Core, usize), bool>) -> bool {
    let mut mentions = |c: &Rc<Core>, i: usize| -> bool {
        if Rc::strong_count(c) == 1 {
            return mentions_in(c, i, known);
        }
        let key = (Rc::as_ptr(c), i);
        if let Some(&answer) = known.get(&key) {
            return answer;
        }
        let answer = mentions_in(c, i, known);
        known.insert(key, answer);
        answer
    };
    match c {
        Core::Var(j, _) => *j == i,
        Core::Pi { grade, in_type, dom, cod, .. } => {
            mentions(grade, i) || mentions(in_type, i) || mentions(dom, i) || mentions(cod, i + 1)
        }
        Core::Lam(_, b) => mentions(b, i + 1),
        Core::Let(_, e, b) => mentions(e, i) || mentions(b, i + 1),
        Core::App(a, b)
        | Core::BoxTy(a, b)
        | Core::GradeAdd(a, b)
        | Core::GradeMul(a, b)
        | Core::GradeRange(a, b) => mentions(a, i) || mentions(b, i),
        Core::BoxIntro(a) | Core::Unbox(a) | Core::Once(a) | Core::Runtime(_, a) | Core::Proj(a, ..) => mentions(a, i),
        Core::Cocase(ms) => ms.iter().any(|m| mentions(&m.body, i)),
        Core::Comp(a, e) => mentions(a, i) || mentions(e, i),
        Core::Handle(b, r, ops) => mentions(b, i) || mentions(r, i) || ops.iter().any(|op| mentions(&op.body, i)),
        Core::Row(labels, tails) => labels.iter().chain(tails).any(|c| mentions(c, i)),
        Core::Case(s, alts) => mentions(s, i) || alts.iter().any(|a| mentions(&a.body, i + a.vars.len())),
        Core::Type(_) | Core::LitTy(_) | Core::Lit(_) | Core::Prim(_) | Core::Opaque(..) | Core::Meta(_) | Core::GradeLit(_) | Core::Error => {
            false
        }
    }
}

/// How many of an equation's patterns are for arguments that are written:
/// all but its implicit ones, `{p}` and `@{p}`.
/// Those before a copattern, `.D`, only: what comes after it is for what
/// the destructor takes.
pub(super) fn explicit_patterns(pats: &[hir::Pattern]) -> usize {
    pats.iter().take_while(|p| !matches!(p.kind, PatKind::Proj(_))).filter(|p| !matches!(p.kind, PatKind::Implicit(..))).count()
}

/// What of a clause's next pattern `p` matches a binder that is `icit`: the
/// pattern itself for an explicit one, the pattern inside `{p}` for an
/// implicit one and inside `@{p}` for an auto one; or nothing, where `p` is
/// for a later binder.
fn takes(p: &hir::Pattern, icit: Icit) -> Option<&hir::Pattern> {
    match (&p.kind, icit) {
        (PatKind::Implicit(i, q), _) if *i == icit => Some(q),
        (PatKind::Implicit(..), _) => None,
        (_, Icit::Explicit) => Some(p),
        _ => None,
    }
}
