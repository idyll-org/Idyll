//! **Number literals take the type wanted**: `5` is an
//! `Int8` where an `Int8` is wanted, and `1.5` a `Float32` where a `Float32`
//! is; with nothing to say, an integer is an `Int` and a number with a point
//! a `Float`.
//!
//! What is wanted may not be known yet where the literal is: in `1 + x`, the
//! `1` is checked before `x` says what `+` is at. So a literal checked
//! against a type still to be worked out waits behind a placeholder, as an
//! auto argument does (see [`auto`](super::auto)), and is read once its type
//! is known, after the application it is in or at the end of its
//! definition, where an unknown type is taken to be the default.
//!
//! At a type variable, a literal is read through the variable's `Integer`
//! instance (`Floating`'s, for one with a point), found as any auto
//! argument is: `0` at `n` is `fromInt 0`, so code written once for any
//! integer type, `{n : Type} -> Integer n => ..`, may say `0`. So it is at
//! a type of a program's own that has such an instance, as Std's `Nat`
//! has: `n + 1` at `Nat` is `n + fromInt 1`, which computes to `S n` in a
//! type. At one with none, `5` where a `List Int` is wanted, it is a
//! mismatch.

/// The trait a literal is read through at a type that is no number: an
/// integer's, or a number with a point's.
pub(super) fn trait_of(lit: &Lit) -> &'static str {
    match lit {
        Lit::Float(_) => "Floating",
        _ => "Integer",
    }
}

use super::*;
use idyllic_ast::Lit;
use idyllic_builtins::NumTy;

/// A number literal whose type was not known yet.
#[derive(Clone)]
pub(super) struct DeferredLiteral {
    pub(super) meta: MetaVar,
    node: NodeId,
    ctx: Ctx,
    ty: VTy,
    lit: Lit,
    /// the meta its type was when last looked at, unsolved: until that is
    /// solved, it waits still (see [`Checker::settle_literals`])
    waits_on: Option<MetaVar>,
}

/// Whether `lit`, as the parser read it, can be read at the builtin `b`:
/// an integer at any integer type, a number with a point at a float type.
pub(super) fn reads_as(lit: &Lit, b: Builtin) -> bool {
    match (lit, b.number()) {
        (Lit::Int(_), Some(n)) => !n.is_float(),
        (Lit::Float(_), Some(n)) => n.is_float(),
        _ => false,
    }
}

/// Whether a literal as written, `5`, is the number `read` is, `5` at
/// `Int8`.
pub(super) fn same_number(written: &Lit, read: &Lit) -> bool {
    match (written, read) {
        (Lit::Int(n), Lit::Word(w, b)) => w.value(*b) == i128::from(*n),
        (Lit::Float(x), Lit::Float32(y)) => (f64::from_bits(*x) as f32).to_bits() == *y,
        _ => written == read,
    }
}

/// What `lit` is with nothing to say otherwise.
fn default_of(lit: &Lit) -> Builtin {
    match lit {
        Lit::Float(_) => Builtin::Float,
        _ => Builtin::Int,
    }
}

impl DeferredLiteral {
    /// What it was waiting on is no longer known.
    pub(super) fn forget(&mut self) {
        self.waits_on = None;
    }

    /// Whether what it was waiting on is a meta made since there were
    /// `metas` of them.
    pub(super) fn made_since(&self, metas: usize) -> bool {
        self.waits_on.is_some_and(|m| m >= metas)
    }
}

impl Checker {
    /// `lit` read at `b`, which [`reads_as`] says it can be; an integer too
    /// big for its type is reported, and wrapped.
    pub(super) fn read_number(&mut self, node: NodeId, lit: &Lit, b: Builtin) -> Lit {
        match (lit, b.number()) {
            (Lit::Int(n), Some(NumTy::Word(w))) => {
                let bits = w.wrap(i128::from(*n));
                if w.value(bits) != i128::from(*n) {
                    self.error(node, TypeErrorKind::NumberTooLarge { number: n.to_string(), ty: b.name().to_string() });
                }
                Lit::Word(w, bits)
            }
            (Lit::Float(x), Some(NumTy::Float32)) => Lit::Float32((f64::from_bits(*x) as f32).to_bits()),
            _ => lit.clone(),
        }
    }

    /// Whether `lit` is a negative integer, at `ty`, a type of a program's
    /// own read through `fromInt`, and said to be wrong there. Such a type
    /// is a count: Std's `Nat` is the one there is, whose `fromInt` would
    /// make `-1` zero; `-1` written where one is wanted is a mistake.
    pub(super) fn negative_count(&mut self, ctx: &Ctx, node: NodeId, lit: &Lit, ty: &VTy) -> bool {
        let Lit::Int(n) = lit else { return false };
        if *n >= 0 {
            return false;
        }
        let name = match &*self.force(ty.clone()) {
            Value::Opaque(_, x, _) => x.clone(),
            _ => "count".into(),
        };
        self.error_in(ctx, node, TypeErrorKind::NegativeNumber { number: n.to_string(), ty: name });
        true
    }

    /// A number literal at the type variable `ty`: `fromInt` (`fromFloat`)
    /// of it, at that type, its instance searched for.
    pub(super) fn literal_through(&mut self, ctx: &Ctx, node: NodeId, lit: &Lit, ty: VTy) -> Rc<Core> {
        let (method, read) = match lit {
            Lit::Float(_) => ("fromFloat", Builtin::Float),
            _ => ("fromInt", Builtin::Int),
        };
        let mismatch = |this: &mut Self, ty: VTy| {
            let expected = this.quote(ctx.lvl, ty);
            this.error_in(ctx, node, TypeErrorKind::Mismatch { expected, actual: Rc::new(Core::LitTy(read)) });
            Rc::new(Core::Error)
        };
        let x = hir::Ident { unique: self.prelude.get(method).copied(), text: method.into() };
        let Some((f, f_ty, _)) = ctx.lookup(&x) else {
            // (not declared yet: a data type's declaration, `Nil : Vec 0 a`,
            // is checked before the prelude's definitions are, and a type
            // is what it is wanted for there. A natural number is its
            // constructors, as `fromInt` makes it)
            return self.nat_literal(lit, &ty).unwrap_or_else(|| mismatch(self, ty));
        };
        // (a method of a trait, and so pure)
        let (f, f_ty) = self.insert(ctx, node, f, f_ty, &mut Usage::none());
        let Value::Pi { cod, .. } = &*self.force(f_ty) else { return mismatch(self, ty) };
        let arg = Rc::new(Core::Lit(lit.clone()));
        let result = self.split_comp(self.apply(cod, self.eval(&ctx.env, &arg))).0;
        if !self.unify(ctx.lvl, result, ty.clone()) {
            return mismatch(self, ty);
        }
        Rc::new(Core::App(f, arg))
    }

    /// Whether a literal waiting for its type waits on: what
    /// `settle_literals` short of the last would leave as it is. And if
    /// it does, the meta its type is, if it is one: what it waits on.
    fn literal_waits(&self, d: &DeferredLiteral) -> (bool, Option<MetaVar>) {
        // (a type that was an unsolved meta is the same while it is one)
        if let Some(m) = d.waits_on.filter(|&m| matches!(self.metas.get(m), Some(MetaEntry::Unsolved(_)))) {
            return (true, Some(m));
        }
        let ty = self.force(d.ty.clone());
        let waits = match &*ty {
            Value::LitTy(b) if reads_as(&d.lit, *b) => false,
            Value::Rigid(_, _, sp) if sp.is_empty() => false,
            Value::Opaque(..) if self.has_instance_at(&d.ctx, trait_of(&d.lit), &ty) => false,
            _ => self.blocked(&ty),
        };
        let on = match &*ty {
            Value::Flex(m, _) if waits => Some(*m),
            _ => None,
        };
        (waits, on)
    }

    /// A number literal checked against `ty`, a type still to be worked
    /// out: a placeholder, read once it is known.
    pub(super) fn defer_literal(&mut self, ctx: &Ctx, node: NodeId, lit: &Lit, ty: VTy) -> Rc<Core> {
        let meta = self.new_meta(node, MetaOrigin::Inferred("a number".into()), None, Rc::new([]));
        self.placeholders.insert(meta);
        self.deferred_literals.push(DeferredLiteral { meta, node, ctx: ctx.clone(), ty, lit: lit.clone(), waits_on: None });
        Rc::new(Core::Meta(meta))
    }

    /// The literals that waited for their types, read where their types are
    /// known now; with `last`, every one, an unknown type taken to be the
    /// default. Whether any was read.
    /// The literals whose type is still nothing but a metavariable, which
    /// nothing will say more of, read at their defaults: `5` in
    /// `showFirst (5 :: Nil) 0`, whose list's type is what the search for
    /// `showFirst`'s instance, and so `0`'s type, waits on. Whether any was
    /// read.
    pub(super) fn settle_free_literals(&mut self) -> bool {
        let (free, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.deferred_literals)
            .into_iter()
            .partition(|d| matches!(&*self.force(d.ty.clone()), Value::Flex(_, sp) if sp.is_empty()));
        self.deferred_literals = free;
        self.literals_waiting.forget();
        let progress = !self.deferred_literals.is_empty() && self.settle_literals(true);
        self.deferred_literals.extend(rest);
        self.literals_waiting.forget();
        progress
    }

    pub(super) fn settle_literals(&mut self, last: bool) -> bool {
        let mut progress = false;
        // (those at the front still waiting are left where they are, as
        // `search_autos` leaves its searches, and those known to wait still
        // from the last time are not looked at again)
        if last {
            self.literals_waiting.forget();
        }
        let start = self.literals_waiting.upto.min(self.deferred_literals.len());
        let mut waiting = start;
        while !last && waiting < self.deferred_literals.len() {
            let (waits, on) = self.literal_waits(&self.deferred_literals[waiting]);
            if !waits {
                break;
            }
            self.deferred_literals[waiting].waits_on = on;
            self.literals_waiting.waits(waiting, on.as_slice());
            waiting += 1;
        }
        // (a literal that waits on something other than a meta is looked
        // at each time: those after it are known to wait no more than it)
        let unknown = self.deferred_literals[start..waiting].iter().position(|d| d.waits_on.is_none());
        self.literals_waiting.upto = unknown.map_or(waiting, |i| start + i);
        for d in self.deferred_literals.split_off(waiting) {
            let ty = self.force(d.ty.clone());
            let core = match &*ty {
                Value::LitTy(b) if reads_as(&d.lit, *b) => Rc::new(Core::Lit(self.read_number(d.node, &d.lit, *b))),
                Value::Rigid(_, _, sp) if sp.is_empty() => self.literal_through(&d.ctx, d.node, &d.lit, ty.clone()),
                Value::Opaque(..) if self.has_instance_at(&d.ctx, trait_of(&d.lit), &ty) => {
                    if self.negative_count(&d.ctx, d.node, &d.lit, &ty) {
                        Rc::new(Core::Error)
                    } else {
                        self.literal_through(&d.ctx, d.node, &d.lit, ty.clone())
                    }
                }
                _ if !last && self.blocked(&ty) => {
                    self.deferred_literals.push(d);
                    continue;
                }
                _ => {
                    let default = default_of(&d.lit);
                    if self.unify(d.ctx.lvl, ty.clone(), Rc::new(Value::LitTy(default))) {
                        Rc::new(Core::Lit(d.lit.clone()))
                    } else {
                        let expected = self.quote(d.ctx.lvl, ty);
                        self.error_in(&d.ctx, d.node, TypeErrorKind::Mismatch { expected, actual: Rc::new(Core::LitTy(default)) });
                        Rc::new(Core::Error)
                    }
                }
            };
            let value = self.eval(&d.ctx.env, &core);
            if let MetaEntry::Unsolved(info) = &self.metas[d.meta] {
                let info = info.clone();
                self.set_solved(d.meta, value, info);
            }
            self.chosen.insert(d.meta, (core, d.ctx.lvl));
            progress = true;
        }
        progress
    }
}
