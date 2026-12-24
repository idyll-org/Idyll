//! Definitions a pattern may name: `@match_pattern` (docs/VIEWS.md).
//!
//! A definition marked so, `two = S (S Z)` or `succ2 n = S (S n)`, is an
//! ordinary definition, checked and run as any is. Where a pattern names it,
//! `f two` or `f (succ2 n)`, matching unfolds it: its value, under its
//! arguments, must be made of constructors, literals and those arguments,
//! each explicit one at most once, and the pattern is that, with the
//! patterns given for the arguments where they are. What comes of it is
//! matched as if it had been written, so it is checked, and covers what it
//! covers, as any pattern does.

use super::core::Lvl;
use super::value::{Elim, Value};
use super::{Checker, Ctx, TypeErrorKind};
use idyllic_ast::Icit;
use idyllic_hir::{self as hir, PatKind};
use std::rc::Rc;

/// What a definition's value is, under its arguments: a constructor with
/// what is under its fields, a literal, or an argument, by position (and
/// whether that one is explicit).
enum Shape {
    Con(usize, String, Vec<Shape>),
    Lit(idyllic_ast::Lit),
    Arg(usize, bool),
}

impl Checker {
    /// `clauses`, with each pattern that names a definition `@match_pattern`
    /// lets one name unfolded, and for each whether one of its could not be
    /// (which has been reported: the clause is to be set aside, as one with
    /// the wrong number of patterns is); `None` where none names one.
    pub(super) fn unfold_match_patterns(&mut self, ctx: &Ctx, clauses: &[hir::Clause]) -> Option<(Vec<hir::Clause>, Vec<bool>)> {
        if self.match_patterns.is_empty() || !clauses.iter().any(|c| c.pats.iter().any(|p| self.names_one(p))) {
            return None;
        }
        let mut failed = Vec::new();
        let mut out = Vec::new();
        for c in clauses {
            let mut bad = false;
            let pats = c.pats.iter().map(|p| self.unfold_pattern(ctx, p, &mut bad)).collect();
            out.push(hir::Clause { pats, ..c.clone() });
            failed.push(bad);
        }
        Some((out, failed))
    }

    /// Whether a pattern names a definition `@match_pattern` lets one name,
    /// anywhere inside it.
    fn names_one(&self, p: &hir::Pattern) -> bool {
        match &p.kind {
            PatKind::Con(c, ps) => c.unique.is_some_and(|u| self.match_patterns.contains(&u)) || ps.iter().any(|q| self.names_one(q)),
            PatKind::SeqCons(ps) => ps.iter().any(|q| self.names_one(q)),
            PatKind::As(_, q) | PatKind::Implicit(_, q) => self.names_one(q),
            PatKind::Var(_) | PatKind::Wild | PatKind::Lit(_) | PatKind::Dot(_) | PatKind::SeqNil | PatKind::Proj(_) => false,
        }
    }

    fn unfold_pattern(&mut self, ctx: &Ctx, p: &hir::Pattern, bad: &mut bool) -> hir::Pattern {
        let kind = match &p.kind {
            PatKind::Con(c, ps) => {
                let ps: Vec<hir::Pattern> = ps.iter().map(|q| self.unfold_pattern(ctx, q, bad)).collect();
                match c.unique.filter(|u| self.match_patterns.contains(u)) {
                    Some(_) => {
                        return self.unfold_definition(ctx, p, c, ps).unwrap_or_else(|| {
                            *bad = true;
                            hir::Pattern { id: p.id, kind: PatKind::Wild }
                        })
                    }
                    None => PatKind::Con(c.clone(), ps),
                }
            }
            PatKind::SeqCons(ps) => PatKind::SeqCons(ps.iter().map(|q| self.unfold_pattern(ctx, q, bad)).collect()),
            PatKind::As(x, q) => PatKind::As(x.clone(), Box::new(self.unfold_pattern(ctx, q, bad))),
            PatKind::Implicit(icit, q) => PatKind::Implicit(*icit, Box::new(self.unfold_pattern(ctx, q, bad))),
            other => other.clone(),
        };
        hir::Pattern { id: p.id, kind }
    }

    /// The pattern `c args` is, `c` a definition `@match_pattern` lets a
    /// pattern name; or nothing, with what is wrong reported.
    fn unfold_definition(&mut self, ctx: &Ctx, at: &hir::Pattern, c: &hir::Ident, args: Vec<hir::Pattern>) -> Option<hir::Pattern> {
        let fail = |chk: &mut Checker, why: String| {
            chk.error(at.id, TypeErrorKind::NotAMatchPattern { name: c.text.clone(), why });
            None
        };
        let Some((core, ty, _)) = ctx.lookup(c) else { return None };
        let mut value = self.eval(&ctx.env, &core);
        let mut ty = ty;
        // its arguments, as variables past the end of the context
        let mut explicit = Vec::new();
        let mut lvl: Lvl = ctx.lvl;
        let mut position = 0;
        loop {
            let Value::Pi { name, icit, cod, .. } = &*self.force(ty.clone()) else { break };
            let x = super::value::vvar(lvl, name.clone());
            value = self.apply_spine(value, &[Elim::App(x.clone())]);
            ty = self.apply(cod, x);
            if *icit == Icit::Explicit {
                explicit.push(position);
            }
            position += 1;
            lvl += 1;
        }
        if args.len() != explicit.len() {
            return fail(self, format!("it takes {} argument(s), and the pattern gives {}", explicit.len(), args.len()));
        }
        let shape = match self.shape(ctx.lvl, &explicit, value) {
            Ok(s) => s,
            Err(why) => return fail(self, why),
        };
        let mut args: Vec<Option<hir::Pattern>> = args.into_iter().map(Some).collect();
        let pattern = match self.place(at, &shape, &explicit, &mut args) {
            Ok(p) => p,
            Err(why) => return fail(self, why),
        };
        // an argument its value never mentions binds nothing, and can only be
        // `_`
        if args.iter().flatten().any(|q| !matches!(q.kind, PatKind::Wild)) {
            return fail(self, "an argument it does not unfold to can only be matched by `_`".to_string());
        }
        Some(pattern)
    }

    /// What `v`, a definition's value under arguments that are the
    /// variables from `base` on, is made of.
    fn shape(&self, base: Lvl, explicit: &[usize], v: Rc<Value>) -> Result<Shape, String> {
        let v = self.force(v);
        let view = self.ctor_view(&v);
        match (view, &*v) {
            (_, Value::Lit(l)) => Ok(Shape::Lit(l.clone())),
            (_, Value::Rigid(l, _, sp)) if sp.is_empty() && *l >= base => Ok(Shape::Arg(l - base, explicit.contains(&(l - base)))),
            (Some((u, name, sp)), _) => {
                let params = self.ctors[&u].params;
                let mut fields = Vec::new();
                for e in sp.iter().skip(params) {
                    let Elim::App(a) = e else { return Err("it unfolds to something other than constructors".into()) };
                    fields.push(self.shape(base, explicit, a.clone())?);
                }
                Ok(Shape::Con(u, name, fields))
            }
            _ => Err("it does not unfold to constructors, literals and its arguments".into()),
        }
    }

    /// The pattern a shape is, the patterns `args` given for the explicit
    /// arguments (each taken once) where those are.
    fn place(&self, at: &hir::Pattern, shape: &Shape, explicit: &[usize], args: &mut [Option<hir::Pattern>]) -> Result<hir::Pattern, String> {
        let kind = match shape {
            Shape::Lit(l) => PatKind::Lit(l.clone()),
            Shape::Arg(_, false) => PatKind::Wild,
            Shape::Arg(i, true) => {
                let k = explicit.iter().position(|j| j == i).expect("an explicit argument");
                match args[k].take() {
                    Some(p) => return Ok(p),
                    None => return Err("it unfolds to one of its arguments twice".into()),
                }
            }
            Shape::Con(u, name, fields) => {
                let ps = fields.iter().map(|f| self.place(at, f, explicit, args)).collect::<Result<Vec<_>, _>>()?;
                PatKind::Con(hir::Ident { unique: Some(*u), text: name.clone() }, ps)
            }
        };
        Ok(hir::Pattern { id: at.id, kind })
    }
}
