//! Cut, the textual IR that Idyll compiles to and Glade and Silo run, and
//! Idyll's lowering to it.
//!
//! The contract is `docs/CUT.md` in the Cut repository (idyll-org/Cut): a
//! program as text, typed by representations, which the back end's reference
//! interpreter runs and Glade and Silo compile.  This crate holds Cut as data
//! ([`Program`] and what it is made of), prints it as that text ([`print`]),
//! and lowers a checked Idyll program to it ([`lower`]).  The printer, and the
//! parser that reads back what it and front/'s write ([`parse`]), are the only
//! places that know the concrete syntax.  Two checkers hold a program to the
//! representations it declares: [`check`] by its text, and [`run`] as it runs.

pub mod check;
pub mod copies;
mod flow;
pub mod lower;
pub mod parse;
pub mod print;
pub mod run;

use std::fmt;

/// How a value is represented at run time: the only types Cut has.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Rep {
    I64,
    /// a sized integer, `i8` to `u64`; `u8` is also what `stringByteAt`
    /// gives, which `toInt` makes an `i64`
    Word(idyllic_builtins::Width),
    /// an IEEE double, and an IEEE single
    F64,
    F32,
    Bool,
    /// a Unicode scalar value: what `stringToChars` gives and
    /// `charsToString` takes, which `charCode` and `charFromCode` go between
    /// it and an `i64`
    Char,
    Unit,
    Str,
    Ptr,
    /// a descriptor: what a representation variable is, at run time
    Desc,
    /// a representation variable, `'a`
    Var(String),
    /// boxed, and self-describing at run time
    Any,
}

impl Rep {
    /// How a number of type `n` is held.
    pub fn number(n: idyllic_builtins::NumTy) -> Rep {
        match n {
            idyllic_builtins::NumTy::Int => Rep::I64,
            idyllic_builtins::NumTy::Word(w) => Rep::Word(w),
            idyllic_builtins::NumTy::Float => Rep::F64,
            idyllic_builtins::NumTy::Float32 => Rep::F32,
        }
    }
}

/// A flat, globally unique name: `idyll:App/Math.double`.  Kept as its parts;
/// [`fmt::Display`] writes it as the spec spells it, quoting a segment that
/// is not a plain identifier.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Symbol {
    pub lang: String,
    /// the package, with its version if it has one: `Json@1.2.0`
    pub package: String,
    /// the module path, then the name
    pub path: Vec<String>,
}

impl Symbol {
    /// An Idyll name: its package, and its path there (`Math.double`, with
    /// the segments split at `.` unless a segment is an operator).
    pub fn idyll(package: &str, path: &str) -> Symbol {
        Symbol { lang: "idyll".into(), package: package.into(), path: split_path(path) }
    }

    /// The symbol of something declared under this one: a constructor under
    /// its type, an operation under its effect.
    pub fn child(&self, name: &str) -> Symbol {
        let mut path = self.path.clone();
        path.push(name.into());
        Symbol { path, ..self.clone() }
    }
}

/// `Math.double` as its segments, and `List.::` as `List` and `::`: the
/// leading segments are identifiers (modules, a type), which may have a `'`
/// in them (`Pi'.MkPi`), and whatever is left
/// is the name, which may be an operator with dots of its own.
fn split_path(path: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = path;
    while let Some((head, tail)) = rest.split_once('.') {
        if !is_ident(&head.replace('\'', "_")) || tail.is_empty() {
            break;
        }
        out.push(head.to_string());
        rest = tail;
    }
    out.push(rest.to_string());
    out
}

fn is_ident(s: &str) -> bool {
    let mut cs = s.chars();
    cs.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && cs.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A segment of a symbol as it is written: as it is if it is a plain
/// identifier, quoted if not.
pub fn segment(seg: &str) -> String {
    if is_ident(seg) {
        seg.to_string()
    } else {
        format!("\"{}\"", seg.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

impl fmt::Display for Symbol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}/", self.lang, self.package)?;
        for (i, seg) in self.path.iter().enumerate() {
            if i > 0 {
                f.write_str(".")?;
            }
            f.write_str(&segment(seg))?;
        }
        Ok(())
    }
}

/// A binder: a name, and how its value is represented.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binder {
    pub name: String,
    pub rep: Rep,
}

/// What makes a value.
#[derive(Clone, Debug, PartialEq)]
pub enum Producer {
    Var(String),
    /// a top-level value, by its symbol
    Val(Symbol),
    Int(i64),
    /// written with a point, always: `2.0`
    Float(f64),
    Str(String),
    /// a character, `'a'`
    Char(char),
    Bool(bool),
    Unit,
    /// a descriptor for a representation known when compiled
    Desc(Rep),
    /// a declared constructor, applied
    Con(Symbol, Vec<Producer>),
    /// the IR's own tuple
    Tuple(Vec<Producer>),
    /// `μ k. s`
    Mu(String, Box<Statement>),
    /// codata: an object with methods
    Cocase(Vec<Method>),
    Array(Vec<Producer>),
}

/// A method of an object: `apply(x: i64; k) ! {E} => s`.
#[derive(Clone, Debug, PartialEq)]
pub struct Method {
    pub name: String,
    pub params: Vec<Binder>,
    pub conts: Vec<String>,
    /// what it may perform (see [`EffectRow`])
    pub row: Option<EffectRow>,
    pub body: Statement,
}

/// What a definition or a method may perform once it has its parameters,
/// other than what it handles itself: `! {E1, E2 | e}`, declared effects
/// and its own effect variables.  Without one, anything: the back end keeps
/// its continuations on the heap if the program has an `@many` operation, and
/// on a stack it is given only if the row says no such operation can be
/// performed while it runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffectRow {
    pub effects: Vec<Symbol>,
    pub vars: Vec<String>,
}

/// What receives a value.
#[derive(Clone, Debug, PartialEq)]
pub enum Consumer {
    Var(String),
    Halt,
    /// `μ̃ x: rep. s`
    MuTilde(Binder, Box<Statement>),
    /// take data apart: an arm for each constructor
    Case(Vec<Arm>),
    /// call a method of the object received
    Method(String, Vec<Producer>, Vec<Consumer>),
}

/// An arm of a `case`: a constructor (or the IR's tuple), its fields bound.
#[derive(Clone, Debug, PartialEq)]
pub struct Arm {
    /// `None` for `#tuple`
    pub ctor: Option<Symbol>,
    pub fields: Vec<Binder>,
    pub body: Statement,
}

/// A producer meeting a consumer, or something that ends the same way.
#[derive(Clone, Debug, PartialEq)]
pub enum Statement {
    Cut(Producer, Consumer),
    /// a top-level definition, called
    Call(Symbol, Vec<Producer>, Vec<Consumer>),
    Prim(String, Vec<Producer>, Vec<Consumer>),
    Let(Binder, Producer, Box<Statement>),
    Handle(Box<Handle>),
    /// `perform E.op(p, ..; c)`
    Perform(Symbol, Vec<Producer>, Consumer),
    Error(String),
    /// `@S:a-b s`: `s`, written at bytes `a` to `b` of a source file of the
    /// program's (see [`Program::sources`]). It does nothing: it says where
    /// a debugger stops.
    At(Pos, Box<Statement>),
}

/// Bytes `start` to `end` of the file at [`Program::sources`]`[source]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Pos {
    pub source: u32,
    pub start: u32,
    pub end: u32,
}

/// A file a program's positions are in: `source S = "path"`, the symbol
/// they name it by, and where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub symbol: Symbol,
    pub path: String,
}

/// What the source calls a binder, `x: rep @"name" "type"`: its name, and
/// its type as the front end writes types (empty if not said).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub name: String,
    pub ty: String,
}

/// What the source calls what a program binds and declares, for a debugger
/// to show it by. A name the lowering binds is bound once in a program, so
/// a binder is known by its name; a method by its first continuation's,
/// which is its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    pub binders: std::collections::HashMap<String, Shown>,
    /// a `def`'s or a `val`'s, `def S @"name"`
    pub decls: std::collections::HashMap<Symbol, String>,
    /// a method's, `apply @"name"(..)`
    pub methods: std::collections::HashMap<String, String>,
}

impl Names {
    pub fn is_empty(&self) -> bool {
        self.binders.is_empty() && self.decls.is_empty() && self.methods.is_empty()
    }
}

/// `handle { clauses; return(..) } in μ b. body ; cont`
#[derive(Clone, Debug, PartialEq)]
pub struct Handle {
    pub clauses: Vec<Clause>,
    /// `return(x: rep; k) => s`
    pub ret: (Binder, String, Statement),
    pub body_cont: String,
    pub body: Statement,
    pub cont: Consumer,
}

/// `E.op(x: rep, ..; r, k) => s`
#[derive(Clone, Debug, PartialEq)]
pub struct Clause {
    pub op: Symbol,
    pub params: Vec<Binder>,
    pub resumption: String,
    pub cont: String,
    pub body: Statement,
}

/// What becomes of the entry's result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    None,
    Str,
}

/// `data S <'a> { K(rep, ..); .. }`
#[derive(Clone, Debug, PartialEq)]
pub struct DataDecl {
    pub symbol: Symbol,
    pub rep_vars: Vec<String>,
    pub ctors: Vec<(String, Vec<Rep>)>,
}

/// `effect S { @many op(rep, ..) -> rep; .. }`
#[derive(Clone, Debug, PartialEq)]
pub struct EffectDecl {
    pub symbol: Symbol,
    pub ops: Vec<OpDecl>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OpDecl {
    pub name: String,
    pub many: bool,
    pub params: Vec<Rep>,
    pub result: Rep,
}

/// An effect variable's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Effect,
    ManyEffect,
}

/// `def S <'a = d; e: Effect> (params; conts) ! {E | e} = body`
#[derive(Clone, Debug, PartialEq)]
pub struct Def {
    pub symbol: Symbol,
    /// each representation variable, with the descriptor parameter that
    /// carries it
    pub rep_vars: Vec<(String, String)>,
    pub effect_vars: Vec<(String, Kind)>,
    pub params: Vec<Binder>,
    pub conts: Vec<String>,
    pub row: Option<EffectRow>,
    pub body: Statement,
}

/// `val S : rep = s`
#[derive(Clone, Debug, PartialEq)]
pub struct Val {
    pub symbol: Symbol,
    pub rep: Rep,
    pub body: Statement,
}

/// A whole program, as one text.
#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub entry: Option<Symbol>,
    pub answer: Answer,
    pub datas: Vec<DataDecl>,
    pub roles: Vec<(String, Symbol)>,
    /// each operation the program may leave unhandled, with the runtime's
    /// operation that does it
    pub natives: Vec<(Symbol, String)>,
    pub effects: Vec<EffectDecl>,
    /// in the order they are computed
    pub vals: Vec<Val>,
    pub defs: Vec<Def>,
    /// what C may call: each a definition, the name C calls it by, and how
    /// what it answers is held (`export "c_name" = S -> rep`)
    pub exports: Vec<Export>,
    /// the files its positions are in, for a program to debug (see
    /// [`Statement::At`]); none for any other
    pub sources: Vec<Source>,
    /// what the source calls its names, likewise
    pub names: Names,
}

impl Program {
    /// The program without its positions and names: what it is when not
    /// built to be debugged.
    pub fn stripped(&self) -> Program {
        let mut p = self.clone();
        p.sources.clear();
        p.names = Names::default();
        for v in &mut p.vals {
            v.body = strip(&v.body);
        }
        for d in &mut p.defs {
            d.body = strip(&d.body);
        }
        p
    }
}

/// `s` without the positions in it.
pub fn strip(s: &Statement) -> Statement {
    let p = |p: &Producer| strip_producer(p);
    let ps = |ps: &[Producer]| ps.iter().map(strip_producer).collect::<Vec<_>>();
    let cs = |cs: &[Consumer]| cs.iter().map(strip_consumer).collect::<Vec<_>>();
    match s {
        Statement::At(_, s) => strip(s),
        Statement::Cut(a, c) => Statement::Cut(p(a), strip_consumer(c)),
        Statement::Call(f, a, c) => Statement::Call(f.clone(), ps(a), cs(c)),
        Statement::Prim(op, a, c) => Statement::Prim(op.clone(), ps(a), cs(c)),
        Statement::Let(x, a, body) => Statement::Let(x.clone(), p(a), Box::new(strip(body))),
        Statement::Handle(h) => Statement::Handle(Box::new(Handle {
            clauses: h.clauses.iter().map(|c| Clause { body: strip(&c.body), ..c.clone() }).collect(),
            ret: (h.ret.0.clone(), h.ret.1.clone(), strip(&h.ret.2)),
            body_cont: h.body_cont.clone(),
            body: strip(&h.body),
            cont: strip_consumer(&h.cont),
        })),
        Statement::Perform(op, a, c) => Statement::Perform(op.clone(), ps(a), strip_consumer(c)),
        Statement::Error(why) => Statement::Error(why.clone()),
    }
}

fn strip_producer(p: &Producer) -> Producer {
    match p {
        Producer::Con(k, ps) => Producer::Con(k.clone(), ps.iter().map(strip_producer).collect()),
        Producer::Tuple(ps) => Producer::Tuple(ps.iter().map(strip_producer).collect()),
        Producer::Array(ps) => Producer::Array(ps.iter().map(strip_producer).collect()),
        Producer::Mu(k, s) => Producer::Mu(k.clone(), Box::new(strip(s))),
        Producer::Cocase(ms) => Producer::Cocase(ms.iter().map(|m| Method { body: strip(&m.body), ..m.clone() }).collect()),
        other => other.clone(),
    }
}

fn strip_consumer(c: &Consumer) -> Consumer {
    match c {
        Consumer::MuTilde(x, s) => Consumer::MuTilde(x.clone(), Box::new(strip(s))),
        Consumer::Case(arms) => Consumer::Case(arms.iter().map(|a| Arm { body: strip(&a.body), ..a.clone() }).collect()),
        Consumer::Method(m, ps, cs) => Consumer::Method(m.clone(), ps.iter().map(strip_producer).collect(), cs.iter().map(strip_consumer).collect()),
        other => other.clone(),
    }
}

/// `export "c_name" = S -> rep`: definition `S` is a function C can call as
/// `c_name`, each of its parameters a C argument, answering `result`. A
/// program of exports is built as a library, not an executable.
#[derive(Clone, Debug, PartialEq)]
pub struct Export {
    pub name: String,
    pub symbol: Symbol,
    pub result: Rep,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_are_written_as_the_spec_spells_them() {
        assert_eq!(Symbol::idyll("App", "double").to_string(), "idyll:App/double");
        assert_eq!(Symbol::idyll("App", "Math.double").to_string(), "idyll:App/Math.double");
        assert_eq!(Symbol::idyll("Prelude", "List").child("::").to_string(), "idyll:Prelude/List.\"::\"");
        assert_eq!(Symbol::idyll("Prelude", "Nat.x'").to_string(), "idyll:Prelude/Nat.\"x'\"");
        assert_eq!(Symbol::idyll("Json@1.2.0-alpha.1", "parse").to_string(), "idyll:Json@1.2.0-alpha.1/parse");
        // an operator with dots of its own stays one segment
        assert_eq!(Symbol::idyll("App", "Ops....").path, ["Ops", "..."]);
    }
}
