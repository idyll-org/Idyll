//! Bidirectional type checking / elaboration for the CoC core, with graded
//! (quantitative) usage tracking.
//!
//! The checker is the standard two-mode pair: `infer` synthesises a type from
//! a term, `check` verifies a term against a known type, and the two meet in
//! `check`'s fallback, which infers and then unifies (see [`elab`]).  Both
//! modes elaborate to [`Core`] as they go, because building a Pi value needs
//! a first-order closure over a term, not just a value.
//!
//! **Grades.**  Every binder has a grade saying how many times it may be
//! used, after Granule's graded modal types; the base is linear.  Both modes
//! also return a [`Usage`]: how many times the term uses each variable.
//! Usages add across subterms, are scaled by a function's grade at an
//! application and by a box's grade at a promotion, and are compared against
//! the binder's grade where the binder is introduced.
//!
//! **Grades in types.**  A type is a term, and using a variable in one is a
//! use like any other, as in Graded Modal Dependent Type Theory (Moon, Eades
//! & Orchard).  A binder therefore has *two* grades, `(x : (s, r) a) -> b`:
//! `s` for the function's body and `r` for `b`, checked where the function
//! type is formed.  What stops this from making every type variable linear
//! is that the two worlds stay apart: a signature or annotation is not part
//! of the computation, so what it uses is never charged to the term it
//! describes.  `{a : Type} -> a -> a` takes an `a` it uses `0` times,
//! and mentions it as a type as often as it likes (`r` defaults to `0..∞`).
//!
//! **Grade polymorphism.**  Grades are terms of type `Grade`, so they can be
//! variables, bound like any other (`{r : Grade} -> a [r] -> ..`).
//! Arithmetic on them is normalised to polynomials ([`value::Poly`]), which
//! is how `r + r` gets to be the same grade as `2 * r`, and a usage fits a
//! grade when it does so monomial by monomial.  That is sound — `+` and `*`
//! are monotone — but not complete; Granule proper asks an SMT solver.
//!
//! **Implicit arguments.**  A binder in braces, `{a : Type} -> ..`, is implicit
//! (and erased unless graded otherwise): applying a function whose type starts
//! with one inserts a metavariable for it, and checking
//! against such a type inserts the lambda.
//!
//! **Metavariables.**  Wherever the elaborator needs a type it has not been
//! given — the domain of an unannotated lambda, an explicit `_` hole — it
//! invents a fresh metavariable and lets [`unify`] work out what it must have
//! been.  Metas are created *closed*: a meta made in context Γ is immediately
//! applied to the bound variables of Γ, so a solution is a closed term that
//! can be substituted anywhere.  Any meta still unsolved at the end is
//! reported.  (The usage of a hole's eventual solution is not counted.)
//!
//! **Side tables.**  Every node's type is written to a table keyed by its
//! [`NodeId`], mirroring the renamer's span table, so a later pass — or an
//! editor — can ask for the type at a source position.
//!
//! **Universes.**  `Type n : Type (n + 1)`, with `Type` meaning `Type 0`.  A
//! function type lives in the larger of its sides' universes, so one that
//! quantifies over `Type` is not in `Type`: that, with strict positivity for
//! data types (see [`positivity`]), is what stops a term with no recursion
//! from looping, as Girard's paradox does under `Type : Type`.  Universes
//! are cumulative, but only at the top: a `Type` is accepted where a
//! `Type 1` is wanted, not a function returning one where a function
//! returning the other is.
//!
//! **Effects.**  A function type's codomain can carry a row, `a -> b ! e`:
//! a *computation type*, which is what calling the function has.  Each term's
//! effects travel with its [`Usage`], and where a lambda ends they must fit
//! the row of its type (see [`elab`]).  Rows are erased terms of type
//! `Effect`, normalised to sets like grades to polynomials.  `Div`, the
//! effect of not terminating, is what the termination checker requires of
//! a recursion it cannot prove; nothing with effects is computed in a type,
//! passed where a result type depends on it, or passed at grade `0`, so
//! everything the types see, and everything erased, is total.  The
//! program's own effects are declared with `effect` and discharged with
//! `handle` (see [`handlers`]).  What is left at the top of a program must
//! be among the prelude's `Eff`, the effects the runtime handles, and so
//! must a `main`'s, which is what running a program with no expression of
//! its own runs.
//!
//! Deliberate limitations for now:
//!
//! * Levels are numbers: there is no universe polymorphism, and a data type
//!   lives in `Type`.  A metavariable's solution is checked against the
//!   metavariable's type only as far as universes go (see [`MetaTy`]); that
//!   is the one way two sides of an equation can differ in type, since
//!   unification only ever compares like with like otherwise.
//!
//! * Members of a recursive group must carry a signature, and are *opaque
//!   constants* while the group is checked.  Afterwards a group the
//!   termination checker passes unfolds, where its case tree can choose a
//!   branch (see [`termination`]); one it does not pass stays a constant
//!   for good.  That is what keeps unification terminating, and it is why
//!   the SCC pass runs first: only genuinely recursive definitions pay the
//!   price, while non-recursive definitions stay transparent.  A recursive
//!   definition nested under a binder is identified by its binding site and
//!   what it goes by of what is around it (see [`around`]), and it never
//!   unfolds.
//!
//! * Pattern matching is dependent (see [`matching`]), except that a
//!   `case` with no expected type has a result type that does not depend
//!   on what it matched.
//!
//! * There is one grade semiring (see [`crate::grade`]), and no approximation
//!   between function types: `a [0..1] -> b` is not accepted where
//!   `a [1] -> b` is wanted.  A grade metavariable is solved by the first
//!   equation that mentions it rather than by collecting constraints.
//!
//! * There is no syntax for giving an implicit argument explicitly.

mod around;
mod auto;
mod closing;
mod compact;
pub mod core;
pub mod counting;
pub mod grade;
mod elab;
mod eval;
mod exports;
mod follow;
pub mod handlers;
mod instance_names;
mod judging;
mod linear;
mod literals;
mod nats;
mod match_patterns;
mod matching;
pub mod natives;
mod overloads;
pub mod packages;
pub mod persistent;
pub mod prune;
mod positivity;
mod sequences;
mod termination;
mod thunks;
mod tests;
pub mod typer;
mod unify;
mod unwritten;
pub mod value;
pub mod work;

use self::core::{Core, Lvl, MetaVar};
use self::value::{vvar, Env, Poly, VTy, Value};
use idyllic_ast::Icit;
use idyllic_builtins::{Builtin, Prim};
use idyllic_diagnostics::Diagnostic;
use crate::grade::Grade;
use idyllic_hir::{self as hir, NodeId, SpanTable};
use idyllic_span::Span;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

// ---------------------------------------------------------------------------
// Usage
// ---------------------------------------------------------------------------

/// How many times a term uses each variable, keyed by the variable's unique.
/// Absent means zero.  This is Granule's context of graded assumptions, read
/// as an *output* of checking rather than an input.
#[derive(Clone, Debug, Default)]
pub struct Usage {
    /// symbolic, since a grade can be a variable: `f x` with
    /// `f : a [r] -> b` uses `x` `r` times
    counts: BTreeMap<usize, Poly>,
    /// Some subterm failed to elaborate, so what it would have used is not
    /// known.  Counts are then a lower bound at best, and holding binders to
    /// them would only pile derivative errors onto the real one.
    unknown: bool,
    /// What the term does besides compute a value: the rows of the calls it
    /// makes, as they came, made into one row where it is needed (see
    /// [`elab`]).  Effects happen once, where the term is evaluated, so they
    /// are not scaled by a grade: using a result twice does not run the
    /// computation twice.  A row with nothing in it is not kept, as there
    /// may be one for each application in the term, and a long one, a list
    /// literal of thousands, would carry them all.
    effects: Vec<Rc<Value>>,
    /// Whether the term calls something, whatever its row (see
    /// [`Self::calls`]).
    calls: bool,
}

impl Usage {
    pub fn none() -> Usage {
        Usage::default()
    }

    /// One use of one variable.
    pub fn var(unique: usize) -> Usage {
        Usage { counts: BTreeMap::from([(unique, Poly::constant(Grade::ONE))]), ..Usage::default() }
    }

    /// The usage of a term that failed to elaborate.
    pub fn unknown() -> Usage {
        Usage { unknown: true, ..Usage::default() }
    }

    /// A call's: having the effects in its row, if it has any.
    pub fn effect(row: Rc<Value>) -> Usage {
        let mut usage = Usage { calls: true, ..Usage::default() };
        usage.add_effect(row);
        usage
    }

    /// Having the effects in `row` as well, if it has any.
    pub fn add_effect(&mut self, row: Rc<Value>) {
        if !matches!(&*row, Value::Row(r) if r.is_empty()) {
            self.effects.push(row);
        }
    }

    /// Remove the effects, where a lambda (or a definition) ends.
    pub fn take_effects(&mut self) -> Vec<Rc<Value>> {
        self.calls = false;
        std::mem::take(&mut self.effects)
    }

    /// Whether the term calls something, or has effects: a `let` runs such
    /// a right-hand side whether its value is used or not (see
    /// `Checker::leave_groups`), as it did when every call kept its row in
    /// [`Self::effects`], an empty one too.
    pub fn calls(&self) -> bool {
        self.calls || !self.effects.is_empty()
    }

    pub fn is_unknown(&self) -> bool {
        self.unknown
    }

    /// Scalar multiplication: everything here happens `g` times.
    pub fn scale(mut self, g: &Poly) -> Usage {
        self.counts.values_mut().for_each(|v| *v = &*v * g);
        self.counts.retain(|_, v| !v.is_zero());
        self
    }

    /// The usage of a `case`, from those of two of its alternatives: only
    /// one of them runs, so each variable is used as one or the other does.
    pub fn join(mut self, other: Usage) -> Usage {
        let mut theirs = other.counts;
        // (a set: a variable both use must be joined once, not once and then
        // again with "absent")
        let keys: std::collections::BTreeSet<usize> = self.counts.keys().chain(theirs.keys()).copied().collect();
        for k in keys {
            let a = self.counts.remove(&k).unwrap_or_default();
            let b = theirs.remove(&k).unwrap_or_default();
            self.counts.insert(k, a.join(b));
        }
        self.unknown |= other.unknown;
        self.calls |= other.calls;
        // either alternative's effects may happen
        self.effects.extend(other.effects);
        self
    }

    /// Remove a variable (its binder is being left), returning its count.
    pub fn take(&mut self, unique: Option<usize>) -> Poly {
        unique.and_then(|u| self.counts.remove(&u)).unwrap_or_default()
    }
}

/// Context addition: the uses of two subterms.
impl std::ops::Add for Usage {
    type Output = Usage;

    /// The smaller of the two is added to the larger, counts and effects
    /// each: a long term, a list literal of thousands, adds up its uses an
    /// application at a time, each its own and those of all after it, and
    /// walking the larger each time would make that quadratic.  (Counts add
    /// either way round; the effects stay in the order they came.)
    fn add(mut self, mut other: Usage) -> Usage {
        if self.counts.len() < other.counts.len() {
            std::mem::swap(&mut self.counts, &mut other.counts);
        }
        for (k, g) in other.counts {
            let slot = self.counts.entry(k).or_default();
            *slot = std::mem::take(slot) + g;
        }
        self.unknown |= other.unknown;
        self.calls |= other.calls;
        if self.effects.len() < other.effects.len() {
            other.effects.splice(0..0, std::mem::take(&mut self.effects));
            self.effects = other.effects;
        } else {
            self.effects.extend(other.effects);
        }
        self
    }
}

// ---------------------------------------------------------------------------
// Metavariables and holes
// ---------------------------------------------------------------------------

/// Why a metavariable was created.
#[derive(Clone, Debug)]
pub enum MetaOrigin {
    /// Stands for an explicit `_`; reported by the hole pass instead of the
    /// generic unsolved-meta pass, so it is never reported twice.
    Hole,
    /// Invented by the elaborator, with a description of what it stands for.
    Inferred(String),
}

/// Where a metavariable came from, so an unsolved one can be reported at a
/// sensible place with a sensible message.
#[derive(Clone, Debug)]
pub struct MetaInfo {
    pub node: NodeId,
    pub origin: MetaOrigin,
    /// what the metavariable's solution must be a member of, where that is
    /// known
    pub ty: Option<MetaTy>,
    /// the levels of the bound variables it was applied to where it was
    /// made (see [`Checker::solution`])
    pub spine: Rc<[Lvl]>,
}

/// The type of a metavariable, in the context it was made in.  A meta is
/// solved as a closed term abstracted over that context's bound variables,
/// so checking a solution means applying it to them again and asking about
/// the result there.
#[derive(Clone, Debug)]
pub struct MetaTy {
    /// the name and type of every slot of the context, by level
    pub types: Types,
    /// the levels of the bound variables the meta was applied to
    pub spine: Vec<Lvl>,
    pub ty: VTy,
}

/// The name (for display) and type of every slot of a context, by level:
/// persistent, so that a meta can keep its context's for nothing.
pub type Types = persistent::PVec<(String, VTy)>;

#[derive(Clone, Debug)]
pub enum MetaEntry {
    Unsolved(MetaInfo),
    Solved(Rc<Value>, MetaInfo),
}

/// A hole, remembered so it can be reported *after* checking, by which time
/// unification may have worked out what belongs in it.
/// A goal, `?name`: where it is, the type wanted there, and the variables
/// of the definition it is in (each its name, type, grade and level).
#[derive(Clone, Debug)]
struct GoalInfo {
    node: NodeId,
    name: String,
    lvl: Lvl,
    ty: VTy,
    context: Vec<(String, VTy, Option<Rc<Value>>, Lvl)>,
}

#[derive(Clone, Debug)]
struct HoleInfo {
    lvl: Lvl,
    node: NodeId,
    /// the meta standing for the hole's value, applied to its spine
    value: Rc<Value>,
    ty: VTy,
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// A message attributed to the HIR node it was found at; the span comes from
/// the renamer's span table.
#[derive(Clone, Debug)]
pub struct TypeError {
    pub node: NodeId,
    pub kind: TypeErrorKind,
    /// what else to say: where each of two types of one name is from, when
    /// both are in what the error shows
    pub notes: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum TypeErrorKind {
    Mismatch { expected: Rc<Core>, actual: Rc<Core> },
    NotAFunction(Rc<Core>),
    BinderMismatch { expected: Rc<Core>, given: Rc<Core> },
    RecursiveBindingNeedsSignature(String),
    /// a declaration whose checking worked out too much (see [`work`])
    TooMuchWork(String),
    /// should not happen if the renamer ran; defensive
    UnknownVariable(String),
    /// a metavariable that unification never pinned down
    UnsolvedMeta(String),
    /// something a signature, a field or a kind does not say (`None` for a
    /// `_`), its type if that can be written, and whether it could be bound
    /// where it is
    SignatureLeavesOut { what: Option<String>, ty: Option<Rc<Core>>, binds: bool },
    /// something still open after its declaration was closed, which nothing
    /// should be: a fault of the checker's (see [`closing`])
    Outlived(String),
    /// an implicit argument given by hand, `f {a}`, to something whose type
    /// has no implicit binder next
    NoImplicitArgument(Rc<Core>),
    /// nothing in scope, no auto binder and no hint, gives an auto argument
    /// of this type; `deep` when the search went too deep looking
    NoInstance { wanted: Rc<Core>, deep: bool },
    /// more than one hint gives it
    AmbiguousInstance { wanted: Rc<Core>, candidates: Vec<String> },
    /// what an auto argument is to be was never known well enough to look
    UnknownInstance(Rc<Core>),
    /// an auto argument given by hand, `f @{d}`, to something whose type
    /// has no auto binder next
    NoAutoArgument(Rc<Core>),
    /// an instance of a trait of another package, for a type of another
    /// package: the trait, and the type
    OrphanInstance { instance: Rc<Core>, trait_name: String },
    /// two instances whose heads unify: which one a search should take
    /// cannot be told
    /// (the other, and where it is, if it is this package's)
    OverlappingInstances { instance: Rc<Core>, other: String, at: Option<NodeId> },
    /// no meaning of an overloaded name fits where it is used: its
    /// spelling, the type wanted there if one was, and each meaning
    NoMeaning { name: String, wanted: Option<Rc<Core>>, candidates: Vec<String> },
    /// more than one meaning of an overloaded name still fits once its
    /// definition is checked
    AmbiguousName { name: String, wanted: Option<Rc<Core>>, fitting: usize, candidates: Vec<String>, example: String },
    /// `{ e | x = v }` of several records with the fields named, where
    /// what `e`'s type is is not known: the records
    UnknownRecord { records: Vec<String> },
    /// the same, where `e`'s type is none of them: it, and the records
    NotOneOfTheRecords { ty: Rc<Core>, records: Vec<String> },
    /// an explicit `_` that unification filled in
    HoleSolved { ty: Rc<Core>, solution: Rc<Core> },
    /// an explicit `_` that nothing determined
    HoleUnsolved(Rc<Core>),
    /// a goal, `?name`, left for later: its type, and the variables of the
    /// definition it is in, each its name, type and grade (a warning)
    Goal { name: String, ty: Rc<Core>, context: Vec<(String, Rc<Core>, Option<Rc<Core>>)> },
    /// a variable used a different number of times than its grade allows;
    /// `in_type` when it is a function type's uses of its own binder;
    /// `operation` when it is a handler clause's argument, whose grade its
    /// operation's type gives: the operation, and its parameter's name
    UsageMismatch { name: String, used: Rc<Core>, allowed: Rc<Core>, in_type: bool, operation: Option<(String, String)> },
    /// a variable of a linear type used more than once, whatever its
    /// grade says
    LinearUsage { name: String, ty: Rc<Core>, used: Rc<Core> },
    /// a value of a linear type boxed, to be used more than once
    LinearBox(Rc<Core>),
    /// A function that holds what may be used at most once (`holds`, its
    /// name if a variable), wanted where it may be called more than once.
    CalledOnce { holds: Option<String> },
    /// a value of a linear type held where an operation may be resumed
    /// more than once, which would run what follows, and use it, again:
    /// `name` (or the argument it is, if `None`) and its type
    LinearAcrossMany { name: Option<String>, ty: Rc<Core> },
    /// a linear type given for a type parameter of something that may hold
    /// a value of that type more than once
    LinearInstance { ty: Rc<Core>, param: String },
    /// a type given for what a compact region is to hold, which could hold
    /// `what`, something that changes or runs
    Uncompactable { ty: Rc<Core>, what: &'static str },
    /// a top-level definition of a linear type, which every use would share
    LinearTopLevel { name: String, ty: Rc<Core> },
    /// a field a pattern bound used a different number of times than the
    /// grade of what it came out of allows
    FieldUsage { name: String, used: Rc<Core>, allowed: Rc<Core>, whole: Option<String> },
    /// a lambda binder's written grade disagrees with the expected function
    /// type's
    BinderGradeMismatch { name: String, expected: Rc<Core>, given: Rc<Core> },
    /// a type-level grade on a lambda whose type is being inferred: only a
    /// function *type* can be held to one
    UncheckedInTypeGrade(String),
    /// a grade literal that does not fit in a machine word
    GradeTooLarge,
    /// an integer literal that does not fit in the sized type it is read at
    NumberTooLarge { number: String, ty: String },
    /// a negative literal where only counts are: a grade, or a type of a
    /// program's own read through `fromInt`, as Std's `Nat` is
    NegativeNumber { number: String, ty: String },
    /// `lo..hi` with `lo > hi`
    EmptyRange { lo: Grade, hi: Grade },
    /// `let [x] = e` where `e` is not a box
    NotABox(Rc<Core>),
    /// `case e of ..` where `e`'s type is not a data type
    NotADataType(Rc<Core>),
    /// a pattern naming something that is not a constructor
    NotAConstructor(String),
    /// a pattern naming a definition `@match_pattern` lets one name, which
    /// cannot be unfolded into one
    NotAMatchPattern { name: String, why: String },
    /// a pattern for a constructor of some other type
    NotAConstructorOf { ctor: String, data: Rc<Core> },
    /// a constructor pattern with the wrong number of fields
    WrongFieldCount { ctor: String, expected: usize, given: usize },
    /// the cases no equation or alternative covers, as patterns
    MissingCases(Vec<String>),
    /// an equation or alternative that can never be reached
    UnreachableClause,
    /// an equation or alternative no value matches, which no clause before
    /// it covers either: a case that cannot happen, which `impossible` says
    ImpossibleClause,
    /// an equation with a different number of patterns from the first
    ClauseArity { expected: usize, given: usize },
    /// a copattern, `.D`, where what is defined is of this type, which is
    /// no codata type
    NotCodata(Rc<Core>),
    /// a copattern naming a destructor the codata type observed has not
    NoSuchDestructor { dtor: String, data: Rc<Core> },
    /// the destructors of a codata type that no equation or alternative of
    /// a `cocase` defines
    MissingDestructors(Vec<String>),
    /// a pattern for an argument where the equations before it observe what
    /// is defined with a destructor, or the other way round
    MixedCopatterns,
    /// a copattern, `.D`, inside another pattern, or in a `case`
    MisplacedCopattern,
    /// a destructor whose first explicit argument is not the codata type it
    /// is declared in, at its parameters
    DtorSelf { dtor: String, data: String },
    /// more patterns than the type has arguments
    TooManyPatterns(Rc<Core>),
    /// a pattern for something matching cannot take apart: not a variable,
    /// not a constructor
    CannotSplit(Rc<Core>),
    /// matching a constructor needs two indices to be equal, and they are
    /// neither plainly equal nor plainly different
    IndexUnificationStuck { lhs: Rc<Core>, rhs: Rc<Core> },
    /// `impossible`, for patterns some value does match
    NotImpossible,
    /// a dot pattern that is not what matching worked out
    DotMismatch { expected: Rc<Core>, given: Rc<Core> },
    /// `{p}` or `@{p}` where no implicit (or auto) argument is to be had
    MisplacedImplicitPattern,
    /// a data type whose kind does not end in `Type`
    DataKindNotType(Rc<Core>),
    /// a constructor whose type does not end in its data type, applied to
    /// its parameters
    CtorResult { ctor: String, data: String },
    /// a constructor with an implicit argument after an explicit one, or
    /// one that is not erased
    CtorImplicit(String),
    /// a data type with indices, declared without constructor types
    IndexedNeedsSignatures(String),
    /// `Type n` where `n` is not a number
    LevelNotANumber,
    /// a constructor field whose type is in a larger universe than its data
    /// type: `data U = U Type`
    LargeField { data: String, level: core::Level },
    /// a data type appearing where it is not strictly positive
    NotStrictlyPositive { data: String, ctor: String, part: positivity::Part, why: Positivity },
    /// a metavariable that must be a type in `Type allowed` solved with one
    /// in `Type actual`: `id Type`, with `id : {a : Type} -> a -> a`
    UniverseTooLarge { what: String, solution: Rc<Core>, allowed: core::Level, actual: core::Level },
    /// a computation with effects its type does not allow
    EffectNotAllowed { effects: Rc<Core>, allowed: Rc<Core> },
    /// a row with two effects of the same head that cannot be made one,
    /// `{State String, State Int}`: an operation is told by its name, not by
    /// its effect's parameters, so a handler of either would answer both
    EffectTwice { effect: String, first: Rc<Core>, second: Rc<Core> },
    /// a row variable that may stand for effects with one of `effect` in
    /// them, beside an `effect` it would then have twice: where nothing says
    /// it has none, in a row a function's type puts it in, or in what a
    /// handler of `effect` handles (`handled`), which would answer both
    MayHaveEffect { effect: String, row: Rc<Core>, handled: bool },
    /// a type whose computation has effects
    ImpureType(Rc<Core>),
    /// an argument with effects, where one has to be pure: erased, or one
    /// the result type depends on
    ImpureArgument { effects: Rc<Core>, erased: bool },
    /// the type of a `let`'s body mentions a variable whose definition has
    /// effects, and so has no value the type could mean
    EffectfulLetEscapes(String),
    /// a part of what is there (`part`: an alternative, a handler's clause)
    /// has effects told by what is bound in it alone, `Exn t` with the `t` of
    /// what was matched, which mean nothing outside it
    EffectEscapes { part: &'static str, effects: Rc<Core> },
    /// a recursive definition the termination checker cannot see ending,
    /// whose type does not say `! Div`
    /// a recursion not seen to end, and whether it counts an `Int` down
    /// with no test to stop it
    MayNotTerminate(String, termination::Counted),
    /// an instance, of this, a method of which is not seen to end
    InstanceMayNotTerminate(Rc<Core>),
    /// `b ! e` anywhere but after an arrow or as a definition's type
    EffectOutsideArrow,
    /// effects left over at the top of the program
    UnhandledEffects(Rc<Core>),
    /// an operation's type that is not `a -> b`
    OpSignature(String),
    /// `@native` anywhere but in Std
    NativeOutsideStd(String),
    /// `@native` on a name no back end knows
    UnknownNative(String),
    /// a native declared with a type of the wrong shape, and what it needs
    NativeSignature(String, String),
    /// a handler clause for something that is not an operation
    NotAnOperation(String),
    /// a handler with clauses for two effects' operations
    HandlerMixesEffects,
    /// a handler with no operation clause
    HandlerHandlesNothing,
    /// a handler without a clause for each of its effect's operations
    MissingOperations(Vec<String>),
    DuplicateOperation(String),
    /// a clause with the wrong number of variables
    ClauseParams { op: String, expected: usize },
    /// a handler's effect twice over in the body's row, or a row the
    /// resumption cannot be given
    AmbiguousHandler { effect: String, row: Rc<Core> },
    /// resuming runs the rest of the handled computation, whose effects
    /// (`row`) the type a clause resumes in does not allow: a clause giving
    /// back a function that resumes, where nothing gave that function's
    /// type a row
    ResumedEffects { effect: String, row: Rc<Core> },
    /// a clause resumes more than once an operation not declared `@many`
    ResumesTooOften { op: String, effect: String },
    /// a row variable of kind `Effect` given effects that may be resumed
    /// more than once
    ManyEffectsInRow { what: String, row: Rc<Core> },
    /// a sequence literal, `#[a, b]`, where a type with no `@seq` is wanted
    NotASequence(Rc<Core>),
    /// an `@seq` whose constructors cannot build sequences of its type
    BadSeq { data: String, why: String },
    /// a `main` that is not `() -> () ! Eff`, or has effects `Eff` does not
    /// have
    MainType(Rc<Core>),
    /// a `@test` that is not `() -> ()` with the runtime's effects
    TestType { name: String, ty: Rc<Core> },
    /// tests to run, and no `Std.Test` to run them with
    NoTestRunner,
    /// an `@export` that is no function C can call, and why
    ExportType { name: String, ty: Rc<Core>, why: String },
}

/// Where a data type appears that makes it fail strict positivity.
#[derive(Clone, Debug)]
pub enum Positivity {
    /// in the domain of a function type: `Bad (Bad -> Int)`
    LeftOfArrow,
    /// in an argument of itself: `Bad (Bad (Bad a))`
    OwnArgument,
    /// in an argument of another data type, for a parameter that type does
    /// not use strictly positively
    Nested(String),
    /// in an index, or in what an operation gives back: anywhere there
    AtAll,
    /// somewhere nothing is known about, such as under a type variable
    Unknown,
}

/// A row as a phrase: `Div`, `{Log, Div}`, or "none".
fn row_or_none(row: &Core) -> String {
    match row {
        Core::Row(labels, tails) if labels.is_empty() && tails.is_empty() => "none".into(),
        _ => row.to_string(),
    }
}

/// "never", "once", "3 times", "0..1 times", "r + 1 times".
fn times(used: &Core) -> String {
    match used {
        Core::GradeLit(g) if *g == Grade::ZERO => "never".into(),
        Core::GradeLit(g) if *g == Grade::ONE => "once".into(),
        Core::GradeLit(g) if *g == Grade::ANY => "an unrestricted number of times".into(),
        _ => format!("{used} times"),
    }
}

/// What is shown of a metavariable is its number in what is shown: `?0`,
/// `?1`, ... in the order they first appear in `text`, `seen` holding those
/// numbered so far. (The checker's own numbers count every metavariable the
/// prelude made too, which says nothing to the reader.)
pub fn number_metas(seen: &mut HashMap<String, usize>, text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        out.push(c);
        if c != '?' {
            continue;
        }
        let mut end = i + 1;
        while let Some(&(j, d)) = chars.peek() {
            if !d.is_ascii_digit() {
                break;
            }
            end = j + 1;
            chars.next();
        }
        if end > i + 1 {
            let next = seen.len();
            let n = *seen.entry(text[i + 1..end].to_string()).or_insert(next);
            out.push_str(&n.to_string());
        }
    }
    out
}

/// What checking found wrong, each once: a type written once may be checked
/// more than once (a trait's method is a field of its record, and a function
/// that reads it). And a `_` the signature it is in was said to leave out is
/// not one that nothing determines as well.
pub fn diagnostics(errors: &[TypeError], spans: &SpanTable) -> Vec<Diagnostic> {
    let mut out: Vec<Diagnostic> = Vec::new();
    for d in errors.iter().map(|e| e.to_diagnostic(spans)) {
        let at = |d: &Diagnostic| d.labels.first().map(|l| l.span);
        let left_out = |e: &Diagnostic| e.message == "the signature leaves something out" && at(e) == at(&d);
        if !out.contains(&d) && !(d.message == "unsolved hole" && out.iter().any(left_out)) {
            out.push(d);
        }
    }
    out
}

impl TypeErrorKind {
    /// Each type (or grade, or row) it shows.
    fn each_type(&mut self, f: &mut dyn FnMut(&mut Rc<Core>)) {
        use TypeErrorKind::*;
        match self {
            Mismatch { expected: a, actual: b }
            | BinderMismatch { expected: a, given: b }
            | BinderGradeMismatch { expected: a, given: b, .. }
            | DotMismatch { expected: a, given: b }
            | HoleSolved { ty: a, solution: b }
            | UsageMismatch { used: a, allowed: b, .. }
            | FieldUsage { used: a, allowed: b, .. }
            | LinearUsage { ty: a, used: b, .. }
            | IndexUnificationStuck { lhs: a, rhs: b }
            | EffectNotAllowed { effects: a, allowed: b }
            | EffectTwice { first: a, second: b, .. } => {
                f(a);
                f(b);
            }
            NotAFunction(a)
            | NoImplicitArgument(a)
            | NoInstance { wanted: a, .. }
            | AmbiguousInstance { wanted: a, .. }
            | UnknownInstance(a)
            | NoAutoArgument(a)
            | OrphanInstance { instance: a, .. }
            | OverlappingInstances { instance: a, .. }
            | NotOneOfTheRecords { ty: a, .. }
            | HoleUnsolved(a)
            | LinearBox(a)
            | LinearAcrossMany { ty: a, .. }
            | LinearInstance { ty: a, .. }
            | Uncompactable { ty: a, .. }
            | LinearTopLevel { ty: a, .. }
            | NotABox(a)
            | NotADataType(a)
            | NotAConstructorOf { data: a, .. }
            | NotCodata(a)
            | NoSuchDestructor { data: a, .. }
            | TooManyPatterns(a)
            | CannotSplit(a)
            | DataKindNotType(a)
            | UniverseTooLarge { solution: a, .. }
            | MayHaveEffect { row: a, .. }
            | ImpureType(a)
            | ImpureArgument { effects: a, .. }
            | UnhandledEffects(a)
            | AmbiguousHandler { row: a, .. }
            | ResumedEffects { row: a, .. }
            | ManyEffectsInRow { row: a, .. }
            | NotASequence(a)
            | MainType(a)
            | TestType { ty: a, .. } => f(a),
            SignatureLeavesOut { ty, .. } => ty.iter_mut().for_each(f),
            NoMeaning { wanted, .. } | AmbiguousName { wanted, .. } => wanted.iter_mut().for_each(f),
            Goal { ty, context, .. } => {
                f(ty);
                for (_, ty, grade) in context {
                    f(ty);
                    grade.iter_mut().for_each(&mut *f);
                }
            }
            _ => {}
        }
    }
}

thread_local! {
    /// Whether this thread's goals are said as warnings (see [`keeping_goals`]).
    static GOALS_KEPT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `f`, with each goal (`?name`) it reports said as a warning rather than an
/// error: for the REPL and a notebook, which keep a definition with a goal to
/// be worked on, and stop the program if it is reached. Everywhere else (a
/// build in any profile, `idyll run`, `idyll test`, the language server, and
/// every package a build depends on) a goal is an error: one standing for an
/// erased proof is never reached, so a program built with it would run on a
/// false proof. (Deferring them in a debug build, `--defer`, is for later.)
pub fn keeping_goals<R>(f: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            GOALS_KEPT.with(|k| k.set(self.0));
        }
    }
    let _restore = Restore(GOALS_KEPT.with(|k| k.replace(true)));
    f()
}

impl TypeError {
    pub fn to_diagnostic(&self, spans: &SpanTable) -> Diagnostic {
        let mut d = self.notes.iter().fold(self.diagnostic(spans), |d, note| d.help(note.clone()));
        let mut seen = HashMap::new();
        d.message = number_metas(&mut seen, &d.message);
        for l in &mut d.labels {
            l.message = number_metas(&mut seen, &l.message);
        }
        for h in &mut d.help {
            *h = number_metas(&mut seen, h);
        }
        d
    }

    fn diagnostic(&self, spans: &SpanTable) -> Diagnostic {
        let here = spans.get(self.node).unwrap_or(Span::at(0));
        match &self.kind {
            TypeErrorKind::Mismatch { expected, actual } => {
                let d = Diagnostic::error("type mismatch").label(here, format!("expected {expected}, but this has type {actual}"));
                // (a type no program writes: say what it is)
                match actual.mentions_once() && !expected.mentions_once() {
                    true => d.help("Once (..) is a function that holds what may be used only once, so it may be called only once: it fits no type that would let it be called again"),
                    false => d,
                }
            }
            TypeErrorKind::NotAFunction(ty) => Diagnostic::error("this is not a function")
                .label(here, format!("it has type {ty}, so it cannot be applied")),
            TypeErrorKind::BinderMismatch { expected, given } => {
                Diagnostic::error("binder annotation does not match the expected argument type")
                    .label(here, format!("expected {expected}, but the binder says {given}"))
            }
            TypeErrorKind::RecursiveBindingNeedsSignature(name) => {
                Diagnostic::error(format!("the recursive binding {name} needs a type signature"))
                    .label(here, "its type cannot be inferred from a recursive definition")
                    .help(format!("give it a signature, as in {name} : .. = .."))
            }
            TypeErrorKind::TooMuchWork(what) => Diagnostic::error(format!("checking {what} takes too much work"))
                .label(here, "what its types compute takes too long, or goes too deep, to work out")
                .help("a type that computes is worked out while the program is checked: write what it comes to, or compute with smaller values"),
            TypeErrorKind::UnknownVariable(name) => {
                // (the renamer found it, so it is declared, but not yet where
                // this is checked)
                Diagnostic::error(format!("not in scope: {name}")).label(here, "unbound here").help(format!(
                    "{name} is declared, but after this needs it: a data type's own constructor in its fields is one, and a `use` of its constructors hides any type of the same name, so bring in only those it does not clash with, as in `use T (A, B)`"
                ))
            }
            TypeErrorKind::NoMeaning { name, wanted, candidates } => {
                let needed = match wanted {
                    Some(w) => format!("no `{name}` in scope has the type needed here, `{w}`"),
                    None => format!("no `{name}` in scope fits here"),
                };
                Diagnostic::error(needed)
                    .label(here, "used here")
                    .help(format!("candidates in scope:\n  {}", candidates.join("\n  ")))
            }
            TypeErrorKind::AmbiguousName { name, wanted, fitting, candidates, example } => {
                let fit = match wanted {
                    Some(w) => format!("fit `{w}`"),
                    None => "fit here".to_string(),
                };
                Diagnostic::error(format!("ambiguous `{name}`: {fitting} of the candidates in scope {fit}"))
                    .label(here, "which one is meant?")
                    .help(format!(
                        "candidates in scope:\n  {}\nsay which with a type annotation, or write it in full, as `{example}`",
                        candidates.join("\n  ")
                    ))
            }
            TypeErrorKind::UnknownRecord { records } => {
                Diagnostic::error(format!("which record this updates is not known here: {} have the fields it names", records.join(", ")))
                    .label(here, "the type of what is updated is not worked out yet")
                    .help(format!("say which with a type annotation, as in `{{ (e : {}) | .. }}`", records[0]))
            }
            TypeErrorKind::NotOneOfTheRecords { ty, records } => {
                Diagnostic::error(format!("`{ty}` is not a record with the fields this updates"))
                    .label(here, format!("updates a field that {} have", records.join(", ")))
            }
            TypeErrorKind::NoInstance { wanted, deep } => {
                let wanted = wanted.to_string();
                let article = if wanted.starts_with(['A', 'E', 'I', 'O', 'U']) { "an" } else { "a" };
                let d = Diagnostic::error(format!("nothing in scope gives {article} {wanted}")).label(here, "an auto argument is wanted here");
                if *deep {
                    d.help("the search went round too many hints that want auto arguments of their own")
                } else {
                    d.help("an auto binder, {auto d : ..} or .. =>, or a definition marked @hint, of that type would")
                }
            }
            TypeErrorKind::AmbiguousInstance { wanted, candidates } => {
                Diagnostic::error(format!("more than one hint gives a {wanted}"))
                    .label(here, "an auto argument is wanted here")
                    .help(format!("the hints that do:\n  {}", candidates.join("\n  ")))
            }
            TypeErrorKind::OrphanInstance { instance, trait_name } => {
                Diagnostic::error(format!("an instance {instance} cannot be here"))
                    .label(here, format!("neither {trait_name} nor the type it is for is this package's"))
                    .help("an instance lives with its trait or with its type, so that no two packages give the same one; a named instance, `instance name : ..`, may live anywhere, and is given by hand, `f @{name}`")
            }
            TypeErrorKind::OverlappingInstances { instance, other, at } => {
                let error = Diagnostic::error(format!("this instance {instance} overlaps another")).label(here, format!("{other} is for the same types"));
                let there = at.and_then(|node| spans.get(node));
                there
                    .map_or(error.clone(), |span| error.label(span, "the other is here"))
                    .help("two instances of a trait may not be for types that unify: a search could not tell which to take; name one, `instance name : ..`, to give it by hand")
            }
            TypeErrorKind::NoAutoArgument(ty) => Diagnostic::error("no auto argument is taken here")
                .label(here, format!("given by hand, but what it is given to has type {ty}"))
                .help("`f @{d}` gives `f` the auto argument its type binds next, as `{auto d : ..} ->` or `.. =>`"),
            TypeErrorKind::UnknownInstance(wanted) => Diagnostic::error("cannot tell what to look for")
                .label(here, format!("an auto argument of type {wanted} is wanted here, and what it is is never worked out"))
                .help("say more of the type, with an annotation"),
            TypeErrorKind::NoImplicitArgument(ty) => Diagnostic::error("no implicit argument is taken here")
                .label(here, format!("given by hand, but what it is given to has type {ty}"))
                .help("`f {a}` gives `f` the implicit argument its type binds next, as `{a : Type} -> ..`"),
            TypeErrorKind::UnsolvedMeta(desc) => Diagnostic::error("unsolved metavariable")
                .label(here, format!("could not infer {desc}"))
                .help("add a type annotation to pin it down"),
            TypeErrorKind::SignatureLeavesOut { what, ty, binds } => {
                let of = ty.as_ref().map(|t| format!(", of type `{t}`")).unwrap_or_default();
                let d = Diagnostic::error("the signature leaves something out");
                match (what, ty) {
                    (None, _) => d.label(here, format!("nothing in it says what `_` is{of}")).help("write what it is in place of `_`"),
                    (Some(what), Some(ty)) if *binds && what.starts_with(elab::IMPLICIT) => {
                        let x = &what[elab::IMPLICIT.len()..];
                        d.label(here, format!("nothing in it says {what}{of}"))
                            .help(format!("bind it, `{{{x} : {ty}}} ->`, and give it here by hand, as `{{({x})}}`, with any implicit arguments before it"))
                    }
                    (Some(what), _) if what.starts_with(elab::IMPLICIT) => d
                        .label(here, format!("nothing in it says {what}{of}"))
                        .help("give it here by hand, in braces, with any implicit arguments before it"),
                    (Some(what), _) => d.label(here, format!("nothing in it says {what}{of}")).help("write what it is"),
                }
            }
            TypeErrorKind::Outlived(what) => Diagnostic::error("internal error: something was left unknown")
                .label(here, format!("{what} was neither found nor reported; please report this as a bug in Idyll")),
            TypeErrorKind::HoleSolved { ty, solution } => {
                Diagnostic::warning("found hole").label(here, format!("_ : {ty}  =  {solution}"))
            }
            TypeErrorKind::HoleUnsolved(ty) => Diagnostic::error("unsolved hole")
                .label(here, format!("_ : {ty}, and nothing determines it")),
            TypeErrorKind::Goal { name, ty, context } => {
                // (an error, but where work is in progress: see [`keeping_goals`])
                let said = format!("goal ?{name}");
                let d = if GOALS_KEPT.with(std::cell::Cell::get) { Diagnostic::warning(said) } else { Diagnostic::error(said) };
                let d = d.label(here, format!("?{name} : {ty}"));
                if context.is_empty() {
                    d
                } else {
                    let lines: Vec<String> = context
                        .iter()
                        .map(|(x, t, g)| match g {
                            Some(g) => format!("  {x} : {t}  (grade {g})"),
                            None => format!("  {x} : {t}"),
                        })
                        .collect();
                    d.help(format!("in scope:\n{}", lines.join("\n")))
                }
            }
            TypeErrorKind::FieldUsage { name, used, allowed, whole } => {
                let (whole, example) = match whole {
                    Some(w) => (w.clone(), w.clone()),
                    None => ("the argument it came out of".to_string(), "x".to_string()),
                };
                Diagnostic::error("usage mismatch")
                    .label(here, format!("{name} has grade {allowed}, but is used {}", times(used)))
                    .help(format!(
                        "a field has the grade of what it came out of; to use {name} {}, give {whole} a grade that allows it, as in ({example} : [0..1] ..)",
                        times(used)
                    ))
            }
            TypeErrorKind::LinearUsage { name, ty, used } => Diagnostic::error("a linear value used more than once")
                .label(here, format!("{name} is of type {ty}, which is linear, but is used {}", times(used)))
                .help(format!("a value of {ty} is changed in place, so it is never shared: each use must give it back for the next, as a write does")),
            TypeErrorKind::CalledOnce { holds } => {
                let d = Diagnostic::error("a function that may be called only once, where it may be called again");
                match holds {
                    Some(what) => d
                        .label(here, format!("this holds {what}, which may be used only once, so the function may be called only once"))
                        .help(format!("call it where it is made, give it to a parameter graded [1], or give {what} to it as an argument rather than have it hold it")),
                    None => d
                        .label(here, "this holds what may be used only once, so it may be called only once")
                        .help("call it where it is made, or give it to a parameter graded [1]"),
                }
            }
            TypeErrorKind::LinearBox(ty) => Diagnostic::error("a linear value boxed")
                .label(here, format!("this is of type {ty}, which is linear, so it may not be boxed to be used more than once")),
            TypeErrorKind::LinearAcrossMany { name, ty } => {
                let what = name.as_ref().map_or_else(|| "this argument".to_string(), |x| format!("{x}"));
                Diagnostic::error(format!("{} is held where an operation may be resumed more than once", name.as_deref().unwrap_or("a linear value")))
                    .label(here, format!("{what} is of type {ty}, which is linear, and what follows may perform an @many operation, whose handler may run the rest more than once, each time with the same value"))
                    .help("make it where no such operation follows, after the operation or inside a branch that performs none")
            }
            TypeErrorKind::LinearInstance { ty, param } => Diagnostic::error("a linear type for a type parameter that is shared")
                .label(here, format!("{ty} is linear, but this may hold a value of type {param} more than once"))
                .help(format!("{ty} is changed in place, so it is never shared: it may be given only for a parameter whose values are used at most once")),
            TypeErrorKind::Uncompactable { ty, what } => Diagnostic::error(format!("a compact cannot hold {what}"))
                .label(here, format!("a value of type {ty} could hold {what}"))
                .help("a compact region holds only immutable data: nothing in it may change, or be a function"),
            TypeErrorKind::LinearTopLevel { name, ty } => Diagnostic::error("a linear value at the top level")
                .label(here, format!("{name} is of type {ty}, which is linear, and every use of a top-level definition shares it"))
                .help("make it a function, so that each call makes one of its own"),
            TypeErrorKind::UsageMismatch { name, used, allowed, in_type: true, .. } => {
                Diagnostic::error("usage mismatch").label(
                    here,
                    format!("{name} has grade {allowed} in this type, but the type mentions it {}", times(used)),
                )
            }
            // a clause's argument has the grade its operation's type gives
            // it, which a grade written on the clause's binder must agree
            // with: what would allow the use is in the operation's type
            TypeErrorKind::UsageMismatch { name, used, allowed, in_type: false, operation: Some((op, param)) } => {
                Diagnostic::error("usage mismatch")
                    .label(here, format!("{name} has grade {allowed}, but is used {}", times(used)))
                    .help(format!(
                        "{op}'s type gives this argument the grade {allowed}, and a clause for {op} must use it so; to use it {}, give it a grade that allows that in {op}'s type, as ({param} : [] ..) does",
                        times(used)
                    ))
            }
            TypeErrorKind::UsageMismatch { name, used, allowed, in_type: false, operation: None } => {
                let d = Diagnostic::error("usage mismatch")
                    .label(here, format!("{name} has grade {allowed}, but is used {}", times(used)));
                let linear = matches!(&**allowed, Core::GradeLit(g) if *g == Grade::ONE);
                match &**used {
                    _ if !linear => d,
                    Core::GradeLit(g) if g.is_zero() => d.help(format!(
                        "{name} is linear; write ({name} : [0] ..) if it is meant to be unused"
                    )),
                    _ => d.help(format!(
                        "{name} is linear, being written [1] or in a module that is @linear; write ({name} : [{used}] ..) to allow this, or ({name} : [] ..) for any number of uses"
                    )),
                }
            }
            TypeErrorKind::BinderGradeMismatch { name, expected, given } => {
                Diagnostic::error("binder grade does not match the expected function type").label(
                    here,
                    format!("{name} is written with grade {given}, but the type says {expected}"),
                )
            }
            TypeErrorKind::UncheckedInTypeGrade(name) => {
                Diagnostic::error("a type-level grade needs a function type to check it against")
                    .label(here, format!("the type of this function is inferred, so nothing holds it to {name}'s second grade"))
                    .help("give the function a signature")
            }
            TypeErrorKind::NumberTooLarge { number, ty } => {
                // "an Int8", but "a UInt8": said as "you-int"
                let a = if ty.starts_with('I') { "an" } else { "a" };
                Diagnostic::error(format!("{number} does not fit in {a} {ty}")).label(here, format!("{a} {ty} is from {}", number_range(ty)))
            }
            TypeErrorKind::NegativeNumber { number, ty } => Diagnostic::error(format!("{number} is negative, and a {ty} cannot be"))
                .label(here, format!("a {ty} is a count, from 0 up")),
            TypeErrorKind::GradeTooLarge => {
                Diagnostic::error("grade is too large").label(here, "grades are counts that fit a machine word")
            }
            TypeErrorKind::EmptyRange { lo, hi } => Diagnostic::error("empty grade range")
                .label(here, format!("{lo} is greater than {hi}, so no number of uses lies between them")),
            TypeErrorKind::NotABox(ty) => Diagnostic::error("this is not a box")
                .label(here, format!("it has type {ty}, so it cannot be unboxed")),
            TypeErrorKind::NotADataType(ty) => Diagnostic::error("this cannot be matched on")
                .label(here, format!("it has type {ty}, which is not a data type")),
            TypeErrorKind::NotAConstructor(name) => Diagnostic::error(format!("{name} is not a constructor"))
                .label(here, "only a constructor can be matched on"),
            TypeErrorKind::NotAMatchPattern { name, why } => Diagnostic::error(format!("{name} cannot be matched on"))
                .label(here, why.clone())
                .help("a definition `@match_pattern` lets a pattern name unfolds to constructors, literals and its arguments, each at most once"),
            TypeErrorKind::NotAConstructorOf { ctor, data } => {
                Diagnostic::error(format!("{ctor} is not a constructor of this type"))
                    .label(here, format!("what is being matched has type {data}"))
            }
            TypeErrorKind::WrongFieldCount { ctor, expected, given } => {
                Diagnostic::error(format!("{ctor} has {expected} fields, not {given}"))
                    .label(here, "one pattern for each field")
            }
            TypeErrorKind::MissingCases(cases) => Diagnostic::error("the patterns do not cover every case")
                .label(here, format!("missing: {}", cases.join(", "))),
            TypeErrorKind::UnreachableClause => {
                Diagnostic::warning("unreachable").label(here, "the cases before this one cover everything it matches")
            }
            TypeErrorKind::ImpossibleClause => Diagnostic::warning("impossible case")
                .label(here, "no value matches these patterns, so this case cannot happen")
                .help("say so with `impossible` in place of its right-hand side"),
            TypeErrorKind::ClauseArity { expected, given } => {
                Diagnostic::error("equations with different numbers of arguments")
                    .label(here, format!("this one has {given}, but the first has {expected}"))
            }
            TypeErrorKind::NotCodata(ty) => Diagnostic::error("a copattern observes a value of a codata type")
                .label(here, format!("what is defined here is {ty}, which no destructor observes")),
            TypeErrorKind::NoSuchDestructor { dtor, data } => Diagnostic::error(format!("{data} has no destructor {dtor}"))
                .label(here, format!("what is defined here is {data}")),
            TypeErrorKind::MissingDestructors(dtors) => Diagnostic::error("not every destructor is defined")
                .label(here, format!("missing: {}", dtors.join(", ")))
                .help("a value of a codata type says what each of its destructors gives"),
            TypeErrorKind::MixedCopatterns => Diagnostic::error("an argument where a destructor is observed")
                .label(here, "the equations before this one observe what is defined with a destructor here, `(f x).D`")
                .help("give every equation of a definition its arguments up to the same destructor"),
            TypeErrorKind::MisplacedCopattern => Diagnostic::error("a copattern is not a pattern")
                .label(here, "`.D` observes what an equation defines, after that equation's own arguments"),
            TypeErrorKind::DtorSelf { dtor, data } => Diagnostic::error(format!("{dtor} does not observe a {data}"))
                .label(here, format!("a destructor's first explicit argument is the {data} it observes, at its parameters")),
            TypeErrorKind::TooManyPatterns(ty) => Diagnostic::error("too many patterns")
                .label(here, format!("what is left to match has type {ty}, which is not a function")),
            TypeErrorKind::CannotSplit(v) => Diagnostic::error("this cannot be matched on")
                .label(here, format!("it is {v}, which is neither a variable nor a constructor")),
            TypeErrorKind::IndexUnificationStuck { lhs, rhs } => {
                Diagnostic::error("cannot tell whether this pattern applies")
                    .label(here, format!("it needs {lhs} and {rhs} to be equal, and they are neither the same nor different"))
            }
            TypeErrorKind::NotImpossible => Diagnostic::error("not impossible")
                .label(here, "some values match these patterns")
                .help("give this equation a right-hand side"),
            TypeErrorKind::DotMismatch { expected, given } => Diagnostic::error("dot pattern does not match")
                .label(here, format!("matching has worked out that this is {expected}, not {given}")),
            TypeErrorKind::MisplacedImplicitPattern => Diagnostic::error("no implicit argument is here to match")
                .label(here, "`{p}` matches an implicit argument, and `@{p}` an auto one, where the type has one next")
                .help("an implicit pattern goes where its binder is, in the order the type gives them"),
            TypeErrorKind::DataKindNotType(kind) => Diagnostic::error("a data type's kind ends in Type")
                .label(here, format!("this is {kind}")),
            TypeErrorKind::CtorResult { ctor, data } => Diagnostic::error(format!("{ctor} does not build a {data}"))
                .label(here, format!("a constructor's type ends in {data}, applied to its parameters and then its indices")),
            TypeErrorKind::CtorImplicit(ctor) => Diagnostic::error(format!("unsupported implicit argument of {ctor}"))
                .label(here, "a constructor's implicit arguments come first, and are erased"),
            TypeErrorKind::IndexedNeedsSignatures(data) => {
                Diagnostic::error(format!("{data} has indices, so its constructors need types"))
                    .label(here, "declare them with where, as in  C : .. -> T i")
            }
            TypeErrorKind::LevelNotANumber => Diagnostic::error("a universe level is a number")
                .label(here, "level variables are not supported yet"),
            TypeErrorKind::LargeField { data, level } => Diagnostic::error("field too large for its data type")
                .label(here, format!("this field's type lives in Type {level}, but {data} lives in Type"))
                .help("a data type lives in Type, so its fields must be types in Type, unless its kind says it lives higher, as a record's or a trait's with a field that is a type does"),
            TypeErrorKind::UniverseTooLarge { what, solution, allowed, actual } => {
                Diagnostic::error("universe too large").label(
                    here,
                    format!("{what} must be a type in {}, but here it would be {solution}, which is in {}", Core::Type(*allowed), Core::Type(*actual)),
                )
            }
            TypeErrorKind::EffectNotAllowed { effects, allowed } => {
                let d = Diagnostic::error("effects not allowed")
                    .label(here, format!("this has the effects {effects}, but its type allows {}", row_or_none(allowed)));
                if let Core::Row(labels, tails) = &**allowed {
                    if labels.is_empty() && tails.is_empty() {
                        return d.help(format!("a type with no row means none; say so with ! {effects}"));
                    }
                    // What the runtime answers, and `abort` maybe, and
                    // nothing the program handles: what starts with no
                    // handlers, a thread's body (`Eff`, `Std.Thread.spawn`)
                    // as `main` does, or a release (`Runtime`).
                    let names: Vec<String> = labels.iter().map(|l| l.to_string()).collect();
                    let has = |n: &str| names.iter().any(|x| x == n);
                    if tails.is_empty() && has("Thread") && has("Console") {
                        return d.help(format!(
                            "nothing handles {effects} here: a thread, as `main`, starts with no handlers, so it may do only what the runtime answers; handle {effects} inside it, or start the thread with Std.Thread.spawnHosted, so that the thread that spawns it performs them for it"
                        ));
                    }
                }
                d
            }
            TypeErrorKind::ImpureType(effects) => Diagnostic::error("a type must be pure")
                .label(here, format!("computing this type has the effects {effects}"))
                .help("only total code runs in types; a function that may not terminate has the effect Div"),
            TypeErrorKind::ImpureArgument { effects, erased: true } => {
                Diagnostic::error("an erased argument must be pure").label(
                    here,
                    format!("this has the effects {effects}, but it is never run, so they could not happen"),
                )
            }
            TypeErrorKind::ImpureArgument { effects, erased: false } => {
                Diagnostic::error("a type cannot depend on this").label(
                    here,
                    format!("the result type mentions this argument, which has the effects {effects}"),
                ).help("bind it with let first, so that the types see a variable")
            }
            TypeErrorKind::EffectfulLetEscapes(name) => Diagnostic::error("a type cannot depend on this")
                .label(here, format!("the type of this depends on {name}, whose definition has effects"))
                .help("give the whole a type annotation that does not mention it"),
            TypeErrorKind::EffectEscapes { part, effects } => Diagnostic::error("effects known only inside")
                .label(here, format!("{part} has the effects {effects}, and what that is, is known only inside it"))
                .help("handle them inside it"),
            TypeErrorKind::MayNotTerminate(name, counted) => {
                let d = Diagnostic::error(format!("{name} may not terminate")).label(
                    here,
                    match counted {
                        termination::Counted::Observed => "no argument gets smaller on every round of its recursion, and no round calls it under more destructors than observe what it gives, so it has the effect Div",
                        _ => "no argument gets smaller on every round of its recursion, so it has the effect Div",
                    },
                );
                let div = format!("say so in its type, as in {name} : .. -> .. ! Div");
                d.help(match counted {
                    termination::Counted::Observed => format!(
                        "a call under a destructor that does not observe it gives that destructor's answer first, as `(nats n).Tail = nats (n + 1)` does; `bad.Head = bad.Head` observes what it is defining, and goes on for ever. Or say so in the destructor's type, as in Tail : Stream a -> Stream a ! Div, or {div}"
                    ),
                    termination::Counted::Down => format!(
                        "an Int counted down ends where a test stops it, as `if n <= 0 then .. else {name} (n - 1)` does; `n == 0` lets a negative n go on for ever. Or {div}"
                    ),
                    termination::Counted::NatDown => format!(
                        "a Nat counted down is seen to end where it is taken apart, as `{name} (Nat.S k) = {name} k` does, or under a test that it is not zero, as `| n == 0 = .. | otherwise = {name} (n - 1)` does; with no test, n - 1 of zero is zero again. Or {div}"
                    ),
                    termination::Counted::Apart => format!(
                        "its recursion goes through a local definition, and a test in one of them is not known in the other: make the test that stops an Int in the definition that counts it, around the call. Or {div}"
                    ),
                    termination::Counted::Past => format!(
                        "an Int wraps, so a step that may take it past the largest or the smallest before the test stops it goes round and on: count up by 1 while it is below another parameter, as `if i < n then {name} (i + 1) n` does, or to a number at least the step from the end. Or {div}"
                    ),
                    termination::Counted::Up | termination::Counted::No => div,
                })
            }
            TypeErrorKind::InstanceMayNotTerminate(of) => Diagnostic::error(format!("instance {of} may not terminate"))
                .label(here, "a method of it calls itself, or may, and no argument gets smaller on every round")
                .help("a method that may not end says so in the trait, with ! Div on its type; @terminating before the instance says that this one does end, though it cannot be seen to"),
            TypeErrorKind::EffectOutsideArrow => Diagnostic::error("effects belong to a function type")
                .label(here, "write this after an arrow, as in a -> b ! e"),
            TypeErrorKind::OpSignature(op) => Diagnostic::error(format!("{op} is not an operation's type"))
                .label(here, "an operation takes arguments and gives a result, as in a -> b; use () for none"),
            TypeErrorKind::NativeOutsideStd(name) => Diagnostic::error("@native is for Std")
                .label(here, format!("a native is whatever its declaration says it is, so a program declares none of its own: {name} as another type could prove anything"))
                .help("Std declares every native there is; use its"),
            TypeErrorKind::UnknownNative(name) => Diagnostic::error(format!("there is no native called {name}"))
                .label(here, "@native declares something every back end implements, and this is not one of them"),
            TypeErrorKind::NativeSignature(name, why) => {
                Diagnostic::error(format!("the type of the native {name} does not fit it")).label(here, why.clone())
            }
            TypeErrorKind::NotAnOperation(name) => Diagnostic::error(format!("{name} is not an operation"))
                .label(here, "a handler's clauses are for the operations of an effect, and return"),
            TypeErrorKind::HandlerMixesEffects => Diagnostic::error("one handler, one effect")
                .label(here, "this operation belongs to another effect than the clauses before it"),
            TypeErrorKind::HandlerHandlesNothing => Diagnostic::error("this handler handles nothing")
                .label(here, "give it a clause for each operation of the effect it is for"),
            TypeErrorKind::MissingOperations(ops) => Diagnostic::error("the handler does not handle every operation")
                .label(here, format!("missing: {}", ops.join(", "))),
            TypeErrorKind::DuplicateOperation(op) => {
                Diagnostic::error(format!("{op} is handled twice")).label(here, "this clause can never be taken")
            }
            TypeErrorKind::ClauseParams { op, expected: 1 } => Diagnostic::error("a return clause names one thing")
                .label(here, format!("{op} x -> .., for the value it is given")),
            TypeErrorKind::ClauseParams { op, expected } => {
                let args: Vec<&str> = ["x", "y", "z", "w"].into_iter().cycle().take(expected - 1).collect();
                let what = if args.len() == 1 { "argument" } else { "arguments" };
                Diagnostic::error(format!("{op}'s clause names {expected} things"))
                    .label(here, format!("{op} {} k -> .., for its {what} and the resumption", args.join(" ")))
            }
            TypeErrorKind::EffectTwice { effect, first, second } => Diagnostic::error(format!("a row has one {effect} at most"))
                .label(here, format!("this has both {first} and {second}, and a handler of either would answer the operations of both"))
                .help(format!("an operation is told by its name, not by its effect's parameters: keep the two in one {effect} (of a pair, say), or make one of them an effect of its own")),
            TypeErrorKind::MayHaveEffect { effect, row, handled: true } => Diagnostic::error(format!("this handler would also answer what {row} does"))
                .label(here, format!("{row} may stand for effects that include {effect}, at other parameters than this handler's, and a handler answers an operation by its name"))
                .help(format!("say that {row} has no {effect} in it: put {effect} beside it in a row of the signature that binds it, as Std.State's `threaded` takes `(body : () -> a ! {{State s | e}})`")),
            TypeErrorKind::MayHaveEffect { effect, row, handled: false } => Diagnostic::error(format!("nothing says {row} has no {effect} in it"))
                .label(here, format!("this puts {row} beside {effect}, and a row has one {effect} at most"))
                .help(format!("say that {row} has no {effect} in it: put {effect} beside it in a row of the signature that binds it, as Std.State's `threaded` takes `(body : () -> a ! {{State s | e}})`")),
            TypeErrorKind::AmbiguousHandler { effect, row } => Diagnostic::error(format!("which {effect}?"))
                .label(here, format!("the handled computation has the effects {row}")),
            TypeErrorKind::ResumedEffects { effect, row } => Diagnostic::error(format!("resuming this {effect} handler does what its clauses may not"))
                .label(here, format!("resuming runs the rest of the handled computation, which has the effects {row}"))
                .help("a clause that gives back a function and resumes in it needs that function's type to allow them: give the handler a signature, as Std.State's `threaded` has"),
            TypeErrorKind::ManyEffectsInRow { what, row } => Diagnostic::error("these effects may be resumed more than once")
                .label(here, format!("{what} stands for effects resumed at most once, and {row} has an operation declared @many"))
                .help("a row variable takes effects resumed at most once unless it says otherwise: bind it as {e : Effect []}"),
            TypeErrorKind::ResumesTooOften { op, effect } => Diagnostic::error(format!("{op} is resumed more than once"))
                .label(here, format!("this clause may resume {op} more than once, and {effect} declares it to be resumed at most once"))
                .help(format!("to let a handler resume it more than once, declare it `@many {op} : ..` in `effect {effect}`")),
            TypeErrorKind::UnhandledEffects(effects) => Diagnostic::error("unhandled effects")
                .label(here, format!("the program has the effects {effects}, and nothing handles them"))
                .help("at the top of a program, only the effects in Eff are handled, by the runtime"),
            TypeErrorKind::NotASequence(ty) => Diagnostic::error("a sequence literal needs a sequence type")
                .label(here, format!("the type wanted here is {ty}, which #[..] cannot build"))
                .help("a type #[..] can build is declared with @seq(nil = .., cons = ..), as List is, and can be matched with #[..] too; or has an instance of Sequence, as Std's Vector has, which builds one but is no pattern"),
            TypeErrorKind::BadSeq { data, why } => {
                Diagnostic::error(format!("{data} cannot be built with #[..]")).label(here, why.clone())
            }
            TypeErrorKind::TestType { name, ty } => Diagnostic::error("a test has the wrong type")
                .label(here, format!("{name} is {ty}"))
                .help("a test takes () and gives (), with at most the effects the runtime handles, as main does: t : () -> () ! Eff"),
            TypeErrorKind::ExportType { name, ty, why } => Diagnostic::error("C cannot call this")
                .label(here, format!("{name} is {ty}: {why}"))
                .help("an @export takes and gives numbers, Bool, Char or (), with at most the effects the runtime handles: f : Int -> Int32 ! Process"),
            TypeErrorKind::NoTestRunner => Diagnostic::error("nothing to run the tests with")
                .help("idyll test runs them with Std.Test's testWanted, testsBegin, testAt and testsEnd"),
            TypeErrorKind::MainType(ty) => Diagnostic::error("main has the wrong type")
                .label(here, format!("main is {ty}"))
                .help("main takes () and gives (), with at most the effects the runtime handles: main : () -> () ! Eff"),
            TypeErrorKind::NotStrictlyPositive { data, ctor, part, why } => {
                use positivity::Part;
                let why = match why {
                    Positivity::LeftOfArrow => "it appears to the left of an arrow".to_string(),
                    Positivity::AtAll => "it appears".to_string(),
                    Positivity::OwnArgument => "it appears in an argument of itself".to_string(),
                    Positivity::Nested(outer) => {
                        format!("it appears inside {outer}, whose parameter is not strictly positive,")
                    }
                    Positivity::Unknown => "it appears under a type it is not known to be positive in,".to_string(),
                };
                Diagnostic::error(format!("{data} is not strictly positive"))
                    .label(
                        here,
                        match part {
                            Part::Field => format!("{why} in this field of {ctor}"),
                            Part::Takes => format!("{why} in what {ctor} takes"),
                            Part::Gives => format!("{why} in what {ctor} gives back, which a handler supplies"),
                            Part::Index => format!("{why} in an index of what {ctor} makes"),
                        },
                    )
                    .help(match part {
                        Part::Gives => "a handler could resume with the computation it is handling, which would loop without recursion",
                        Part::Index => "whoever matches on one finds out what the index is, and could loop without recursion",
                        Part::Field | Part::Takes => {
                            "a data type may appear in its own constructors' fields only to the right of every \
                             arrow; otherwise it can express a term that loops without recursion"
                        }
                    })
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Contexts
// ---------------------------------------------------------------------------

/// Whether a context slot is an opaque binder or a transparent definition.
/// Only `Bound` slots go into a fresh meta's spine: a meta must depend on
/// the variables it could legitimately mention, and a definition is not one
/// of those (it already has a value).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BinderInfo {
    Bound,
    Defined,
    /// Defined, but by a computation with effects: at run time it has a
    /// value like any definition, but the types may not see it, since two
    /// runs of the same computation need not agree.  To the types it is as
    /// good as bound.
    Opaque,
}

impl BinderInfo {
    /// Whether the types know nothing of the slot's value.
    fn unknown(self) -> bool {
        matches!(self, BinderInfo::Bound | BinderInfo::Opaque)
    }
}

/// One slot of the context, but for its name and type, which are in
/// [`Ctx::types`].
#[derive(Clone)]
struct Binder {
    info: BinderInfo,
    /// The unique a use of this slot is charged to.  Usually that of the
    /// name that bound it; a pattern variable standing for a slot the match
    /// compiler made is charged to that slot's own key instead, so the grade
    /// is held to all its uses together, whichever name they went by.
    key: Option<usize>,
    /// How often it may be used, where that is known: matching takes a
    /// value apart into fields of the same grade.
    grade: Option<Rc<Value>>,
    /// Whether it is an auto binder, which a search for an auto argument
    /// may find (see [`auto`]).
    auto: bool,
    /// For a slot a `let` defined, the term it was defined by, in the
    /// context of the slots before it: what matching evaluates again when
    /// it learns what a variable before it is (see `Checker::refine`), in
    /// place of reading its value back. A value is the term with every
    /// definition it uses unfolded, so read back it is as large as all of
    /// them together, each spelled out once for every use: a `let` whose
    /// value uses the one before twice, and so on, made matching take time
    /// exponential in how many there were.
    def: Option<Rc<Core>>,
    /// For a row variable a function type binds, the effects that type has
    /// beside it in a row, `State s` of `{State s | e}`, each with the level
    /// it is read at: what it is known to have none of, as every use of
    /// that type gives it a row without them (see [`handlers::RowWant`]).
    beside: Option<handlers::Beside>,
}

/// How a name is referred to.
#[derive(Clone)]
enum Entry {
    /// A context slot, by level.  Several names can share one: see
    /// [`Binder::key`].
    Local(Lvl),
    /// A recursive definition: a constant, with no slot; and, of one inside
    /// another, what a reference to it is applied to first (see [`around`]).
    /// The constant's own unique is the name's, but for a copy of one (see
    /// [`Checker::declare_recursive`]).
    Opaque(usize, VTy, around::Around),
}

/// The typing context.
///
/// `env` holds a neutral variable for an opaque binding (a lambda/Pi binder)
/// and the binding's value for a transparent definition, which then unfolds
/// during unification.  Matching can turn the one into the other: once a
/// variable is known to be `S n`, it is defined as that (see [`matching`]).
///
/// A context is copied wherever a binder is opened and kept by every meta
/// made in it, and a linked program's holds every top-level definition it
/// sees, so everything held per slot is persistent (see [`persistent`]):
/// copying one is O(1), not O(slots). For the same reason what would take a
/// walk over every slot is kept as slots are pushed: a slot is its entry in
/// `binders` and its name and type in `types`, and `bound`, `autos` and
/// `vars` are indexes of them. Each change to a slot (`grow`, `grow_later`,
/// `auto_bound`, and `refine` in [`matching`], which sets types and defines
/// what it solved) keeps them all in step.
#[derive(Clone)]
pub struct Ctx {
    lvl: Lvl,
    env: Env,
    /// outermost first, so the index is the level
    binders: persistent::PVec<Binder>,
    /// by name unique
    names: persistent::PMap<Entry>,
    /// the name and type of each slot, by level, as `binders`: kept apart
    /// for a meta to share (see [`MetaTy::types`])
    types: Types,
    /// the levels of the slots whose values the types do not know
    /// ([`BinderInfo::unknown`]), ascending
    bound: persistent::PVec<Lvl>,
    /// the levels of the auto binders ([`Binder::auto`]), ascending
    autos: persistent::PVec<Lvl>,
    /// every slot as itself, a variable named as its binder: what a
    /// substitution of a few of them starts from (see `sigma_env`)
    vars: Env,
    /// The slots matching has split, with the constructor each turned out to
    /// be and the slots of that constructor's arguments.
    splits: HashMap<Lvl, (usize, Vec<Lvl>)>,
}

impl Ctx {
    /// The context as it was when it had `lvl` variables: the outermost
    /// `lvl` of these.
    pub(crate) fn prefix(&self, lvl: Lvl) -> Ctx {
        if lvl >= self.lvl {
            return self.clone();
        }
        let mut binders = self.binders.clone();
        binders.truncate(lvl);
        let mut types = self.types.clone();
        types.truncate(lvl);
        let mut bound = self.bound.clone();
        bound.truncate(bound.binary_search(&lvl).unwrap_or_else(|i| i));
        let mut autos = self.autos.clone();
        autos.truncate(autos.binary_search(&lvl).unwrap_or_else(|i| i));
        let splits = self.splits.iter().filter(|(l, _)| **l < lvl).map(|(l, s)| (*l, s.clone())).collect();
        Ctx { lvl, env: self.env.outer(self.lvl - lvl), vars: self.vars.outer(self.lvl - lvl), binders, names: self.names.clone(), types, bound, autos, splits }
    }

    /// The context every module starts in: the primitive type constants (each
    /// a transparent definition of sort `Type`) and the primitive operations
    /// (each a transparent definition at its function type), at the uniques
    /// the renamer reserved for them.
    fn initial(tc: &Checker) -> Ctx {
        let mut ctx =
            Ctx { lvl: 0, env: Env::empty(), vars: Env::empty(), binders: Default::default(), names: Default::default(), types: Types::new(), bound: Default::default(), autos: Default::default(), splits: HashMap::new() };
        for b in Builtin::ALL {
            let ty = tc.eval(&Env::empty(), &builtin_type(b));
            ctx = ctx.extend(Some(b.unique()), b.name(), ty, BinderInfo::Defined, Rc::new(Value::LitTy(b)));
        }
        for p in Prim::ALL {
            let ty = tc.eval(&Env::empty(), &prim_type(p));
            ctx = ctx.extend(Some(p.unique()), p.name(), ty, BinderInfo::Defined, Rc::new(Value::Prim(p, Vec::new())));
        }
        ctx
    }

    fn extend(&self, unique: Option<usize>, hint: &str, ty: VTy, info: BinderInfo, value: Rc<Value>) -> Ctx {
        self.extend_env(unique, hint, ty, info, self.env.push(value))
    }

    /// [`Ctx::extend`], `env` the environment with the slot's value pushed.
    fn extend_env(&self, unique: Option<usize>, hint: &str, ty: VTy, info: BinderInfo, env: Env) -> Ctx {
        let mut next = self.clone();
        next.grow(hint, ty, info, env);
        if let Some(u) = unique {
            next.binders[self.lvl].key = unique;
            next.names.insert(u, Entry::Local(self.lvl));
        }
        next
    }

    /// The same, with no name, and this context itself (`env` its
    /// environment with the slot's value pushed).
    fn grow(&mut self, hint: &str, ty: VTy, info: BinderInfo, env: Env) {
        if info.unknown() {
            self.bound.push_back(self.lvl);
        }
        self.vars = self.vars.push(vvar(self.lvl, hint));
        self.lvl += 1;
        self.env = env;
        self.types.push_back((hint.to_string(), ty));
        self.binders.push_back(Binder { info, key: None, grade: None, auto: false, def: None, beside: None });
    }

    /// [`Ctx::grow`], with the value of `rhs` (a term here) worked out only
    /// when something asks for it: a `let` the [`typer::Typer`] goes under.
    /// Only the Typer may use it, see [`Env::push_later`] for why; the
    /// elaborator's are [`Ctx::define_delayed`].
    pub(crate) fn grow_later(&mut self, hint: &str, ty: VTy, rhs: Rc<Core>) {
        let env = self.env.push_later(rhs);
        self.grow(hint, ty, BinderInfo::Defined, env);
    }

    /// Extend with an opaque binder.  `None` is the anonymous binder of a
    /// non-dependent arrow: it still occupies a slot so that indices line up,
    /// it just is not nameable.
    fn bind(&self, x: Option<&hir::Ident>, hint: &str, ty: VTy) -> Ctx {
        self.extend(x.and_then(|x| x.unique), hint, ty, BinderInfo::Bound, vvar(self.lvl, hint))
    }

    /// Extend with an opaque binder that no name refers to yet, charged to
    /// `key`.
    fn bind_keyed(&self, key: usize, hint: &str, ty: VTy, grade: Option<Rc<Value>>) -> Ctx {
        let mut next = self.extend(None, hint, ty, BinderInfo::Bound, vvar(self.lvl, hint));
        next.binders[self.lvl].key = Some(key);
        next.binders[self.lvl].grade = grade;
        next
    }

    /// Record what the innermost slot, a row variable, is known to have
    /// none of: what the type that bound it has beside it.
    fn beside(mut self, beside: Option<handlers::Beside>) -> Ctx {
        if let Some(b) = self.binders.back_mut() {
            b.beside = beside;
        }
        self
    }

    /// Record the grade of the innermost slot.
    fn graded(mut self, grade: &Rc<Value>) -> Ctx {
        if let Some(b) = self.binders.back_mut() {
            b.grade = Some(grade.clone());
        }
        self
    }

    /// The last binder, as an auto binder: what a search may find.
    fn auto_bound(mut self) -> Ctx {
        if let Some(b) = self.binders.back_mut() {
            if !b.auto {
                self.autos.push_back(self.lvl - 1);
            }
            b.auto = true;
        }
        self
    }

    /// Extend with a top-level definition, closed: its value is that of
    /// `rhs` (a term here), worked out only when something asks for it
    /// ([`Env::push_later`]), and no trial can change what it is. See
    /// [`Binder::def`].
    fn define_later(&self, x: &hir::Ident, ty: VTy, rhs: Rc<Core>) -> Ctx {
        let mut next = self.extend_env(x.unique, &x.text, ty, BinderInfo::Defined, self.env.push_later(rhs.clone()));
        next.binders[self.lvl].def = Some(rhs);
        next
    }

    /// Extend with a transparent definition, which unfolds during unification.
    fn define(&self, x: &hir::Ident, ty: VTy, value: Rc<Value>) -> Ctx {
        self.extend(x.unique, &x.text, ty, BinderInfo::Defined, value)
    }

    /// Extend with a definition whose value is that of `rhs` (a term here),
    /// worked out only when something asks for it ([`Env::push_delayed`]): a local
    /// `let`, whose value a type may never mention.
    fn define_delayed(&self, x: &hir::Ident, ty: VTy, rhs: Rc<Core>) -> Ctx {
        let mut next = self.extend_env(x.unique, &x.text, ty, BinderInfo::Defined, self.env.push_delayed(rhs.clone()));
        next.binders[self.lvl].def = Some(rhs);
        next
    }

    /// Extend with a definition whose value the types may not know.
    fn define_opaque(&self, x: &hir::Ident, ty: VTy) -> Ctx {
        self.extend(x.unique, &x.text, ty, BinderInfo::Opaque, vvar(self.lvl, &x.text))
    }

    /// Declare a recursive definition, the constant `unique`: nameable, but
    /// with no slot and no value.
    fn declare_opaque(&self, x: &hir::Ident, unique: usize, ty: VTy, around: around::Around) -> Ctx {
        let mut next = self.clone();
        if let Some(u) = x.unique {
            next.names.insert(u, Entry::Opaque(unique, ty, around));
        }
        next
    }

    /// Let `x` name the slot at `lvl`.
    fn alias(&mut self, x: &hir::Ident, lvl: Lvl) {
        if let Some(u) = x.unique {
            self.names.insert(u, Entry::Local(lvl));
        }
    }

    /// Look up a name, returning the Core reference to use for it, its type,
    /// and the unique its uses are charged to.
    fn lookup(&self, x: &hir::Ident) -> Option<(Rc<Core>, VTy, usize)> {
        let unique = x.unique?;
        Some(match self.names.get(&unique)? {
            Entry::Local(lvl) => {
                (Rc::new(Core::Var(self.lvl - lvl - 1, x.text.clone())), self.slot_ty(*lvl).clone(), self.binders[*lvl].key.unwrap_or(unique))
            }
            Entry::Opaque(constant, ty, around) => {
                let given = |l: &Option<Lvl>| match l {
                    Some(l) => Core::Var(self.lvl - l - 1, self.slot_name(*l).clone()),
                    None => Core::Lit(idyllic_ast::Lit::Unit),
                };
                let constant = Rc::new(Core::Opaque(*constant, x.text.clone()));
                (around.iter().fold(constant, |f, l| Rc::new(Core::App(f, Rc::new(given(l))))), ty.clone(), unique)
            }
        })
    }

    /// The `Bound` slots of the context, by level.  A freshly created meta
    /// is applied to these, which is what keeps metas closed.
    fn bound_levels(&self) -> impl Iterator<Item = Lvl> + '_ {
        self.bound.iter().copied()
    }

    /// The `Bound` slots of the context as Core variables, in level order.
    fn bound_var_cores(&self) -> impl Iterator<Item = Rc<Core>> + '_ {
        self.bound_levels().map(|lvl| Rc::new(Core::Var(self.lvl - lvl - 1, self.slot_name(lvl).clone())))
    }

    /// The value in a slot.
    fn value(&self, chk: &Checker, lvl: Lvl) -> Rc<Value> {
        self.env.get(self.lvl - lvl - 1, chk).expect("a slot of this context")
    }

    /// The slot a name refers to, if it is a variable nothing has defined.
    fn bound_slot(&self, x: &hir::Ident) -> Option<Lvl> {
        match self.names.get(&x.unique?)? {
            Entry::Local(lvl) if self.binders[*lvl].info.unknown() => Some(*lvl),
            _ => None,
        }
    }

    /// The name and type of every slot, by level.
    fn types(&self) -> Types {
        self.types.clone()
    }

    /// The name of the slot at `lvl`, for display.
    fn slot_name(&self, lvl: Lvl) -> &String {
        &self.types[lvl].0
    }

    /// The type of the slot at `lvl`.
    fn slot_ty(&self, lvl: Lvl) -> &VTy {
        &self.types[lvl].1
    }
}

// ---------------------------------------------------------------------------
// The checker
// ---------------------------------------------------------------------------

/// All of the checker's mutable state.  The metacontext is the important
/// one: solving a meta must be visible immediately to every value that
/// already mentions it, which `&mut self` gives us for free.  It is cloned
/// to try what an overloaded name means (see [`overloads`]).
#[derive(Clone)]
pub struct Checker {
    metas: persistent::PVec<MetaEntry>,
    /// node id to that node's type, quoted in the node's context
    node_types: persistent::PVec<Option<Rc<Core>>>,
    errors: Vec<TypeError>,
    holes: Vec<HoleInfo>,
    /// the goals, `?name`, to report at the end
    goals: Vec<GoalInfo>,
    /// the level at which the top-level definition being checked starts:
    /// what a goal in it lists of its context is what is bound from there
    local_from: Lvl,
    rec_defs: persistent::Shared<Vec<RecDef>>,
    /// where each is in that, as far as was looked; those of the packages
    /// depended on; and what was found of them (see [`judging`])
    rec_index: std::cell::RefCell<(usize, HashMap<usize, usize>)>,
    recursions: Rc<Vec<judging::Recursions>>,
    definitions: std::cell::RefCell<HashMap<usize, Rc<judging::Definition>>>,
    /// whether a group's calls are being looked for now
    judged: std::cell::Cell<bool>,
    /// what the declaration being checked has taken (see [`work`])
    work: Rc<work::Work>,
    /// the recursive definitions inside others, this package's and those it
    /// depends on, with something around them: how much a reference to each
    /// is applied to first (see [`around`])
    around: persistent::Shared<HashMap<usize, usize>>,
    /// the types of those of the packages it depends on that give types, as
    /// functions of what is around them
    families: persistent::Shared<HashMap<usize, Rc<Value>>>,
    /// this package's, where each is
    inner: persistent::PMap<Rc<around::Inner>>,
    /// the next of the module's uniques, for what checking makes more of (see
    /// [`Checker::declare_recursive`])
    next_unique: usize,
    /// every declared constructor, by the unique of its name
    ctors: persistent::Shared<HashMap<usize, CtorInfo>>,
    /// every declared destructor of a codata type, by the unique of its
    /// name (docs/CODATA.md)
    dtors: persistent::Shared<HashMap<usize, DtorInfo>>,
    /// every declared codata type, by the unique of its name: its
    /// destructors, in order
    codatas: persistent::Shared<HashMap<usize, Vec<usize>>>,
    /// every declared data type, by the unique of its name: its
    /// constructors, in order
    datas: persistent::Shared<HashMap<usize, Vec<usize>>>,
    /// for each data type, which of its parameters it uses strictly
    /// positively (see [`positivity`]); and for each native type, all
    positive_params: persistent::Shared<HashMap<usize, Vec<bool>>>,
    /// for each data type and effect, which of its parameters one of it
    /// may be widened in, as subtyping does (see [`positivity`]): those it
    /// uses strictly positively, but never inside what is changed in
    /// place; and for each native type, an array's only
    covariant_params: persistent::Shared<HashMap<usize, Vec<bool>>>,
    /// every declared native, by its unique
    natives: HashMap<usize, natives::NativeInfo>,
    /// the definitions `@terminating` vouches for
    terminating: std::collections::HashSet<usize>,
    /// whether what is being checked was written in a linear module: what
    /// has no grade there is used once, not as often as wanted
    linear: bool,
    /// the type of every constant (data type, constructor, recursive
    /// definition), by its unique
    constants: persistent::Shared<HashMap<usize, VTy>>,
    /// which data types are linear, as far as worked out (see [`linear`])
    linear_datas: HashMap<usize, bool>,
    /// the type parameters given what may be a linear type, to check once
    /// it is known (see [`linear`])
    linear_wants: Vec<linear::LinearWant>,
    /// Rows a row variable was given where a type has effects beside it, and
    /// what a handler handles beside: checked to have none of them once
    /// the definition is closed (see [`handlers::RowWant`]).
    row_wants: Vec<handlers::RowWant>,
    /// The arguments an application was given, by where it is (and the
    /// last one's, `last_given`), for those given it after: each is held
    /// while the next is computed (see [`linear`]). Forgotten once the
    /// definition is closed.
    given_before: HashMap<NodeId, Rc<Vec<(NodeId, VTy)>>>,
    last_given: Option<Rc<Vec<(NodeId, VTy)>>>,
    /// the next key for a slot the checker makes itself (see
    /// [`Binder::key`]); counts down from the top, far from the renamer's
    /// uniques
    next_key: usize,
    /// the recursive definitions that are known to terminate, and so unfold
    /// (see [`termination`])
    transparent: persistent::Shared<HashMap<usize, termination::Unfold>>,
    /// How many times what is in `transparent` has changed: what a type
    /// reads back as may change with it (see [`auto::DeferredAuto`]).
    unfoldings: usize,
    /// the program's effects and their operations, by unique
    effects: HashMap<usize, handlers::EffectInfo>,
    ops: persistent::Shared<HashMap<usize, handlers::OpInfo>>,
    /// the data types a sequence literal can build, with the constructors
    /// it builds them with: `nil` and `cons`, by unique
    seqs: HashMap<usize, (usize, usize)>,
    /// every name the prelude declares (see [`hir::Module::prelude`])
    prelude: persistent::Shared<HashMap<String, usize>>,
    /// what other packages' transparent definitions are, by unique: a
    /// constant of theirs evaluates to its value (see [`packages`])
    /// kept as the environment it is the last of ([`Checker::global`])
    globals: persistent::Shared<HashMap<usize, value::Env>>,
    /// how many `let`s in the checker is, which makes a recursive group
    /// defined there local (see [`RecDef::local`])
    lets: usize,
    /// What a term had to fit but could not yet, its expected type stuck on
    /// a meta nothing had solved (see [`Checker::postpone`]): tried again
    /// once the definition it is in has been checked.
    postponed: Vec<Postponed>,
    /// How many of the metavariables belong to declarations that have been
    /// closed, and so are solved (see [`closing`]).
    closed: usize,
    /// How many of the metavariables, from the first, are known to be
    /// solved: where [`Checker::still_open`] looks from, as a meta solved
    /// stays solved (nothing sets one back to unsolved; were anything to,
    /// it would have to lower this, as a roll-back that forgets metas
    /// does).
    settled: std::cell::Cell<usize>,
    /// The recursive groups inside the top-level definition being checked,
    /// to be judged again once it is closed.
    nested: Vec<closing::Nested>,
    /// The parts of the top-level definition being checked that run only
    /// where something says `! Div`: a lambda whose own type says so, `\u
    /// -> nats (n + 1)` as a `tail : () -> Stream ! Div`, and the methods of
    /// a `cocase` whose destructors' types say so where they get to, `Tail
    /// -> from (n + 1)` at `Tail : Lazy a -> Lazy a ! Div`. What is called
    /// only in one of them is called only where something says it may not
    /// end (see [`Checker::without_div_parts`]). Each kept by its address,
    /// and held so that no other term is made there.
    div_parts: (HashMap<*const Core, elab::DivPart>, Vec<Rc<Core>>),
    /// How many of the recursive definitions had been made when the last
    /// declaration was closed.
    rec_closed: usize,
    /// The program's `main`, by its unique.
    main: Option<usize>,
    /// The uses of what may be found to be of a linear type once the
    /// definition is closed (see [`linear`]).
    undecided: Vec<linear::Undecided>,
    /// The row variables made to keep a solved row open for more (see
    /// [`Checker::sibling`]): closed to the empty row when the top-level
    /// definition they were made in has been checked, if nothing filled
    /// them. Each with how many arguments it is applied to.
    opened: Vec<(MetaVar, usize)>,
    /// The metas a solution met applied to variables it may not mention,
    /// with which of their arguments it may (see [`Checker::solve`]): to be
    /// pruned of the others, and the solution tried again.
    prunes: std::cell::RefCell<Vec<(MetaVar, Vec<bool>)>>,
    /// The grades being worked out, of the parameters that say none in a
    /// module that is not linear (see [`Checker::settle_grade`]).
    inferred: HashMap<MetaVar, Inferred>,
    /// The joins of two alternatives' uses that mention a grade still being
    /// worked out, each standing for `join(p, q)` until it can be worked out
    /// (see [`Checker::join_usage`]), in the order they were made.
    joins: Vec<(MetaVar, Poly, Poly)>,
    /// How many of the explicit arrows ahead are a definition's parameters,
    /// on its signature's spine (or its lambdas, with none): those that say
    /// no grade have theirs worked out.
    infer_spine: usize,
    /// where a program built to be debugged was written, if it is one: what
    /// the elaborator puts its positions from (see [`core::Note::At`])
    places: Option<Rc<Places>>,
    /// whether the term being inferred is the function of an application,
    /// which is no call of its own: only the whole application is
    in_head: bool,
    /// Calling once (`linear.rs`, *Call-once functions*): the lambdas that
    /// are a definition's own parameters, each with the level its first
    /// parameter is bound at, so that what it uses of those is no capture;
    /// the uniques of the continuations resumed at most once; whether the
    /// lambda being checked may be called once only (it is wanted as one);
    /// whether the application being elaborated was given what may be used
    /// once; and whether the argument just checked was a function to be
    /// called once.
    spine_lams: HashMap<NodeId, Lvl>,
    one_shot: std::collections::HashSet<usize>,
    once_ok: bool,
    accept_once: bool,
    given_once: bool,
    arg_once: bool,
    /// Whether the ascription being inferred is given where a function to
    /// be called once may go, as one applied where it is written is.
    once_here: bool,
    /// Local definitions to be called once that are charged a linear
    /// variable they hold at each use (`linear.rs`).
    once_charged: HashSet<usize>,
    /// The names with more than one meaning where they are written, by
    /// node (see [`hir::Module::overloads`]), and the meaning chosen for
    /// each so far.
    overloads: HashMap<NodeId, Vec<usize>>,
    forced: HashMap<NodeId, usize>,
    /// The constructor chosen for each overloaded pattern.
    pattern_choice: HashMap<NodeId, usize>,
    /// The record chosen for each update of one of several records, by
    /// the update's node (see [`hir::TermKind::Update`]).
    update_choice: HashMap<NodeId, usize>,
    /// Where a `delay` (true) or a `force` (false) was put in, by the node
    /// of the term it was put around (see `thunks`).
    thunked: HashMap<NodeId, bool>,
    /// The terms put off until their definition has been checked (see
    /// [`overloads`]), and each placeholder's meaning once chosen, with the
    /// level it was elaborated at.
    deferred: Vec<overloads::Deferred>,
    chosen: persistent::Shared<HashMap<MetaVar, (Rc<Core>, Lvl)>>,
    /// How many terms put off have had their meaning chosen: a top-level
    /// definition in which one has is checked again (see
    /// [`overloads`]).
    settled_overloads: usize,
    /// the placeholders, whose solutions are no closed terms
    placeholders: HashSet<MetaVar>,
    /// For messages about an overloaded name: how it is written, by node;
    /// and each meaning, how it is written in full and where it is from.
    overload_names: HashMap<NodeId, String>,
    written_as: persistent::Shared<HashMap<usize, String>>,
    origin: persistent::Shared<HashMap<usize, String>>,
    /// where each type and constructor is from, by unique: its package, for
    /// a message about two of one name
    homes: persistent::Shared<HashMap<usize, String>>,
    /// where in it each type is, for two of one package's: its full path,
    /// `Std.Collections.Mut.Vector.Vector`
    paths: persistent::Shared<HashMap<usize, String>>,
    /// the uniques of this package's earlier parts (see `idyllic::parts`),
    /// which are its own as much as the module's are
    kin: Vec<std::ops::Range<usize>>,
    /// The definitions offered to the search for an auto argument, this
    /// package's and those it depends on, with their names for messages;
    /// and the searches waiting for their types (see [`auto`]).
    hints: HashSet<usize>,
    hint_names: persistent::Shared<HashMap<usize, String>>,
    /// the definitions `@match_pattern` lets a pattern name, this package's
    /// and those it depends on (see [`match_patterns`])
    match_patterns: HashSet<usize>,
    /// What a search looks at of each hint, kept from one search to the
    /// next (see [`auto::HintHeads`]): shared by the copies a search or an
    /// overloaded name is tried on, as what it keeps is the same for all.
    hint_heads: Rc<std::cell::RefCell<auto::HintHeads>>,
    deferred_autos: Vec<auto::DeferredAuto>,
    /// The package's hints declared by their signatures before any
    /// definition is checked, and whether each is still to be checked
    /// itself; the top-level group being checked; and each time a search
    /// there took one of them, the group's definitions with it, and whether
    /// it was (see [`TypeCheckResult::ahead`]).
    ahead: HashMap<usize, bool>,
    top_group: Vec<usize>,
    ahead_uses: Vec<HintUse>,
    /// how many of those at the front are known to wait still (see
    /// [`auto::Waiting`])
    autos_waiting: auto::Waiting,
    /// and of the literals (see [`literals`])
    literals_waiting: auto::Waiting,
    /// the number literals waiting for their types (see [`literals`])
    deferred_literals: Vec<literals::DeferredLiteral>,
    /// the traits' records, this package's and those it depends on
    traits: HashSet<usize>,
    /// each trait's superclass projections, by its record type
    supers: HashMap<usize, Vec<usize>>,
    /// each trait's methods (see [`hir::Module::methods`]), and each
    /// instance with no parameters, with those of its fields that are a
    /// constant or a primitive: a method of it is that (see [`auto`])
    methods: HashMap<usize, (usize, usize, usize)>,
    instance_fields: persistent::Shared<HashMap<usize, Vec<Option<Rc<Core>>>>>,
    /// a signature's implicit binders that equations naming one before
    /// them left to their matching, by name (see `check_against_sig`)
    quantified: Vec<hir::Ident>,
    /// what signatures were generalised over, each by its binder's key (see
    /// [`Binder::key`]), with what an error that shows it is to say
    generalised: HashMap<usize, String>,
    /// the instances being unfolded (see `Checker::opened`): one whose
    /// default reads another of its fields reads it once it is there
    opening: std::cell::RefCell<Vec<usize>>,
    /// what each [`Env::push_delayed`] slot was worked out to, by its id:
    /// cloned with the checker, so that a trial's copy keeps what it worked
    /// out only if the copy is kept (see [`Checker::delayed_value`])
    delayed: std::cell::RefCell<persistent::PMap<Rc<Value>>>,
    /// that a metavariable's solution is being read off what it was
    /// equated with keeping definitions by their names (see `Checker::solve`)
    naming: std::cell::Cell<bool>,
    /// the data types that live above `Type`, and where
    large: HashMap<usize, core::Level>,
    /// what constants are to natural numbers, as far as that is known (see
    /// [`nats`])
    nat_roles: std::cell::RefCell<HashMap<usize, nats::NatRole>>,
    /// each type of natural numbers' addition, by its unique and name, as
    /// they are found
    nat_plus: std::cell::RefCell<HashMap<usize, (usize, String)>>,
    /// which transparent definitions need not count, as worked out (see
    /// [`counting`])
    counted: std::cell::RefCell<HashMap<usize, Option<counting::Fast>>>,
    /// that the application being inferred is the head of `f x @{d}`, so
    /// that its auto argument is left for `d`
    auto_given: bool,
    /// Which grades `[]` need not have been written, if that was asked (see
    /// [`unwritten`]).
    unwritten: Option<unwritten::Unwritten>,
}

/// A parameter's grade being worked out: how many variables its meta is
/// applied to, and the constraints on it that waited for it, to be checked
/// once it is settled.
#[derive(Clone)]
struct Inferred {
    args: usize,
    waiting: Vec<Waiting>,
}

/// A use that had to fit a grade still being worked out.
#[derive(Clone)]
struct Waiting {
    ctx: Ctx,
    node: NodeId,
    name: String,
    used: Poly,
    allowed: Rc<Value>,
    /// a field's, with what it is a field of; `None` for a binder's
    field: Option<Option<String>>,
}

/// What is known about a constructor.  At run time it is its `tag` and its
/// `fields`; the type parameters it is also applied to are erased.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct CtorInfo {
    pub name: String,
    /// the unique of its data type
    pub data: usize,
    /// its position among the type's constructors
    pub tag: usize,
    /// how many (implicit, erased) type parameters come before the fields
    pub params: usize,
    pub fields: usize,
    /// which of its fields a type may read off a known instance (see
    /// `Checker::opened`): a record's fields that are types, and a trait's
    /// superclasses
    #[serde(default)]
    pub opens: Vec<bool>,
    /// whether it is the zero or the successor of a type of natural numbers
    /// (one made like Std's `Nat`, see `nats`): a value made of these is
    /// shown as the number it counts, `3` and not `S (S (S Z))`
    #[serde(default)]
    pub nat: bool,
    /// whether it is the `Nil` or the `::` of a type of lists (one whose
    /// constructors are those two, as Std's `List`): a value made of these
    /// is shown as a list literal is written, `#[1, 2]`, and not as
    /// `1 :: 2 :: Nil`
    #[serde(default)]
    pub list: bool,
}

/// What is known about a destructor of a codata type: at run time a
/// `cocase`'s method, the `index`th, named `name`; the type parameters it
/// is applied to before the value it observes are erased.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct DtorInfo {
    pub name: String,
    /// the unique of its codata type, and that type's name
    pub data: usize,
    pub data_name: String,
    /// its position among the type's destructors
    pub index: usize,
    /// how many (implicit, erased) type parameters come before the value
    /// it observes
    pub params: usize,
}

/// An elaborated recursive definition.  In Core a recursive definition is a
/// constant ([`Core::Opaque`]) with no binding site, so that unification
/// never unfolds it; this is where its body is kept for whoever wants to
/// *run* the program.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct RecDef {
    /// the unique of its binder, as in `Core::Opaque`
    pub unique: usize,
    pub name: String,
    /// The size of the context it was defined in: `core` may refer to that
    /// many enclosing variables, and every use of the definition sees the
    /// same ones at the same levels.
    pub lvl: Lvl,
    pub core: Rc<Core>,
    /// Whether it is defined inside another definition, in a `let`, rather
    /// than at the top level.  Its level alone cannot say: a definition
    /// inside the top-level one with two parameters before it is at the
    /// level of the top-level definition two after.
    pub local: bool,
    /// Where the variables of the top-level definition it is inside of
    /// start: what is before them are top-level definitions.
    pub from: Lvl,
    /// The type of one that is local, where its package was compiled: it may
    /// mention the variables it is defined under, as `core` does, so it is
    /// none of the package's constants, and whoever links the package is
    /// told of it here.
    pub ty: Option<Rc<Core>>,
}

/// A term's type, and the type it was to have, that could not be unified
/// yet: at `lvl`, for the term at `node`.
#[derive(Clone)]
struct Postponed {
    lvl: Lvl,
    actual: Rc<Value>,
    expected: Rc<Value>,
    node: NodeId,
    /// the variables in scope a signature was generalised over, each with
    /// what an error that shows it is to say
    told: Vec<(Lvl, String)>,
}

/// One name a program can use, for whoever lists or searches them.
#[derive(Clone, Debug)]
pub struct Declared {
    /// where it is declared
    pub node: NodeId,
    pub unique: Option<usize>,
    /// as a program writes it: `double`, `Nat.Z` (a constructor lives under
    /// its type), `Math.double` (a name of a module other than the root)
    pub name: String,
    pub kind: DeclKind,
    /// its type; for a data type or an effect, its kind
    pub ty: Rc<Core>,
}

/// What a [`Declared`] name is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeclKind {
    /// a definition: a function, a value, a type alias, an effect alias
    Value,
    Constructor,
    /// a data type
    Type,
    Effect,
    /// an effect's operation
    Operation,
}

/// A search that took a hint declared ahead (see [`TypeCheckResult::ahead`]).
#[derive(Clone)]
struct HintUse {
    /// a definition of the group being checked
    user: usize,
    hint: usize,
    /// whether the hint was still to be checked
    unchecked: bool,
    /// where the search was made
    node: NodeId,
}

pub struct TypeCheckResult {
    /// The type of the module's trailing expression, if it has one.
    pub body_type: Option<Rc<Core>>,
    /// What compiling the package made, for its dependents, for a build to
    /// keep, and for linking (see [`packages`]).
    pub compiled: Option<packages::CompiledPackage>,
    /// Whether the expression is `main ()`, the module having none of its
    /// own (see [`check_module`]).
    pub ran_main: bool,
    /// Whether the expression was wrapped in its type's `Debug` instance,
    /// `debug e`, to be shown: then what it computes is the text to show, as
    /// it is, though `body_type` is still the type of `e`. A type with no
    /// instance is shown by its constructors, as the runtime's printer
    /// writes them; so are the primitive types and natural numbers, which
    /// that printer writes as their literals are.
    pub answer_debug: bool,
    /// The types of the top-level definitions, in source order.
    /// With the node each is declared at, which says where in the source.
    pub decl_types: Vec<(NodeId, String, Rc<Core>)>,
    /// The elaborated program: the trailing expression under the top-level
    /// (non-recursive) definitions as `let`s.  Its context is the initial
    /// one: the builtins, then the primitives.
    pub program: Option<Rc<Core>>,
    /// The recursive definitions `program` (and each other) refer to.
    pub rec_defs: Vec<RecDef>,
    /// What each metavariable was solved with, as a closed term.
    pub meta_solutions: Vec<Option<Rc<Core>>>,
    /// The declared constructors, by the unique of their names.
    pub ctors: HashMap<usize, CtorInfo>,
    /// The declared destructors of codata types, by the unique of their
    /// names.
    pub dtors: HashMap<usize, DtorInfo>,
    /// The declared effects' operations, by the unique of their names.
    pub ops: HashMap<usize, handlers::OpInfo>,
    /// The uniques of the declared data types, and of the native types.  As
    /// terms they are types, and so are erased.
    pub type_constructors: Vec<usize>,
    /// The natives, by unique: what each is at run time.
    pub natives: HashMap<usize, natives::NativeInfo>,
    /// Side table: node id to type, for every node the checker visited.
    pub node_types: Vec<Option<Rc<Core>>>,
    /// What was chosen where the renamer left a choice: the meaning of each
    /// overloaded name (by the node it is written at), and the record of
    /// each update of one of several records (by the update's node).
    pub choices: HashMap<NodeId, usize>,
    /// The final metacontext, so callers can inspect what was solved.
    pub metas: Vec<MetaEntry>,
    pub errors: Vec<TypeError>,
    /// Every name the program, the prelude and (once linked) the packages it
    /// uses declare, by unique: the package it is in, and its path there
    /// (`Math.double`, `Nat.Z`).
    pub symbols: HashMap<usize, (String, String)>,
    /// The unique of each top-level `let` of `program`, outermost first.
    pub toplevel: Vec<usize>,
    /// Every name the program and the prelude declare, with its type, in
    /// the order they were declared: what the REPL lists and searches.
    pub catalog: Vec<Declared>,
    /// Definitions every back end keeps, used or not (see [`prune`]): none,
    /// unless whoever lowers the program says otherwise.
    pub roots: HashSet<usize>,
    /// The functions C may call (`@export`), each checked to be one, with the
    /// name C calls it by and its type: the package's own, and in a program
    /// those of every package it is linked with.
    pub exports: Vec<(usize, String, Rc<Core>)>,
    /// The package's functions marked `@extract`, with the names their C
    /// has: what `idyllic --extract` makes C of (docs/LOW.md)
    pub extracts: Vec<(usize, String)>,
    /// The top-level definitions whose values compute with no effects,
    /// which a back end may leave out when nothing uses them (see [`prune`])
    pub pure: HashSet<usize>,
    /// Each search that took one of the package's hints, as the definition
    /// it was made in and the hint, if one took a hint before that hint was
    /// checked: a definition and the hint it needs, which the dependency order did not
    /// see, as a search finds what nothing names. Hints are declared by
    /// their signatures before anything is checked, so that what wants one
    /// finds it whatever order they are written in; but what uses a hint
    /// that has not been checked yet cannot be trusted to end, or to run,
    /// as the hint may need it in turn. So when this is not empty the
    /// module is put in order again with these as dependencies (see
    /// `idyllic_scc::scc_module_with`), every hint before what needs it
    /// and a hint and what needs each other in one recursive group, and
    /// checked again: see `idyllic::pipeline`.
    pub ahead: Vec<(usize, usize)>,
    /// Each search that took one of the package's hints, checked by then or
    /// not: where it was made, and the hint. ([`Self::ahead`] says a hint is
    /// needed by every definition checked together with the one it is in.)
    pub hints_taken: Vec<(NodeId, usize)>,
    /// Where the checker put a `delay` (true) or a `force` (false) in, by
    /// the node of the term it is around: what an editor shows, so that
    /// what is put off stays in sight.
    pub thunked: Vec<(NodeId, bool)>,
    /// The grades `[]` that need not have been written, each by the node of
    /// the grade, with whether it is so: the binder has the grade without
    /// it, and every type stays as it is. Empty unless
    /// [`check_module_judged`] was asked.
    pub unneeded_grades: HashMap<NodeId, bool>,
    /// The checker, kept to work out the types of the program's terms
    /// again for whoever lowers it (see [`typer`]).
    pub typer: typer::Typer,
}

/// The type of one of the compiler's own types: `Int : Type`. `Div` is an
/// effect; the rest are types.
pub fn builtin_type(b: Builtin) -> Rc<Core> {
    Rc::new(match b {
        Builtin::Div => Core::LitTy(Builtin::Effect),
        _ => Core::Type(0),
    })
}

/// The type of a primitive operation: it consumes each argument exactly
/// once, so the default (linear) arrow is the right one, `Int -> Int -> Int`.
pub fn prim_type(p: Prim) -> Rc<Core> {
    let (args, ret) = p.signature();
    args.iter().rev().fold(Rc::new(Core::LitTy(ret)), |acc, a| {
        Rc::new(Core::Pi {
            name: "_".into(),
            icit: Icit::Explicit,
            grade: Core::grade(Grade::ONE),
            in_type: Core::grade(Grade::DEFAULT_IN_TYPE),
            dom: Rc::new(Core::LitTy(*a)),
            cod: acc,
        })
    })
}

/// Type check a renamed, SCC-ordered module.  Never fails: every problem
/// becomes a [`TypeError`] and checking continues with an error value
/// standing in for the offending subterm.  `node_count` sizes the type table
/// (it is the length of the renamer's span table).
///
/// With `entry`, a module with a `main` and no expression of its own runs
/// `main ()`, once `main` has been found to be `() -> () ! Eff`.
///
/// The module is checked against the compiled packages it depends on, which
/// come in an order where each follows those it depends on.
pub fn check_module(m: &hir::Module, node_count: usize, entry: bool, deps: &[&packages::CompiledPackage]) -> TypeCheckResult {
    check_module_placed(m, node_count, entry, deps, None)
}

/// [`check_module`], for an editor or a linter: also saying which grades
/// `[]` need not have been written ([`TypeCheckResult::unneeded_grades`]).
/// Each definition with one is checked again without it.
pub fn check_module_judged(m: &hir::Module, node_count: usize, entry: bool, deps: &[&packages::CompiledPackage]) -> TypeCheckResult {
    check_module_as(m, node_count, entry, deps, None, true)
}

/// Where a program to be debugged was written: the span of each node, and
/// the files the spans are in, each with the range of the address space
/// that is its. A node in a file with none (the prelude's) has no place.
#[derive(Clone, Debug, Default)]
pub struct Places {
    pub spans: hir::SpanTable,
    /// each file, with where it starts and ends among the spans
    pub files: Vec<(usize, usize, Rc<core::SourceFile>)>,
}

impl Places {
    /// Where the node `id` was written, if in a file that has a place.
    pub fn place(&self, id: hir::NodeId) -> Option<Rc<core::Place>> {
        let span = self.spans.get(id)?;
        let (base, _, file) = self.files.iter().find(|(start, end, _)| *start <= span.start && span.end <= *end)?;
        let start = u32::try_from(span.start - base).ok()?;
        let end = u32::try_from(span.end - base).ok()?;
        (start < end).then(|| Rc::new(core::Place { file: file.clone(), start, end, call: false }))
    }
}

/// [`check_module`], putting positions in the program where a debugger
/// stops, if `places` says where it was written (see [`core::Note::At`]).
pub fn check_module_placed(
    m: &hir::Module,
    node_count: usize,
    entry: bool,
    deps: &[&packages::CompiledPackage],
    places: Option<Rc<Places>>,
) -> TypeCheckResult {
    check_module_as(m, node_count, entry, deps, places, false)
}

fn check_module_as(
    m: &hir::Module,
    node_count: usize,
    entry: bool,
    deps: &[&packages::CompiledPackage],
    places: Option<Rc<Places>>,
    judge: bool,
) -> TypeCheckResult {
    // the types of what is checked, and of the answer, are printed as the
    // root module reads them (a group of another mode says so as it goes)
    core::print_linear(m.linear_body);
    let mut tc = Checker {
        metas: persistent::PVec::new(),
        node_types: std::iter::repeat_n(None, node_count).collect(),
        errors: Vec::new(),
        holes: Vec::new(),
        goals: Vec::new(),
        local_from: 0,
        rec_defs: Vec::new().into(),
        rec_index: Default::default(),
        recursions: Default::default(),
        definitions: Default::default(),
        judged: Default::default(),
        work: Default::default(),
        around: HashMap::new().into(),
        families: HashMap::new().into(),
        inner: persistent::PMap::new(),
        next_unique: m.uniques.1,
        ctors: HashMap::new().into(),
        dtors: HashMap::new().into(),
        codatas: HashMap::new().into(),
        datas: HashMap::new().into(),
        positive_params: HashMap::new().into(),
        covariant_params: HashMap::new().into(),
        natives: HashMap::new(),
        terminating: m.terminating.difference(&m.judged).copied().collect(),
        linear: false,
        constants: HashMap::new().into(),
        linear_datas: HashMap::new(),
        linear_wants: Vec::new(),
        row_wants: Vec::new(),
        given_before: HashMap::new(),
        last_given: None,
        next_key: usize::MAX,
        transparent: HashMap::new().into(),
        unfoldings: 0,
        effects: HashMap::new(),
        ops: HashMap::new().into(),
        seqs: HashMap::new(),
        prelude: m.prelude.clone().into(),
        globals: HashMap::new().into(),
        lets: 0,
        postponed: Vec::new(),
        closed: 0,
        settled: std::cell::Cell::new(0),
        nested: Vec::new(),
        div_parts: (HashMap::new(), Vec::new()),
        rec_closed: 0,
        main: m.main,
        undecided: Vec::new(),
        opened: Vec::new(),
        prunes: Default::default(),
        inferred: HashMap::new(),
        joins: Vec::new(),
        infer_spine: 0,
        places,
        in_head: false,
        spine_lams: HashMap::new(),
        one_shot: Default::default(),
        once_ok: false,
        accept_once: false,
        given_once: false,
        arg_once: false,
        once_here: false,
        once_charged: HashSet::new(),
        overloads: m.overloads.clone(),
        forced: HashMap::new(),
        update_choice: HashMap::new(),
        thunked: HashMap::new(),
        pattern_choice: HashMap::new(),
        deferred: Vec::new(),
        settled_overloads: 0,
        chosen: HashMap::new().into(),
        placeholders: HashSet::new(),
        overload_names: HashMap::new(),
        written_as: HashMap::new().into(),
        origin: HashMap::new().into(),
        homes: HashMap::new().into(),
        paths: HashMap::new().into(),
        kin: deps.iter().filter(|p| p.name == m.package).map(|p| p.uniques.clone()).collect(),
        hints: m.hints.clone(),
        hint_names: HashMap::new().into(),
        match_patterns: m.match_patterns.clone(),
        hint_heads: Default::default(),
        deferred_autos: Vec::new(),
        ahead: HashMap::new(),
        top_group: Vec::new(),
        ahead_uses: Vec::new(),
        autos_waiting: Default::default(),
        literals_waiting: Default::default(),
        deferred_literals: Vec::new(),
        traits: m.datas.iter().filter(|d| d.is_trait).filter_map(|d| d.name.unique).collect(),
        supers: m.supers.clone(),
        methods: m.methods.clone(),
        instance_fields: HashMap::new().into(),
        quantified: Vec::new(),
        generalised: HashMap::new(),
        opening: Default::default(),
        delayed: Default::default(),
        naming: Default::default(),
        large: HashMap::new(),
        nat_roles: Default::default(),
        nat_plus: Default::default(),
        counted: Default::default(),
        auto_given: false,
        unwritten: judge.then(unwritten::Unwritten::default),
    };
    for b in m.groups.iter().flat_map(hir::BindGroup::binds) {
        if let Some(u) = b.name.unique.filter(|u| m.hints.contains(u)) {
            let name = match m.qualifiers.get(&u) {
                Some(q) => format!("{q}.{}", b.name.text),
                None => b.name.text.clone(),
            };
            tc.hint_names.insert(u, name);
        }
    }
    for p in deps {
        tc.hints.extend(p.hints.iter().copied());
        tc.traits.extend(p.traits.iter().copied());
        tc.instance_fields.extend(p.instance_fields.iter().cloned());
        for (u, package, path) in &p.symbols {
            if p.hints.contains(u) {
                tc.hint_names.insert(*u, format!("{path}, from `{package}`"));
            }
        }
    }
    // (a package is known by its name and version: `Shapes@0.1.0`)
    let this = match &m.version {
        Some(v) => format!("`{}@{v}`", m.package),
        None => format!("`{}`", m.package),
    };
    let in_prelude: HashSet<usize> = m.prelude.values().copied().collect();
    for d in &m.datas {
        for u in std::iter::once(&d.name).chain(d.ctors.iter().map(|c| &c.name)).filter_map(|x| x.unique) {
            let home = if in_prelude.contains(&u) { "the prelude".to_string() } else { this.clone() };
            tc.homes.insert(u, home);
        }
        if let Some(u) = d.name.unique {
            let path = m.qualifiers.get(&u).map_or_else(|| d.name.text.clone(), |q| format!("{q}.{}", d.name.text));
            tc.paths.insert(u, format!("{}.{path}", m.package));
        }
    }
    for p in deps {
        for (u, package, path) in &p.symbols {
            // (a path is written with no version: `Shapes@0.1.0` is `Shapes`)
            let last = path.rsplit('.').next().unwrap_or(path);
            if last.starts_with(char::is_uppercase) {
                let name = package.split('@').next().unwrap_or(package);
                tc.paths.insert(*u, format!("{name}.{path}"));
            }
            let home = if in_prelude.contains(u) { "the prelude".to_string() } else { format!("`{package}`") };
            tc.homes.insert(*u, home);
        }
    }
    if !m.overloads.is_empty() {
        tc.name_meanings(m, deps);
    }
    tc.work.begin();
    let ctx = Ctx::initial(&tc);
    // (the prelude's definitions with a slot, in order, which their code
    // names by it: see `prelude_lets`)
    let prelude_slots: Vec<(usize, String)> = (m.groups.iter())
        .filter_map(|g| match g {
            hir::BindGroup::NonRec(b) => b.name.unique.filter(|u| in_prelude.contains(u)).map(|u| (u, b.name.text.clone())),
            _ => None,
        })
        .collect();
    tc.recursions = Rc::new(deps.iter().map(|p| judging::Recursions::of(p, &ctx, &prelude_slots)).collect());
    let ctx = tc.import(&ctx, deps);
    // native types first, which the data types and effects may mention; and
    // native operations once those are known, as their types may mention them
    // (only Std declares any: what a native is, its type included, is
    // taken at its word. What reads packages lets nothing but
    // Std be called Std: `idyllic::stdlib::named`)
    let trusted = |_: &&hir::NativeDecl| m.package == "Std";
    let (natives, foreign): (Vec<&hir::NativeDecl>, Vec<_>) = m.natives.iter().partition(trusted);
    let ctx = tc.declare_natives(&ctx, &natives, true);
    let ctx = tc.foreign_natives(&ctx, &foreign);
    let ctx = tc.declare_effects(&ctx, &m.effects);
    // the data types that mention no definition (see the SCC pass); the
    // rest once what they mention is
    let after = |i: usize| m.data_after.get(i).copied().unwrap_or(0);
    let first = (0..m.datas.len()).take_while(|&i| after(i) == 0).count();
    let (ctx, shapes) = tc.declare_datas(&ctx, &m.datas[..first]);
    let ctx = tc.declare_ops(&ctx, &m.effects);
    // (a data type may mention an effect, whose operations mention it)
    let effects = tc.effect_shapes(&ctx, &m.effects);
    tc.check_positivity(&shapes.into_iter().chain(effects).collect::<Vec<_>>());
    let ctx = tc.declare_natives(&ctx, &natives, false);
    // the package's hints, by their signatures, for a search to find
    // whatever order they are checked in (see `TypeCheckResult::ahead`)
    tc.finish_work();
    let ctx = tc.declare_hints_ahead(&ctx, m);
    tc.forget_met();
    // Top-level definitions are closed, so whatever they and the entry
    // expression use is only ever a definition or a primitive: there is no
    // binder left to hold the final usage to account.
    let (mut ctx, mut owed, mut lets) = (ctx, Vec::new(), Vec::new());
    let (mut g, mut d) = (0, first);
    while g < m.groups.len() || d < m.datas.len() {
        let upto = if d < m.datas.len() { after(d).min(m.groups.len()) } else { m.groups.len() };
        let (next, o, l) = tc.enter_groups(&ctx, &m.groups[g..upto.max(g)]);
        ctx = next;
        owed.extend(o);
        lets.extend(l);
        g = upto.max(g);
        let stop = (d..m.datas.len()).take_while(|&i| after(i) <= g).count();
        if stop > 0 {
            let (next, shapes) = tc.declare_datas(&ctx, &m.datas[d..d + stop]);
            ctx = next;
            tc.check_positivity(&shapes);
            d += stop;
        } else if g >= m.groups.len() {
            // (data types the groups do not reach, declared last)
            let (next, shapes) = tc.declare_datas(&ctx, &m.datas[d..]);
            ctx = next;
            tc.check_positivity(&shapes);
            d = m.datas.len();
        }
    }
    let ctx = ctx;
    tc.finish_work();
    // What is left over at the top is run there, where the runtime handles
    // the effects in the prelude's `Eff`, and nothing else.
    let world = tc.world(&ctx);
    for (group, pending) in m.groups.iter().zip(&owed) {
        if let (hir::BindGroup::NonRec(b), elab::Pending::NonRec { rhs, .. }) = (group, pending) {
            tc.work_on_again(b.id, work::called(&b.name.text));
            tc.unhandled(&ctx, b.rhs.id, rhs, &world);
        }
    }
    let main = m.groups.iter().flat_map(hir::BindGroup::binds).find(|b| b.name.unique.is_some() && b.name.unique == m.main);
    let main_fits = main.map(|b| tc.check_main(&ctx, b, world.clone()));
    // what C may call, which are used whatever else is: the package's own,
    // and, in a program, every package's it is linked with (a library of
    // bindings exports what its users' plugins are called through)
    let own_exports = tc.check_exports(&ctx, m, world.clone());
    let exports: Vec<(usize, String, Rc<Core>)> = own_exports
        .iter()
        .cloned()
        .chain(deps.iter().filter(|_| entry).flat_map(|p| p.exports.iter().cloned()))
        .collect();
    // what the program uses of its top-level definitions: its expression's
    // uses, or `main`, used once
    let mut uses: Option<Usage> = main.map(|b| b.name.unique.map_or_else(Usage::none, Usage::var));
    let mut answer_debug = false;
    let body = match (&m.body, main.zip(main_fits)) {
        (Some(body), _) => {
            tc.work_on(body.id, "the program's expression");
            // in the root module's mode
            tc.linear = m.linear_body;
            let mark = tc.rec_defs.len();
            let (core, ty, usage) = tc.checked_again(|tc| {
                let checked = tc.infer(&ctx, body);
                tc.settle_deferred();
                checked
            });
            uses = Some(usage.clone());
            // shown as its `Debug` instance writes it, where it has one
            // (see [`TypeCheckResult::answer_debug`]): the entry's, and one
            // shown though it is not the entry, as the REPL's and a
            // notebook's entries are (`hir::Module::shown`)
            let core = match (entry || m.shown) && !m.testing && shown_by_debug(&tc, &ty) {
                true => match tc.debugged(&ctx, body.id, &core, &ty) {
                    Some(called) => {
                        answer_debug = true;
                        called
                    }
                    None => core,
                },
                false => core,
            };
            let core = tc.resolve(&core, ctx.lvl);
            tc.resolve_rec_defs(mark);
            let core = tc.specialize(&ctx, &core, ctx.lvl);
            tc.specialize_rec_defs(&ctx, mark);
            // (a `main` that is wrong has said so already)
            if main_fits != Some(false) {
                tc.unhandled(&ctx, body.id, &usage, &world);
            }
            // (its type shown with what is not known of it as unknown)
            tc.settle_definition();
            let ty = tc.quote(ctx.lvl, ty);
            tc.close_definition(&ctx, &[], &[]);
            tc.finish_work();
            Some((core, ty))
        }
        // `main ()`
        (None, Some((main, true))) if entry => ctx.lookup(&main.name).map(|(f, _, _)| {
            let call = Rc::new(Core::App(f, Rc::new(Core::Lit(idyllic_ast::Lit::Unit))));
            (call, Rc::new(Core::LitTy(Builtin::Unit)))
        }),
        // a library of what C may call, and nothing of its own to run
        (None, _) if entry && (!exports.is_empty() || m.extracting) => Some((Rc::new(Core::Lit(idyllic_ast::Lit::Unit)), Rc::new(Core::LitTy(Builtin::Unit)))),
        (None, _) => None,
    };
    let mut uses = match (uses, exports.is_empty()) {
        (uses, true) => uses,
        (uses, false) => Some(own_exports.iter().fold(uses.unwrap_or_else(Usage::none), |u, (x, _, _)| u + Usage::var(*x))),
    };
    // `idyll test`: the tests, in place of the expression or `main`
    let body = if m.testing && entry {
        uses = Some(m.tests.iter().fold(Usage::none(), |u, t| u + Usage::var(*t)));
        tc.tests_program(&ctx, m, deps, world.clone()).map(|c| (c, Rc::new(Core::LitTy(Builtin::Unit))))
    } else {
        body
    };
    // what the program exports to C: nothing, from `idyll test`'s, which is
    // run as a program, not built as a library of what its packages export
    // (a package of tests that depends on bindings, as a game's scripts on
    // Mira's, would run none of them)
    let exported = if m.testing && entry { Vec::new() } else { exports };
    tc.judge_declared(m.linear_body);
    let ran_main = m.body.is_none() && body.is_some();
    let program = body.as_ref().map(|(core, _)| Checker::wrap_lets(core.clone(), lets.clone()));
    let body_type = body.as_ref().map(|(_, ty)| ty.clone());
    // instances of traits: where they live, and that no two overlap
    tc.check_instances(&ctx, m);
    tc.linear_top_level(&ctx, &m.groups, &owed, uses);
    tc.close_definition(&ctx, &[], &[]);
    // what the program declares: data types with their constructors, and
    // definitions (data types are renamed first, so for the order they were
    // written in, ask the span table)
    // (a constructor is reported under its type, where it lives, and a name
    // of a module other than the root under that module)
    let mut declared: Vec<(NodeId, String, Option<usize>, DeclKind)> = Vec::new();
    let qualified = |x: &hir::Ident| match x.unique.and_then(|u| m.qualifiers.get(&u)) {
        Some(q) => format!("{q}.{}", x.text),
        None => x.text.clone(),
    };
    // every name the program declares, by unique, with the package it is in
    // and its path there, for the symbols a back end names things by:
    // `Math.double`, `Nat.Z`. What the prelude gives is `Prelude`'s, by the
    // name every program has it by (`List.Nil`, `Console.putStr`), whichever
    // module of Std defines it: the runtimes and the lowering know it so.
    let mut symbols: HashMap<usize, (String, String)> = HashMap::new();
    {
        let given = |x: &hir::Ident| m.package == "Std" && x.unique.is_some_and(|u| in_prelude.contains(&u));
        // a package with a version is known by both: `Util@0.1.0`
        let this = match &m.version {
            Some(v) => format!("{}@{v}", m.package),
            None => m.package.clone(),
        };
        // `x`, or what is in it: a type's constructor, an effect's operation
        let mut add = |x: &hir::Ident, inner: Option<&hir::Ident>| {
            let Some(u) = inner.unwrap_or(x).unique else { return };
            let (package, home) = if given(x) { ("Prelude".to_string(), x.text.clone()) } else { (this.clone(), qualified(x)) };
            symbols.insert(u, (package, inner.map_or(home.clone(), |i| format!("{home}.{}", i.text))));
        };
        for d in &m.datas {
            add(&d.name, None);
            for c in &d.ctors {
                add(&d.name, Some(&c.name));
            }
        }
        for e in &m.effects {
            add(&e.name, None);
            for op in &e.ops {
                add(&e.name, Some(&op.name));
            }
        }
        for b in m.groups.iter().flat_map(hir::BindGroup::binds) {
            add(&b.name, None);
        }
    }
    // an instance with no name is called after what it is an instance of (its
    // own is only to tell it from the module's others: see `idyllic_parser`)
    let path = |u: usize| {
        let own = symbols.get(&u).map(|(package, path)| (package, path));
        let (package, path) = own.or_else(|| deps.iter().find_map(|p| p.symbols.iter().find(|(v, ..)| *v == u)).map(|(_, package, path)| (package, path)))?;
        Some(format!("{package}/{path}"))
    };
    let instances: HashMap<usize, String> = m
        .groups
        .iter()
        .flat_map(hir::BindGroup::binds)
        .filter(|b| b.name.text.starts_with("#instance@"))
        .filter_map(|b| {
            let ty = tc.without_around(tc.node_types.get(b.id.0)?.as_ref()?);
            let text = instance_names::name(&ty, &path);
            Some((b.name.unique?, qualified(&hir::Ident { unique: b.name.unique, text })))
        })
        .collect();
    for (u, name) in &instances {
        symbols.entry(*u).and_modify(|(_, path)| path.clone_from(name));
    }
    let named = |id: NodeId, x: &hir::Ident, kind| (id, qualified(x), x.unique, kind);
    for d in &m.datas {
        declared.push(named(d.id, &d.name, DeclKind::Type));
        let ctor = |c: &hir::CtorDecl| {
            (c.id, format!("{}.{}", qualified(&d.name), c.name.text), c.name.unique, DeclKind::Constructor)
        };
        declared.extend(d.ctors.iter().map(ctor));
    }
    for e in &m.effects {
        declared.push(named(e.id, &e.name, DeclKind::Effect));
        declared.extend(e.ops.iter().map(|op| named(op.id, &op.name, DeclKind::Operation)));
    }
    declared.extend(m.groups.iter().flat_map(hir::BindGroup::binds).map(|b| {
        let instance = b.name.unique.and_then(|u| instances.get(&u));
        (b.id, instance.cloned().unwrap_or_else(|| qualified(&b.name)), b.name.unique, DeclKind::Value)
    }));
    declared.sort_by_key(|(id, ..)| *id);
    let catalog: Vec<Declared> = declared
        .iter()
        .filter_map(|(id, name, unique, kind)| {
            let ty = tc.without_around(tc.node_types.get(id.0)?.as_ref()?);
            Some(Declared { node: *id, unique: *unique, name: name.clone(), kind: *kind, ty })
        })
        .collect();
    // the unique of each top-level `let` of the program, in order
    let toplevel: Vec<usize> = m
        .groups
        .iter()
        .zip(&lets)
        .filter(|(_, w)| w.is_some())
        .filter_map(|(g, _)| match g {
            hir::BindGroup::NonRec(b) => b.name.unique,
            hir::BindGroup::Rec(_) => None,
        })
        .collect();
    // (those a definition, not a computation with effects, binds)
    let pure: HashSet<usize> = toplevel
        .iter()
        .copied()
        .filter(|u| matches!(ctx.names.get(u), Some(Entry::Local(level)) if ctx.binders[*level].info == BinderInfo::Defined))
        .collect();
    let decl_types = catalog.iter().map(|d| (d.node, d.name.clone(), d.ty.clone())).collect();
    let meta_solutions: Vec<Option<Rc<Core>>> = tc
        .metas
        .iter()
        .enumerate()
        .map(|(i, e)| match e {
            // metas are closed, so their solutions make sense in any context
            // (see [`Checker::solution`]); but for an overloaded name's placeholders, which were written
            // over (see [`overloads`])
            MetaEntry::Solved(_, _) if tc.placeholders.contains(&i) => None,
            MetaEntry::Solved(v, info) => {
                tc.work_on_again(info.node, "this");
                Some(tc.solution(v, info))
            }
            MetaEntry::Unsolved(_) => None,
        })
        .collect();
    let mut rec_defs = std::mem::take(&mut tc.rec_defs).into_inner();
    let mut compiled = tc.compile_package(m, &ctx, &lets, body, &rec_defs, meta_solutions.clone());
    // (what is left of it is to run, or to show: see [`around`])
    rec_defs.iter_mut().for_each(|d| d.core = tc.without_around(&d.core));
    let program = program.map(|p| tc.without_around(&p));
    let body_type = body_type.map(|ty| tc.without_around(&ty));
    let meta_solutions = meta_solutions.iter().map(|c| c.as_ref().map(|c| tc.without_around(c))).collect();
    compiled.exports = own_exports.clone();
    compiled.main = ran_main;
    compiled.answer_debug = answer_debug;
    compiled.testing = m.testing && entry;
    compiled.symbols = symbols
        .iter()
        .filter(|(u, _)| (m.uniques.0..m.uniques.1).contains(*u))
        .map(|(u, (p, path))| (*u, p.clone(), path.clone()))
        .collect();
    compiled.symbols.sort();
    let compiled = Some(compiled);
    let type_constructors = tc
        .datas
        .keys()
        .chain(tc.codatas.keys())
        .copied()
        .chain(tc.natives.iter().filter(|(_, n)| n.native.is_type()).map(|(u, _)| *u))
        .collect();
    let natives = tc.natives.clone();
    let ctors = (*tc.ctors).clone();
    let dtors = (*tc.dtors).clone();
    let ops = (*tc.ops).clone();
    let node_types = tc.node_types.iter().map(|ty| ty.as_ref().map(|ty| tc.without_around(ty))).collect();
    let choices = tc.forced.iter().chain(&tc.update_choice).map(|(&n, &u)| (n, u)).collect();
    let metas = tc.metas.iter().cloned().collect();
    tc.finish_work();
    let mut errors = std::mem::take(&mut tc.errors);
    for e in &mut errors {
        if let TypeErrorKind::Mismatch { expected, actual } = &mut e.kind {
            *expected = tc.solved_in(expected);
            *actual = tc.solved_in(actual);
        }
        tc.show_as_written(&mut e.kind);
    }
    let ahead = match tc.ahead_uses.iter().any(|u| u.unchecked) {
        true => tc.ahead_uses.iter().map(|u| (u.user, u.hint)).collect(),
        false => Vec::new(),
    };
    let hints_taken = tc.ahead_uses.iter().map(|u| (u.node, u.hint)).collect();
    let mut thunked: Vec<(NodeId, bool)> = tc.thunked.iter().map(|(&n, &d)| (n, d)).collect();
    thunked.sort_unstable_by_key(|(n, _)| n.0);
    TypeCheckResult {
        body_type,
        compiled,
        ran_main,
        answer_debug,
        decl_types,
        program,
        rec_defs,
        meta_solutions,
        ctors,
        dtors,
        ops,
        type_constructors,
        natives,
        node_types,
        choices,
        metas,
        errors,
        symbols,
        toplevel,
        roots: exported.iter().map(|(u, _, _)| *u).collect(),
        exports: exported,
        extracts: m.extracts.clone(),
        pure,
        catalog,
        ahead,
        hints_taken,
        thunked,
        unneeded_grades: tc.unwritten.take().map(|u| u.judged).unwrap_or_default(),
        typer: {
            tc.work.stop();
            typer::Typer::new(tc)
        },
    }
}

impl Checker {
    /// A type an error shows, with what its metas came to since it was
    /// reported: a number literal's type, say, which is known only once its
    /// definition is done (see [`literals`]). A meta whose answer mentions
    /// a variable is left as it is.
    fn solved_in(&self, ty: &Rc<Core>) -> Rc<Core> {
        ty.rewrite(0, &|c, _| match c {
            Core::Meta(m) => match &self.metas[*m] {
                MetaEntry::Solved(v, info) => {
                    let answer = self.solution(v, info);
                    let open = std::cell::Cell::new(false);
                    answer.rewrite(0, &|c, d| {
                        if matches!(c, Core::Var(i, _) if *i >= d) {
                            open.set(true);
                        }
                        None
                    });
                    // (nor one that came to nothing, which is as unknown as
                    // it was)
                    (!open.get() && !matches!(*answer, Core::Error)).then(|| self.solved_in(&answer))
                }
                _ => None,
            },
            _ => None,
        })
    }

    fn error(&mut self, node: NodeId, kind: TypeErrorKind) {
        self.note_error();
        let notes = self.homes_of(&kind);
        self.errors.push(TypeError { node, kind, notes });
    }

    /// For an error that shows two types: each name in them that stands for
    /// two different types, and where each is from.
    fn homes_of(&self, kind: &TypeErrorKind) -> Vec<String> {
        let (a, b) = match kind {
            TypeErrorKind::Mismatch { expected, actual } => (expected, actual),
            TypeErrorKind::BinderMismatch { expected, given } => (expected, given),
            _ => return Vec::new(),
        };
        let (ours, theirs) = (core::opaques(a), core::opaques(b));
        let mut notes = Vec::new();
        for (u, name) in &ours {
            for (v, other) in &theirs {
                if name == other && u != v && !notes.iter().any(|n: &String| n.starts_with(&format!("`{name}` "))) {
                    let home = |u: &usize| self.homes.get(u).cloned().unwrap_or_else(|| "somewhere else".into());
                    let (expected, this) = (home(u), home(v));
                    // (two of one package's: the module says which is which)
                    let paths = (expected == this).then(|| self.paths.get(u).zip(self.paths.get(v))).flatten();
                    notes.push(match paths {
                        Some((expected, this)) => format!("`{name}` is two types here: the one expected is `{expected}`, this one `{this}`"),
                        None => format!("`{name}` is two types here: the one expected is from {expected}, this one from {this}"),
                    });
                }
            }
        }
        notes
    }

    fn record(&mut self, node: NodeId, ty: Rc<Core>) {
        if let Some(slot) = self.node_types.get_mut(node.0) {
            *slot = Some(ty);
        }
    }

    /// The effects the runtime handles, at the top of a program: the
    /// prelude's `Eff` (whatever the program means by `Eff`), or failing
    /// that, `Div`.
    fn world(&mut self, ctx: &Ctx) -> Rc<Value> {
        let eff = self.prelude.get("Eff").map(|&u| hir::Ident { unique: Some(u), text: "Eff".into() });
        match eff.and_then(|x| ctx.lookup(&x)) {
            Some((core, _, _)) => self.eval(&ctx.env, &core),
            None => self.row(std::iter::once(Rc::new(Value::LitTy(Builtin::Div)))),
        }
    }

    /// Report the effects in `usage` that nothing will handle: all but the
    /// `world`'s.
    fn unhandled(&mut self, ctx: &Ctx, node: NodeId, usage: &Usage, world: &Rc<Value>) {
        let Some(effects) = self.effects_of(usage) else { return };
        let parts = self.row_parts(&effects);
        let handled = self.row_parts(world);
        // a row variable nothing has said anything about, at the top, where
        // nothing more will: no more effects (an effect-polymorphic function
        // given one with none, say)
        let open: Vec<Rc<Value>> =
            parts.tails.iter().filter(|(_, v)| matches!(*self.force(v.clone()), Value::Flex(..))).map(|(_, v)| v.clone()).collect();
        for tail in open {
            let none = value::empty_row();
            self.unify(ctx.lvl, tail, none);
        }
        // (a part of Std that an editor reads without `Eff` does not know
        // what the runtime handles, but for its being the prelude's)
        let unsaid = |v: &Rc<Value>| {
            let the_preludes = |u: &usize| self.prelude.values().any(|p| p == u);
            !self.prelude.contains_key("Eff") && matches!(&*self.force(v.clone()), Value::Opaque(head, ..) if the_preludes(head))
        };
        let parts = self.row_parts(&effects);
        let left: Vec<Rc<Value>> = parts
            .labels
            .iter()
            .filter(|(k, v)| !handled.labels.iter().any(|(k2, _)| k2 == k) && !unsaid(v))
            .chain(&parts.tails)
            .map(|(_, v)| v.clone())
            .collect();
        // (an effect that is an error has been reported already)
        if left.iter().any(|v| matches!(*self.force(v.clone()), Value::Error)) {
            return;
        }
        if !left.is_empty() {
            let row = self.row(left.into_iter());
            let row = self.quote(ctx.lvl, row);
            self.error(node, TypeErrorKind::UnhandledEffects(row));
        }
    }

    /// `main : () -> () ! e`, where the runtime handles every effect in
    /// `e`: it is what running the program runs.  Whether it is.
    fn check_main(&mut self, ctx: &Ctx, main: &hir::Bind, world: Rc<Value>) -> bool {
        let Some((_, ty, _)) = ctx.lookup(&main.name) else { return false };
        let unit = || Rc::new(Value::LitTy(Builtin::Unit));
        let fits = match &*self.force(ty.clone()) {
            Value::Pi { name, icit: Icit::Explicit, dom, cod, .. } => {
                let (result, effects) = self.split_comp(self.apply(cod, vvar(ctx.lvl, name.clone())));
                self.unify(ctx.lvl, dom.clone(), unit())
                    && self.unify(ctx.lvl + 1, result, unit())
                    && self.effects_fit(ctx.lvl + 1, effects, world)
            }
            Value::Error => true,
            _ => false,
        };
        if !fits {
            let ty = self.quote(ctx.lvl, ty);
            self.error(main.id, TypeErrorKind::MainType(ty));
        }
        fits
    }

    fn fresh_key(&mut self) -> usize {
        self.next_key -= 1;
        self.next_key
    }

    /// Solve the metavariable `m` as `value`: what waited on it is to be
    /// looked at again.
    fn set_solved(&mut self, m: MetaVar, value: Rc<Value>, info: MetaInfo) {
        self.metas[m] = MetaEntry::Solved(value, info);
        self.autos_waiting.woken(m);
        self.literals_waiting.woken(m);
    }

    fn new_meta(&mut self, node: NodeId, origin: MetaOrigin, ty: Option<MetaTy>, spine: Rc<[Lvl]>) -> MetaVar {
        self.metas.push_back(MetaEntry::Unsolved(MetaInfo { node, origin, ty, spine }));
        self.metas.len() - 1
    }

    /// The variables a metavariable was applied to where it was made.
    fn spine_of(&self, m: MetaVar) -> Rc<[Lvl]> {
        let (MetaEntry::Unsolved(info) | MetaEntry::Solved(_, info)) = &self.metas[m];
        info.spine.clone()
    }

    /// A metavariable's solution as a closed term: a function of the
    /// variables it was applied to where it was made.
    ///
    /// It may hold a placeholder that had no answer yet when it was solved:
    /// `K a ?d`, an associated type, of an instance still to be searched
    /// for. A placeholder's answer is said in the context it was made in
    /// (`d`, the parameter), so the solution is applied to those variables
    /// again, read there, and made a function of them once more.
    fn solution(&self, v: &Rc<Value>, info: &MetaInfo) -> Rc<Core> {
        // (deeper than any context: a variable below it is one of a context)
        const DEEP: Lvl = 1 << 30;
        let (mut names, mut body) = (Vec::new(), v.clone());
        for k in info.spine.iter() {
            let Value::Lam(x, b) = &*self.force(body.clone()) else { break };
            body = self.apply(b, Rc::new(Value::Rigid(*k, x.clone(), Vec::new())));
            names.push(x.clone());
        }
        let params = &info.spine[..names.len()];
        let read = self.quote(DEEP, body).rewrite(0, &|c, d| match c {
            Core::Var(i, x) if *i >= d => {
                let level = DEEP - 1 - (i - d);
                Some(match params.iter().rposition(|k| *k == level) {
                    Some(p) => Rc::new(Core::Var(d + params.len() - 1 - p, x.clone())),
                    None => Rc::new(Core::Error),
                })
            }
            _ => None,
        });
        names.into_iter().rev().fold(read, |acc, x| Rc::new(Core::Lam(x, acc)))
    }

    /// Report every goal, `?name`, with its type and context: an error, so
    /// that nothing is built with one, but a warning where work on it is in
    /// progress (see [`keeping_goals`]).
    fn report_goals(&mut self) {
        for g in std::mem::take(&mut self.goals) {
            let ty = self.quote(g.lvl, g.ty);
            let context = g
                .context
                .into_iter()
                .map(|(x, t, grade, lvl)| {
                    let t = self.quote(lvl, t);
                    let grade = grade.map(|v| self.quote(lvl, v));
                    (x, t, grade)
                })
                .collect();
            self.error(g.node, TypeErrorKind::Goal { name: g.name, ty, context });
        }
    }

    /// Report every `_` in the source.  Run at the very end, so a hole that
    /// unification filled in reports the term it was filled with rather than
    /// just its type.
    fn report_holes(&mut self) {
        for h in std::mem::take(&mut self.holes) {
            let ty = self.quote(h.lvl, h.ty);
            let v = self.force(h.value);
            let kind = match &*v {
                Value::Flex(..) => TypeErrorKind::HoleUnsolved(ty),
                _ => TypeErrorKind::HoleSolved { ty, solution: self.quote(h.lvl, v.clone()) },
            };
            self.error(h.node, kind);
        }
    }

    /// A row variable nothing ever constrained stands for no more effects:
    /// there is nothing else it could be found to be.  Solved so, rather
    /// than reported unsolved.
    /// Close the row variables made to keep rows open (see
    /// [`Checker::sibling`]) that nothing filled: a definition's effects are
    /// then what it was found to do, and no more.
    fn close_opened(&mut self) {
        for (m, n) in std::mem::take(&mut self.opened) {
            self.close_meta(m, n);
        }
    }

    /// `m`, a row of `n` variables, solved as the empty one if it is still to
    /// be found.
    fn close_meta(&mut self, m: MetaVar, n: usize) {
        let MetaEntry::Unsolved(info) = &self.metas[m] else { return };
        let info = info.clone();
        let none = (0..n).fold(Rc::new(Core::Row(Vec::new(), Vec::new())), |body, _| Rc::new(Core::Lam("_".into(), body)));
        let solution = self.eval(&Default::default(), &none);
        self.set_solved(m, solution, info);
    }

    fn close_rows(&mut self) {
        for m in self.closed..self.metas.len() {
            self.close_row(m);
        }
    }

    /// `m`, if it is a row still to be found, solved as the empty one.
    /// Whether it was.
    fn close_row(&mut self, m: MetaVar) -> bool {
        let MetaEntry::Unsolved(info) = &self.metas[m] else { return false };
        let Some(mt) = &info.ty else { return false };
        if self.row_kind(&mt.ty).is_none() {
            return false;
        }
        let n = mt.spine.len();
        self.close_meta(m, n);
        true
    }

    /// Anything unification never pinned down is a genuine gap in the
    /// program, reported where it is and then an error.  Holes report
    /// themselves, so nothing is said of them here; and nor is it of what a
    /// signature was found not to say, which a use of what it is the
    /// signature of then says nothing of either.
    fn report_unsolved_metas(&mut self) {
        let unsaid: HashSet<String> = self
            .errors
            .iter()
            .filter_map(|e| match &e.kind {
                TypeErrorKind::SignatureLeavesOut { what, .. } => what.clone(),
                _ => None,
            })
            .collect();
        for m in self.closed..self.metas.len() {
            let MetaEntry::Unsolved(info) = &self.metas[m] else { continue };
            let info = info.clone();
            if let MetaOrigin::Inferred(desc) = &info.origin {
                if !unsaid.contains(desc) {
                    self.error(info.node, TypeErrorKind::UnsolvedMeta(desc.clone()));
                }
            }
            self.set_solved(m, Rc::new(Value::Error), info);
        }
    }
}

/// The values a sized integer type has, `-128 to 127`.
fn number_range(ty: &str) -> String {
    match idyllic_builtins::Width::ALL.into_iter().find(|w| w.name() == ty) {
        Some(w) => format!("{} to {}", w.value(if w.signed() { 1 << (w.bits() - 1) } else { 0 }), w.value(if w.signed() { (1u64 << (w.bits() - 1)) - 1 } else { u64::MAX })),
        None => "what it holds".to_string(),
    }
}

/// Whether the program's answer, of type `ty`, is shown by its `Debug`
/// instance where it has one (see [`TypeCheckResult::answer_debug`]): not a
/// primitive's, which the runtime's printer writes as its literal is, and
/// not a natural number's, which it writes as the number.
fn shown_by_debug(tc: &Checker, ty: &VTy) -> bool {
    match &*tc.force(ty.clone()) {
        Value::LitTy(_) => false,
        Value::Opaque(u, _, _) => !tc.datas.get(u).is_some_and(|cs| cs.iter().any(|c| tc.ctors.get(c).is_some_and(|i| i.nat))),
        _ => true,
    }
}
