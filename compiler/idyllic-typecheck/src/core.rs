//! Core: the elaborated, fully explicit term language the type checker works
//! with.
//!
//! Unlike [`idyllic_hir`], Core uses de Bruijn *indices* and carries no node
//! ids — it is produced by elaboration and by quoting values back from the
//! semantic domain ([`super::value`]).  Because binders are nameless,
//! structural equality on [`Core`] *is* alpha-equality: the name in `Var` /
//! `Lam` / `Pi` / `Let` is only a display hint and is ignored by `PartialEq`.
//!
//! A Core term is closed up to the context it was elaborated in: every index
//! refers either to a binder inside the term (`Lam`, `Pi`, `Let`) or to an
//! entry of that context.  In particular a `let` is a real binder here, so a
//! term containing one can be evaluated anywhere its context is available.
//!
//! Grades are Core terms too, of type `Grade`: literals, `+`, `*`, `..`, and
//! anything else of that type (a variable, a metavariable).  Implicit
//! arguments are not distinguished in `App` and `Lam`: by the time a term is
//! Core every argument is there.

use idyllic_ast::{Icit, Lit};
use idyllic_builtins::{Builtin, Prim};
use crate::grade::Grade;
use std::fmt;
use std::rc::Rc;

/// What a section's parameter is named from (see `idyllic-parser`): a name
/// a type is shown without.
const SECTION: &str = "#section@";

/// The same for the parameter a lambda's pattern, `\(a, b) -> ..`, is
/// matched through.
const MATCHED: &str = "#match@";

/// Whether a binder's name is one the parser made up, which a type is
/// shown without.
pub(crate) fn made_up(x: &str) -> bool {
    x.starts_with(SECTION) || x.starts_with(MATCHED)
}

/// de Bruijn index: 0 is the innermost binder.  Used in [`Core`].
pub type Idx = usize;
/// de Bruijn level: 0 is the outermost binder.  Used in values.
pub type Lvl = usize;
/// Identifies an entry in the metacontext.
pub type MetaVar = usize;
/// A universe level: `Type n` lives in `Type (n + 1)`.
pub type Level = usize;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Core {
    /// A universe, `Type n`.  `Type` is `Type 0`, `Type n : Type (n + 1)`,
    /// and a type in one universe is also in every larger one.
    Type(Level),
    /// A primitive type constant (`Int`, `Bool`, `Grade`, ...).
    LitTy(Builtin),
    Lit(Lit),
    /// A primitive operation (`+`), unapplied.  Arguments arrive by `App`.
    Prim(Prim),
    /// A variable, by de Bruijn index, plus a name hint for display.
    Var(Idx, String),
    /// A recursive definition, by the unique of its binder.  It never
    /// unfolds, so it needs no context slot: it is a constant.
    Opaque(usize, String),
    /// A metavariable: a not-yet-known term, to be solved by unification.
    /// Metas are always *closed*; the elaborator inserts them applied to the
    /// bound variables in scope, so this constructor never captures.
    Meta(MetaVar),
    /// `(x : (grade, in_type) dom) -> cod`: a function using its argument
    /// `grade` times, whose result type mentions it `in_type` times.  The
    /// hint is `"_"` for a non-dependent arrow.
    Pi { name: String, icit: Icit, grade: Rc<Core>, in_type: Rc<Core>, dom: Rc<Core>, cod: Rc<Core> },
    Lam(String, Rc<Core>),
    App(Rc<Core>, Rc<Core>),
    /// The graded modality `a [r]`: grade, then type.
    BoxTy(Rc<Core>, Rc<Core>),
    /// [`Value::Once`]: a function to be called at most once.
    Once(Rc<Core>),
    /// Promotion `[e]`.
    BoxIntro(Rc<Core>),
    /// The eliminator behind `let [x] = e in ..`, which elaborates to
    /// `let x = unbox e in ..`.
    Unbox(Rc<Core>),
    /// `let x = e in body`; index 0 in `body` is `x`.
    Let(String, Rc<Core>, Rc<Core>),
    /// A constant grade, `2` or `0..1`.
    GradeLit(Grade),
    GradeAdd(Rc<Core>, Rc<Core>),
    GradeMul(Rc<Core>, Rc<Core>),
    /// `lo..hi` between grades that are not (yet) constants.
    GradeRange(Rc<Core>, Rc<Core>),
    /// `case e of { C x y -> a; .. }`.  Each alternative's body binds its
    /// variables, the last innermost.
    Case(Rc<Core>, Rc<Vec<CaseAlt>>),
    /// A note for whoever runs the program, invisible to the type theory:
    /// the term means exactly what it would without it.
    Runtime(Note, Rc<Core>),
    /// `b ! e`, the type of a computation giving a `b` with effects `e`:
    /// what a function type's codomain is when calling it has effects.  A
    /// pure one is just `b`.
    Comp(Rc<Core>, Rc<Core>),
    /// An effect row: the effects, then the row variables for the rest.
    Row(Vec<Rc<Core>>, Vec<Rc<Core>>),
    /// `handle body with clauses`: the body, the `return` clause (a lambda),
    /// and a clause for each of the effect's operations, in order.
    Handle(Rc<Core>, Rc<Core>, Rc<Vec<OpClause>>),
    /// A value of a codata type: what each of its destructors gives, in the
    /// order they are declared, as terms of the context the `cocase` is in
    /// (one that takes arguments is a lambda). Nothing in it is computed
    /// until a destructor observes it (docs/CODATA.md).
    Cocase(Rc<Vec<CoMethod>>),
    /// `e.D`: the destructor `D` (by the unique of its name, and its name
    /// for display) observing the codata value `e`. Its type's parameters
    /// are not kept: `e`'s type says what they are.
    Proj(Rc<Core>, usize, String),
    /// Stands in for a subterm that failed to elaborate, so that one error
    /// does not cascade into a hundred.
    Error,
}

/// A destructor's method in a [`Core::Cocase`]: what observing the value
/// with it gives.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct CoMethod {
    /// the destructor, by the unique of its name
    pub dtor: usize,
    /// its name, for display
    pub name: String,
    pub body: Rc<Core>,
}

/// What an alternative matches: a declared constructor, by the unique of its
/// name, or one of the two `Bool` literals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Head {
    Con(usize),
    Bool(bool),
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct CaseAlt {
    pub head: Head,
    /// the constructor's name, for display
    pub name: String,
    /// hints for the variables the body binds, one per field
    pub vars: Vec<String>,
    pub body: Rc<Core>,
}

/// A handler's clause for an operation: its body is a lambda for each of
/// the operation's own implicit arguments (`erased` of them, which are
/// never passed), then for the argument, then for the resumption.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct OpClause {
    /// the operation, by the unique of its name
    pub op: usize,
    pub name: String,
    pub erased: usize,
    pub body: Rc<Core>,
}

/// What the elaborator knew, and erasure would otherwise forget.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Note {
    /// An argument to a grade-`0` parameter, or the contents of a grade-`0`
    /// box: never used at run time, so never computed.
    Erased,
    /// On a lambda or an unboxing: the variable it binds, as the elaborator
    /// knew it.  Its grade, if it is a constant, which says how often the
    /// program uses it; and its type (in the context the note is in, outside
    /// the binder), from which the lowering works out how the variable is
    /// represented at run time.
    Binds { grade: Option<Grade>, ty: Option<Rc<Core>> },
    /// On a `case` on an erased value whose constructor its type forces:
    /// there is nothing to look at, and nothing to choose, so its one
    /// alternative (or none) is taken without evaluating the scrutinee, its
    /// variables all erased.
    Forced,
    /// A goal left for later, `?name`, in place of a term of its type: the
    /// term under it is no value (`Core::Error`, which the checker takes for
    /// anything); reaching it at run time stops the program, saying so.
    Goal(String),
    /// On a `case` whose alternatives are not all of one type: what type it
    /// is of, as matching knew it. `case b of { True => 3; False => "no" }`
    /// is an `Of b`, which neither alternative says; and `case r of { RI =>
    /// n; RS => 0 }`, an `Int`, with an `n : a` that is one as `r : Rep a` is
    /// `RI`.
    Has(Rc<Core>),
    /// Where a person wrote the term, for a debugger: put where a step
    /// stops (a function's body, a call, a branch, a `let` that computes),
    /// and only in a program built to be debugged (see
    /// [`crate::Places`]). Every pass looks through it.
    At(Rc<Place>),
}

/// A file a program was written in, as a debugger names and finds it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct SourceFile {
    /// the package it is part of, as the symbols a back end is given name
    /// it: `App`, `Json@1.2.0`
    pub package: String,
    /// the file in the package: `src/Main.idl`
    pub name: String,
    /// the file on disk, absolute
    pub path: String,
}

/// Bytes `start` to `end` of a file.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Place {
    pub file: Rc<SourceFile>,
    pub start: u32,
    pub end: u32,
    /// whether it is a call's: which is no step where what is called turns
    /// out to be a primitive the lowering opens up (`x + 1` on `Int`, a
    /// method its instance gives a primitive for)
    pub call: bool,
}

impl Core {
    /// Whether the term mentions the variable with de Bruijn index `i`.
    pub fn mentions(&self, i: usize) -> bool {
        crate::matching::mentions(self, i)
    }

    /// Whether a definition of this term, unused, can be left out: whether
    /// computing it does nothing but make a value.  A function, a literal, a
    /// variable, and a constructor applied to such terms; `ctor` says which
    /// constants are constructors.
    pub fn is_pure_value(&self, ctor: &dyn Fn(usize) -> bool) -> bool {
        match self {
            Core::Lam(..) | Core::Lit(_) | Core::Var(..) | Core::Prim(_) | Core::Opaque(..) => true,
            Core::Runtime(Note::Erased, _) => true,
            Core::Runtime(_, inner) | Core::BoxIntro(inner) => inner.is_pure_value(ctor),
            Core::App(..) => {
                let mut head = self;
                let mut args = Vec::new();
                while let Core::App(f, a) = head {
                    args.push(a);
                    head = f;
                }
                matches!(head, Core::Opaque(u, _) if ctor(*u)) && args.iter().all(|a| a.is_pure_value(ctor))
            }
            _ => false,
        }
    }

    pub fn grade(g: Grade) -> Rc<Core> {
        Rc::new(Core::GradeLit(g))
    }

    /// The term, without the positions on it (see [`Note::At`]).
    pub fn unplaced(self: &Rc<Core>) -> &Rc<Core> {
        let mut c = self;
        while let Core::Runtime(Note::At(_), inner) = &**c {
            c = inner;
        }
        c
    }

    fn is_grade(&self, g: Grade) -> bool {
        matches!(self, Core::GradeLit(h) if *h == g)
    }
}

/// Alpha-equality: name hints are display-only and do not participate.
impl PartialEq for Core {
    fn eq(&self, other: &Self) -> bool {
        use Core::*;
        match (self, other) {
            // (where a term was written is no part of what it is)
            (Runtime(Note::At(_), a), b) => **a == *b,
            (a, Runtime(Note::At(_), b)) => *a == **b,
            (Error, Error) => true,
            (Type(a), Type(b)) => a == b,
            (LitTy(a), LitTy(b)) => a == b,
            (Lit(a), Lit(b)) => a == b,
            (Prim(a), Prim(b)) => a == b,
            (Var(i, _), Var(j, _)) => i == j,
            (Opaque(a, _), Opaque(b, _)) => a == b,
            (Meta(a), Meta(b)) => a == b,
            (
                Pi { icit, grade, in_type, dom, cod, .. },
                Pi { icit: icit2, grade: grade2, in_type: in_type2, dom: dom2, cod: cod2, .. },
            ) => icit == icit2 && grade == grade2 && in_type == in_type2 && dom == dom2 && cod == cod2,
            (Lam(_, b), Lam(_, b2)) => b == b2,
            (GradeLit(a), GradeLit(b)) => a == b,
            (App(f, a), App(g, b))
            | (BoxTy(f, a), BoxTy(g, b))
            | (GradeAdd(f, a), GradeAdd(g, b))
            | (GradeMul(f, a), GradeMul(g, b))
            | (GradeRange(f, a), GradeRange(g, b)) => f == g && a == b,
            (BoxIntro(a), BoxIntro(b)) | (Unbox(a), Unbox(b)) | (Once(a), Once(b)) => a == b,
            (Runtime(n, a), Runtime(m, b)) => n == m && a == b,
            (Comp(a, e), Comp(b, f)) => a == b && e == f,
            (Row(l, t), Row(l2, t2)) => l == l2 && t == t2,
            (Handle(b, r, ops), Handle(b2, r2, ops2)) => {
                b == b2
                    && r == r2
                    && ops.len() == ops2.len()
                    && ops.iter().zip(ops2.iter()).all(|(x, y)| x.op == y.op && x.body == y.body)
            }
            (Cocase(ms), Cocase(ms2)) => {
                ms.len() == ms2.len() && ms.iter().zip(ms2.iter()).all(|(a, b)| a.dtor == b.dtor && a.body == b.body)
            }
            (Proj(a, d, _), Proj(b, d2, _)) => d == d2 && a == b,
            (Case(s, alts), Case(s2, alts2)) => {
                s == s2
                    && alts.len() == alts2.len()
                    && alts.iter().zip(alts2.iter()).all(|(a, b)| a.head == b.head && a.body == b.body)
            }
            (Let(_, a, b), Let(_, a2, b2)) => a == a2 && b == b2,
            _ => false,
        }
    }
}

impl Eq for Core {}

/// The primitive type of a literal.
pub fn lit_builtin(l: &Lit) -> Builtin {
    match l {
        Lit::Unit => Builtin::Unit,
        Lit::Int(_) => Builtin::Int,
        Lit::Bool(_) => Builtin::Bool,
        Lit::Str(_) => Builtin::Str,
        Lit::Char(_) => Builtin::Char,
        Lit::Float(_) => Builtin::Float,
        Lit::Float32(_) => Builtin::Float32,
        Lit::Word(w, _) => Builtin::ALL.into_iter().find(|b| b.width() == Some(*w)).expect("every width is a builtin"),
    }
}

thread_local! {
    /// Whether types are printed for a linear module, where an unannotated
    /// binder is linear: there `1` goes unsaid and `[]` is written, and
    /// elsewhere the other way round.
    static LINEAR_PRINTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Print types from here on as a linear module (or not) reads them; what
/// it was before.
pub fn print_linear(linear: bool) -> bool {
    LINEAR_PRINTING.with(|l| l.replace(linear))
}

/// What an unannotated explicit binder has, as types are printed now.
fn printed_default() -> Grade {
    if LINEAR_PRINTING.with(std::cell::Cell::get) { Grade::ONE } else { Grade::DEFAULT }
}

/// Every constant a term mentions, with the name it is printed with.
pub fn opaques(c: &Rc<Core>) -> Vec<(usize, String)> {
    let found = std::cell::RefCell::new(Vec::new());
    c.rewrite(0, &|c, _| {
        if let Core::Opaque(u, name) = c {
            let mut found = found.borrow_mut();
            if !found.iter().any(|(v, _)| v == u) {
                found.push((*u, name.clone()));
            }
        }
        None
    });
    found.into_inner()
}

/// `a`, if `g` is `Pair a`: a pair's type, waiting for its second.
fn pair_of(g: &Core) -> Option<&Rc<Core>> {
    match g {
        Core::App(h, a) if matches!(&**h, Core::Opaque(_, name) if name == "Pair") => Some(a),
        _ => None,
    }
}

/// What `t` wants and what it gives, if it is written `C a => b`: an auto
/// binder with no name. One of a tuple is not (`{auto _ : (a, b)} -> c`),
/// since a tuple before a `=>` is read as a list of constraints.
fn constraint(t: &Core) -> Option<(&Rc<Core>, &Rc<Core>)> {
    match t {
        Core::Pi { name, icit: Icit::Auto, grade, dom, cod, .. } if name == "_" && grade.is_grade(Grade::DEFAULT) => {
            let tuple = matches!(&**dom, Core::App(g, _) if pair_of(g).is_some());
            (!tuple).then_some((dom, cod))
        }
        _ => None,
    }
}

impl fmt::Display for Core {
    /// Render for error messages, in the surface syntax.  Binders are shown
    /// using their name hints, so shadowed names can look ambiguous; that is
    /// a display nicety only.  Grades are shown only when they differ from
    /// the defaults, the way they are written: in a linear module's way, if
    /// [`print_linear`] says so.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        /// `x : a`, `x : [s] a` or `x : (s, r) a`.
        fn binder(
            x: &str,
            (grade, in_type): (&Core, &Core),
            default: Grade,
            dom: &Core,
            f: &mut fmt::Formatter<'_>,
        ) -> fmt::Result {
            // a section's parameter has a name no program can write, and
            // none to show, as a lambda's pattern's has
            let x = if made_up(x) { "_" } else { x };
            write!(f, "{x} : ")?;
            if !in_type.is_grade(Grade::DEFAULT_IN_TYPE) {
                write!(f, "(")?;
                go(grade, 0, f)?;
                write!(f, ", ")?;
                go(in_type, 0, f)?;
                write!(f, ") ")?;
            } else if grade.is_grade(default) {
                // (what an unannotated binder has goes unsaid)
            } else if grade.is_grade(Grade::ANY) {
                write!(f, "[] ")?;
            } else {
                write!(f, "[")?;
                go(grade, 0, f)?;
                write!(f, "] ")?;
            }
            go(dom, 0, f)
        }
        fn infix(
            (a, op, b): (&Core, &str, &Core),
            level: u8,
            prec: u8,
            f: &mut fmt::Formatter<'_>,
        ) -> fmt::Result {
            paren(prec > level, f, |f| {
                go(a, level, f)?;
                write!(f, "{op}")?;
                go(b, level + 1, f)
            })
        }
        fn go(c: &Core, prec: u8, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match c {
                Core::Type(0) => write!(f, "Type"),
                // written like an application, which is how it is parsed
                Core::Type(n) => paren(prec > 10, f, |f| write!(f, "Type {n}")),
                // the unit type is written as its value is, as in Haskell
                Core::LitTy(Builtin::Unit) => write!(f, "()"),
                Core::LitTy(b) => write!(f, "{}", b.name()),
                Core::Lit(l) => write!(f, "{l}"),
                // (an instance with no name is shown as `instance Ord Int`)
                Core::Var(_, n) | Core::Opaque(_, n) => paren(prec > 10 && n.contains(' '), f, |f| write!(f, "{n}")),
                Core::Meta(m) => write!(f, "?{m}"),
                Core::Error => write!(f, "?!"),
                Core::Runtime(_, inner) => go(inner, prec, f),
                // looser than application, tighter than an arrow
                Core::Comp(t, e) => paren(prec > 1, f, |f| {
                    go(t, 2, f)?;
                    write!(f, " ! ")?;
                    // an application needs no parentheses: `! State s`
                    go(e, 10, f)
                }),
                Core::Handle(body, ret, ops) => paren(prec > 0, f, |f| {
                    write!(f, "handle ")?;
                    go(body, 0, f)?;
                    write!(f, " with {{ return ")?;
                    go(ret, 11, f)?;
                    for op in ops.iter() {
                        write!(f, "; {} ", op.name)?;
                        go(&op.body, 11, f)?;
                    }
                    write!(f, " }}")
                }),
                Core::Row(labels, tails) if labels.len() + tails.len() == 1 => {
                    go(labels.first().or(tails.first()).expect("one"), prec, f)
                }
                Core::Row(labels, tails) => {
                    write!(f, "{{")?;
                    for (i, l) in labels.iter().enumerate() {
                        if i > 0 {
                            write!(f, ", ")?;
                        }
                        go(l, 0, f)?;
                    }
                    for (i, t) in tails.iter().enumerate() {
                        write!(f, "{}", if i == 0 && !labels.is_empty() { " | " } else if i > 0 { ", " } else { "| " })?;
                        go(t, 0, f)?;
                    }
                    write!(f, "}}")
                }
                Core::Case(scrutinee, alts) => paren(prec > 0, f, |f| {
                    write!(f, "case ")?;
                    go(scrutinee, 0, f)?;
                    write!(f, " of {{ ")?;
                    for (i, alt) in alts.iter().enumerate() {
                        if i > 0 {
                            write!(f, "; ")?;
                        }
                        write!(f, "{}", alt.name)?;
                        for x in &alt.vars {
                            write!(f, " {x}")?;
                        }
                        write!(f, " -> ")?;
                        go(&alt.body, 0, f)?;
                    }
                    write!(f, " }}")
                }),
                Core::Cocase(ms) => paren(prec > 0, f, |f| {
                    write!(f, "cocase {{")?;
                    for (i, m) in ms.iter().enumerate() {
                        write!(f, "{} {} -> ", if i > 0 { ";" } else { "" }, m.name)?;
                        go(&m.body, 0, f)?;
                    }
                    write!(f, " }}")
                }),
                // tighter than application, as it is written
                Core::Proj(e, _, d) => {
                    go(e, 11, f)?;
                    write!(f, ".{d}")
                }
                Core::BoxIntro(e) => {
                    write!(f, "[")?;
                    go(e, 0, f)?;
                    write!(f, "]")
                }
                // the modality is postfix, and binds like an application
                Core::BoxTy(g, a) => paren(prec > 10, f, |f| {
                    go(a, 10, f)?;
                    if g.is_grade(Grade::ANY) {
                        return write!(f, " []");
                    }
                    write!(f, " [")?;
                    go(g, 0, f)?;
                    write!(f, "]")
                }),
                // (never written: shown as what calling it once is)
                Core::Once(a) => paren(prec > 10, f, |f| {
                    write!(f, "Once ")?;
                    go(a, 11, f)
                }),
                Core::Unbox(e) => paren(prec > 10, f, |f| {
                    write!(f, "unbox ")?;
                    go(e, 11, f)
                }),
                Core::GradeLit(g) => paren(!g.is_exact() && prec > 5, f, |f| write!(f, "{g}")),
                Core::GradeAdd(a, b) => infix((a, " + ", b), 6, prec, f),
                Core::GradeMul(a, b) => infix((a, " * ", b), 7, prec, f),
                Core::GradeRange(a, b) => paren(prec > 5, f, |f| {
                    go(a, 6, f)?;
                    write!(f, "..")?;
                    go(b, 6, f)
                }),
                // a bare or partially applied operator is written sectioned
                Core::Prim(p) => write!(f, "({})", p.name()),
                // a saturated binary primitive reads infix: left associative,
                // tighter than `->` and `:`, looser than application
                Core::App(g, b) if matches!(&**g, Core::App(h, _) if matches!(**h, Core::Prim(_))) => {
                    let Core::App(h, a) = &**g else { unreachable!() };
                    let Core::Prim(p) = **h else { unreachable!() };
                    infix((a, &format!(" {} ", p.name()), b), p.precedence(), prec, f)
                }
                // the prelude's pair is a tuple, `(Int, Bool)`, and one nested
                // to the right a longer one, `(Int, Bool, String)`
                Core::App(g, b) if pair_of(g).is_some() => {
                    let mut items = vec![pair_of(g).expect("checked")];
                    let mut rest = b;
                    while let Core::App(g, b) = &**rest {
                        let Some(a) = pair_of(g) else { break };
                        items.push(a);
                        rest = b;
                    }
                    write!(f, "(")?;
                    for a in items {
                        go(a, 0, f)?;
                        write!(f, ", ")?;
                    }
                    go(rest, 0, f)?;
                    write!(f, ")")
                }
                Core::App(g, a) => paren(prec > 10, f, |f| {
                    go(g, 10, f)?;
                    write!(f, " ")?;
                    go(a, 11, f)
                }),
                Core::Lam(x, b) => paren(prec > 0, f, |f| {
                    write!(f, "\\{x} -> ")?;
                    go(b, 0, f)
                }),
                Core::Let(x, e, b) => paren(prec > 0, f, |f| {
                    write!(f, "let {x} = ")?;
                    go(e, 0, f)?;
                    write!(f, " in ")?;
                    go(b, 0, f)
                }),
                // an implicit binder is written like an explicit one, in
                // braces; it is erased unless it says otherwise
                Core::Pi { name, icit: Icit::Implicit, grade, in_type, dom, cod } => paren(prec > 0, f, |f| {
                    write!(f, "{{")?;
                    binder(name, (grade, in_type), Grade::ZERO, dom, f)?;
                    write!(f, "}} -> ")?;
                    go(cod, 0, f)
                }),
                // an auto binder with no name is a constraint, `C a => b`;
                // several in a row are a list of them, `(C a, D b) => c`
                _ if constraint(c).is_some() => {
                    let mut wanted = Vec::new();
                    let mut rest: &Core = c;
                    while let Some((dom, cod)) = constraint(rest) {
                        wanted.push(dom);
                        rest = cod;
                    }
                    paren(prec > 0, f, |f| {
                        if let [one] = wanted[..] {
                            go(one, 1, f)?;
                        } else {
                            for (i, d) in wanted.iter().enumerate() {
                                write!(f, "{}", if i == 0 { "(" } else { ", " })?;
                                go(d, 0, f)?;
                            }
                            write!(f, ")")?;
                        }
                        write!(f, " => ")?;
                        go(rest, 0, f)
                    })
                }
                Core::Pi { name, icit: Icit::Auto, grade, in_type, dom, cod } => paren(prec > 0, f, |f| {
                    write!(f, "{{auto ")?;
                    binder(name, (grade, in_type), Grade::DEFAULT, dom, f)?;
                    write!(f, "}} -> ")?;
                    go(cod, 0, f)
                }),
                // an anonymous, default-graded binder is just an arrow
                Core::Pi { name, grade, in_type, dom, cod, .. }
                    if (name == "_" || made_up(name))
                        && grade.is_grade(printed_default())
                        && in_type.is_grade(Grade::DEFAULT_IN_TYPE) =>
                {
                    paren(prec > 0, f, |f| {
                        go(dom, 1, f)?;
                        write!(f, " -> ")?;
                        go(cod, 0, f)
                    })
                }
                Core::Pi { name, grade, in_type, dom, cod, .. } => paren(prec > 0, f, |f| {
                    write!(f, "(")?;
                    binder(name, (grade, in_type), printed_default(), dom, f)?;
                    write!(f, ") -> ")?;
                    go(cod, 0, f)
                }),
            }
        }
        fn paren(
            yes: bool,
            f: &mut fmt::Formatter<'_>,
            inner: impl FnOnce(&mut fmt::Formatter<'_>) -> fmt::Result,
        ) -> fmt::Result {
            if yes {
                write!(f, "(")?;
                inner(f)?;
                write!(f, ")")
            } else {
                inner(f)
            }
        }
        go(self, 0, f)
    }
}

impl Core {
    /// The same term with its leaves rewritten: `f` is given each `Var`,
    /// `Opaque` and `Meta`, with how many binders are around it there, and
    /// what it returns replaces it (`None` keeps it as it is).
    /// Every node, outermost first: what `f` answers for one is put in its
    /// place, and what it answers nothing for is gone into. `f` takes the
    /// node and how many binders are around it.
    /// Whether an error is anywhere in the term.
    pub fn mentions_error(self: &Rc<Core>) -> bool {
        let found = std::cell::Cell::new(false);
        self.transform(0, &|c, _| {
            if matches!(**c, Core::Error) {
                found.set(true);
            }
            found.get().then(|| c.clone())
        });
        found.get()
    }

    /// Whether it shows a function to be called once (`Value::Once`).
    pub fn mentions_once(self: &Rc<Core>) -> bool {
        let found = std::cell::Cell::new(false);
        self.transform(0, &|c, _| {
            if matches!(**c, Core::Once(_)) {
                found.set(true);
            }
            found.get().then(|| c.clone())
        });
        found.get()
    }

    /// Each of a term's immediate subterms, in the order `transform` goes
    /// into them (the types its notes hold among them).
    pub fn each_child(&self, f: &mut dyn FnMut(&Rc<Core>)) {
        match self {
            Core::Var(..) | Core::Opaque(..) | Core::Meta(_) => {}
            Core::Type(_) | Core::LitTy(_) | Core::Lit(_) | Core::Prim(_) | Core::GradeLit(_) | Core::Error => {}
            Core::Pi { grade, in_type, dom, cod, .. } => [grade, in_type, dom, cod].into_iter().for_each(f),
            Core::Lam(_, a) | Core::BoxIntro(a) | Core::Unbox(a) | Core::Once(a) | Core::Proj(a, ..) => f(a),
            Core::Cocase(ms) => ms.iter().for_each(|m| f(&m.body)),
            Core::App(a, b)
            | Core::BoxTy(a, b)
            | Core::Let(_, a, b)
            | Core::GradeAdd(a, b)
            | Core::GradeMul(a, b)
            | Core::GradeRange(a, b)
            | Core::Comp(a, b) => {
                f(a);
                f(b);
            }
            Core::Case(s, alts) => {
                f(s);
                alts.iter().for_each(|a| f(&a.body));
            }
            Core::Runtime(n, a) => {
                if let Note::Binds { ty: Some(t), .. } | Note::Has(t) = n {
                    f(t);
                }
                f(a);
            }
            Core::Row(labels, tails) => labels.iter().chain(tails).for_each(f),
            Core::Handle(b, r, ops) => {
                f(b);
                f(r);
                ops.iter().for_each(|op| f(&op.body));
            }
        }
    }

    /// Each node of a term once, outermost first, however many times it is
    /// shared (see [`super::Checker::quote_shared`]): the first time
    /// `transform` would come to it.
    pub fn each_node(self: &Rc<Core>, f: &mut dyn FnMut(&Rc<Core>)) {
        fn go(c: &Rc<Core>, seen: &mut std::collections::HashSet<*const Core>, f: &mut dyn FnMut(&Rc<Core>)) {
            if seen.insert(Rc::as_ptr(c)) {
                f(c);
                c.each_child(&mut |k| go(k, seen, f));
            }
        }
        go(self, &mut std::collections::HashSet::new(), f)
    }

    pub fn transform(self: &Rc<Core>, depth: usize, f: &dyn Fn(&Rc<Core>, usize) -> Option<Rc<Core>>) -> Rc<Core> {
        if let Some(replaced) = f(self, depth) {
            return replaced;
        }
        let go = |c: &Rc<Core>, d: usize| c.transform(d, f);
        match &**self {
            Core::Var(..) | Core::Opaque(..) | Core::Meta(_) => self.clone(),
            Core::Type(_) | Core::LitTy(_) | Core::Lit(_) | Core::Prim(_) | Core::GradeLit(_) | Core::Error => self.clone(),
            Core::Pi { name, icit, grade, in_type, dom, cod } => Rc::new(Core::Pi {
                name: name.clone(),
                icit: *icit,
                grade: go(grade, depth),
                in_type: go(in_type, depth),
                dom: go(dom, depth),
                cod: go(cod, depth + 1),
            }),
            Core::Lam(x, b) => Rc::new(Core::Lam(x.clone(), go(b, depth + 1))),
            Core::App(a, b) => Rc::new(Core::App(go(a, depth), go(b, depth))),
            Core::BoxTy(a, b) => Rc::new(Core::BoxTy(go(a, depth), go(b, depth))),
            Core::BoxIntro(a) => Rc::new(Core::BoxIntro(go(a, depth))),
            Core::Once(a) => Rc::new(Core::Once(go(a, depth))),
            Core::Unbox(a) => Rc::new(Core::Unbox(go(a, depth))),
            Core::Proj(a, d, n) => Rc::new(Core::Proj(go(a, depth), *d, n.clone())),
            Core::Cocase(ms) => {
                Rc::new(Core::Cocase(Rc::new(ms.iter().map(|m| CoMethod { body: go(&m.body, depth), ..m.clone() }).collect())))
            }
            Core::Let(x, e, b) => Rc::new(Core::Let(x.clone(), go(e, depth), go(b, depth + 1))),
            Core::GradeAdd(a, b) => Rc::new(Core::GradeAdd(go(a, depth), go(b, depth))),
            Core::GradeMul(a, b) => Rc::new(Core::GradeMul(go(a, depth), go(b, depth))),
            Core::GradeRange(a, b) => Rc::new(Core::GradeRange(go(a, depth), go(b, depth))),
            Core::Case(s, alts) => {
                let alts = alts.iter().map(|a| CaseAlt { body: go(&a.body, depth + a.vars.len()), ..a.clone() }).collect();
                Rc::new(Core::Case(go(s, depth), Rc::new(alts)))
            }
            Core::Runtime(n, a) => {
                let n = match n {
                    Note::Binds { grade, ty: Some(t) } => Note::Binds { grade: *grade, ty: Some(go(t, depth)) },
                    Note::Has(t) => Note::Has(go(t, depth)),
                    other => other.clone(),
                };
                Rc::new(Core::Runtime(n, go(a, depth)))
            }
            Core::Comp(a, e) => Rc::new(Core::Comp(go(a, depth), go(e, depth))),
            Core::Row(labels, tails) => Rc::new(Core::Row(
                labels.iter().map(|l| go(l, depth)).collect(),
                tails.iter().map(|t| go(t, depth)).collect(),
            )),
            Core::Handle(b, r, ops) => {
                let ops = ops.iter().map(|op| OpClause { body: go(&op.body, depth), ..op.clone() }).collect();
                Rc::new(Core::Handle(go(b, depth), go(r, depth), Rc::new(ops)))
            }
        }
    }

    /// The term with each solved metavariable replaced by its solution. One
    /// applied to a spine has a function of it for its solution, which is
    /// applied there and then, for each argument that is a variable (as a
    /// metavariable's are): run as it is, it would build a closure at each
    /// use.
    pub fn zonked(self: &Rc<Core>, solutions: &[Option<Rc<Core>>]) -> Rc<Core> {
        self.transform(0, &|c, _| match &**c {
            Core::Meta(m) => solutions.get(*m).cloned().flatten().map(|s| s.zonked(solutions)),
            Core::App(..) => {
                let mut args = Vec::new();
                let mut head = c;
                while let Core::App(f, a) = &**head {
                    args.push(a);
                    head = f;
                }
                let Core::Meta(m) = &**head else { return None };
                let mut f = solutions.get(*m).cloned().flatten()?.zonked(solutions);
                let mut args = args.into_iter().rev().map(|a| a.zonked(solutions)).peekable();
                while let (Core::Lam(_, body), Some(Core::Var(j, x))) = (&*f.clone(), args.peek().map(|a| &**a)) {
                    f = body.instantiate(*j, x);
                    args.next();
                }
                Some(args.fold(f, |f, a| Rc::new(Core::App(f, a))))
            }
            _ => None,
        })
    }

    /// A lambda's body with its variable made `Var(j)` of the context the
    /// lambda is in.
    pub(crate) fn instantiate(self: &Rc<Core>, j: usize, x: &str) -> Rc<Core> {
        self.transform(0, &|c, d| match &**c {
            Core::Var(i, _) if *i == d => Some(Rc::new(Core::Var(j + d, x.to_string()))),
            Core::Var(i, n) if *i > d => Some(Rc::new(Core::Var(i - 1, n.clone()))),
            _ => None,
        })
    }

    pub fn rewrite(self: &Rc<Core>, depth: usize, f: &dyn Fn(&Core, usize) -> Option<Rc<Core>>) -> Rc<Core> {
        let go = |c: &Rc<Core>, d: usize| c.rewrite(d, f);
        match &**self {
            Core::Var(..) | Core::Opaque(..) | Core::Meta(_) => f(self, depth).unwrap_or_else(|| self.clone()),
            Core::Type(_) | Core::LitTy(_) | Core::Lit(_) | Core::Prim(_) | Core::GradeLit(_) | Core::Error => self.clone(),
            Core::Pi { name, icit, grade, in_type, dom, cod } => Rc::new(Core::Pi {
                name: name.clone(),
                icit: *icit,
                grade: go(grade, depth),
                in_type: go(in_type, depth),
                dom: go(dom, depth),
                cod: go(cod, depth + 1),
            }),
            Core::Lam(x, b) => Rc::new(Core::Lam(x.clone(), go(b, depth + 1))),
            Core::App(a, b) => Rc::new(Core::App(go(a, depth), go(b, depth))),
            Core::BoxTy(a, b) => Rc::new(Core::BoxTy(go(a, depth), go(b, depth))),
            Core::BoxIntro(a) => Rc::new(Core::BoxIntro(go(a, depth))),
            Core::Once(a) => Rc::new(Core::Once(go(a, depth))),
            Core::Unbox(a) => Rc::new(Core::Unbox(go(a, depth))),
            Core::Proj(a, d, n) => Rc::new(Core::Proj(go(a, depth), *d, n.clone())),
            Core::Cocase(ms) => {
                Rc::new(Core::Cocase(Rc::new(ms.iter().map(|m| CoMethod { body: go(&m.body, depth), ..m.clone() }).collect())))
            }
            Core::Let(x, e, b) => Rc::new(Core::Let(x.clone(), go(e, depth), go(b, depth + 1))),
            Core::GradeAdd(a, b) => Rc::new(Core::GradeAdd(go(a, depth), go(b, depth))),
            Core::GradeMul(a, b) => Rc::new(Core::GradeMul(go(a, depth), go(b, depth))),
            Core::GradeRange(a, b) => Rc::new(Core::GradeRange(go(a, depth), go(b, depth))),
            Core::Case(s, alts) => {
                let alts = alts.iter().map(|a| CaseAlt { body: go(&a.body, depth + a.vars.len()), ..a.clone() }).collect();
                Rc::new(Core::Case(go(s, depth), Rc::new(alts)))
            }
            Core::Runtime(n, a) => {
                let n = match n {
                    Note::Binds { grade, ty: Some(t) } => Note::Binds { grade: *grade, ty: Some(go(t, depth)) },
                    Note::Has(t) => Note::Has(go(t, depth)),
                    other => other.clone(),
                };
                Rc::new(Core::Runtime(n, go(a, depth)))
            }
            Core::Comp(a, e) => Rc::new(Core::Comp(go(a, depth), go(e, depth))),
            Core::Row(labels, tails) => Rc::new(Core::Row(
                labels.iter().map(|l| go(l, depth)).collect(),
                tails.iter().map(|t| go(t, depth)).collect(),
            )),
            Core::Handle(b, r, ops) => {
                let ops = ops.iter().map(|op| OpClause { body: go(&op.body, depth), ..op.clone() }).collect();
                Rc::new(Core::Handle(go(b, depth), go(r, depth), Rc::new(ops)))
            }
        }
    }
}
