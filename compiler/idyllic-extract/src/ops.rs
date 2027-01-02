//! `Std.Low`'s operations, in C: a table from each one's path to what
//! writes it ([`LowOp`]), which [`Fn::call`] looks a call up in before it
//! extracts it as any other function.
//!
//! A feature's operations, of a module `Std.Low.<Sub>` of its own, are a
//! table of their own (`Std.Low.Word.tag`, ..), named once in [`TABLES`].
//! Each entry is a function ([`LowOp`]) given the function being written,
//! the operation's name as messages have it (what comes after `Std.Low.`,
//! with the effect's `Mem.` left off) and all of the call's arguments,
//! erased ones included. `Ok(None)` has the call extracted as any other
//! function's is.

use crate::ctype::CTy;
use crate::emit::{unerased, Body, Fn};
use crate::{MAX_WORDS, R};
use idyllic_builtins::{NumTy, Width};
use idyllic_typecheck::core::Core;
use idyllic_typecheck::typer::Scope;
use std::collections::HashMap;
use std::rc::Rc;

/// What writes one of `Std.Low`'s operations: given its name and the call's
/// arguments, the C of its value, with what comes before it written out, or
/// `None` to extract it as any other function.
pub(crate) type LowOp = fn(&mut Fn<'_, '_>, &mut Body, &Scope, &str, &[Rc<Core>]) -> R<Option<(String, CTy)>>;

/// Every table of operations: a feature adds its own here.
const TABLES: &[&[(&str, LowOp)]] = &[MEM, MODEL];

/// The operations on C's memory: buffers and frames.
const MEM: &[(&str, LowOp)] = &[
    ("Std.Low.index", access),
    ("Std.Low.update", access),
    ("Std.Low.read", access),
    ("Std.Low.write", access),
    ("Std.Low.malloc", allocate),
    ("Std.Low.alloca", allocate),
    ("Std.Low.free", free),
    ("Std.Low.length", length),
    ("Std.Low.Mem.pushFrame", push_frame),
    ("Std.Low.Mem.popFrame", pop_frame),
    ("Std.Low.withFrame", with_frame_elsewhere),
];

/// What is the model's, and is refused: the effect's own operations, on
/// words, and what runs or looks into the model.
const MODEL: &[(&str, LowOp)] = &[
    ("Std.Low.Mem.allocaWords", words),
    ("Std.Low.Mem.mallocWords", words),
    ("Std.Low.Mem.freeWords", words),
    ("Std.Low.Mem.readWord", words),
    ("Std.Low.Mem.writeWord", words),
    ("Std.Low.toList", model_only),
    ("Std.Low.runMem", model_only),
    ("Std.Low.runMemFrom", model_only),
    ("Std.Low.live", model_only),
    ("Std.Low.contents", model_only),
    ("Std.Low.disjoint", model_only),
    ("Std.Low.leaked", model_only),
    ("Std.Low.describe", model_only),
];

/// The operations, by path.
pub(crate) fn table() -> HashMap<&'static str, LowOp> {
    let mut ops = HashMap::new();
    for (path, op) in TABLES.iter().flat_map(|t| t.iter()) {
        let before = ops.insert(*path, *op);
        assert!(before.is_none(), "{path} is in two tables of Std.Low's operations");
    }
    ops
}

impl Fn<'_, '_> {
    /// A call of one of `Std.Low`'s operations, `u`, written out: `None` if
    /// `u` is none, or is to be extracted as any other function is.
    pub(crate) fn low(&mut self, b: &mut Body, s: &Scope, u: usize, args: &[Rc<Core>]) -> R<Option<(String, CTy)>> {
        let Some((package, path)) = self.x.symbol(u) else { return Ok(None) };
        let Some(op) = self.x.low_ops.get(format!("{package}.{path}").as_str()).copied() else { return Ok(None) };
        let Some(name) = self.x.low(u).map(str::to_string) else { return Ok(None) };
        op(self, b, s, &name, args)
    }

    /// The element type of a buffer an operation is at, its `at`th argument:
    /// each takes its type, then what the rest say.
    pub(crate) fn elem(&mut self, s: &Scope, args: &[Rc<Core>], at: usize) -> R<CTy> {
        let Some(a) = args.get(at) else { return Err("partly applied".into()) };
        let v = self.x.typer.eval_type(s, unerased(a));
        match self.x.c_type(s, &v) {
            Ok(CTy::Num(n)) => Ok(CTy::Num(n)),
            Ok(other) => Err(format!("a buffer of {}", other.idyll())),
            Err(why) => Err(format!("a buffer of what is {why}")),
        }
    }
}

/// `name` given all `n` of its arguments, or why it is a closure.
fn whole(b: &Body, name: &str, args: &[Rc<Core>], n: usize) -> R<()> {
    if args.len() == n {
        Ok(())
    } else {
        Err(format!("{}: Std.Low's {name} partly applied, a closure", b.name))
    }
}

/// index {a} {len} dict b i ok, update {a} {len} dict b i ok x: the
/// proof says the index is in bounds, and nothing is checked; read {a}
/// {len} dict b i, write {a} {len} dict b i x: checked
fn access(f: &mut Fn<'_, '_>, b: &mut Body, s: &Scope, name: &str, args: &[Rc<Core>]) -> R<Option<(String, CTy)>> {
    let proved = name == "index" || name == "update";
    let writes = name == "update" || name == "write";
    whole(b, name, args, 5 + usize::from(proved) + usize::from(writes))?;
    let t = f.elem(s, args, 0).map_err(|why| format!("{}: {why}", b.name))?;
    let len = unerased(&args[1]).clone();
    let (buf, _) = f.value(b, s, &args[3])?;
    let (i, _) = f.value(b, s, &args[4])?;
    let i = f.held(b, i, &CTy::Num(NumTy::Word(Width::U32)));
    // (what is written is worked out first, as Idyll gives a
    // function its arguments before it runs)
    let x = if writes {
        let (x, _) = f.value(b, s, &args[5 + usize::from(proved)])?;
        Some(f.held(b, x, &t))
    } else {
        None
    };
    if !proved {
        let (n, _) = f.value(b, s, &len).map_err(|why| {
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

/// malloc {a} dict init len, alloca alike
fn allocate(f: &mut Fn<'_, '_>, b: &mut Body, s: &Scope, name: &str, args: &[Rc<Core>]) -> R<Option<(String, CTy)>> {
    whole(b, name, args, 4)?;
    let t = f.elem(s, args, 0).map_err(|why| format!("{}: {why}", b.name))?;
    let (init, _) = f.value(b, s, &args[2])?;
    let init = f.held(b, init, &t);
    let (n, _) = f.value(b, s, &args[3])?;
    let n = f.held(b, n, &CTy::Num(NumTy::Word(Width::U32)));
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

/// free {a} {len} b
fn free(f: &mut Fn<'_, '_>, b: &mut Body, s: &Scope, name: &str, args: &[Rc<Core>]) -> R<Option<(String, CTy)>> {
    whole(b, name, args, 3)?;
    let (buf, _) = f.value(b, s, &args[2])?;
    b.line(format!("free({buf});"));
    Ok(Some((String::new(), CTy::Unit)))
}

/// length {a} {len} b
fn length(f: &mut Fn<'_, '_>, b: &mut Body, s: &Scope, name: &str, args: &[Rc<Core>]) -> R<Option<(String, CTy)>> {
    whole(b, name, args, 3)?;
    let (n, t) = f.value(b, s, unerased(&args[1]))?;
    Ok(Some((n, t)))
}

fn push_frame(_: &mut Fn<'_, '_>, b: &mut Body, _: &Scope, _: &str, _: &[Rc<Core>]) -> R<Option<(String, CTy)>> {
    b.line("{");
    b.depth += 1;
    b.frames += 1;
    Ok(Some((String::new(), CTy::Unit)))
}

fn pop_frame(_: &mut Fn<'_, '_>, b: &mut Body, _: &Scope, _: &str, _: &[Rc<Core>]) -> R<Option<(String, CTy)>> {
    if b.frames == 0 {
        return Err(format!("{}: popFrame with no frame pushed in the same function: push and pop a frame in one function", b.name));
    }
    b.frames -= 1;
    b.depth -= 1;
    b.line("}");
    Ok(Some((String::new(), CTy::Unit)))
}

/// (`withFrame (\(u : ()) -> ..)` is [`Fn::within_frame`]'s, in tail
/// position or bound; here it is anything else.)
fn with_frame_elsewhere(_: &mut Fn<'_, '_>, b: &mut Body, _: &Scope, _: &str, _: &[Rc<Core>]) -> R<Option<(String, CTy)>> {
    Err(format!("{}: withFrame given a function computed elsewhere: write it as withFrame (\\(u : ()) -> ..)", b.name))
}

fn words(_: &mut Fn<'_, '_>, b: &mut Body, _: &Scope, name: &str, _: &[Rc<Core>]) -> R<Option<(String, CTy)>> {
    Err(format!("{}: {name} is the model's: an extracted function uses Std.Low's buffers (index, update, malloc, ..)", b.name))
}

fn model_only(_: &mut Fn<'_, '_>, b: &mut Body, _: &Scope, name: &str, _: &[Rc<Core>]) -> R<Option<(String, CTy)>> {
    Err(format!("{}: Std.Low's {name} is for the model and for checking, and is not extracted", b.name))
}
