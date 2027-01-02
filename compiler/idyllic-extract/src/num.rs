//! Machine arithmetic: `Int`'s primitives, the natives on sized integers,
//! and the prelude's and `Std.Num.Bits`' methods and conversions at them,
//! each as C that wraps as Idyll's does.

use crate::ctype::{num_c, CTy};
use crate::emit::{unerased, Body, Fn};
use crate::{c_ident, R};
use idyllic_builtins::{Native, NumOp, NumTy, Prim, Width};
use idyllic_typecheck::core::Core;
use idyllic_typecheck::typer::Scope;
use std::rc::Rc;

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

fn num_unsigned(n: NumTy) -> &'static str {
    match n {
        NumTy::Word(Width::I8) | NumTy::Word(Width::U8) => "uint8_t",
        NumTy::Word(Width::I16) | NumTy::Word(Width::U16) => "uint16_t",
        NumTy::Word(Width::I32) | NumTy::Word(Width::U32) => "uint32_t",
        _ => "uint64_t",
    }
}

impl Fn<'_, '_> {
    /// An operation on `Int`.
    pub(crate) fn prim(&mut self, b: &mut Body, s: &Scope, p: Prim, args: &[Rc<Core>]) -> R<(String, CTy)> {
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
    pub(crate) fn native(&mut self, b: &mut Body, s: &Scope, n: Native, erased: usize, x: &str, args: &[Rc<Core>]) -> R<(String, CTy)> {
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
    pub(crate) fn num(&mut self, b: &mut Body, op: NumOp, ty: NumTy, given: &[(String, CTy)]) -> R<(String, CTy)> {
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
    pub(crate) fn method(&mut self, b: &mut Body, s: &Scope, u: usize, args: &[Rc<Core>]) -> R<Option<(String, CTy)>> {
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
}
