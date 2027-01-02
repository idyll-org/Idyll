//! The types C has for the fragment's values ([`CTy`]), what a type of
//! Idyll's is in C ([`Extractor::c_type`]), and why one is refused, and how C
//! writes a literal.
//!
//! A new type in the fragment goes here: a case of [`CTy`], what
//! [`Extractor::c_type`] makes it of, and its literal.

use crate::{Extractor, R};
use idyllic_builtins::{Builtin, NumTy, Width};
use idyllic_typecheck::typer::Scope;
use idyllic_typecheck::value::Value;
use std::rc::Rc;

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

pub(crate) fn num_c(n: NumTy) -> &'static str {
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

/// `t` as it is written before a name: `uint32_t *b`, `bool x`.
pub(crate) fn decl_ty(t: &CTy) -> String {
    let c = t.c();
    if c.ends_with('*') {
        c
    } else {
        format!("{c} ")
    }
}

pub(crate) fn is_value_builtin(b: Builtin) -> bool {
    matches!(b, Builtin::Unit | Builtin::Bool | Builtin::Int | Builtin::Char | Builtin::Str) || b.number().is_some()
}

/// A literal, in C.
pub(crate) fn literal(l: &idyllic_ast::Lit) -> Option<(String, CTy)> {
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

impl Extractor<'_> {
    /// The type C has for a value of `ty` (in `s`), or why there is none.
    pub(crate) fn c_type(&mut self, s: &Scope, ty: &Rc<Value>) -> R<CTy> {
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
}
