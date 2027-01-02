//! `@extract`: C made of the functions of a package written against
//! `Std.Low`, Idyll's low-level fragment (docs/LOW.md, step 4).
//!
//! A function marked `@extract` is read as it was elaborated (its `Core`),
//! with the types the checker knew of it worked out again by the
//! [`Typer`], and written out as plain C: no runtime, no collector. What it
//! calls is written out with it, as `static` functions; only the marked ones
//! are C's to call, by the names `@extract(name)` gives them.
//!
//! | Idyll                                   | C                                  |
//! | --------------------------------------- | ---------------------------------- |
//! | `UInt8` .. `UInt64`, `Int8` .. `Int`    | `uint8_t` .. `int64_t`, wrapping   |
//! | `Bool`, `()`                            | `bool`, `void`                     |
//! | `Buffer a len`                          | `a *` (its length where kept)      |
//! | `malloc x n`, `free b`                  | `malloc`, `free`                   |
//! | `alloca x n` in a frame                 | an array local to a block          |
//! | `pushFrame ()` .. `popFrame ()`, `withFrame` | `{` .. `}`                    |
//! | `index b i ok`, `update b i ok x`       | `b[i]`, `b[i] = x`: `ok` proved it |
//! | `read b i`, `write b i x`               | the same, bounds checked           |
//! | a function                              | a C function; a call of itself in  |
//! |                                         | tail position, a loop              |
//!
//! What is not in the fragment is refused, each with why: a function taken
//! or made as a value (a closure), data other than those above, an effect
//! other than `Mem`, and a function still generic in a type.
//!
//! The C checks what the model (`runMem`) catches as it runs where checking
//! costs little: an index out of bounds (where it comes with no proof, by
//! `read` and `write`), a length past the model's `maxWords`, a `malloc` that gives
//! nothing, and division by zero. Each stops the program, saying which, as
//! the model would stop the run. A use after `free` or after a frame is
//! popped is not checked: step 3 proves those away.

use idyllic_builtins::{Builtin, Native, NumOp, NumTy, Prim, Width};
use idyllic_typecheck::core::{Core, Head, Note};
use idyllic_typecheck::typer::{Scope, Typer};
use idyllic_typecheck::value::Value;
use idyllic_typecheck::TypeCheckResult;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::rc::Rc;

/// What extracting a package made.
#[derive(Clone, Debug)]
pub struct Extracted {
    /// the C: one translation unit, with every function the marked ones need
    pub c: String,
    /// a header declaring the marked ones
    pub header: String,
    /// the marked ones, as C has them, in the order they were marked
    pub functions: Vec<Signature>,
}

/// A function C may call, as the extracted C has it.
#[derive(Clone, Debug)]
pub struct Signature {
    /// its Idyll name, and its C one
    pub name: String,
    pub c_name: String,
    /// what it takes, in order, including what C does not get
    pub params: Vec<Param>,
    pub ret: CTy,
}

/// A parameter of an extracted function.
#[derive(Clone, Debug)]
pub struct Param {
    pub name: String,
    /// `None` if it is nothing at run time (a type, a proof, a length taken
    /// at grade 0); C does not get it
    pub ty: Option<CTy>,
    /// whether it is implicit, `{len : [] UInt32}`
    pub implicit: bool,
    /// for a buffer, its length: the parameter it is (by place), or a
    /// constant
    pub len: Option<Len>,
}

/// What a buffer's type says its length is.
#[derive(Clone, Debug, PartialEq)]
pub enum Len {
    Param(usize),
    Const(u64),
}

/// A type C has for a value of the fragment.
#[derive(Clone, Debug, PartialEq)]
pub enum CTy {
    Unit,
    Bool,
    /// `Int`, a 64-bit integer, and the sized ones
    Num(NumTy),
    /// a buffer of these
    Buf(Box<CTy>),
}

impl CTy {
    /// How C writes it.
    pub fn c(&self) -> String {
        match self {
            CTy::Unit => "void".into(),
            CTy::Bool => "bool".into(),
            CTy::Num(n) => num_c(*n).into(),
            CTy::Buf(e) => format!("{} *", e.c()),
        }
    }

    /// How Idyll writes it.
    pub fn idyll(&self) -> String {
        match self {
            CTy::Unit => "()".into(),
            CTy::Bool => "Bool".into(),
            CTy::Num(n) => n.name().into(),
            CTy::Buf(e) => format!("Buffer {}", e.idyll()),
        }
    }

    /// How many bytes an element of this type is in a buffer.
    pub fn bytes(&self) -> usize {
        match self {
            CTy::Num(NumTy::Word(w)) => (w.bits() / 8) as usize,
            CTy::Bool => 1,
            _ => 8,
        }
    }
}

fn num_c(n: NumTy) -> &'static str {
    match n {
        NumTy::Int => "int64_t",
        NumTy::Word(Width::I8) => "int8_t",
        NumTy::Word(Width::I16) => "int16_t",
        NumTy::Word(Width::I32) => "int32_t",
        NumTy::Word(Width::U8) => "uint8_t",
        NumTy::Word(Width::U16) => "uint16_t",
        NumTy::Word(Width::U32) => "uint32_t",
        NumTy::Word(Width::U64) => "uint64_t",
        NumTy::Float => "double",
        NumTy::Float32 => "float",
    }
}

/// The unsigned type arithmetic on `n` is done in, so that it wraps rather
/// than overflow (which C leaves undefined for a signed type, and for a
/// small unsigned one promoted to `int`).
fn wide_c(n: NumTy) -> &'static str {
    match n {
        NumTy::Word(w) if w.bits() <= 32 => "uint32_t",
        _ => "uint64_t",
    }
}

fn bits(n: NumTy) -> u32 {
    match n {
        NumTy::Word(w) => w.bits(),
        _ => 64,
    }
}

/// The most elements a buffer may have: the model's `maxWords`, 2^24.
pub const MAX_WORDS: u64 = 1 << 24;

/// How the C is to be made.
#[derive(Clone, Debug, Default)]
pub struct Config {
    /// what every marked function's C name begins with (`idyllic --extract
    /// --symbol-prefix`), so that the C may be linked into a program that
    /// has names of its own like them; none by default
    pub prefix: String,
}

/// Make C of the `@extract` functions of a checked and linked program.
/// What cannot be is refused: each reason, saying where.
pub fn extract(tc: &mut TypeCheckResult) -> Result<Extracted, Vec<String>> {
    extract_with(tc, &Config::default())
}

/// [`extract`], made as `config` says.
pub fn extract_with(tc: &mut TypeCheckResult, config: &Config) -> Result<Extracted, Vec<String>> {
    if tc.extracts.is_empty() {
        return Err(vec!["nothing is marked @extract".into()]);
    }
    let names: Vec<(String, String)> = tc
        .extracts
        .iter()
        .map(|(u, c)| (tc.symbols.get(u).map_or_else(|| c.clone(), |(_, p)| p.rsplit('.').next().unwrap_or(p).to_string()), format!("{}{c}", config.prefix)))
        .collect();
    let refused = linkable(&config.prefix, &names);
    if !refused.is_empty() {
        return Err(refused);
    }
    let solutions = tc.meta_solutions.clone();
    let program = tc.program.as_ref().map(|p| p.zonked(&solutions));
    let recs: HashMap<usize, (usize, Rc<Core>, String, bool)> =
        tc.rec_defs.iter().map(|d| (d.unique, (d.lvl, d.core.zonked(&solutions), d.name.clone(), d.local))).collect();
    let typer = &mut tc.typer;
    // the scope at each top-level definition: the builtins, the primitives,
    // then the definitions, as the lowering has it
    let mut scope = typer.scope();
    let base = Builtin::ALL.len() + Prim::ALL.len();
    let mut tops: Vec<(String, Rc<Core>)> = Vec::new();
    let mut levels = vec![scope.clone()];
    let mut c = program.clone();
    while let Some(p) = c.clone() {
        let Core::Let(x, rhs, body) = &*p else { break };
        if tops.len() >= tc.toplevel.len() {
            break;
        }
        scope = typer.define(&scope, x, rhs);
        levels.push(scope.clone());
        tops.push((x.clone(), rhs.clone()));
        c = Some(body.clone());
    }
    let mut x = Extractor {
        typer,
        symbols: &tc.symbols,
        natives: &tc.natives,
        ops: &tc.ops,
        ctors: &tc.ctors,
        toplevel: &tc.toplevel,
        icits: tc
            .catalog
            .iter()
            .filter_map(|d| {
                let mut out = Vec::new();
                let mut t = &d.ty;
                while let Core::Pi { icit, cod, .. } = &**t {
                    out.push(*icit == idyllic_ast::Icit::Implicit);
                    t = cod;
                }
                d.unique.map(|u| (u, out))
            })
            .collect(),
        recs,
        tops,
        levels,
        base,
        fns: HashMap::new(),
        order: Vec::new(),
        queue: Vec::new(),
        errors: Vec::new(),
        helpers: Vec::new(),
        bodies: Vec::new(),
    };
    let mut functions = Vec::new();
    for (u, c_name) in tc.extracts.clone() {
        match x.function(u, Some(format!("{}{c_name}", config.prefix))) {
            Ok(info) => functions.push(info.signature()),
            Err(why) => x.errors.push(why),
        }
    }
    while let Some(u) = x.queue.pop() {
        if let Err(why) = x.body(u) {
            x.errors.push(why);
        }
    }
    if !x.errors.is_empty() {
        let mut errors = std::mem::take(&mut x.errors);
        errors.dedup();
        return Err(errors);
    }
    Ok(x.finish(functions))
}

/// C's keywords (C11's, and C23's new ones), which no function may be
/// called.
const C_KEYWORDS: &[&str] = &[
    "alignas", "alignof", "auto", "bool", "break", "case", "char", "const", "constexpr", "continue", "default", "do", "double",
    "else", "enum", "extern", "false", "float", "for", "goto", "if", "inline", "int", "long", "nullptr", "register", "restrict",
    "return", "short", "signed", "sizeof", "static", "static_assert", "struct", "switch", "thread_local", "true", "typedef",
    "typeof", "typeof_unqual", "union", "unsigned", "void", "volatile", "while",
];

/// What the C made of a function not marked is called: `idyll_` and its
/// name. A marked one's name may not begin so, since it is global and they
/// are not, and the two would be one name in one translation unit.
const OWN: &str = "idyll_";

/// Why the marked functions (each its Idyll name and the C name it is to
/// have, the prefix on it) cannot be linked by those names: a prefix that
/// cannot begin a C identifier, a name that is none, or is a keyword, or
/// begins as the C's own functions' do, and a name two functions have.
fn linkable(prefix: &str, names: &[(String, String)]) -> Vec<String> {
    let mut why = Vec::new();
    let ident_start = |c: char| c.is_ascii_alphabetic() || c == '_';
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    if !prefix.is_empty() && !(prefix.starts_with(ident_start) && prefix.chars().all(ident)) {
        why.push(format!("the symbol prefix `{prefix}` is not the start of a C identifier: it must be letters, digits and `_`, not beginning with a digit"));
        return why;
    }
    let mut seen: Vec<(&str, &str)> = Vec::new();
    for (name, c) in names {
        if !(c.starts_with(ident_start) && c.chars().all(ident)) {
            why.push(format!("`{c}`, the C name of {name}, is not a C identifier: give it one with `@extract(name)`"));
        } else if C_KEYWORDS.contains(&c.as_str()) {
            why.push(format!("`{c}`, the C name of {name}, is a keyword of C's: give it another with `@extract(name)`"));
        } else if let Some(own) = [OWN, "IDYLL_"].into_iter().find(|o| c.starts_with(o)) {
            why.push(format!("`{c}`, the C name of {name}, begins with `{own}`, which the extracted C keeps for its own names"));
        }
        match seen.iter().find(|(_, d)| d == c) {
            Some((other, _)) => why.push(format!("{other} and {name} are both `{c}` in C: give one another name with `@extract(name)`")),
            None => seen.push((name, c)),
        }
    }
    why
}

/// A function being extracted: what C calls it, what it takes, what it
/// gives.
#[derive(Clone)]
struct FnInfo {
    name: String,
    c_name: String,
    exported: bool,
    params: Vec<Param>,
    ret: CTy,
    /// its body, under its parameters' lambdas, and the scope it is in
    body: Rc<Core>,
    scope: Scope,
}

impl FnInfo {
    fn signature(&self) -> Signature {
        Signature { name: self.name.clone(), c_name: self.c_name.clone(), params: self.params.clone(), ret: self.ret.clone() }
    }

    fn prototype(&self) -> String {
        let params: Vec<String> = self
            .params
            .iter()
            .filter_map(|p| p.ty.as_ref().filter(|t| **t != CTy::Unit).map(|t| format!("{}{}", decl_ty(t), c_ident(&p.name))))
            .collect();
        let params = if params.is_empty() { "void".to_string() } else { params.join(", ") };
        format!("{}{}({})", decl_ty(&self.ret), self.c_name, params)
    }
}

/// `t` as it is written before a name: `uint32_t *b`, `bool x`.
fn decl_ty(t: &CTy) -> String {
    let c = t.c();
    if c.ends_with('*') {
        c
    } else {
        format!("{c} ")
    }
}

struct Extractor<'a> {
    typer: &'a mut Typer,
    symbols: &'a HashMap<usize, (String, String)>,
    natives: &'a HashMap<usize, idyllic_typecheck::natives::NativeInfo>,
    ops: &'a HashMap<usize, idyllic_typecheck::handlers::OpInfo>,
    ctors: &'a HashMap<usize, idyllic_typecheck::CtorInfo>,
    toplevel: &'a [usize],
    /// whether each argument of a declared function is implicit, as its
    /// signature says
    icits: HashMap<usize, Vec<bool>>,
    /// each recursive definition: the level it is at, its body, its name,
    /// and whether it is local to another
    recs: HashMap<usize, (usize, Rc<Core>, String, bool)>,
    /// the top-level `let`s, by level after `base`
    tops: Vec<(String, Rc<Core>)>,
    levels: Vec<Scope>,
    base: usize,
    fns: HashMap<usize, FnInfo>,
    /// the functions, in the order they were first met
    order: Vec<usize>,
    /// those whose bodies are still to write
    queue: Vec<usize>,
    errors: Vec<String>,
    /// helpers the C needs, by name, written once
    helpers: Vec<(String, String)>,
    /// each function's C, by its unique
    bodies: Vec<(usize, String)>,
}

/// Where a variable of the function being written is.
#[derive(Clone, Debug)]
enum Local {
    /// nothing at run time
    Erased,
    /// a `()`
    Unit,
    /// a C variable, or an expression with no effects (a literal)
    Val(String, CTy),
    /// what `holds test` gives, a `Maybe (So test)`: `Just` a proof, which
    /// is nothing at run time, exactly where the C test (a variable) is true
    Holds(String),
}

/// What is done with a value a term computes, where it is in tail position.
#[derive(Clone, Debug)]
enum Dest {
    Return,
    Assign(String),
    Discard,
}

/// One function's C, as it is written.
struct Body {
    unique: usize,
    /// the function's parameters' C names, kept ones only, for a call of
    /// itself in tail position to assign
    params: Vec<String>,
    decls: Vec<String>,
    lines: Vec<String>,
    depth: usize,
    fresh: usize,
    /// how many frames are pushed, here
    frames: usize,
    /// whether it calls itself in tail position, and so is a loop
    loops: bool,
    /// what it is, for messages
    name: String,
}

impl Body {
    fn line(&mut self, s: impl Into<String>) {
        let pad = "  ".repeat(self.depth + 1);
        self.lines.push(format!("{pad}{}", s.into()));
    }

    fn fresh(&mut self, hint: &str) -> String {
        self.fresh += 1;
        format!("{}_{}", c_ident(hint), self.fresh)
    }

    /// A new variable of type `t`, declared at the top of the function.
    fn temp(&mut self, hint: &str, t: &CTy) -> String {
        let v = self.fresh(hint);
        self.decls.push(format!("  {}{v};", decl_ty(t)));
        v
    }
}

/// A name as a C identifier: letters, digits and `_`, anything else as its
/// code, and never a keyword (every local has a number after it anyway).
pub fn c_ident(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else if ch == '.' {
            out.push('_');
        } else if ch == '\'' {
            out.push_str("_q");
        } else {
            let _ = write!(out, "_{:x}", ch as u32);
        }
    }
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}

type R<T> = Result<T, String>;

/// `c` with its applications taken apart: the head, and its arguments in
/// order.
fn spine(c: &Rc<Core>) -> (Rc<Core>, Vec<Rc<Core>>) {
    let mut args = Vec::new();
    let mut c = c.clone();
    loop {
        match &*c.clone() {
            Core::App(f, a) => {
                args.push(a.clone());
                c = f.clone();
            }
            Core::Runtime(Note::Has(_) | Note::At(_), inner) => c = inner.clone(),
            _ => break,
        }
    }
    args.reverse();
    (c, args)
}

/// What is under an erased argument's note.
fn unerased(c: &Rc<Core>) -> &Rc<Core> {
    match &**c {
        Core::Runtime(Note::Erased, inner) => inner,
        _ => c,
    }
}

impl Extractor<'_> {
    fn symbol(&self, u: usize) -> Option<(&str, &str)> {
        self.symbols.get(&u).map(|(p, path)| (p.as_str(), path.as_str()))
    }

    /// `Std.Low`'s `name`, if `u` is it.
    fn low(&self, u: usize) -> Option<&str> {
        match self.symbol(u) {
            Some(("Std", path)) => path.strip_prefix("Low.").map(|p| p.strip_prefix("Mem.").unwrap_or(p)),
            _ => None,
        }
    }

    /// Whether the constructor `u` is `ty`'s `name` (the prelude's).
    fn ctor_is(&self, u: usize, ty: &str, name: &str) -> bool {
        self.symbol(u).is_some_and(|(p, path)| p == "Prelude" && path == format!("{ty}.{name}"))
    }

    /// What a definition's name says it is, for messages.
    fn name_of(&self, u: usize) -> String {
        match self.symbol(u) {
            Some((p, path)) if p == "Std" || p == "Prelude" => format!("{path} (in {p})"),
            Some((_, path)) => path.to_string(),
            None => self.recs.get(&u).map_or_else(|| format!("#{u}"), |r| r.2.clone()),
        }
    }

    /// The type C has for a value of `ty` (in `s`), or why there is none.
    fn c_type(&mut self, s: &Scope, ty: &Rc<Value>) -> R<CTy> {
        let v = self.typer.head_of(s, ty);
        match &*v {
            Value::LitTy(Builtin::Unit) => Ok(CTy::Unit),
            Value::LitTy(Builtin::Bool) => Ok(CTy::Bool),
            Value::LitTy(b) => match b.number() {
                Some(n) if !n.is_float() => Ok(CTy::Num(n)),
                Some(_) => Err("a float, which the fragment has not got yet".into()),
                None => Err(format!("a {b:?}, which C has no plain type for")),
            },
            Value::BoxTy(_, a) => self.c_type(s, a),
            Value::Opaque(u, _, spine) if self.low(*u) == Some("Buffer") => {
                let Some(idyllic_typecheck::value::Elim::App(a)) = spine.first() else {
                    return Err("a buffer of something unknown".into());
                };
                match self.c_type(s, a)? {
                    CTy::Num(n) => Ok(CTy::Buf(Box::new(CTy::Num(n)))),
                    other => Err(format!("a buffer of {}, where a buffer holds machine integers", other.idyll())),
                }
            }
            Value::Rigid(_, x, _) => Err(format!("of the type {x}, a variable: a function generic in a type is extracted only once it is given one")),
            Value::Pi { .. } | Value::Once(_) => Err("a function: closures are not extracted, only first-order functions".into()),
            Value::Opaque(u, x, _) => {
                let _ = u;
                Err(format!("{x}, data or a trait's dictionary: only machine integers, Bool, () and buffers are extracted, and a function generic in a type only once it is given one"))
            }
            Value::Comp(..) => Err("a computation".into()),
            _ => Err("a type the fragment has nothing for".into()),
        }
    }

    /// The function `u`, read: what it takes and gives. It is queued for
    /// its body to be written the first time.
    fn function(&mut self, u: usize, c_name: Option<String>) -> R<FnInfo> {
        if let Some(f) = self.fns.get_mut(&u) {
            if let Some(c) = c_name {
                f.c_name = c;
                f.exported = true;
            }
            return Ok(f.clone());
        }
        let name = self.name_of(u);
        // where it is defined, and as what
        let (lvl, core) = if let Some((lvl, core, _, local)) = self.recs.get(&u).cloned() {
            if local {
                return Err(format!("{name} is defined inside another function: a local function is a closure, which is not extracted"));
            }
            (lvl, core)
        } else if let Some(k) = self.toplevel.iter().position(|t| *t == u) {
            (self.base + k, self.tops[k].1.clone())
        } else {
            return Err(format!("{name} is not a function of the program's"));
        };
        let Some(at) = lvl.checked_sub(self.base).and_then(|k| self.levels.get(k)).cloned() else {
            return Err(format!("{name} is where the extraction cannot place it"));
        };
        // its type, as declared
        let head = if self.recs.contains_key(&u) {
            Rc::new(Core::Opaque(u, name.clone()))
        } else {
            let k = lvl - self.base;
            // (the variable, as seen from just after it)
            let after = self.levels[k + 1].clone();
            let ty = self.typer.var_type(&after, lvl);
            return self.read_function(u, name, c_name, core, at, ty);
        };
        let Some(ty) = self.typer.type_of(&at, &head) else {
            return Err(format!("{name}: its type is not known"));
        };
        self.read_function(u, name, c_name, core, at, ty)
    }

    fn read_function(&mut self, u: usize, name: String, c_name: Option<String>, core: Rc<Core>, at: Scope, ty: Rc<Value>) -> R<FnInfo> {
        let mut s = at;
        let mut ty = ty;
        let mut c = core;
        let mut params = Vec::new();
        // (whether it takes a type)
        let mut generic = false;
        loop {
            let (x, inner) = match &*c {
                Core::Runtime(Note::Binds { .. }, l) => match &**l {
                    Core::Lam(x, b) => (x.clone(), b.clone()),
                    _ => break,
                },
                Core::Lam(x, b) => (x.clone(), b.clone()),
                _ => break,
            };
            // (as the signature says: a non-recursive definition's type, as
            // the checker keeps it, has its implicit arguments explicit)
            let implicit = match self.icits.get(&u).and_then(|is| is.get(params.len())) {
                Some(i) => *i,
                None => matches!(&*self.typer.head_of(&s, &ty), Value::Pi { icit: idyllic_ast::Icit::Implicit, .. }),
            };
            let Some((_, zero, dom, cod)) = self.typer.arrow(&s, &ty) else {
                return Err(format!("{name}: it takes more than its type says"));
            };
            generic |= self.typer.is_kind(&dom);
            let erased = zero || self.typer.is_kind(&dom) || matches!(&*self.typer.head_of(&s, &dom), Value::LitTy(b) if !is_value_builtin(*b));
            let pty = if erased {
                None
            } else {
                match self.c_type(&s, &dom) {
                    Ok(t) => Some(t),
                    Err(_) if generic => {
                        return Err(format!(
                            "{name} cannot be extracted: it is generic in a type, and a function generic in a type is extracted only once it is given one"
                        ))
                    }
                    Err(why) => return Err(format!("{name} cannot be extracted: its argument {x} is {why}")),
                }
            };
            let len = match &pty {
                Some(CTy::Buf(_)) => self.buffer_len(&s, &dom, params.len()),
                _ => None,
            };
            params.push(Param { name: x.clone(), ty: pty, implicit, len });
            s = self.typer.bind_value(&s, &x, &dom);
            ty = cod;
            c = inner;
        }
        let ret = match self.c_type(&s, &ty) {
            Ok(t) => t,
            Err(why) => return Err(format!("{name} cannot be extracted: what it gives is {why}")),
        };
        if let CTy::Buf(_) = ret {
            // (fine: a pointer)
        }
        // what it performs: Mem, and nothing else
        match self.typer.performs(&s, &c) {
            Some((effects, vars)) => {
                if let Some(e) = effects.iter().find(|e| self.low(**e) != Some("Mem")) {
                    return Err(format!(
                        "{name} cannot be extracted: it performs {}, and an extracted function performs only Mem",
                        self.name_of(*e)
                    ));
                }
                if !vars.is_empty() {
                    return Err(format!("{name} cannot be extracted: it performs effects it is generic in, and an extracted function performs only Mem"));
                }
            }
            None => return Err(format!("{name} cannot be extracted: what it performs is not known")),
        }
        let exported = c_name.is_some();
        let c_name = c_name.unwrap_or_else(|| format!("idyll_{}", c_ident(&self.symbol(u).map_or(name.clone(), |(_, p)| p.to_string()))));
        let info = FnInfo { name, c_name, exported, params, ret, body: c, scope: s };
        self.fns.insert(u, info.clone());
        self.order.push(u);
        self.queue.push(u);
        Ok(info)
    }

    /// What a buffer parameter's type says its length is, if a parameter
    /// before it or a constant.
    fn buffer_len(&mut self, s: &Scope, ty: &Rc<Value>, here: usize) -> Option<Len> {
        let v = self.typer.head_of(s, ty);
        let Value::Opaque(_, _, spine) = &*v else { return None };
        let Some(idyllic_typecheck::value::Elim::App(len)) = spine.get(1) else { return None };
        match &*self.typer.head_of(s, len) {
            Value::Rigid(l, _, sp) if sp.is_empty() => {
                let first = s.len() - here;
                l.checked_sub(first).filter(|p| *p < here).map(Len::Param)
            }
            Value::Lit(idyllic_ast::Lit::Word(_, n)) => Some(Len::Const(*n)),
            Value::Lit(idyllic_ast::Lit::Int(n)) => Some(Len::Const(*n as u64)),
            _ => None,
        }
    }

    /// Write the body of `u`.
    fn body(&mut self, u: usize) -> R<()> {
        let info = self.fns[&u].clone();
        let mut b = Body {
            unique: u,
            params: Vec::new(),
            decls: Vec::new(),
            lines: Vec::new(),
            depth: 0,
            fresh: 0,
            frames: 0,
            loops: false,
            name: info.name.clone(),
        };
        let mut env = Vec::new();
        for p in &info.params {
            match &p.ty {
                Some(CTy::Unit) => env.push(Local::Unit),
                Some(t) => {
                    let c = c_ident(&p.name);
                    b.params.push(c.clone());
                    env.push(Local::Val(c, t.clone()));
                }
                None => env.push(Local::Erased),
            }
        }
        let first = info.scope.len() - info.params.len();
        let mut f = Fn { x: self, first, env };
        f.tail(&mut b, &info.scope, &info.body, &Dest::Return)?;
        // a frame left pushed has said so already
        let mut text = String::new();
        let _ = writeln!(text, "{}{} {{", if info.exported { "" } else { "static " }, info.prototype());
        for d in &b.decls {
            let _ = writeln!(text, "{d}");
        }
        if b.loops {
            let _ = writeln!(text, "  for (;;) {{");
            for l in &b.lines {
                let _ = writeln!(text, "  {l}");
            }
            let _ = writeln!(text, "  }}");
        } else {
            for l in &b.lines {
                let _ = writeln!(text, "{l}");
            }
        }
        let _ = writeln!(text, "}}");
        self.bodies.push((u, text));
        Ok(())
    }

    /// A helper the C needs, written once.
    fn helper(&mut self, name: &str, text: impl FnOnce() -> String) -> String {
        if !self.helpers.iter().any(|(n, _)| n == name) {
            let t = text();
            self.helpers.push((name.to_string(), t));
        }
        name.to_string()
    }

    fn finish(mut self, functions: Vec<Signature>) -> Extracted {
        let mut c = String::new();
        c.push_str(PRELUDE);
        for (_, h) in &self.helpers {
            c.push_str(h);
            c.push('\n');
        }
        // every function declared first, so that they may call each other
        // in any order
        for u in &self.order {
            let f = &self.fns[u];
            let _ = writeln!(c, "{}{};", if f.exported { "" } else { "static " }, f.prototype());
        }
        c.push('\n');
        self.bodies.sort_by_key(|(u, _)| self.order.iter().position(|o| o == u));
        for (_, b) in &self.bodies {
            c.push_str(b);
            c.push('\n');
        }
        let mut header = String::from("/* Made by idyllic --extract: the functions marked @extract. */\n#pragma once\n#include <stdbool.h>\n#include <stdint.h>\n\n");
        for u in &self.order {
            let f = &self.fns[u];
            if f.exported {
                let _ = writeln!(header, "{};", f.prototype());
            }
        }
        Extracted { c, header, functions }
    }
}

fn is_value_builtin(b: Builtin) -> bool {
    matches!(b, Builtin::Unit | Builtin::Bool | Builtin::Int | Builtin::Char | Builtin::Str) || b.number().is_some()
}

const PRELUDE: &str = r#"/* Made by idyllic --extract, of Idyll functions written against Std.Low
   (docs/LOW.md): plain C, with no runtime. */
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

/* What the model (Std.Low's runMem) would stop at, stopping here: define
   IDYLL_LOW_FAULT to do otherwise. */
#ifndef IDYLL_LOW_FAULT
#define IDYLL_LOW_FAULT idyll_low_fault
static void idyll_low_fault(const char *what, int64_t a, int64_t b) {
  fprintf(stderr, "fault: %s (%lld, %lld)\n", what, (long long)a, (long long)b);
  abort();
}
#endif

"#;

/// The function being written: its extractor, the level its parameters
/// start at, and its variables from there.
struct Fn<'x, 'a> {
    x: &'x mut Extractor<'a>,
    first: usize,
    env: Vec<Local>,
}

/// What a variable refers to.
enum VarIs {
    Local(Local),
    /// a top-level definition, by its place among them
    Top(usize),
    Prim(Prim),
    Builtin,
}

impl Fn<'_, '_> {
    fn var(&self, s: &Scope, i: usize) -> VarIs {
        let lvl = s.len() - 1 - i;
        if lvl >= self.first {
            return VarIs::Local(self.env.get(lvl - self.first).cloned().unwrap_or(Local::Erased));
        }
        if lvl >= self.x.base {
            return VarIs::Top(lvl - self.x.base);
        }
        let nb = Builtin::ALL.len();
        if lvl >= nb {
            return VarIs::Prim(Prim::ALL[lvl - nb]);
        }
        VarIs::Builtin
    }

    fn type_of(&mut self, s: &Scope, c: &Rc<Core>) -> R<CTy> {
        let Some(ty) = self.x.typer.type_of(s, c) else { return Err("a term whose type is not known".into()) };
        self.x.c_type(s, &ty)
    }

    /// `c`, in tail position: what it computes given to `dest`.
    fn tail(&mut self, b: &mut Body, s: &Scope, c: &Rc<Core>, dest: &Dest) -> R<()> {
        match &**c {
            Core::Let(x, rhs, body) => {
                let local = self.bind(b, s, x, rhs)?;
                let s2 = self.x.typer.define(s, x, rhs);
                self.env.push(local);
                let r = self.tail(b, &s2, body, dest);
                self.env.pop();
                r
            }
            Core::Case(scrut, alts) => {
                if alts.iter().all(|a| matches!(a.head, Head::Bool(_))) {
                    let (cond, _) = self.value(b, s, scrut)?;
                    let at = b.frames;
                    let arm = |val: bool| alts.iter().find(|a| a.head == Head::Bool(val));
                    match (arm(true), arm(false)) {
                        (Some(t), Some(f)) => {
                            b.line(format!("if ({cond}) {{"));
                            b.depth += 1;
                            let st = self.x.typer.bool_scope(s, scrut, true);
                            self.tail(b, &st, &t.body, dest)?;
                            self.same_frames(b, at)?;
                            b.depth -= 1;
                            b.line("} else {");
                            b.depth += 1;
                            let sf = self.x.typer.bool_scope(s, scrut, false);
                            self.tail(b, &sf, &f.body, dest)?;
                            self.same_frames(b, at)?;
                            b.depth -= 1;
                            b.line("}");
                            Ok(())
                        }
                        (Some(a), None) | (None, Some(a)) => {
                            let st = self.x.typer.bool_scope(s, scrut, a.head == Head::Bool(true));
                            self.tail(b, &st, &a.body, dest)
                        }
                        (None, None) => {
                            b.line("abort();");
                            Ok(())
                        }
                    }
                } else if let Some(test) = self.holds(b, s, scrut)? {
                    // `case holds t of { Just ok -> ..; Nothing -> .. }`: a
                    // test, the proof in its first branch nothing in C
                    let at = b.frames;
                    let mut branches = Vec::new();
                    for want in ["Just", "Nothing"] {
                        let Some(alt) = alts.iter().find(|a| matches!(a.head, Head::Con(u) if self.x.ctor_is(u, "Maybe", want))) else {
                            branches.push(None);
                            continue;
                        };
                        branches.push(Some(alt));
                    }
                    b.line(format!("if ({test}) {{"));
                    for (k, alt) in branches.into_iter().enumerate() {
                        if k == 1 {
                            b.line("} else {");
                        }
                        b.depth += 1;
                        match alt {
                            Some(alt) => {
                                let inner = self.x.typer.alt_scope(s, scrut, alt);
                                let n = inner.len() - s.len();
                                for _ in 0..n {
                                    self.env.push(Local::Erased);
                                }
                                let r = self.tail(b, &inner, &alt.body, dest);
                                for _ in 0..n {
                                    self.env.pop();
                                }
                                r?;
                            }
                            None => b.line("abort();"),
                        }
                        self.same_frames(b, at)?;
                        b.depth -= 1;
                    }
                    b.line("}");
                    Ok(())
                } else {
                    Err(format!("{}: a case on data, which is not extracted: only on Bool, and on what holds gives", b.name))
                }
            }
            Core::Runtime(Note::Has(_), inner) | Core::BoxIntro(inner) | Core::Unbox(inner) => self.tail(b, s, inner, dest),
            Core::Runtime(Note::Forced | Note::At(_), inner) => self.tail(b, s, inner, dest),
            _ => {
                // a call of itself, in tail position: a loop
                let (head, args) = spine(c);
                if let (Dest::Return, Core::Opaque(u, _)) = (dest, &*head) {
                    if *u == b.unique && args.len() == self.x.fns[u].params.len() {
                        return self.again(b, s, &args);
                    }
                }
                if let Some(w) = self.within_frame(b, s, &head, &args, dest)? {
                    return Ok(w);
                }
                let (e, t) = self.value(b, s, c)?;
                self.give(b, e, &t, dest)
            }
        }
    }

    fn give(&mut self, b: &mut Body, e: String, t: &CTy, dest: &Dest) -> R<()> {
        match dest {
            Dest::Return => {
                if b.frames > 0 {
                    return Err(format!("{}: it returns with a frame still pushed: pop it first, as the model would leave it pushed", b.name));
                }
                if *t == CTy::Unit {
                    if !e.is_empty() {
                        b.line(format!("{e};"));
                    }
                    b.line("return;");
                } else {
                    b.line(format!("return {e};"));
                }
            }
            Dest::Assign(v) if *t != CTy::Unit => b.line(format!("{v} = {e};")),
            Dest::Assign(_) | Dest::Discard => {
                if !e.is_empty() && *t == CTy::Unit {
                    b.line(format!("{e};"));
                } else if !e.is_empty() && !is_simple(&e) {
                    b.line(format!("(void)({e});"));
                }
            }
        }
        Ok(())
    }

    fn same_frames(&self, b: &Body, at: usize) -> R<()> {
        if b.frames != at {
            return Err(format!("{}: a frame is pushed or popped on one branch and not the other", b.name));
        }
        Ok(())
    }

    /// A call of the function itself, in tail position: its parameters
    /// given the new values, and round again.
    fn again(&mut self, b: &mut Body, s: &Scope, args: &[Rc<Core>]) -> R<()> {
        if b.frames > 0 {
            return Err(format!("{}: it calls itself with a frame still pushed", b.name));
        }
        let params = self.x.fns[&b.unique].params.clone();
        let mut news = Vec::new();
        for (p, a) in params.iter().zip(args) {
            match &p.ty {
                Some(CTy::Unit) => self.tail(b, s, a, &Dest::Discard)?,
                Some(t) => {
                    let (e, _) = self.value(b, s, a)?;
                    news.push((e, t.clone()));
                }
                None => {}
            }
        }
        // each new value in a variable of its own first, as one may be
        // computed from another's old value
        let mut temps = Vec::new();
        for (i, (e, t)) in news.into_iter().enumerate() {
            if e == b.params[i] {
                temps.push(None);
                continue;
            }
            if is_simple(&e) && !b.params.iter().any(|p| mentions_ident(&e, p)) {
                temps.push(Some(e));
                continue;
            }
            let v = b.temp(&b.params[i].clone(), &t);
            b.line(format!("{v} = {e};"));
            temps.push(Some(v));
        }
        for (i, t) in temps.into_iter().enumerate() {
            if let Some(t) = t {
                let p = b.params[i].clone();
                b.line(format!("{p} = {t};"));
            }
        }
        b.line("continue;");
        b.loops = true;
        Ok(())
    }

    /// `let x = rhs`, as what `x` is then.
    fn bind(&mut self, b: &mut Body, s: &Scope, x: &str, rhs: &Rc<Core>) -> R<Local> {
        if let Core::Runtime(Note::Erased, _) = &**rhs {
            return Ok(Local::Erased);
        }
        if let Some(test) = self.holds(b, s, rhs)? {
            return Ok(Local::Holds(test));
        }
        let t = match self.type_of(s, rhs) {
            Ok(t) => t,
            Err(why) => {
                // a proof, a type: nothing at run time
                if let Some(ty) = self.x.typer.type_of(s, rhs) {
                    if self.x.typer.is_kind(&ty) {
                        return Ok(Local::Erased);
                    }
                }
                return Err(format!("{}: {x} is {why}", b.name));
            }
        };
        if t == CTy::Unit {
            self.tail(b, s, rhs, &Dest::Discard)?;
            return Ok(Local::Unit);
        }
        let (head, args) = spine(rhs);
        let framed = self.head_unique(s, &head).is_some_and(|u| self.x.low(u) == Some("withFrame"));
        match &**rhs {
            _ if framed => {
                let v = b.temp(x, &t);
                self.tail(b, s, rhs, &Dest::Assign(v.clone()))?;
                let _ = args;
                Ok(Local::Val(v, t))
            }
            Core::Let(..) | Core::Case(..) => {
                let v = b.temp(x, &t);
                self.tail(b, s, rhs, &Dest::Assign(v.clone()))?;
                Ok(Local::Val(v, t))
            }
            _ => {
                let (e, _) = self.value(b, s, rhs)?;
                if is_simple(&e) {
                    return Ok(Local::Val(e, t));
                }
                let v = b.temp(x, &t);
                b.line(format!("{v} = {e};"));
                Ok(Local::Val(v, t))
            }
        }
    }

    /// `c` as a C expression, with what has to come before it written
    /// out: its value, and its type. A `()` is the empty expression, or a
    /// call made for what it does.
    fn value(&mut self, b: &mut Body, s: &Scope, c: &Rc<Core>) -> R<(String, CTy)> {
        match &**c {
            Core::Runtime(Note::Erased, _) => Err(format!("{}: something erased is used at run time", b.name)),
            Core::Runtime(Note::Binds { .. }, inner) if matches!(**inner, Core::Lam(..)) => {
                Err(format!("{}: a function made as a value (a closure), which is not extracted", b.name))
            }
            Core::Lam(..) => Err(format!("{}: a function made as a value (a closure), which is not extracted", b.name)),
            Core::Runtime(Note::Goal(g), _) => Err(format!("{}: the goal ?{g} is still to fill", b.name)),
            Core::Runtime(_, inner) | Core::BoxIntro(inner) | Core::Unbox(inner) => self.value(b, s, inner),
            Core::Lit(l) => literal(l).ok_or_else(|| format!("{}: a literal C has no plain value for", b.name)),
            Core::Let(..) | Core::Case(..) => {
                let t = self.type_of(s, c).map_err(|why| format!("{}: {why}", b.name))?;
                if t == CTy::Unit {
                    self.tail(b, s, c, &Dest::Discard)?;
                    return Ok((String::new(), CTy::Unit));
                }
                let v = b.temp("v", &t);
                self.tail(b, s, c, &Dest::Assign(v.clone()))?;
                Ok((v, t))
            }
            Core::Var(i, x) => match self.var(s, *i) {
                VarIs::Local(Local::Val(e, t)) => Ok((e, t)),
                VarIs::Local(Local::Unit) => Ok((String::new(), CTy::Unit)),
                VarIs::Local(Local::Erased) => Err(format!("{}: {x} is used at run time, but is nothing there", b.name)),
                VarIs::Local(Local::Holds(_)) => Err(format!("{}: {x}, what holds gave, is used other than by a case on it", b.name)),
                VarIs::Top(_) | VarIs::Prim(_) | VarIs::Builtin => self.call(b, s, c, c, &[]),
            },
            Core::App(..) | Core::Opaque(..) | Core::Prim(_) => {
                let (head, args) = spine(c);
                self.call(b, s, c, &head, &args)
            }
            Core::Handle(..) => Err(format!("{}: a handler: an extracted function performs Mem, and handles nothing", b.name)),
            Core::Cocase(_) | Core::Proj(..) => Err(format!("{}: a codata value: an extracted function has none", b.name)),
            Core::Error => Err(format!("{}: a term that did not check", b.name)),
            _ => Err(format!("{}: a type, where a value is wanted", b.name)),
        }
    }

    /// The arguments of `args` that are there at run time, as C
    /// expressions, each a variable or a constant if `pure` is false.
    fn args(&mut self, b: &mut Body, s: &Scope, args: &[Rc<Core>]) -> R<Vec<(String, CTy)>> {
        let mut out = Vec::new();
        for a in args {
            if matches!(&**a, Core::Runtime(Note::Erased, _)) {
                continue;
            }
            out.push(self.value(b, s, a)?);
        }
        Ok(out)
    }

    /// A value given to a variable of its own, if it is more than a
    /// variable or a constant: what a call's arguments are, so that what
    /// they do is done in order.
    fn held(&mut self, b: &mut Body, e: String, t: &CTy) -> String {
        if is_simple(&e) || *t == CTy::Unit {
            return e;
        }
        let v = b.temp("t", t);
        b.line(format!("{v} = {e};"));
        v
    }

    /// The test, as a C variable, if `c` is what `holds test` gives.
    fn holds(&mut self, b: &mut Body, s: &Scope, c: &Rc<Core>) -> R<Option<String>> {
        let mut c = c;
        while let Core::Runtime(_, inner) = &**c {
            c = inner;
        }
        if let Core::Var(i, _) = &**c {
            if let VarIs::Local(Local::Holds(t)) = self.var(s, *i) {
                return Ok(Some(t));
            }
            return Ok(None);
        }
        let (head, args) = spine(c);
        let is_holds = self.head_unique(s, &head).is_some_and(|u| self.x.symbol(u) == Some(("Prelude", "holds")));
        if !is_holds || args.len() != 1 {
            return Ok(None);
        }
        let (e, _) = self.value(b, s, &args[0])?;
        let v = self.held(b, e, &CTy::Bool);
        Ok(Some(v))
    }

    /// The definition `head` is, if it is one.
    fn head_unique(&self, s: &Scope, head: &Rc<Core>) -> Option<usize> {
        match &**head {
            Core::Opaque(u, _) => Some(*u),
            Core::Var(i, _) => match self.var(s, *i) {
                VarIs::Top(k) => Some(self.x.toplevel[k]),
                _ => None,
            },
            _ => None,
        }
    }

    /// `withFrame body`: the body, in a block of its own.
    fn within_frame(&mut self, b: &mut Body, s: &Scope, head: &Rc<Core>, args: &[Rc<Core>], dest: &Dest) -> R<Option<()>> {
        let Some(u) = self.head_unique(s, head) else { return Ok(None) };
        if self.x.low(u) != Some("withFrame") {
            return Ok(None);
        }
        let Some(body) = args.last() else { return Ok(None) };
        let lam = match &**body {
            Core::Runtime(Note::Binds { .. }, l) => l,
            _ => body,
        };
        let Core::Lam(x, inner) = &**lam else {
            return Err(format!("{}: withFrame is given a function that is not written there: write it as \\(u : ()) -> ..", b.name));
        };
        let t = self.type_of(s, &Rc::new(Core::App(head.clone(), body.clone())).clone()).or_else(|_| self.type_of(s, &spine_whole(head, args)))?;
        let s2 = self.x.typer.bind_value(s, x, &Rc::new(Value::LitTy(Builtin::Unit)));
        let into = match (dest, &t) {
            (_, CTy::Unit) => None,
            (Dest::Assign(v), _) => Some(v.clone()),
            _ => Some(b.temp("framed", &t)),
        };
        b.line("{");
        b.depth += 1;
        b.frames += 1;
        self.env.push(Local::Unit);
        let r = self.tail(b, &s2, inner, &into.clone().map_or(Dest::Discard, Dest::Assign));
        self.env.pop();
        r?;
        b.frames -= 1;
        b.depth -= 1;
        b.line("}");
        match (dest, into) {
            (Dest::Assign(_), _) => {}
            (_, Some(v)) => self.give(b, v, &t, dest)?,
            (_, None) => self.give(b, String::new(), &CTy::Unit, dest)?,
        }
        Ok(Some(()))
    }

    /// A call, or a constant: `head` applied to `args` (`whole` is the
    /// two together).
    fn call(&mut self, b: &mut Body, s: &Scope, whole: &Rc<Core>, head: &Rc<Core>, args: &[Rc<Core>]) -> R<(String, CTy)> {
        match &**head {
            Core::Prim(p) => self.prim(b, s, *p, args),
            Core::Var(i, x) => match self.var(s, *i) {
                VarIs::Prim(p) => self.prim(b, s, p, args),
                VarIs::Top(k) => {
                    let u = self.x.toplevel[k];
                    if let Some(name) = self.x.low(u).map(str::to_string) {
                        if let Some(r) = self.low(b, s, &name, args)? {
                            return Ok(r);
                        }
                    }
                    if let Some(r) = self.method(b, s, u, args)? {
                        return Ok(r);
                    }
                    self.user_call(b, s, u, args)
                }
                VarIs::Local(Local::Val(..)) if !args.is_empty() => {
                    Err(format!("{}: {x} is a function given as a value (a closure), which is not extracted", b.name))
                }
                VarIs::Local(_) => Err(format!("{}: {x} cannot be applied here", b.name)),
                VarIs::Builtin => Err(format!("{}: a type, where a value is wanted", b.name)),
            },
            Core::Opaque(u, x) => {
                let u = *u;
                if let Some(n) = self.x.natives.get(&u).cloned() {
                    return self.native(b, s, n.native, n.params, x, args);
                }
                if let Some(name) = self.x.low(u).map(str::to_string) {
                    if let Some(r) = self.low(b, s, &name, args)? {
                        return Ok(r);
                    }
                }
                if let Some(op) = self.x.ops.get(&u) {
                    let effect = self.x.name_of(op.effect);
                    return Err(format!("{}: it performs {} of {effect}: an extracted function performs only Mem, through Std.Low's buffers", b.name, op.name));
                }
                if self.x.ctors.contains_key(&u) {
                    return Err(format!("{}: it makes {x}, data: only machine integers, Bool, () and buffers are extracted", b.name));
                }
                if let Some(r) = self.method(b, s, u, args)? {
                    return Ok(r);
                }
                self.user_call(b, s, u, args)
            }
            _ => {
                let _ = whole;
                Err(format!("{}: a function computed at run time, which is not extracted", b.name))
            }
        }
    }

    /// A call of a function of the program's (or the prelude's, or Std's),
    /// which is extracted with this one.
    fn user_call(&mut self, b: &mut Body, s: &Scope, u: usize, args: &[Rc<Core>]) -> R<(String, CTy)> {
        let f = match self.x.function(u, None) {
            Ok(f) => f,
            Err(why) => return Err(format!("{}, which {} calls", why, b.name)),
        };
        if args.len() != f.params.len() {
            return Err(format!(
                "{}: {} is given {} arguments of {}: a function partly applied is a closure, which is not extracted",
                b.name,
                f.name,
                args.len(),
                f.params.len()
            ));
        }
        let mut given = Vec::new();
        for (p, a) in f.params.iter().zip(args) {
            match &p.ty {
                None => {}
                Some(CTy::Unit) => self.tail(b, s, a, &Dest::Discard)?,
                Some(_) => {
                    let (e, t) = self.value(b, s, a)?;
                    given.push(self.held(b, e, &t));
                }
            }
        }
        let call = format!("{}({})", f.c_name, given.join(", "));
        if f.ret == CTy::Unit {
            b.line(format!("{call};"));
            return Ok((String::new(), CTy::Unit));
        }
        let v = b.temp("r", &f.ret);
        b.line(format!("{v} = {call};"));
        Ok((v, f.ret))
    }

    /// An operation on `Int`.
    fn prim(&mut self, b: &mut Body, s: &Scope, p: Prim, args: &[Rc<Core>]) -> R<(String, CTy)> {
        let op = match p {
            Prim::IntAdd => NumOp::Add,
            Prim::IntSub => NumOp::Sub,
            Prim::IntMul => NumOp::Mul,
            Prim::IntDiv => NumOp::Div,
            Prim::IntMod => NumOp::Mod,
            Prim::IntLt => NumOp::Lt,
            Prim::IntEq => NumOp::Eq,
            Prim::StrAppend => return Err(format!("{}: a string, which is not extracted", b.name)),
        };
        if args.len() != 2 {
            return Err(format!("{}: an arithmetic operation partly applied, a closure", b.name));
        }
        let given = self.args(b, s, args)?;
        self.num(b, op, NumTy::Int, &given)
    }

    /// A native: an operation on numbers, or one the fragment has not got.
    fn native(&mut self, b: &mut Body, s: &Scope, n: Native, erased: usize, x: &str, args: &[Rc<Core>]) -> R<(String, CTy)> {
        let Native::Num(op, ty) = n else {
            return Err(format!("{}: it uses {x}, which is not in the fragment", b.name));
        };
        if args.len() != erased + op.arity() {
            return Err(format!("{}: {x} partly applied, a closure", b.name));
        }
        let given = self.args(b, s, &args[erased..])?;
        self.num(b, op, ty, &given)
    }

    /// `op` at the number type `ty`, on `given`.
    fn num(&mut self, b: &mut Body, op: NumOp, ty: NumTy, given: &[(String, CTy)]) -> R<(String, CTy)> {
        if ty.is_float() {
            return Err(format!("{}: arithmetic on a float, which the fragment has not got yet", b.name));
        }
        let t = num_c(ty);
        let w = wide_c(ty);
        let arg = |i: usize| given.get(i).map(|g| g.0.clone()).unwrap_or_default();
        let (a, c) = (arg(0), arg(1));
        let wrap = |e: String| format!("(({t})({e}))");
        let me = CTy::Num(ty);
        Ok(match op {
            NumOp::Add => (wrap(format!("({w}){a} + ({w}){c}")), me),
            NumOp::Sub => (wrap(format!("({w}){a} - ({w}){c}")), me),
            NumOp::Mul => (wrap(format!("({w}){a} * ({w}){c}")), me),
            NumOp::Div | NumOp::Mod => {
                let which = if op == NumOp::Div { "div" } else { "mod" };
                let name = format!("idyll_{which}_{}", c_ident(ty.name()));
                let signed = matches!(ty, NumTy::Int) || matches!(ty, NumTy::Word(w) if w.signed());
                let body = if op == NumOp::Div {
                    if signed { format!("y == -1 ? ({t})(0u - ({w})x) : ({t})(x / y)") } else { format!("({t})(x / y)") }
                } else if signed {
                    format!("y == -1 ? ({t})0 : ({t})(x % y)")
                } else {
                    format!("({t})(x % y)")
                };
                let f = self.x.helper(&name, || {
                    format!("static inline {t} {name}({t} x, {t} y) {{\n  if (y == 0) IDYLL_LOW_FAULT(\"division by zero\", (int64_t)x, 0);\n  return {body};\n}}\n")
                });
                let a = self.held(b, a, &me);
                let c = self.held(b, c, &me);
                let v = b.temp("q", &me);
                b.line(format!("{v} = {f}({a}, {c});"));
                (v, me)
            }
            NumOp::Eq => (format!("({a} == {c})"), CTy::Bool),
            NumOp::Lt => (format!("({a} < {c})"), CTy::Bool),
            NumOp::ToInt => (format!("((int64_t){a})"), CTy::Num(NumTy::Int)),
            NumOp::FromInt => (wrap(a), me),
            NumOp::BitAnd => (wrap(format!("{a} & {c}")), me),
            NumOp::BitOr => (wrap(format!("{a} | {c}")), me),
            NumOp::BitXor => (wrap(format!("{a} ^ {c}")), me),
            NumOp::BitNot => (wrap(format!("~({w}){a}")), me),
            NumOp::Shl => (wrap(format!("({w}){a} << ({c} & {})", bits(ty) - 1)), me),
            NumOp::Shr => {
                let signed = matches!(ty, NumTy::Int) || matches!(ty, NumTy::Word(w) if w.signed());
                if signed {
                    (wrap(format!("{a} >> ({c} & {})", bits(ty) - 1)), me)
                } else {
                    (wrap(format!("({w}){a} >> ({c} & {})", bits(ty) - 1)), me)
                }
            }
            NumOp::Ushr => {
                let u = match ty {
                    NumTy::Word(Width::I8) => "uint8_t",
                    NumTy::Word(Width::I16) => "uint16_t",
                    NumTy::Word(Width::I32) => "uint32_t",
                    _ => w,
                };
                (wrap(format!("(({w})({u}){a}) >> ({c} & {})", bits(ty) - 1)), me)
            }
            NumOp::PopCount => (format!("((int64_t)__builtin_popcountll((uint64_t)({}){a}))", num_unsigned(ty)), CTy::Num(NumTy::Int)),
            other => return Err(format!("{}: {other:?} on {}, which the fragment has not got", b.name, ty.name())),
        })
    }

    /// A trait's method, or a conversion, at a machine integer type: its
    /// C operator. `None` if `u` is none of them.
    fn method(&mut self, b: &mut Body, s: &Scope, u: usize, args: &[Rc<Core>]) -> R<Option<(String, CTy)>> {
        let Some((package, path)) = self.x.symbol(u).map(|(p, q)| (p.to_string(), q.to_string())) else { return Ok(None) };
        let name = match package.as_str() {
            "Prelude" => path.as_str(),
            "Std" => match path.strip_prefix("Num.Bits.") {
                Some(n) => n,
                None => return Ok(None),
            },
            _ => return Ok(None),
        };
        // a conversion to a sized integer, from any `Integer`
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
            ("popCount", NumOp::PopCount, 1),
        ];
        let compare = ["!=", ">", "<=", ">="];
        let known = ops.iter().any(|(n, _, _)| *n == name) || compare.contains(&name) || name == "toInt" || to(name).is_some();
        if !known || args.len() < 2 {
            return Ok(None);
        }
        // its type argument, and the dictionary, then what it takes
        let ty = match self.x.typer.type_of(s, unerased(&args[0])).filter(|t| self.x.typer.is_kind(t)) {
            Some(_) => {
                let v = self.x.typer.eval_type(s, unerased(&args[0]));
                match self.x.c_type(s, &v) {
                    Ok(CTy::Num(n)) => n,
                    _ => return Ok(None),
                }
            }
            None => return Ok(None),
        };
        let rest = &args[2..];
        let given = self.args(b, s, rest)?;
        if let Some((_, op, arity)) = ops.iter().find(|(n, _, _)| *n == name) {
            if given.len() != *arity {
                return Ok(None);
            }
            return self.num(b, *op, ty, &given).map(Some);
        }
        if given.len() != 1 && name.starts_with("to") || given.len() != 2 && compare.contains(&name) {
            return Ok(None);
        }
        let g = |i: usize| given[i].0.clone();
        Ok(Some(match name {
            "!=" => (format!("({} != {})", g(0), g(1)), CTy::Bool),
            ">" => (format!("({} > {})", g(0), g(1)), CTy::Bool),
            "<=" => (format!("({} <= {})", g(0), g(1)), CTy::Bool),
            ">=" => (format!("({} >= {})", g(0), g(1)), CTy::Bool),
            "toInt" => self.num(b, NumOp::ToInt, ty, &given)?,
            n => {
                let target = to(n).expect("a conversion");
                (format!("(({})({}))", num_c(target), g(0)), CTy::Num(target))
            }
        }))
    }

    /// One of `Std.Low`'s: `None` if it is a function to extract as any
    /// other is.
    fn low(&mut self, b: &mut Body, s: &Scope, name: &str, args: &[Rc<Core>]) -> R<Option<(String, CTy)>> {
        // each takes its type, then what the rest say
        let elem = |me: &mut Self, at: usize| -> R<CTy> {
            let Some(a) = args.get(at) else { return Err("partly applied".into()) };
            let v = me.x.typer.eval_type(s, unerased(a));
            match me.x.c_type(s, &v) {
                Ok(CTy::Num(n)) => Ok(CTy::Num(n)),
                Ok(other) => Err(format!("a buffer of {}", other.idyll())),
                Err(why) => Err(format!("a buffer of what is {why}")),
            }
        };
        let partly = |n: usize| if args.len() == n { Ok(()) } else { Err(format!("{}: Std.Low's {name} partly applied, a closure", b.name)) };
        match name {
            // index {a} {len} dict b i ok, update {a} {len} dict b i ok x:
            // the proof says the index is in bounds, and nothing is checked;
            // read {a} {len} dict b i, write {a} {len} dict b i x: checked
            "index" | "update" | "read" | "write" => {
                let proved = name == "index" || name == "update";
                let writes = name == "update" || name == "write";
                partly(5 + usize::from(proved) + usize::from(writes))?;
                let t = elem(self, 0).map_err(|why| format!("{}: {why}", b.name))?;
                let len = unerased(&args[1]).clone();
                let (buf, _) = self.value(b, s, &args[3])?;
                let (i, _) = self.value(b, s, &args[4])?;
                let i = self.held(b, i, &CTy::Num(NumTy::Word(Width::U32)));
                // (what is written is worked out first, as Idyll gives a
                // function its arguments before it runs)
                let x = if writes {
                    let (x, _) = self.value(b, s, &args[5 + usize::from(proved)])?;
                    Some(self.held(b, x, &t))
                } else {
                    None
                };
                if !proved {
                    let (n, _) = self.value(b, s, &len).map_err(|why| {
                        format!("{why}: the bounds check of {name} needs the buffer's length at run time: take it as {{len : [] UInt32}}, or give {} a proof that the index is in bounds", if writes { "update" } else { "index" })
                    })?;
                    b.line(format!("if (!({i} < {n})) IDYLL_LOW_FAULT(\"index out of bounds\", (int64_t){i}, (int64_t){n});"));
                }
                match x {
                    None => {
                        let v = b.temp("x", &t);
                        b.line(format!("{v} = {buf}[{i}];"));
                        Ok(Some((v, t)))
                    }
                    Some(x) => {
                        b.line(format!("{buf}[{i}] = {x};"));
                        Ok(Some((String::new(), CTy::Unit)))
                    }
                }
            }
            // malloc {a} dict init len, alloca alike
            "malloc" | "alloca" => {
                partly(4)?;
                let t = elem(self, 0).map_err(|why| format!("{}: {why}", b.name))?;
                let (init, _) = self.value(b, s, &args[2])?;
                let init = self.held(b, init, &t);
                let (n, _) = self.value(b, s, &args[3])?;
                let n = self.held(b, n, &CTy::Num(NumTy::Word(Width::U32)));
                let bt = CTy::Buf(Box::new(t.clone()));
                b.line(format!("if ({n} > {MAX_WORDS}u) IDYLL_LOW_FAULT(\"a buffer too big\", (int64_t){n}, {MAX_WORDS});"));
                let p = b.temp(if name == "malloc" { "heap" } else { "stack" }, &bt);
                if name == "malloc" {
                    b.line(format!("{p} = malloc(sizeof({}) * ({n} ? {n} : 1u));", t.c()));
                    b.line(format!("if (!{p}) IDYLL_LOW_FAULT(\"malloc gave nothing\", (int64_t){n}, 0);"));
                } else {
                    if b.frames == 0 {
                        return Err(format!("{}: alloca with no frame pushed: push one first, with pushFrame or withFrame, in the same function", b.name));
                    }
                    // an array of the block's own, which ends with the
                    // block: the frame
                    let arr = b.fresh("frame");
                    b.line(format!("{} {arr}[{n} ? {n} : 1u];", t.c()));
                    b.line(format!("{p} = {arr};"));
                }
                let k = b.fresh("k");
                b.line(format!("for (uint32_t {k} = 0; {k} < {n}; {k}++) {p}[{k}] = {init};"));
                Ok(Some((p, bt)))
            }
            // free {a} {len} b
            "free" => {
                partly(3)?;
                let (buf, _) = self.value(b, s, &args[2])?;
                b.line(format!("free({buf});"));
                Ok(Some((String::new(), CTy::Unit)))
            }
            // length {a} {len} b
            "length" => {
                partly(3)?;
                let (n, t) = self.value(b, s, unerased(&args[1]))?;
                Ok(Some((n, t)))
            }
            "pushFrame" => {
                b.line("{");
                b.depth += 1;
                b.frames += 1;
                Ok(Some((String::new(), CTy::Unit)))
            }
            "popFrame" => {
                if b.frames == 0 {
                    return Err(format!("{}: popFrame with no frame pushed in the same function: push and pop a frame in one function", b.name));
                }
                b.frames -= 1;
                b.depth -= 1;
                b.line("}");
                Ok(Some((String::new(), CTy::Unit)))
            }
            "withFrame" => Err(format!("{}: withFrame given a function computed elsewhere: write it as withFrame (\\(u : ()) -> ..)", b.name)),
            "allocaWords" | "mallocWords" | "freeWords" | "readWord" | "writeWord" => {
                Err(format!("{}: {name} is the model's: an extracted function uses Std.Low's buffers (index, update, malloc, ..)", b.name))
            }
            "toList" | "runMem" | "runMemFrom" | "live" | "contents" | "disjoint" | "leaked" | "describe" => {
                Err(format!("{}: Std.Low's {name} is for the model and for checking, and is not extracted", b.name))
            }
            _ => Ok(None),
        }
    }
}

fn num_unsigned(n: NumTy) -> &'static str {
    match n {
        NumTy::Word(Width::I8) | NumTy::Word(Width::U8) => "uint8_t",
        NumTy::Word(Width::I16) | NumTy::Word(Width::U16) => "uint16_t",
        NumTy::Word(Width::I32) | NumTy::Word(Width::U32) => "uint32_t",
        _ => "uint64_t",
    }
}

fn spine_whole(head: &Rc<Core>, args: &[Rc<Core>]) -> Rc<Core> {
    args.iter().fold(head.clone(), |f, a| Rc::new(Core::App(f, a.clone())))
}

/// A literal, in C.
fn literal(l: &idyllic_ast::Lit) -> Option<(String, CTy)> {
    use idyllic_ast::Lit;
    Some(match l {
        Lit::Unit => (String::new(), CTy::Unit),
        Lit::Bool(b) => (if *b { "true" } else { "false" }.into(), CTy::Bool),
        Lit::Int(n) => (if *n == i64::MIN { "INT64_MIN".into() } else { format!("INT64_C({n})") }, CTy::Num(NumTy::Int)),
        Lit::Word(w, bits) => {
            let n = NumTy::Word(*w);
            let e = if w.signed() { format!("(({}){})", num_c(n), w.value(*bits)) } else { format!("(({}){}u)", num_c(n), bits) };
            let e = if *w == Width::U64 { format!("UINT64_C({bits})") } else { e };
            (e, CTy::Num(n))
        }
        _ => return None,
    })
}

/// Whether a C expression is a variable or a constant: what may be used
/// more than once, and out of order, at no cost.
fn is_simple(e: &str) -> bool {
    let e = e.trim();
    e.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        || e.starts_with("((") && e.matches('(').count() == 2 && !e.contains(' ')
        || e.starts_with("INT64_C(") && e.matches('(').count() == 1
        || e.starts_with("UINT64_C(") && e.matches('(').count() == 1
}

fn mentions_ident(e: &str, ident: &str) -> bool {
    e.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|w| w == ident)
}

/// The library's name, as C and the binding have it.
pub fn library_name(package: &str) -> String {
    let base: String = package.split('@').next().unwrap_or(package).chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    base.to_lowercase()
}

/// An Idyll module binding the extracted library: a function for each
/// marked one, at its types, which calls the C through `Std.Ffi`, taking
/// `Std.Low.Host`'s buffers in C's memory for its buffers, and checking
/// that their lengths are what the types say.
pub fn binding(package: &str, functions: &[Signature]) -> String {
    let lib = library_name(package);
    let ty = "Library";
    let mut out = String::new();
    let _ = writeln!(out, "-- Made by `idyllic --extract`: lib{lib}, the C made of {package}'s");
    let _ = writeln!(out, "-- @extract functions, bound at their types. `load` finds them in the library;");
    let _ = writeln!(out, "-- each function then calls its C through Std.Ffi, with buffers in C's memory");
    let _ = writeln!(out, "-- (Std.Low.Host), whose lengths are checked against what its type says.\n");
    let _ = writeln!(out, "use Std.Ffi (Function, Arg)");
    let _ = writeln!(out, "use Std.Ffi as Ffi");
    let _ = writeln!(out, "use Std.Low.Host (CBuffer)");
    let _ = writeln!(out, "use Std.Low.Host as Host\n");
    let fields: Vec<&str> = functions.iter().map(|_| "Function").collect();
    let _ = writeln!(out, "-- The library, its functions found.");
    let _ = writeln!(out, "@pub\ndata {ty} = {ty} {}\n", fields.join(" "));
    let _ = writeln!(out, "-- The library at `path`, opened, and each of its functions found.");
    let _ = writeln!(out, "@pub\nload : (path : String) -> Result String {ty} ! Process");
    let _ = writeln!(out, "load path = case Ffi.open path of");
    let _ = writeln!(out, "  Err why -> Err why");
    let mut indent = String::from("  ");
    let _ = writeln!(out, "{indent}Ok lib ->");
    for (i, f) in functions.iter().enumerate() {
        let _ = writeln!(out, "{indent}  case Ffi.function lib \"{}\" of", f.c_name);
        let _ = writeln!(out, "{indent}    Err why -> Err why");
        let _ = writeln!(out, "{indent}    Ok f{i} ->");
        indent.push_str("    ");
    }
    let all: Vec<String> = (0..functions.len()).map(|i| format!("f{i}")).collect();
    let _ = writeln!(out, "{indent}  Ok ({ty}.{ty} {})\n", all.join(" "));
    for (i, f) in functions.iter().enumerate() {
        match bound(ty, i, functions.len(), f) {
            Ok(text) => out.push_str(&text),
            Err(why) => {
                let _ = writeln!(out, "-- {} is not bound: {why}\n", f.name);
            }
        }
    }
    out
}

/// The binding of one function.
fn bound(ty: &str, i: usize, n: usize, f: &Signature) -> Result<String, String> {
    let mut out = String::new();
    // what the Idyll function takes: what C does, but for an implicit
    // length a buffer's type names, which the buffer says
    let told = |p: usize| f.params.iter().any(|q| q.len == Some(Len::Param(p)));
    let mut takes = vec![format!("(lib : {ty})")];
    let mut names = vec![format!("({ty}.{ty} {})", (0..n).map(|k| if k == i { format!("f{k}") } else { "_".into() }).collect::<Vec<_>>().join(" "))];
    let mut checks = Vec::new();
    let mut lets = Vec::new();
    let mut wire = Vec::new();
    for (k, p) in f.params.iter().enumerate() {
        let x = format!("{}{k}", c_ident(&p.name).to_lowercase().trim_start_matches('_'));
        match &p.ty {
            None => {
                if told(k) {
                    continue;
                }
                if p.implicit {
                    continue;
                }
                return Err(format!("its argument {} is nothing at run time, which a binding cannot give", p.name));
            }
            Some(CTy::Buf(e)) => {
                takes.push(format!("({x} : CBuffer {})", e.idyll()));
                names.push(x.clone());
                match &p.len {
                    Some(Len::Param(at)) => {
                        let q = &f.params[*at];
                        let lx = format!("{}{at}", c_ident(&q.name).to_lowercase().trim_start_matches('_'));
                        if q.implicit && !lets.iter().any(|(v, _): &(String, String)| *v == lx) {
                            lets.push((lx.clone(), format!("Host.length {x}")));
                        } else {
                            checks.push(format!("Host.length {x} == {lx}"));
                        }
                    }
                    Some(Len::Const(c)) => checks.push(format!("Host.length {x} == {c}")),
                    None => return Err(format!("the length of {} is neither a constant nor an argument", p.name)),
                }
                wire.push(format!("Arg.Ptr (Host.pointer {x})"));
            }
            Some(CTy::Unit) => {
                takes.push(format!("({x} : ())"));
                names.push(x.clone());
            }
            Some(t) => {
                if !(p.implicit && told(k)) {
                    takes.push(format!("({x} : {})", t.idyll()));
                    names.push(x.clone());
                }
                wire.push(match t {
                    CTy::Bool => format!("Arg.Int (if {x} then 1 else 0)"),
                    _ => format!("Arg.Int (toInt {x})"),
                });
            }
        }
    }
    let ret = f.ret.idyll();
    let _ = writeln!(out, "-- {}, in C: {}.", f.name, f.c_name);
    let _ = writeln!(out, "@pub\n{} : {} -> Result String {} ! Process", f.name, takes.join(" -> "), if ret == "()" { "()".into() } else { ret.clone() });
    let _ = writeln!(out, "{} {} =", f.name, names.join(" "));
    for (v, e) in &lets {
        let _ = writeln!(out, "  let {v} = {e} in");
    }
    let call = match f.ret {
        CTy::Unit => format!("Ffi.callUnit f{i} ({}Nil)", wire.iter().map(|w| format!("{w} :: ")).collect::<String>()),
        _ => format!("Ffi.callInt f{i} ({}Nil)", wire.iter().map(|w| format!("{w} :: ")).collect::<String>()),
    };
    let answer = match &f.ret {
        CTy::Unit => "Ok r".to_string(),
        CTy::Bool => "Ok (r != 0)".to_string(),
        CTy::Num(NumTy::Int) => "Ok r".to_string(),
        CTy::Num(_) => "Ok (fromInt r)".to_string(),
        CTy::Buf(_) => return Err("it gives a buffer, which a binding does not take back yet".into()),
    };
    let body = format!("case {call} of\n    Err why -> Err why\n    Ok r -> {answer}");
    if checks.is_empty() {
        let _ = writeln!(out, "  {body}\n");
    } else {
        let _ = writeln!(out, "  if {} then", checks.join(" and "));
        let _ = writeln!(out, "    {}", body.replace("\n", "\n  "));
        let _ = writeln!(out, "  else Err \"{}: a buffer's length is not what its type says\"\n", f.name);
    }
    Ok(out)
}
