//! Reading a function to extract: what it takes and gives, as C has them,
//! and what it performs, which is to be what [`LOW_EFFECTS`] allows.

use crate::ctype::{decl_ty, is_value_builtin, CTy};
use crate::{c_ident, Extractor, Len, Param, Signature, R};
use idyllic_typecheck::core::{Core, Note};
use idyllic_typecheck::typer::Scope;
use idyllic_typecheck::value::Value;
use std::rc::Rc;

/// An effect an extracted function may perform: its path (`Std.Low.Mem`),
/// and its name, for messages.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LowEffect {
    pub(crate) path: &'static str,
    pub(crate) name: &'static str,
}

/// The effects an extracted function may perform. (`Div`, diverging, it may
/// always: what a function performs, as the checker gives it, leaves it out.)
pub(crate) const LOW_EFFECTS: &[LowEffect] = &[LowEffect { path: "Std.Low.Mem", name: "Mem" }];

/// A function being extracted: what C calls it, what it takes, what it
/// gives.
#[derive(Clone)]
pub(crate) struct FnInfo {
    pub(crate) name: String,
    pub(crate) c_name: String,
    pub(crate) exported: bool,
    pub(crate) params: Vec<Param>,
    pub(crate) ret: CTy,
    /// its body, under its parameters' lambdas, and the scope it is in
    pub(crate) body: Rc<Core>,
    pub(crate) scope: Scope,
}

impl FnInfo {
    pub(crate) fn signature(&self) -> Signature {
        Signature { name: self.name.clone(), c_name: self.c_name.clone(), params: self.params.clone(), ret: self.ret.clone() }
    }

    pub(crate) fn prototype(&self) -> String {
        let params: Vec<String> = self
            .params
            .iter()
            .filter_map(|p| p.ty.as_ref().filter(|t| **t != CTy::Unit).map(|t| format!("{}{}", decl_ty(t), c_ident(&p.name))))
            .collect();
        let params = if params.is_empty() { "void".to_string() } else { params.join(", ") };
        format!("{}{}({})", decl_ty(&self.ret), self.c_name, params)
    }
}

impl Extractor<'_> {
    /// The function `u`, read: what it takes and gives. It is queued for
    /// its body to be written the first time.
    pub(crate) fn function(&mut self, u: usize, c_name: Option<String>) -> R<FnInfo> {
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
            let effects = self.effects.clone();
            return self.read_function(u, name, c_name, core, at, ty, &effects);
        };
        let Some(ty) = self.typer.type_of(&at, &head) else {
            return Err(format!("{name}: its type is not known"));
        };
        let effects = self.effects.clone();
        self.read_function(u, name, c_name, core, at, ty, &effects)
    }

    /// The function `u` is, read from its definition `core` (in `at`) and
    /// its type `ty`: it may perform the effects of `allowed`, and nothing
    /// else.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn read_function(
        &mut self,
        u: usize,
        name: String,
        c_name: Option<String>,
        core: Rc<Core>,
        at: Scope,
        ty: Rc<Value>,
        allowed: &[LowEffect],
    ) -> R<FnInfo> {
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
        // what it performs: what `allowed` has, and nothing else
        let only = allowed.iter().map(|e| e.name).collect::<Vec<_>>().join(", ");
        match self.typer.performs(&s, &c) {
            Some((effects, vars)) => {
                if let Some(e) = effects.iter().find(|e| !allowed.iter().any(|a| self.is_path(**e, a.path))) {
                    return Err(format!("{name} cannot be extracted: it performs {}, and an extracted function performs only {only}", self.name_of(*e)));
                }
                if !vars.is_empty() {
                    return Err(format!("{name} cannot be extracted: it performs effects it is generic in, and an extracted function performs only {only}"));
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
    pub(crate) fn buffer_len(&mut self, s: &Scope, ty: &Rc<Value>, here: usize) -> Option<Len> {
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
}
