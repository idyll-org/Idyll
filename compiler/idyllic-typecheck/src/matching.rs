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

use super::core::{CaseAlt, Core, Head, Lvl, Note};
use super::value::{vvar, Closure, Elim, Env, Poly, VTy, Value};
use super::{BinderInfo, Checker, Ctx, Entry, TypeErrorKind, Usage};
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
}

impl<'a> Problem<'a> {
    fn new(clause: &'a hir::Clause, index: usize, pending: &'a [hir::Pattern], constraints: Vec<(&'a hir::Pattern, Target)>) -> Self {
        Problem { clause, index, pending, constraints, bindings: Vec::new(), dots: Vec::new() }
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

/// More variables than are ever in scope: where something is read back that
/// may mention any bound further in than here.
pub(super) const PAST_ALL: Lvl = 1 << 30;

/// The row a function's body is to have its effects in, as far as what is
/// known where it is checked goes: in the alternative where `a` is `List b`,
/// `Exn a` is `Exn (List b)`. An alternative's effects are said again as the
/// `Exn a` they are outside it ([`Checker::effects_outside`]).
#[derive(Clone)]
pub(super) struct Allowed {
    pub row: Rc<Value>,
    /// The effects that the `handle`s between here and where `row` is said
    /// handle, nearest first. If there are any, not all that what is being
    /// checked does is to be in `row`: some of it is handled on the way.
    pub handled: Vec<usize>,
}

impl Allowed {
    /// Whether all that what is being checked does is to be in the row.
    pub fn all(&self) -> bool {
        self.handled.is_empty()
    }
}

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
        // (an implicit pattern, `{p}`, is for an argument written nowhere,
        // so does not count)
        let arity = clauses.first().map_or(0, |c| explicit_patterns(&c.pats));
        let mut problems = Vec::new();
        for (index, clause) in clauses.iter().enumerate() {
            let given = explicit_patterns(&clause.pats);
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
        let (s_c, s_ty, mut s_usage) = self.infer(ctx, scrutinee);
        let (s_c, s_ty) = self.insert(ctx, scrutinee.id, s_c, s_ty, &mut s_usage);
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
        let problems = |slot: Lvl| -> Vec<Problem<'_>> {
            clauses
                .iter()
                .enumerate()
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
        // (a top-level definition with effects is no variable to refine: to
        // look at it has them)
        let variable = match &scrutinee.kind {
            TermKind::Var(x) if self.effects_of(&s_usage).is_none() => ctx.bound_slot(x),
            _ => None,
        };
        match variable {
            // its use is the split's, if there is one
            Some(k) => {
                let (core, usage) = self.run_match(ctx, nid, clauses, problems(k), goal.clone(), vec![k], false);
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
                    self.run_match(&ctx2, nid, clauses, problems(ctx.lvl), goal.clone(), vec![ctx.lvl], false);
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
        let arg_types = args.iter().map(|&k| ctx.binders[k].ty.clone()).collect();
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
            let caught_up = self.catch_up(ctx, problems.first(), &m.args);
            let ctx = caught_up.as_ref().unwrap_or(ctx);
            let Some(first) = problems.first_mut() else {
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
                }
                if *icit == Icit::Explicit || taken {
                    m.args.push(lvl);
                    m.arg_types.push(dom.clone());
                }
                let (cod, effects) = self.split_comp(self.apply(cod, vvar(lvl, hint.clone())));
                let (body, mut usage) = self.within(&effects, |c| c.tree(m, &ctx2, problems, cod));
                // after an error, what was used is anyone's guess
                if m.failed {
                    usage = Usage::unknown();
                }
                // what the equations do is what calling the function does
                self.close_effects(&ctx2, m.node, &mut usage, effects);
                self.leave_key(&ctx2, m.node, (Some(key), &hint), grade.clone(), &mut usage, false);
                (self.lam(ctx, hint, grade, dom, body), usage)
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
                        Value::LitTy(b) if super::literals::reads_as(lit, *b) => self.read_number(pat.id, lit, *b),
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
                    match &*v {
                        Value::Opaque(c2, _, sp) if self.ctors.contains_key(c2) => {
                            if *c2 != cu {
                                return Step::Fails;
                            }
                            let fields = self.field_targets(ctx, &target, cu, sp);
                            p.constraints.splice(i..=i, args.iter().zip(fields));
                        }
                        Value::Rigid(k, _, sp) if sp.is_empty() => return Step::Split(*k, Split::Con),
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
        for (pat, ty) in clause.pats.iter().zip(&m.arg_types) {
            let pat = peel(pat);
            let PatKind::Con(c, _) = &pat.kind else { continue };
            let Some(u) = self.pattern_ctor(ctx, pat, c, ty) else { return false };
            let Some(info) = self.ctors.get(&u) else {
                self.error(pat.id, TypeErrorKind::NotAConstructor(c.text.clone()));
                return false;
            };
            let ty = self.force(ty.clone());
            if !matches!(&*ty, Value::Opaque(d, _, _) if *d == info.data) {
                let data = self.quote(ctx.lvl, ty);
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
            Target::Slot(k) => ctx.value(*k),
            Target::Value(v, _) => v.clone(),
        }
    }

    fn target_type(&self, ctx: &Ctx, t: &Target) -> VTy {
        match t {
            Target::Slot(k) => ctx.binders[*k].ty.clone(),
            Target::Value(_, ty) => ty.clone(),
        }
    }

    /// The first problem has won: check its right-hand side, with its names
    /// bound.
    fn leaf(&mut self, m: &mut Matcher, ctx: &Ctx, mut problems: Vec<Problem<'_>>, goal: VTy) -> (Rc<Core>, Usage) {
        let p = problems.remove(0);
        let caught_up = self.catch_up_named(ctx, &p);
        let ctx = caught_up.as_ref().unwrap_or(ctx);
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
            hir::Rhs::Plain(e) => self.check(&inner, e, goal),
            hir::Rhs::Guarded(gs) => self.guards(m, &inner, gs, problems, goal),
            hir::Rhs::Impossible => unreachable!("handled above"),
        };
        let zero = Poly::constant(Grade::ZERO).into_value();
        for (x, _) in lets.iter().rev() {
            self.leave_binder(&inner, p.clause.id, x, zero.clone(), &mut usage, false);
        }
        let core = lets.into_iter().rev().fold(body, |acc, (x, c)| Rc::new(Core::Let(x.text.clone(), c, acc)));
        (core, usage)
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
            match &*self.force(self.target_value(ctx, &target)) {
                Value::Opaque(c2, _, _) if self.ctors.contains_key(c2) && *c2 != u => return false,
                Value::Opaque(c2, _, sp) if *c2 == u => left.extend(args.iter().zip(self.field_targets(ctx, &target, u, sp))),
                Value::Rigid(k, _, sp) if sp.is_empty() => {
                    let of = self.force(ctx.binders[*k].ty.clone());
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
        let scrutinee = Rc::new(Core::Var(ctx.lvl - k - 1, ctx.binders[k].name.clone()));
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
                let (yes, yes_usage) = match self.unify_indices(ctx, vec![(ctx.value(k), is)]) {
                    Unified::Refined(ctx2, sigma) => {
                        let goal2 = self.refine_goal(ctx.lvl, &sigma, &goal);
                        differs = self.refined(ctx.lvl, &goal, &goal2);
                        let ps = self.resubst_problems(ctx.lvl, &sigma, problems.clone());
                        self.alternative(m, ctx, &ctx2, &sigma, ps, goal2)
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
                let ty = self.force(ctx.binders[k].ty.clone());
                match &*ty {
                    Value::LitTy(Builtin::Bool) => {
                        for b in [true, false] {
                            let is = Rc::new(Value::Lit(Lit::Bool(b)));
                            let Unified::Refined(ctx2, sigma) = self.unify_indices(ctx, vec![(ctx.value(k), is)]) else {
                                continue;
                            };
                            let goal2 = self.refine_goal(ctx.lvl, &sigma, &goal);
                            differs |= self.refined(ctx.lvl, &goal, &goal2);
                            let ps = self.resubst_problems(ctx.lvl, &sigma, problems.clone());
                            let (body, u) = self.alternative(m, ctx, &ctx2, &sigma, ps, goal2);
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
                                    differs |= self.refined(inner.lvl, &goal, &goal2) || self.tells(ctx.lvl, inner.lvl, k, &sigma);
                                    let ps = self.resubst_problems(inner.lvl, &sigma, problems.clone());
                                    let (body, mut u) = self.alternative(m, ctx, &ctx2, &sigma, ps, goal2);
                                    let absurd = std::mem::take(&mut m.absurd);
                                    if m.failed {
                                        u = Usage::unknown();
                                    }
                                    let whole = (!m.unnamed.contains(&k)).then(|| ctx.binders[k].name.clone());
                                    for (lvl, key, hint, grade) in delta.iter().rev().filter(|_| !absurd) {
                                        // a field that is a type (an associated type) is
                                        // read off as often as wanted: a type has nothing at
                                        // run time but its descriptor, kept all the same
                                        if matches!(*self.force(ctx2.binders[*lvl].ty.clone()), Value::Type(_)) {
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

    /// `check`, of what has its effects in `row` and in no other.
    pub(super) fn within<T>(&mut self, row: &Rc<Value>, check: impl FnOnce(&mut Self) -> T) -> T {
        self.allowing(Some(Allowed { row: row.clone(), handled: Vec::new() }), check)
    }

    pub(super) fn allowing<T>(&mut self, allowed: Option<Allowed>, check: impl FnOnce(&mut Self) -> T) -> T {
        let before = std::mem::replace(&mut self.allowed, allowed);
        let checked = check(self);
        self.allowed = before;
        checked
    }

    /// An alternative, in `ctx`, which knows `sigma` of the context it is in,
    /// `outer`: what it does is said as it is there.
    fn alternative(
        &mut self,
        m: &mut Matcher,
        outer: &Ctx,
        ctx: &Ctx,
        sigma: &Option<Env>,
        problems: Vec<Problem<'_>>,
        goal: VTy,
    ) -> (Rc<Core>, Usage) {
        let allowed = self.allowed.clone().map(|a| {
            let parts = self.allowed_inside(ctx.lvl, sigma, &a.row);
            Allowed { row: self.row(parts.into_iter().map(|(_, inside)| inside)), handled: a.handled }
        });
        let (body, mut usage) = self.allowing(allowed, |c| c.tree(m, ctx, problems, goal));
        self.effects_outside(m.node, outer, ctx, sigma, &mut usage);
        (body, usage)
    }

    /// Each effect and row variable of `row`, and what it is where `sigma` is
    /// known. (A variable still to be found is left as it is, as a goal is:
    /// see [`Self::refine_goal`].)
    fn allowed_inside(&self, l: Lvl, sigma: &Option<Env>, row: &Rc<Value>) -> Vec<(Rc<Value>, Rc<Value>)> {
        let parts = self.row_parts(row);
        parts.labels.into_iter().chain(parts.tails).map(|(_, v)| (v.clone(), self.refine_goal(l, sigma, &v))).collect()
    }

    /// Leaving the alternative checked in `ctx`, for the context it is in,
    /// `outer`: the effects it had, said without what is known in it alone.
    ///
    /// One that is, there, an effect `E` of the row the function has its
    /// effects in, is `E`; and any other is what it is with the variables for
    /// what they are there ([`Self::said_outside`]). So nothing is taken for an
    /// effect that it is not. It may not mention what is bound in the
    /// alternative then. (It would mean another variable outside, one bound
    /// later in the same place.)
    fn effects_outside(&mut self, node: NodeId, outer: &Ctx, ctx: &Ctx, sigma: &Option<Env>, usage: &mut Usage) {
        let l = ctx.lvl;
        let effects = self.row(usage.take_effects().into_iter());
        if usage.is_unknown() {
            return;
        }
        let allowed = self.allowed.clone();
        let parts = self.row_parts(&effects);
        let (mut outside, mut lost) = (Vec::new(), Vec::new());
        for (tail, v) in parts.labels.iter().map(|(_, v)| (false, v)).chain(parts.tails.iter().map(|(_, v)| (true, v))) {
            match self.effect_outside(outer, ctx, &allowed, sigma, v, tail) {
                Some(e) => outside.push(e),
                None => lost.push(v.clone()),
            }
        }
        outside.into_iter().for_each(|e| usage.add_effect(e));
        if lost.is_empty() {
            return;
        }
        usage.add_effect(Rc::new(Value::Error));
        // the function's own row says what it may be instead, if it has the
        // effect at something else
        let heads: Vec<_> = lost.iter().map(|v| self.effect_head(v)).collect();
        let lost = self.row(lost.into_iter());
        let past = l.max(PAST_ALL);
        let effects = self.quote(past, lost);
        let row = allowed.filter(|a| a.all()).map(|a| {
            let inside = self.allowed_inside(l, sigma, &a.row);
            self.row(inside.into_iter().map(|(_, inside)| inside))
        });
        let alike = |row: &Rc<Value>| self.row_parts(row).labels.iter().any(|(_, w)| heads.contains(&self.effect_head(w)));
        let kind = match row.filter(alike) {
            Some(row) => TypeErrorKind::EffectNotAllowed { effects, allowed: self.quote(past, self.shown_row(row)) },
            None => TypeErrorKind::EffectsOfMatched(effects),
        };
        self.error(node, kind);
    }

    /// What `v`, an effect of an alternative, is outside it, or a row
    /// variable if `tail`; `None` if nothing says.
    fn effect_outside(
        &mut self,
        outer: &Ctx,
        ctx: &Ctx,
        allowed: &Option<Allowed>,
        sigma: &Option<Env>,
        v: &Rc<Value>,
        tail: bool,
    ) -> Option<Rc<Value>> {
        let l = ctx.lvl;
        if let Some(a) = allowed {
            let key = self.effect_key(v);
            let parts = self.allowed_inside(l, sigma, &a.row);
            if parts.iter().any(|(e, _)| self.effect_key(e) == key) {
                return Some(v.clone());
            }
            let is_in = |row: &Rc<Value>| {
                let row = self.row_parts(row);
                row.labels.iter().chain(&row.tails).any(|(k, _)| *k == key)
            };
            // (one a `handle` on the way handles is not taken for a part of
            // the row of another head, a row variable `e` the match says is
            // `Exn Int`: the `handle` is where it goes, and it has to see it.
            // `Exn a`, where `a` is `Int` here, is the same effect)
            let handled = matches!(self.effect_head(v), Some((false, u)) if a.handled.contains(&u));
            let found = parts.iter().find(|(_, inside)| is_in(inside));
            if let Some((e, _)) = found.filter(|(e, _)| !handled || self.effect_head(e) == self.effect_head(v)) {
                return Some(e.clone());
            }
            // the one of its head there, as `effects_fit` has it
            if let (true, false, Some(head)) = (a.all(), tail, self.effect_head(v)) {
                let mut same = Vec::new();
                for (e, inside) in &parts {
                    let alike = self.row_parts(inside).labels.into_iter().filter(|(_, w)| self.effect_head(w) == Some(head));
                    same.extend(alike.map(|(_, w)| (e.clone(), w)));
                }
                if let [(e, w)] = same.as_slice() {
                    if self.effect_key(e) != self.effect_key(w) && self.unify(l, v.clone(), w.clone()) {
                        return Some(e.clone());
                    }
                }
            }
        }
        let open = match &*self.force(v.clone()) {
            Value::Flex(m, sp) if tail => Some((*m, sp.len())),
            _ => None,
        };
        let told = match &*self.force(v.clone()) {
            Value::Flex(_, sp) if tail => sp.iter().any(|e| self.variable_of(outer.lvl, e).is_none()),
            _ => !self.mentions_only(outer.lvl, v),
        };
        let v = if told { self.said_outside(outer, ctx, sigma, v) } else { v.clone() };
        if self.leaves(outer.lvl, &v) {
            return Some(v);
        }
        // (a row nothing more is said of is none, as it is at the end)
        open.map(|(m, n)| {
            self.close_meta(m, n);
            super::value::empty_row()
        })
    }

    /// `v`, of an alternative checked in `ctx`, with each variable of `outer`
    /// that `sigma` says is something put where that is: `Exn (List b)` is
    /// `Exn a` where `a` is `List b`.
    ///
    /// A row still to be found is told by the variables it was made under, in
    /// their order, as each is known to be by then: `?e (S m)` is `?e n` where
    /// `n` is `S m`.
    fn said_outside(&self, outer: &Ctx, ctx: &Ctx, sigma: &Option<Env>, v: &Rc<Value>) -> Rc<Value> {
        let name = |k: Lvl| ctx.binders.get(k).map_or_else(|| "x".to_string(), |b| b.name.clone());
        let itself = |k: Lvl, v: &Rc<Value>| matches!(&**v, Value::Rigid(x, _, sp) if *x == k && sp.is_empty());
        let mut known: Vec<Rc<Value>> = sigma.iter().flat_map(|env| env.iter()).collect();
        known.reverse();
        let solved: Vec<(Lvl, Rc<Value>)> = known.into_iter().take(outer.lvl).enumerate().filter(|(k, v)| !itself(*k, v)).collect();
        let back = |a: &Rc<Value>| {
            let mut l = ctx.lvl;
            variables(&self.quote(PAST_ALL, a.clone()), 0, &mut |i| l = l.max(PAST_ALL - i));
            let c = self.quote(l, a.clone()).transform(0, &|c, d| {
                let (k, _) = solved.iter().find(|(_, is)| self.quote(l + d, is.clone()) == *c)?;
                Some(Rc::new(Core::Var(l + d - k - 1, name(*k))))
            });
            self.eval(&(0..l).fold(Env::empty(), |env, k| env.push(vvar(k, name(k)))), &c)
        };
        let Value::Flex(m, sp) = &*self.force(v.clone()) else { return back(v) };
        // each variable it may have been made under, as it is known to be
        // outside and in the alternative
        let caught_up = (outer.moved < outer.behind).then(|| self.caught_up(outer, outer.found.to_vec()));
        let outer = caught_up.as_ref().unwrap_or(outer);
        let under: Vec<(Lvl, Rc<Value>, Rc<Core>)> = (0..outer.lvl)
            .filter(|k| outer.binders[*k].info.unknown() || outer.found.contains(k))
            .map(|k| (k, outer.value(k), self.quote(PAST_ALL, self.resubst(ctx.lvl, sigma, outer.value(k)))))
            .collect();
        let mut next = 0;
        let args = sp.iter().map(|e| {
            let Elim::App(a) = e else { return e.clone() };
            if let Some(k) = self.variable_of(outer.lvl, e) {
                next = k + 1;
                return e.clone();
            }
            let here = self.quote(PAST_ALL, a.clone());
            match under.iter().find(|(k, _, inside)| *k >= next && *inside == here) {
                Some((k, outside, _)) => {
                    next = k + 1;
                    Elim::App(outside.clone())
                }
                None => Elim::App(back(a)),
            }
        });
        Rc::new(Value::Flex(*m, args.collect()))
    }

    /// The one of the first `outer` variables that something is applied to.
    fn variable_of(&self, outer: Lvl, e: &Elim) -> Option<Lvl> {
        let Elim::App(a) = e else { return None };
        match &*self.force(a.clone()) {
            Value::Rigid(k, _, sp) if *k < outer && sp.is_empty() => Some(*k),
            _ => None,
        }
    }

    /// Whether `v` is a value of the context of the first `outer` variables of
    /// those it may mention: it mentions none of the others. A metavariable
    /// in it that is applied to one may no longer depend on that.
    fn leaves(&mut self, outer: Lvl, v: &Rc<Value>) -> bool {
        self.mentions_only(outer, v) || self.scoped(outer, PAST_ALL, v)
    }

    fn mentions_only(&self, outer: Lvl, v: &Rc<Value>) -> bool {
        let mut only = true;
        variables(&self.quote(PAST_ALL, v.clone()), 0, &mut |i| only &= PAST_ALL - i <= outer);
        only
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
        let itself = |j: Lvl| matches!(env.get(lvl - j - 1).as_deref(), Some(Value::Rigid(x, _, sp)) if *x == j && sp.is_empty());
        (0..outer).any(|j| j != k && !itself(j))
    }

    /// `case`, noted to be of type `goal` if its alternatives are of others,
    /// or are by what is known in them alone.
    fn case_at(&self, ctx: &Ctx, case: Rc<Core>, goal: Option<VTy>) -> Rc<Core> {
        match goal {
            Some(goal) => Rc::new(Core::Runtime(Note::Has(self.quote(ctx.lvl, goal)), case)),
            None => case,
        }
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
        let ty = ctx.binders[k].ty.clone();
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
        let slot_ty = ctx.binders[k].ty.clone();
        let linear_slot = self.is_linear(&slot_ty) && self.constant(&whole).is_some_and(|g| !g.is_zero());
        let mut inner = ctx.clone();
        let mut delta = Vec::new();
        for hint in hints {
            let forced = self.force(cty.clone());
            let Value::Pi { name, grade, dom, cod, .. } = &*forced else { break };
            let hint = hint.clone().unwrap_or_else(|| if name == "_" { "x".to_string() } else { name.clone() });
            let key = self.fresh_key();
            let lvl = inner.lvl;
            let (grade, dom) = (grade.clone(), dom.clone());
            let whole = if linear_slot && !self.is_linear(&dom) { Poly::constant(self.default_grade()).into_value() } else { whole.clone() };
            let grade = (&self.to_poly(grade) * &self.to_poly(whole)).into_value();
            inner = inner.bind_keyed(key, &hint, dom.clone(), Some(grade.clone()));
            delta.push((lvl, key, hint.clone(), grade));
            cty = self.apply(cod, vvar(lvl, hint));
        }
        let ty = self.force(ctx.binders[k].ty.clone());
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
        eqs.push((ctx.value(k), Rc::new(Value::Opaque(c, name, spine))));
        let unified = self.unify_indices(&inner, eqs);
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
            let Value::Opaque(d, _, _) = &*self.force(ctx.binders[k].ty.clone()) else { continue };
            let Some(ctors) = self.whole_data(*d) else { continue };
            let empty = ctors.into_iter().all(|c| {
                let hints = vec![None; self.ctor_arity(c)];
                matches!(self.instantiate(ctx, k, c, &hints).2, Unified::Absurd)
            });
            if empty {
                let scrutinee = Rc::new(Core::Var(ctx.lvl - k - 1, ctx.binders[k].name.clone()));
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
        args.iter().map(|&l| self.show_pattern(ctx.value(l), nested)).collect::<Vec<_>>().join(" ")
    }

    fn show_pattern(&self, v: Rc<Value>, nested: bool) -> String {
        let v = self.force(v);
        match &*v {
            Value::Opaque(c, name, sp) if self.ctors.contains_key(c) => {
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
            Value::Lit(l) => l.to_string(),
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
        if !mentions(&self.quote(l, t.clone()), l - x - 1) {
            return None;
        }
        Some(self.rigidly_in(x, t))
    }

    fn rigidly_in(&self, x: Lvl, t: &Rc<Value>) -> bool {
        match &*self.force(t.clone()) {
            Value::Rigid(y, _, sp) => *y == x && sp.is_empty(),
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
            *s = self.eval(&single, &self.quote(ctx.lvl, s.clone()));
        }
        sigma.insert(x, t);
    }

    /// A substitution as an environment: each solved variable's solution,
    /// every other variable itself.
    fn sigma_env(&self, ctx: &Ctx, sigma: &HashMap<Lvl, Rc<Value>>) -> Env {
        (0..ctx.lvl).fold(Env::empty(), |env, k| {
            env.push(sigma.get(&k).cloned().unwrap_or_else(|| vvar(k, ctx.binders[k].name.clone())))
        })
    }

    fn apply_sigma(&self, ctx: &Ctx, sigma: &HashMap<Lvl, Rc<Value>>, v: Rc<Value>) -> Rc<Value> {
        if sigma.is_empty() {
            return v;
        }
        self.eval(&self.sigma_env(ctx, sigma), &self.quote(ctx.lvl, v))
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
                self.metas[*m] = super::MetaEntry::Solved(Rc::new(Value::Error), info.clone());
            }
        }
    }

    /// Apply a substitution to a value of a context `l` slots long.
    fn resubst(&self, l: Lvl, sigma: &Option<Env>, v: Rc<Value>) -> Rc<Value> {
        match sigma {
            None => v,
            Some(env) => self.eval(env, &self.quote(l, v)),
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

    /// The context as what is looked at next needs it, the patterns of
    /// `first` or, no equation being left, the arguments themselves; nothing
    /// if it is that already.
    ///
    /// It is left until it is needed, which where one value is taken apart
    /// level by level is at the end ([`Self::catch_up_named`]): each level
    /// finds out what the one above it is made of.
    fn catch_up(&self, ctx: &Ctx, first: Option<&Problem<'_>>, args: &[Lvl]) -> Option<Ctx> {
        if ctx.moved >= ctx.behind {
            return None;
        }
        let Some(first) = first else { return Some(self.caught_up(ctx, args.to_vec())) };
        if !first.pending.is_empty() {
            return None;
        }
        let looked_at = |p: &hir::Pattern| !matches!(peel(p).kind, PatKind::Var(_) | PatKind::Wild | PatKind::Dot(_));
        let (_, target) = first.constraints.iter().find(|(p, _)| looked_at(p))?;
        // (what was found last is up to date)
        if matches!(target, Target::Slot(k) if *k >= ctx.behind) {
            return None;
        }
        // what may be a constructor by now, and wasn't one
        let waits = |k: &Lvl| match &*self.force(ctx.value(*k)) {
            Value::Opaque(c, ..) => !self.ctors.contains_key(c),
            Value::Rigid(_, _, sp) => !sp.is_empty(),
            Value::Lit(_) | Value::LitTy(_) | Value::Type(_) => false,
            _ => true,
        };
        let wanted = (ctx.moved..ctx.behind.min(ctx.lvl)).filter(waits).collect();
        Some(self.caught_up(ctx, wanted))
    }

    /// The context for the right-hand side of `p`, which has won: what each
    /// variable with a name was found to be, up to date.
    fn catch_up_named(&self, ctx: &Ctx, p: &Problem<'_>) -> Option<Ctx> {
        if ctx.moved >= ctx.behind {
            return None;
        }
        let slot = |t: &Target| match t {
            Target::Slot(k) => Some(*k),
            Target::Value(..) => None,
        };
        let named = ctx.names.values().filter_map(|e| match e {
            Entry::Local(k) => Some(*k),
            Entry::Opaque(..) => None,
        });
        let bound = p.bindings.iter().filter_map(|(_, _, t)| slot(t));
        let dotted = p.dots.iter().filter_map(|(_, t)| slot(t));
        Some(self.caught_up(ctx, named.chain(bound).chain(dotted).collect()))
    }

    /// `ctx` with what is known of the slots `wanted`, and the type of each of
    /// those and of every variable nothing is known of, as it is now.
    ///
    /// What a variable was found to be mentions those still unknown then,
    /// which may be newer than it is, and be found out later: `a` is `(b, c)`,
    /// by matching a `Rep a`, and `b` is then `Int`, by matching the `Rep b`
    /// inside. Those mention only what was found later still, so each is put
    /// right after the ones it mentions.
    fn caught_up(&self, ctx: &Ctx, wanted: Vec<Lvl>) -> Ctx {
        let range = ctx.moved..ctx.behind.min(ctx.lvl);
        let mut values: Vec<Rc<Value>> = ctx.env.iter().collect();
        values.reverse();
        let mut done = vec![false; ctx.lvl];
        let mut next = ctx.clone();
        let mut types: Vec<Lvl> = range.clone().filter(|k| ctx.binders[*k].info.unknown()).collect();
        for k in wanted.into_iter().filter(|k| range.contains(k)) {
            self.catch_up_slot(ctx, k, &mut values, &mut done);
            types.push(k);
        }
        for k in types {
            let ty = self.quote(ctx.lvl, ctx.binders[k].ty.clone());
            let found = found_in(ctx, &ty);
            if !found.is_empty() {
                found.into_iter().for_each(|j| self.catch_up_slot(ctx, j, &mut values, &mut done));
                next.binders[k].ty = self.eval(&values.iter().fold(Env::empty(), |env, v| env.push(v.clone())), &ty);
            }
        }
        next.env = values.into_iter().fold(Env::empty(), |env, v| env.push(v));
        next
    }

    /// What slot `k` is, in `values`, where what it mentions is known now.
    fn catch_up_slot(&self, ctx: &Ctx, k: Lvl, values: &mut Vec<Rc<Value>>, done: &mut [bool]) {
        if std::mem::replace(&mut done[k], true) || ctx.binders[k].info.unknown() {
            return;
        }
        let value = self.quote(ctx.lvl, values[k].clone());
        let found = found_in(ctx, &value);
        if !found.is_empty() {
            found.into_iter().for_each(|j| self.catch_up_slot(ctx, j, values, done));
            values[k] = self.eval(&values.iter().fold(Env::empty(), |env, v| env.push(v.clone())), &value);
        }
    }

    /// The context, having learned `sigma`: each solved variable defined as
    /// its solution, and every value and type that could mention one
    /// brought up to date.  A slot's value and type mention only the slots
    /// before it, so those before the first solved one stay as they are —
    /// which spares the (closed) top-level definitions — unless matching had
    /// found something of one already, which may be told by newer ones: those
    /// are behind, and are brought up to date where they are looked at
    /// ([`Self::caught_up`]).
    fn refine(&self, ctx: &Ctx, sigma: &HashMap<Lvl, Rc<Value>>, env: &Env) -> Ctx {
        let first = sigma.keys().copied().min().unwrap_or(ctx.lvl);
        let l = ctx.lvl;
        let old: Vec<Rc<Value>> = ctx.env.iter().collect::<Vec<_>>().into_iter().rev().collect();
        let mut next = ctx.clone();
        next.behind = if ctx.moved < first { first.max(ctx.behind) } else { ctx.behind };
        next.moved = first.min(ctx.moved);
        next.found = Rc::new(ctx.found.iter().chain(sigma.keys()).copied().collect());
        let mut new_env = Env::empty();
        for (k, v) in old.into_iter().enumerate() {
            if k < first {
                new_env = new_env.push(v);
                continue;
            }
            new_env = new_env.push(self.eval(env, &self.quote(l, v)));
            next.binders[k].ty = self.eval(env, &self.quote(l, ctx.binders[k].ty.clone()));
            if sigma.contains_key(&k) {
                next.binders[k].info = BinderInfo::Defined;
            }
        }
        next.env = new_env;
        next
    }
}

/// The variables a term in `ctx` mentions that the types know the value of.
/// (None that is up to date mentions one: it is what that is instead.)
fn found_in(ctx: &Ctx, c: &Core) -> Vec<Lvl> {
    let mut found = std::collections::BTreeSet::new();
    variables(c, 0, &mut |i| {
        let k = ctx.lvl - i - 1;
        if !ctx.binders[k].info.unknown() {
            found.insert(k);
        }
    });
    found.into_iter().collect()
}

/// Each variable a term mentions, by its index outside the term, `depth` of
/// the variables around here being the term's own.
pub(super) fn variables(c: &Core, depth: usize, seen: &mut dyn FnMut(usize)) {
    match c {
        Core::Var(j, _) => {
            if *j >= depth {
                seen(j - depth);
            }
        }
        Core::Pi { grade, in_type, dom, cod, .. } => {
            [grade, in_type, dom].into_iter().for_each(|c| variables(c, depth, seen));
            variables(cod, depth + 1, seen);
        }
        Core::Lam(_, b) => variables(b, depth + 1, seen),
        Core::Let(_, e, b) => {
            variables(e, depth, seen);
            variables(b, depth + 1, seen);
        }
        Core::App(a, b)
        | Core::BoxTy(a, b)
        | Core::GradeAdd(a, b)
        | Core::GradeMul(a, b)
        | Core::GradeRange(a, b)
        | Core::Comp(a, b) => [a, b].into_iter().for_each(|c| variables(c, depth, seen)),
        Core::BoxIntro(a) | Core::Unbox(a) | Core::Runtime(_, a) => variables(a, depth, seen),
        Core::Handle(b, r, ops) => {
            [b, r].into_iter().chain(ops.iter().map(|op| &op.body)).for_each(|c| variables(c, depth, seen));
        }
        Core::Row(labels, tails) => labels.iter().chain(tails).for_each(|c| variables(c, depth, seen)),
        Core::Case(s, alts) => {
            variables(s, depth, seen);
            alts.iter().for_each(|a| variables(&a.body, depth + a.vars.len(), seen));
        }
        Core::Type(_) | Core::LitTy(_) | Core::Lit(_) | Core::Prim(_) | Core::Opaque(..) | Core::Meta(_) | Core::GradeLit(_) | Core::Error => {}
    }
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
        Core::BoxIntro(a) | Core::Unbox(a) | Core::Runtime(_, a) => mentions(a, i),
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
pub(super) fn explicit_patterns(pats: &[hir::Pattern]) -> usize {
    pats.iter().filter(|p| !matches!(p.kind, PatKind::Implicit(..))).count()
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
