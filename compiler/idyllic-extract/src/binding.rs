//! The Idyll module binding an extracted library, `<Name>C.idl`: a
//! function for each marked one, which calls its C through `Std.Ffi`.

use crate::{c_ident, CTy, Len, Signature};
use idyllic_builtins::NumTy;
use std::fmt::Write as _;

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
