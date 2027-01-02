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
//!
//! # Where things are
//!
//! - [`extract`], here: the package read, each marked function and all it
//!   calls extracted, and the C put together (`Extractor`);
//! - `function`: a function's signature read, and what it may perform
//!   (`LOW_EFFECTS`);
//! - `ctype`: the types C has ([`CTy`]), what each of Idyll's is, and why
//!   one is refused; literals;
//! - `emit`: the walk that writes a function's body (`Fn`: `tail`, `bind`,
//!   `value`, `call`);
//! - `num`: arithmetic, comparisons and conversions at machine integers;
//! - `ops`: `Std.Low`'s operations, a table keyed by path;
//! - `binding`: the Idyll module binding the library, `<Name>C.idl`;
//! - `prelude`: the text the C starts with.
//!
//! # Adding a Low feature
//!
//! - **A new type**: a case of [`CTy`] (`ctype.rs`), what `c_type` makes of
//!   Idyll's type, how C writes a literal of it, and, if C may be handed one,
//!   what the binding says of it (`binding.rs`).
//! - **A new operation**, of a module of its own, `Std.Low.<Sub>`: a table
//!   of its own in `ops.rs` (or `ops/<sub>.rs`), from each operation's path
//!   (`Std.Low.Word.tag`) to the function that writes its C (`ops::LowOp`),
//!   named once in `ops::TABLES`. Arithmetic on a new number type goes in
//!   `num.rs`.
//! - **A new effect** an extracted function may perform: its path in
//!   `function::LOW_EFFECTS`.
//! - **Its tests**: `compiler/idyllic/tests/low_<feature>.rs`, a file of its
//!   own, which takes the helpers of `tests/low/common.rs`
//!   (`#[path = "low/common.rs"] mod common;`): a package extracted, built
//!   and run as C beside the model, and what is refused refused, saying why.
//!   Run one with `cargo test -p idyllic --test low_<feature>`.

mod binding;
mod ctype;
mod emit;
mod function;
mod num;
mod ops;
mod prelude;

pub use binding::{binding, library_name};
pub use ctype::CTy;

use function::{FnInfo, LowEffect, LOW_EFFECTS};
use prelude::PRELUDE;

use idyllic_builtins::{Builtin, Prim};
use idyllic_typecheck::core::Core;
use idyllic_typecheck::typer::{Scope, Typer};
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

/// The most elements a buffer may have: the model's `maxWords`, 2^24.
pub const MAX_WORDS: u64 = 1 << 24;

/// Make C of the `@extract` functions of a checked and linked program.
/// What cannot be is refused: each reason, saying where.
pub fn extract(tc: &mut TypeCheckResult) -> Result<Extracted, Vec<String>> {
    if tc.extracts.is_empty() {
        return Err(vec!["nothing is marked @extract".into()]);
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
        low_ops: ops::table(),
        effects: LOW_EFFECTS.to_vec(),
        fns: HashMap::new(),
        order: Vec::new(),
        queue: Vec::new(),
        errors: Vec::new(),
        helpers: Vec::new(),
        bodies: Vec::new(),
    };
    let mut functions = Vec::new();
    for (u, c_name) in tc.extracts.clone() {
        match x.function(u, Some(c_name.clone())) {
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

pub(crate) struct Extractor<'a> {
    pub(crate) typer: &'a mut Typer,
    pub(crate) symbols: &'a HashMap<usize, (String, String)>,
    pub(crate) natives: &'a HashMap<usize, idyllic_typecheck::natives::NativeInfo>,
    pub(crate) ops: &'a HashMap<usize, idyllic_typecheck::handlers::OpInfo>,
    pub(crate) ctors: &'a HashMap<usize, idyllic_typecheck::CtorInfo>,
    pub(crate) toplevel: &'a [usize],
    /// whether each argument of a declared function is implicit, as its
    /// signature says
    pub(crate) icits: HashMap<usize, Vec<bool>>,
    /// each recursive definition: the level it is at, its body, its name,
    /// and whether it is local to another
    pub(crate) recs: HashMap<usize, (usize, Rc<Core>, String, bool)>,
    /// the top-level `let`s, by level after `base`
    pub(crate) tops: Vec<(String, Rc<Core>)>,
    pub(crate) levels: Vec<Scope>,
    pub(crate) base: usize,
    /// `Std.Low`'s operations, by path
    pub(crate) low_ops: HashMap<&'static str, ops::LowOp>,
    /// the effects an extracted function may perform
    pub(crate) effects: Vec<LowEffect>,
    pub(crate) fns: HashMap<usize, FnInfo>,
    /// the functions, in the order they were first met
    pub(crate) order: Vec<usize>,
    /// those whose bodies are still to write
    pub(crate) queue: Vec<usize>,
    pub(crate) errors: Vec<String>,
    /// helpers the C needs, by name, written once
    pub(crate) helpers: Vec<(String, String)>,
    /// each function's C, by its unique
    pub(crate) bodies: Vec<(usize, String)>,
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

pub(crate) type R<T> = Result<T, String>;

impl Extractor<'_> {
    pub(crate) fn symbol(&self, u: usize) -> Option<(&str, &str)> {
        self.symbols.get(&u).map(|(p, path)| (p.as_str(), path.as_str()))
    }

    /// `Std.Low`'s `name`, if `u` is it.
    pub(crate) fn low(&self, u: usize) -> Option<&str> {
        match self.symbol(u) {
            Some(("Std", path)) => path.strip_prefix("Low.").map(|p| p.strip_prefix("Mem.").unwrap_or(p)),
            _ => None,
        }
    }

    /// Whether the constructor `u` is `ty`'s `name` (the prelude's).
    pub(crate) fn ctor_is(&self, u: usize, ty: &str, name: &str) -> bool {
        self.symbol(u).is_some_and(|(p, path)| p == "Prelude" && path == format!("{ty}.{name}"))
    }

    /// Whether `u` is the definition at `path`, its package's name first:
    /// `Std.Low.Mem`.
    pub(crate) fn is_path(&self, u: usize, path: &str) -> bool {
        self.symbol(u).is_some_and(|(p, q)| path.strip_prefix(p).and_then(|r| r.strip_prefix('.')) == Some(q))
    }

    /// What a definition's name says it is, for messages.
    pub(crate) fn name_of(&self, u: usize) -> String {
        match self.symbol(u) {
            Some((p, path)) if p == "Std" || p == "Prelude" => format!("{path} (in {p})"),
            Some((_, path)) => path.to_string(),
            None => self.recs.get(&u).map_or_else(|| format!("#{u}"), |r| r.2.clone()),
        }
    }


    /// A helper the C needs, written once.
    pub(crate) fn helper(&mut self, name: &str, text: impl FnOnce() -> String) -> String {
        if !self.helpers.iter().any(|(n, _)| n == name) {
            let t = text();
            self.helpers.push((name.to_string(), t));
        }
        name.to_string()
    }

    pub(crate) fn finish(mut self, functions: Vec<Signature>) -> Extracted {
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
