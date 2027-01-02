//! The walk that writes a function's C: its body in tail position
//! ([`Fn::tail`]), a `let` ([`Fn::bind`]), a value ([`Fn::value`]) and a call
//! ([`Fn::call`]), which hands `Std.Low`'s operations to [`crate::ops`] and
//! arithmetic to [`crate::num`].

use crate::ctype::{decl_ty, literal, CTy};
use crate::{c_ident, Extractor, R};
use idyllic_builtins::{Builtin, Prim};
use idyllic_typecheck::core::{Core, Head, Note};
use idyllic_typecheck::typer::Scope;
use idyllic_typecheck::value::Value;
use std::fmt::Write as _;
use std::rc::Rc;

/// Where a variable of the function being written is.
#[derive(Clone, Debug)]
pub(crate) enum Local {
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
pub(crate) enum Dest {
    Return,
    Assign(String),
    Discard,
}

/// One function's C, as it is written.
pub(crate) struct Body {
    pub(crate) unique: usize,
    /// the function's parameters' C names, kept ones only, for a call of
    /// itself in tail position to assign
    pub(crate) params: Vec<String>,
    pub(crate) decls: Vec<String>,
    pub(crate) lines: Vec<String>,
    pub(crate) depth: usize,
    pub(crate) fresh: usize,
    /// how many frames are pushed, here
    pub(crate) frames: usize,
    /// whether it calls itself in tail position, and so is a loop
    pub(crate) loops: bool,
    /// what it is, for messages
    pub(crate) name: String,
}

impl Body {
    pub(crate) fn line(&mut self, s: impl Into<String>) {
        let pad = "  ".repeat(self.depth + 1);
        self.lines.push(format!("{pad}{}", s.into()));
    }

    pub(crate) fn fresh(&mut self, hint: &str) -> String {
        self.fresh += 1;
        format!("{}_{}", c_ident(hint), self.fresh)
    }

    /// A new variable of type `t`, declared at the top of the function.
    pub(crate) fn temp(&mut self, hint: &str, t: &CTy) -> String {
        let v = self.fresh(hint);
        self.decls.push(format!("  {}{v};", decl_ty(t)));
        v
    }
}

/// The function being written: its extractor, the level its parameters
/// start at, and its variables from there.
pub(crate) struct Fn<'x, 'a> {
    pub(crate) x: &'x mut Extractor<'a>,
    pub(crate) first: usize,
    pub(crate) env: Vec<Local>,
}

/// What a variable refers to.
pub(crate) enum VarIs {
    Local(Local),
    /// a top-level definition, by its place among them
    Top(usize),
    Prim(Prim),
    Builtin,
}

impl Extractor<'_> {
    /// Write the body of `u`.
    pub(crate) fn body(&mut self, u: usize) -> R<()> {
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
}

impl Fn<'_, '_> {
    pub(crate) fn var(&self, s: &Scope, i: usize) -> VarIs {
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

    pub(crate) fn type_of(&mut self, s: &Scope, c: &Rc<Core>) -> R<CTy> {
        let Some(ty) = self.x.typer.type_of(s, c) else { return Err("a term whose type is not known".into()) };
        self.x.c_type(s, &ty)
    }

    /// `c`, in tail position: what it computes given to `dest`.
    pub(crate) fn tail(&mut self, b: &mut Body, s: &Scope, c: &Rc<Core>, dest: &Dest) -> R<()> {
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

    pub(crate) fn give(&mut self, b: &mut Body, e: String, t: &CTy, dest: &Dest) -> R<()> {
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

    pub(crate) fn same_frames(&self, b: &Body, at: usize) -> R<()> {
        if b.frames != at {
            return Err(format!("{}: a frame is pushed or popped on one branch and not the other", b.name));
        }
        Ok(())
    }

    /// A call of the function itself, in tail position: its parameters
    /// given the new values, and round again.
    pub(crate) fn again(&mut self, b: &mut Body, s: &Scope, args: &[Rc<Core>]) -> R<()> {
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
    pub(crate) fn bind(&mut self, b: &mut Body, s: &Scope, x: &str, rhs: &Rc<Core>) -> R<Local> {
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
    pub(crate) fn value(&mut self, b: &mut Body, s: &Scope, c: &Rc<Core>) -> R<(String, CTy)> {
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
    pub(crate) fn args(&mut self, b: &mut Body, s: &Scope, args: &[Rc<Core>]) -> R<Vec<(String, CTy)>> {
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
    pub(crate) fn held(&mut self, b: &mut Body, e: String, t: &CTy) -> String {
        if is_simple(&e) || *t == CTy::Unit {
            return e;
        }
        let v = b.temp("t", t);
        b.line(format!("{v} = {e};"));
        v
    }

    /// The test, as a C variable, if `c` is what `holds test` gives.
    pub(crate) fn holds(&mut self, b: &mut Body, s: &Scope, c: &Rc<Core>) -> R<Option<String>> {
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
    pub(crate) fn head_unique(&self, s: &Scope, head: &Rc<Core>) -> Option<usize> {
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
    pub(crate) fn within_frame(&mut self, b: &mut Body, s: &Scope, head: &Rc<Core>, args: &[Rc<Core>], dest: &Dest) -> R<Option<()>> {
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
    pub(crate) fn call(&mut self, b: &mut Body, s: &Scope, whole: &Rc<Core>, head: &Rc<Core>, args: &[Rc<Core>]) -> R<(String, CTy)> {
        match &**head {
            Core::Prim(p) => self.prim(b, s, *p, args),
            Core::Var(i, x) => match self.var(s, *i) {
                VarIs::Prim(p) => self.prim(b, s, p, args),
                VarIs::Top(k) => {
                    let u = self.x.toplevel[k];
                    if let Some(r) = self.low(b, s, u, args)? {
                        return Ok(r);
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
                if let Some(r) = self.low(b, s, u, args)? {
                    return Ok(r);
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
    pub(crate) fn user_call(&mut self, b: &mut Body, s: &Scope, u: usize, args: &[Rc<Core>]) -> R<(String, CTy)> {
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
}

/// `c` with its applications taken apart: the head, and its arguments in
/// order.
pub(crate) fn spine(c: &Rc<Core>) -> (Rc<Core>, Vec<Rc<Core>>) {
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
pub(crate) fn unerased(c: &Rc<Core>) -> &Rc<Core> {
    match &**c {
        Core::Runtime(Note::Erased, inner) => inner,
        _ => c,
    }
}

pub(crate) fn spine_whole(head: &Rc<Core>, args: &[Rc<Core>]) -> Rc<Core> {
    args.iter().fold(head.clone(), |f, a| Rc::new(Core::App(f, a.clone())))
}

/// Whether a C expression is a variable or a constant: what may be used
/// more than once, and out of order, at no cost.
pub(crate) fn is_simple(e: &str) -> bool {
    let e = e.trim();
    e.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        || e.starts_with("((") && e.matches('(').count() == 2 && !e.contains(' ')
        || e.starts_with("INT64_C(") && e.matches('(').count() == 1
        || e.starts_with("UINT64_C(") && e.matches('(').count() == 1
}

pub(crate) fn mentions_ident(e: &str, ident: &str) -> bool {
    e.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|w| w == ident)
}
