//! `@export` definitions: the functions C may call, a library of which a
//! package with them is built as. Each takes its arguments, and gives its
//! answer, as C passes them, so each is of a type C has: a number of any
//! size, a `Bool`, a `Char`, or `()` for nothing; it takes nothing implicit,
//! which C would have no way to give; and it does at most what the runtime
//! does itself, as `main` does, since nothing is around it to handle more.

use super::value::Value;
use super::{Checker, Ctx, TypeErrorKind};
use idyllic_builtins::Builtin;
use idyllic_hir as hir;
use std::rc::Rc;

impl Checker {
    /// The exports of `m` that are what C can call, each checked, with its
    /// type: the others are reported.
    pub(super) fn check_exports(&mut self, ctx: &Ctx, m: &hir::Module, world: Rc<Value>) -> Vec<(usize, String, Rc<super::core::Core>)> {
        let binds: Vec<&hir::Bind> = m.groups.iter().flat_map(hir::BindGroup::binds).collect();
        let mut fit = Vec::new();
        for (u, c_name) in &m.exports {
            let Some(b) = binds.iter().find(|b| b.name.unique == Some(*u)) else { continue };
            let Some((_, ty, _)) = ctx.lookup(&b.name) else { continue };
            self.work_on_again(b.id, &b.name.text);
            match self.c_function(ctx, ty.clone(), world.clone()) {
                Ok(()) => fit.push((*u, c_name.clone(), self.quote(ctx.lvl, ty))),
                Err(why) => {
                    let ty = self.quote(ctx.lvl, ty);
                    self.error(b.id, TypeErrorKind::ExportType { name: b.name.text.clone(), ty, why });
                }
            }
        }
        fit
    }

    /// Whether `ty` is a function C can call: `Ok`, or what is wrong.
    fn c_function(&mut self, ctx: &Ctx, ty: Rc<Value>, world: Rc<Value>) -> Result<(), String> {
        let mut ty = ty;
        let mut lvl = ctx.lvl;
        let mut arguments = 0;
        loop {
            match &*self.force(ty.clone()) {
                Value::Error => return Ok(()),
                Value::Pi { name, icit: idyllic_ast::Icit::Explicit, dom, cod, .. } => {
                    if !self.c_type(dom.clone()) {
                        return Err(format!("its argument {} is not of a type C can pass: a number, Bool, Char or ()", arguments + 1));
                    }
                    let (result, effects) = self.split_comp(self.apply(cod, super::value::vvar(lvl, name.clone())));
                    lvl += 1;
                    arguments += 1;
                    if matches!(&*self.force(result.clone()), Value::Pi { .. }) {
                        ty = result;
                        continue;
                    }
                    if !self.c_type(result) {
                        return Err("what it answers is not of a type C can take: a number, Bool, Char or ()".into());
                    }
                    if !self.effects_fit(lvl, effects, world) {
                        return Err("it has effects the runtime does not do itself, which nothing would be there to handle".into());
                    }
                    return Ok(());
                }
                Value::Pi { .. } => return Err("it takes something implicit, which C has no way to give".into()),
                _ => return Err("it is no function".into()),
            }
        }
    }

    /// Whether a value of `ty` is one C passes as it is.
    fn c_type(&mut self, ty: Rc<Value>) -> bool {
        match &*self.force(ty) {
            Value::LitTy(b) => matches!(b, Builtin::Int | Builtin::Bool | Builtin::Char | Builtin::Unit) || b.number().is_some(),
            Value::BoxTy(_, a) => self.c_type(a.clone()),
            Value::Error => true,
            _ => false,
        }
    }
}
