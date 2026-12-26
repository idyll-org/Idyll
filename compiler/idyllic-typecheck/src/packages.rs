//! Packages compiled apart: a package is checked
//! against the *compiled* packages it depends on, never their source, and
//! what checking it makes is a [`CompiledPackage`] of its own, which is what
//! its dependents are checked against, what a build saves to reuse, and what
//! is linked into a program.
//!
//! A compiled package has two halves.
//!
//! **Its interface**, for checking a dependent: what it calls everything it
//! gives (for `use`), the types of its constants, and the
//! *bodies* of its transparent definitions, since a dependent may compute
//! with them in its types (`plus n Z` must be `n` in someone else's package
//! too).  Everything there is closed: where the package's own definitions
//! were variables of its context, they are constants, `Core::Opaque`, whose
//! values a dependent keeps among its globals.
//!
//! **Its code**, for linking: the top-level definitions in the order they
//! are computed, and the recursive ones.  Within a package a definition
//! refers to the ones before it, and to the prelude's, by index, and to every
//! other package's as a constant.  Linking nests every package's definitions
//! in dependency order, so each is computed once, before what depends on it,
//! as a program's modules are initialised in OCaml: and it renumbers each
//! package's variables, and turns its constants for other packages'
//! definitions into the variables they now are.
//!
//! Every package of a build names its own things with uniques from a range
//! of its own (see `idyllic-rename`), so packages linked together never share
//! one.  The prelude is named the same in every package, so its types are
//! the same types everywhere.

use super::core::{Core, Lvl, Note};
use super::handlers::{EffectInfo, OpInfo};
use super::termination::Unfold;
use super::value::Env;
use super::{BinderInfo, Checker, Ctx, CtorInfo, RecDef, TypeCheckResult};
use idyllic_hir as hir;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// A constant a dependent knows of: its type, what it is if it is a
/// transparent definition, and how it unfolds if it is a recursive one that
/// terminates.  All closed.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ImportedConstant {
    pub unique: usize,
    pub name: String,
    pub ty: Rc<Core>,
    pub value: Option<Rc<Core>>,
    /// how many arguments it takes before it can compute, and its case tree
    /// under them
    pub unfold: Option<(usize, Rc<Core>)>,
    /// whether it unfolds only where a `case` waits on it (an instance)
    #[serde(default)]
    pub unfold_on_case: bool,
}

/// What compiling a package makes: see the module docs.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct CompiledPackage {
    pub name: String,
    /// the uniques it named its own things with
    pub uniques: std::ops::Range<usize>,
    /// what its modules give, for its dependents' `use`s
    pub names: hir::PackageNames,
    /// the interface proper
    pub constants: Vec<ImportedConstant>,
    pub ctors: Vec<(usize, CtorInfo)>,
    pub datas: Vec<(usize, Vec<usize>)>,
    /// its codata types' destructors, and the types with them in order
    #[serde(default)]
    pub dtors: Vec<(usize, super::DtorInfo)>,
    #[serde(default)]
    pub codatas: Vec<(usize, Vec<usize>)>,
    pub positive_params: Vec<(usize, Vec<bool>)>,
    pub covariant_params: Vec<(usize, Vec<bool>)>,
    pub seqs: Vec<(usize, (usize, usize))>,
    pub effects: Vec<(usize, EffectInfo)>,
    pub ops: Vec<(usize, OpInfo)>,
    /// its natives, which its code may use
    pub natives: Vec<(usize, super::natives::NativeInfo)>,
    /// its code: where its own definitions start in its context (after the
    /// builtins and the prelude's), then those definitions in order, its
    /// recursive ones, and its trailing expression with its type
    pub base: Lvl,
    pub lets: Vec<(usize, String, Rc<Core>)>,
    pub rec_defs: Vec<RecDef>,
    pub body: Option<(Rc<Core>, Rc<Core>)>,
    /// whether that expression is `main ()`, the package having none of
    /// its own
    pub main: bool,
    /// its names, by unique, with its package's name and their paths in it,
    /// for the symbols a back end names things by
    pub symbols: Vec<(usize, String, String)>,
    /// what its metavariables were solved with, which its code may mention
    pub meta_solutions: Vec<Option<Rc<Core>>>,
    /// its recursive definitions inside others that a type names applied to
    /// what is around them, and to how much (see [`super::around`])
    #[serde(default)]
    pub around: Vec<(usize, usize)>,
    /// the types of those inside others that give types, as functions of
    /// what is around them
    #[serde(default)]
    pub families: Vec<(usize, Rc<Core>)>,
    /// its definitions offered to the search for an auto argument
    #[serde(default)]
    pub hints: Vec<usize>,
    /// its traits' records
    #[serde(default)]
    pub traits: Vec<usize>,
    /// its instances with no parameters, and those of their fields that are
    /// a constant or a primitive (see [`Checker::specialize`])
    #[serde(default)]
    pub instance_fields: Vec<(usize, Vec<Option<Rc<Core>>>)>,
    /// the fixities its own files declare, which hold in the packages that
    /// depend on it (the pipeline's to fill in: they are read before
    /// anything is parsed)
    #[serde(default)]
    pub fixities: Vec<(String, idyllic_ast::Fixity)>,
    /// what C may call (`@export`), each with the name C calls it by and its
    /// type: a library linked with the package has them
    #[serde(default)]
    pub exports: Vec<(usize, String, Rc<Core>)>,
    /// the files its modules embedded with `includeStr`, each with the
    /// digest of what was read (the pipeline's to fill in, from the
    /// renamer's): inputs its sources do not show, which a cache of it
    /// checks before reusing it
    #[serde(default)]
    pub embedded: Vec<(String, u64)>,
}

impl Checker {
    /// Declare what the packages depended on give: each constant with its
    /// type, a transparent one with its value, and everything known about
    /// their data types and effects.
    pub(super) fn import(&mut self, ctx: &Ctx, deps: &[&CompiledPackage]) -> Ctx {
        let mut ctx = ctx.clone();
        let empty = Env::empty();
        // the definitions already in the context (the builtins' and the
        // primitives'), by their names: what an exported right-hand side
        // names them by (the prelude's are as they are entered)
        for (level, b) in ctx.binders.iter().enumerate() {
            if let (Some(key), BinderInfo::Defined) = (b.key, b.info) {
                if !self.globals.contains_key(&key) {
                    let v = ctx.value(self, level);
                    self.globals.insert(key, v);
                }
            }
        }
        for p in deps {
            for c in &p.constants {
                let ty = self.eval(&empty, &c.ty);
                let x = hir::Ident { unique: Some(c.unique), text: c.name.clone() };
                ctx = self.declare_constant(&ctx, &x, ty);
                if let Some(v) = &c.value {
                    let v = self.eval(&empty, v);
                    self.globals.insert(c.unique, v);
                }
                if let Some((arity, body)) = &c.unfold {
                    self.transparent.insert(c.unique, Unfold::closed(*arity, body.clone(), c.unfold_on_case));
                    self.unfoldings += 1;
                }
            }
            self.ctors.extend(p.ctors.iter().cloned());
            self.datas.extend(p.datas.iter().cloned());
            self.dtors.extend(p.dtors.iter().cloned());
            self.codatas.extend(p.codatas.iter().cloned());
            self.positive_params.extend(p.positive_params.iter().cloned());
            self.covariant_params.extend(p.covariant_params.iter().cloned());
            self.seqs.extend(p.seqs.iter().cloned());
            self.effects.extend(p.effects.iter().cloned());
            self.ops.extend(p.ops.iter().cloned());
            self.natives.extend(p.natives.iter().cloned());
            self.around.extend(p.around.iter().copied());
            for (u, family) in &p.families {
                let family = self.eval(&empty, family);
                self.families.insert(*u, family);
            }
        }
        self.recursions = Rc::new(deps.iter().map(|p| super::judging::Recursions::of(p, &ctx)).collect());
        ctx
    }

    /// Close a term quoted in the top-level context `ctx`: a variable for a
    /// top-level definition becomes the constant it is to everyone else.
    fn close(&self, ctx: &Ctx, core: &Rc<Core>) -> Rc<Core> {
        self.close_at(ctx, ctx.lvl, ctx.lvl, core)
    }

    /// The same, for a term quoted at level `at`, where only the levels
    /// below `limit` are top-level definitions.
    pub(super) fn close_at(&self, ctx: &Ctx, at: Lvl, limit: Lvl, core: &Rc<Core>) -> Rc<Core> {
        core.rewrite(0, &|c, d| match c {
            Core::Var(i, n) if *i >= d && i - d < at => {
                let level = at - 1 - (i - d);
                if level >= limit {
                    return None;
                }
                let unique = ctx.binders.get(level)?.key?;
                Some(Rc::new(Core::Opaque(unique, n.clone())))
            }
            _ => None,
        })
    }

    /// The type of a constant, closed.
    fn constant_type(&self, ctx: &Ctx, unique: usize) -> Option<Rc<Core>> {
        let ty = self.constants.get(&unique)?.clone();
        Some(self.close(ctx, &self.quote(ctx.lvl, ty)))
    }

    /// What compiling the module made, as a package: see the module docs.
    /// `ctx` is the top-level context once every definition is checked;
    /// `lets` are the definitions' re-bindings, one per group.
    pub(super) fn compile_package(
        &self,
        m: &hir::Module,
        ctx: &Ctx,
        lets: &[super::elab::LetWrap],
        body: Option<(Rc<Core>, Rc<Core>)>,
        rec_defs: &[RecDef],
        meta_solutions: Vec<Option<Rc<Core>>>,
    ) -> CompiledPackage {
        // its own: named from its own range of uniques (not the builtins',
        // the prelude's or another package's)
        let own = |u: &Option<usize>| u.is_some_and(|u| (m.uniques.0..m.uniques.1).contains(&u));
        let mut constants = Vec::new();
        // a constant with no slot: a data type, a constructor, an effect, an
        // operation or a recursive definition
        let constant = |this: &Self, x: &hir::Ident| -> Option<ImportedConstant> {
            let unique = x.unique?;
            let ty = this.constant_type(ctx, unique)?;
            let unfold = this.transparent.get(&unique).map(|u| u.export(this, ctx, &meta_solutions));
            let unfold_on_case = this.transparent.get(&unique).is_some_and(|u| u.on_case);
            Some(ImportedConstant { unique, name: x.text.clone(), ty, value: None, unfold, unfold_on_case })
        };
        for d in m.datas.iter().filter(|d| own(&d.name.unique)) {
            constants.extend(constant(self, &d.name));
            constants.extend(d.ctors.iter().filter_map(|c| constant(self, &c.name)));
        }
        for e in m.effects.iter().filter(|e| own(&e.name.unique)) {
            constants.extend(constant(self, &e.name));
            constants.extend(e.ops.iter().filter_map(|op| constant(self, &op.name)));
        }
        for n in m.natives.iter().filter(|n| own(&n.name.unique)) {
            constants.extend(constant(self, &n.name));
        }
        // the definitions: a non-recursive one has a slot, and a value the
        // types may see unless computing it has effects; a recursive one is a
        // constant already
        let mut code = Vec::new();
        let mut base = None;
        for (group, wrap) in m.groups.iter().zip(lets) {
            let binds = group.binds();
            if !binds.iter().any(|b| own(&b.name.unique)) {
                continue;
            }
            for b in binds {
                let Some(unique) = b.name.unique else { continue };
                match ctx.names.get(&unique) {
                    Some(super::Entry::Local(level)) => {
                        base.get_or_insert(*level);
                        let ty = self.close(ctx, &self.quote(ctx.lvl, ctx.slot_ty(*level).clone()));
                        // its right-hand side, as it was written (closed over
                        // the definitions before it, by their names): not what
                        // it computes to, which takes in all it uses, and can
                        // be many times the size (a parser of combinators)
                        let written = match (group, wrap) {
                            (hir::BindGroup::NonRec(_), Some((_, rhs))) => {
                                Some(self.close_at(ctx, *level, *level, &rhs.zonked(&meta_solutions)))
                            }
                            _ => None,
                        };
                        let value = (ctx.binders[*level].info == BinderInfo::Defined)
                            .then(|| written.unwrap_or_else(|| self.close(ctx, &self.quote(ctx.lvl, ctx.value(self, *level)))));
                        constants.push(ImportedConstant { unique, name: b.name.text.clone(), ty, value, unfold: None, unfold_on_case: false });
                    }
                    _ => constants.extend(constant(self, &b.name)),
                }
            }
            if let (hir::BindGroup::NonRec(b), Some((name, rhs))) = (group, wrap) {
                code.extend(b.name.unique.map(|u| (u, name.clone(), self.without_around(rhs))));
            }
        }
        let first_own = ctx.binders.iter().position(|b| own(&b.key));
        let base = base.or(first_own).unwrap_or(ctx.lvl);
        let pick = |set: &HashSet<usize>, u: &usize| set.contains(u);
        let own_set: HashSet<usize> = (m.uniques.0..self.next_unique).collect();
        CompiledPackage {
            name: m.package.clone(),
            uniques: m.uniques.0..self.next_unique,
            names: m.names.clone(),
            constants,
            ctors: self.ctors.iter().filter(|(u, _)| pick(&own_set, u)).map(|(u, c)| (*u, c.clone())).collect(),
            datas: self.datas.iter().filter(|(u, _)| pick(&own_set, u)).map(|(u, c)| (*u, c.clone())).collect(),
            dtors: self.dtors.iter().filter(|(u, _)| pick(&own_set, u)).map(|(u, d)| (*u, d.clone())).collect(),
            codatas: self.codatas.iter().filter(|(u, _)| pick(&own_set, u)).map(|(u, d)| (*u, d.clone())).collect(),
            positive_params: self.positive_params.iter().filter(|(u, _)| pick(&own_set, u)).map(|(u, p)| (*u, p.clone())).collect(),
            covariant_params: self.covariant_params.iter().filter(|(u, _)| pick(&own_set, u)).map(|(u, p)| (*u, p.clone())).collect(),
            seqs: self.seqs.iter().filter(|(u, _)| pick(&own_set, u)).map(|(u, s)| (*u, *s)).collect(),
            effects: self.effects.iter().filter(|(u, _)| pick(&own_set, u)).map(|(u, e)| (*u, e.clone())).collect(),
            ops: self.ops.iter().filter(|(u, _)| pick(&own_set, u)).map(|(u, o)| (*u, o.clone())).collect(),
            natives: self.natives.iter().filter(|(u, _)| pick(&own_set, u)).map(|(u, n)| (*u, *n)).collect(),
            base,
            lets: code,
            // (its code as it runs; what the types see of it says what is
            // around a definition inside another)
            rec_defs: rec_defs
                .iter()
                .filter(|d| own_set.contains(&d.unique))
                .map(|d| {
                    // (a top-level one's type is its constant's)
                    let ty = self.constants.get(&d.unique).filter(|_| d.local);
                    let ty = ty.map(|ty| self.close_at(ctx, d.lvl, d.from, &self.quote(d.lvl, ty.clone())));
                    let ty = ty.map(|ty| self.without_around(&ty));
                    RecDef { ty, core: self.without_around(&d.core), ..d.clone() }
                })
                .collect(),
            body: body.map(|(core, ty)| (self.without_around(&core), self.without_around(&ty))),
            main: false,
            symbols: Vec::new(),
            meta_solutions: meta_solutions.iter().map(|c| c.as_ref().map(|c| self.without_around(c))).collect(),
            around: {
                let mut around: Vec<(usize, usize)> = self.around.iter().filter(|(u, _)| own_set.contains(u)).map(|(u, n)| (*u, *n)).collect();
                around.sort_unstable();
                around
            },
            families: {
                let inner = rec_defs.iter().filter(|d| d.local && own_set.contains(&d.unique));
                inner.filter_map(|d| Some((d.unique, self.family(ctx, d.unique)?))).collect()
            },
            hints: {
                let mut hints: Vec<usize> = self.hints.iter().copied().filter(|u| own_set.contains(u)).collect();
                hints.sort_unstable();
                hints
            },
            traits: m.datas.iter().filter(|d| d.is_trait).filter_map(|d| d.name.unique).filter(|u| own_set.contains(u)).collect(),
            instance_fields: {
                let mut fields: Vec<(usize, Vec<Option<Rc<Core>>>)> =
                    self.instance_fields.iter().filter(|(u, _)| own_set.contains(u)).map(|(u, f)| (*u, f.clone())).collect();
                fields.sort_by_key(|(u, _)| *u);
                fields
            },
            fixities: Vec::new(),
            exports: Vec::new(),
            embedded: Vec::new(),
        }
    }
}

/// Whether the program refers to anything `dep` declares: a definition, a
/// constructor (built, or matched on), an operation. What it computes, that
/// is: through what its metavariables were solved with (an implicit
/// argument used at run time may be one), and not into what is erased.
pub fn uses(root: &TypeCheckResult, dep: &CompiledPackage) -> bool {
    fn mentions(c: &Core, range: &std::ops::Range<usize>, solutions: &[Option<Rc<Core>>]) -> bool {
        let go = |c: &Core| mentions(c, range, solutions);
        match c {
            Core::Opaque(u, _) => range.contains(u),
            Core::Meta(m) => solutions.get(*m).cloned().flatten().is_some_and(|s| go(&s)),
            Core::Runtime(Note::Erased, _) => false,
            Core::Pi { grade, in_type, dom, cod, .. } => go(grade) || go(in_type) || go(dom) || go(cod),
            Core::Lam(_, b) | Core::BoxIntro(b) | Core::Unbox(b) | Core::Runtime(_, b) => go(b),
            Core::Proj(b, d, _) => range.contains(d) || go(b),
            Core::Cocase(ms) => ms.iter().any(|m| range.contains(&m.dtor) || go(&m.body)),
            Core::Let(_, a, b)
            | Core::App(a, b)
            | Core::BoxTy(a, b)
            | Core::GradeAdd(a, b)
            | Core::GradeMul(a, b)
            | Core::GradeRange(a, b)
            | Core::Comp(a, b) => go(a) || go(b),
            Core::Case(s, alts) => {
                go(s) || alts.iter().any(|a| matches!(a.head, super::core::Head::Con(u) if range.contains(&u)) || go(&a.body))
            }
            Core::Handle(b, r, ops) => go(b) || go(r) || ops.iter().any(|op| range.contains(&op.op) || go(&op.body)),
            Core::Row(labels, tails) => labels.iter().chain(tails).any(|x| go(x)),
            _ => false,
        }
    }
    let (range, solutions) = (&dep.uniques, &root.meta_solutions);
    // (what C may call is used, though the program, a library's, is `()`:
    // the definitions its exports are, and what those call, in any part of
    // the package)
    // (and what any module of the package computes: one checked a part at
    // a time has only its root's part as its program, and the rest in the
    // package it was compiled to, merged)
    root.program.as_ref().is_some_and(|p| mentions(p, range, solutions))
        || root.rec_defs.iter().any(|d| mentions(&d.core, range, solutions))
        || root.compiled.as_ref().is_some_and(|cp| {
            cp.rec_defs.iter().any(|d| mentions(&d.core, range, &cp.meta_solutions))
                || cp.lets.iter().any(|(_, _, c)| mentions(c, range, &cp.meta_solutions))
        })
}

/// A program put together from a root package (checked, with its own code
/// and the prelude's) and the compiled packages it depends on, directly or
/// not, in an order where each comes after those it depends on.  Replaces
/// the root's program, recursive definitions and tables with the whole
/// program's; its metavariables are solved away.
pub fn link(root: &mut TypeCheckResult, deps: &[&CompiledPackage]) {
    let Some(own) = root.compiled.clone() else { return };
    let base = own.base;
    // each package's definitions get the slots after those before it
    let mut slots: HashMap<usize, Lvl> = HashMap::new();
    let mut offsets = Vec::new();
    let mut next = base;
    for p in deps.iter().copied().chain(std::iter::once(&own)) {
        offsets.push(next);
        for (u, _, _) in &p.lets {
            slots.insert(*u, next);
            next += 1;
        }
    }
    let relocate = |p: &CompiledPackage, offset: Lvl, at: Lvl, core: &Rc<Core>| -> Rc<Core> {
        let moved = |l: Lvl| if l < p.base { l } else { l - p.base + offset };
        let placed = moved(at);
        zonk(p, core).rewrite(0, &|c, d| match c {
            Core::Var(i, n) if *i >= d => {
                let level = at - 1 - (i - d);
                Some(Rc::new(Core::Var(placed + d - 1 - moved(level), n.clone())))
            }
            Core::Opaque(u, n) => slots.get(u).map(|&s| Rc::new(Core::Var(placed + d - 1 - s, n.clone()))),
            _ => None,
        })
    };
    let mut lets: Vec<(String, Rc<Core>)> = Vec::new();
    let packages: Vec<&CompiledPackage> = deps.iter().copied().chain(std::iter::once(&own)).collect();
    // the prelude's recursive definitions, which are the same in every
    // package and no package's own: the root's, as its prelude `let`s are
    let mut rec_defs: Vec<RecDef> =
        root.rec_defs.iter().filter(|d| !packages.iter().any(|p| p.uniques.contains(&d.unique))).cloned().collect();
    for (p, &offset) in packages.iter().zip(&offsets) {
        for (k, (_, name, rhs)) in p.lets.iter().enumerate() {
            lets.push((name.clone(), relocate(p, offset, p.base + k, rhs)));
        }
        for d in &p.rec_defs {
            let lvl = if d.lvl < p.base { d.lvl } else { d.lvl - p.base + offset };
            rec_defs.push(RecDef { lvl, core: relocate(p, offset, d.lvl, &d.core), ..d.clone() });
        }
    }
    let Some((body, ty)) = &own.body else { return };
    let at = own.base + own.lets.len();
    let body = relocate(&own, *offsets.last().expect("the root"), at, body);
    // the prelude's own definitions, outermost: they are the same in every
    // package, and the root's are taken
    let prelude_lets = root.prelude_lets.clone();
    let program = prelude_lets
        .into_iter()
        .chain(lets)
        .rev()
        .fold(body, |acc, (name, rhs)| Rc::new(Core::Let(name, rhs, acc)));
    // (the root's own are among its tables already, unless it is linked
    // from its compiled package alone)
    for p in deps.iter().copied().chain(std::iter::once(&own)) {
        root.ctors.extend(p.ctors.iter().cloned());
        root.dtors.extend(p.dtors.iter().cloned());
        root.ops.extend(p.ops.iter().cloned());
        root.type_constructors.extend(p.datas.iter().map(|(u, _)| *u));
        root.type_constructors.extend(p.codatas.iter().map(|(u, _)| *u));
        root.natives.extend(p.natives.iter().cloned());
        root.type_constructors.extend(p.natives.iter().filter(|(_, n)| n.native.is_type()).map(|(u, _)| *u));
    }
    root.program = Some(program);
    root.rec_defs = rec_defs;
    // and the root's own constants, which its checker has not seen when it
    // is linked from its compiled package alone: without them, what its
    // recursive definitions answer has no type to lower by
    let mut known: Vec<&CompiledPackage> = deps.to_vec();
    if own.constants.iter().any(|c| c.value.is_none() && !root.typer.knows(c.unique)) {
        known.push(&own);
    }
    root.typer.import(&known);
    // a recursive definition inside another has a type that may mention
    // the variables of the one it is in, which have moved as its body's have
    for (p, &offset) in packages.iter().zip(&offsets) {
        for d in &p.rec_defs {
            let Some(ty) = &d.ty else { continue };
            root.typer.declare_local(d.unique, d.lvl, &zonk(p, ty), |l| if l < p.base { l } else { l - p.base + offset });
        }
    }
    // the top-level `let`s: the prelude's, then each package's in order
    let prelude = root.prelude_lets.len();
    root.toplevel = root.toplevel.iter().take(prelude).copied().chain(packages.iter().flat_map(|p| p.lets.iter().map(|(u, ..)| *u))).collect();
    // (a package's definition has a value exactly when computing it has no
    // effects)
    root.pure.extend(packages.iter().flat_map(|p| p.constants.iter().filter(|c| c.value.is_some()).map(|c| c.unique)));
    for p in deps.iter().copied().chain(std::iter::once(&own)) {
        root.symbols.extend(p.symbols.iter().map(|(u, pkg, path)| (*u, (pkg.clone(), path.clone()))));
    }
    root.body_type = Some(zonk(&own, ty));
    root.meta_solutions = Vec::new();
    root.ran_main = own.main;
    // what C may call: the root's own, and every package's it is linked
    // with, as a program checked whole has them, kept whether it uses them
    // or not
    root.exports = own.exports.iter().chain(deps.iter().flat_map(|p| p.exports.iter())).cloned().collect();
    root.roots.extend(root.exports.iter().map(|(u, _, _)| *u));
}

/// A package compiled a part at a time (see `idyllic::parts`), as one
/// package: what its dependents import and what a program is linked from.
/// Each part's code is moved to the slots after those of the parts before
/// it, and its metavariables, numbered by its own checker, are solved
/// away. The root's part, whose body is the package's, is the last.
pub fn merge(parts: Vec<CompiledPackage>) -> CompiledPackage {
    let mut parts = parts.into_iter();
    let Some(first) = parts.next() else { panic!("a package has a part") };
    let mut out = solved(first);
    for p in parts {
        let offset = out.base + out.lets.len();
        let moved = |l: Lvl| if l < p.base { l } else { l - p.base + offset };
        let relocate = |at: Lvl, core: &Rc<Core>| -> Rc<Core> {
            let placed = moved(at);
            zonk(&p, core).rewrite(0, &|c, d| match c {
                Core::Var(i, n) if *i >= d => {
                    let level = at - 1 - (i - d);
                    Some(Rc::new(Core::Var(placed + d - 1 - moved(level), n.clone())))
                }
                _ => None,
            })
        };
        let lets: Vec<_> = p.lets.iter().enumerate().map(|(k, (u, name, rhs))| (*u, name.clone(), relocate(p.base + k, rhs))).collect();
        let rec_defs: Vec<_> = p.rec_defs.iter().map(|d| RecDef {
            lvl: moved(d.lvl),
            core: relocate(d.lvl, &d.core),
            from: moved(d.from),
            ty: d.ty.as_ref().map(|ty| relocate(d.lvl, ty)),
            ..d.clone()
        }).collect();
        let body = p.body.as_ref().map(|(b, ty)| (relocate(p.base + p.lets.len(), b), zonk(&p, ty)));
        let instance_fields: Vec<_> =
            p.instance_fields.iter().map(|(u, fs)| (*u, fs.iter().map(|f| f.as_ref().map(|c| zonk(&p, c))).collect())).collect();
        // Every field is named, with no `..`, so that one added to either
        // struct can't be left out of the merge unnoticed.
        let CompiledPackage {
            name: _, // the first part's
            base: _, // the first part's: the later parts' code is moved after it
            meta_solutions: _, // solved away
            lets: _, // relocated above
            rec_defs: _, // relocated above
            body: _, // relocated above
            instance_fields: _, // zonked above
            around,
            families,
            uniques,
            names,
            constants,
            ctors,
            datas,
            dtors,
            codatas: codata_types,
            positive_params,
            covariant_params,
            seqs,
            effects,
            ops,
            natives,
            main,
            symbols,
            hints,
            traits,
            fixities,
            exports,
            embedded,
        } = &p;
        let hir::PackageNames { modules, exports: name_exports, types, effect_ops, fields, defaults, supers, methods, match_patterns, codatas, derives } = names;
        out.names.modules.extend(modules.iter().cloned());
        out.names.exports.extend(name_exports.iter().cloned());
        out.exports.extend(exports.iter().cloned());
        out.names.types.extend(types.iter().cloned());
        out.names.effect_ops.extend(effect_ops.iter().cloned());
        out.names.fields.extend(fields.iter().cloned());
        out.names.defaults.extend(defaults.iter().cloned());
        out.names.supers.extend(supers.iter().cloned());
        out.names.methods.extend(methods.iter().cloned());
        out.names.match_patterns.extend(match_patterns.iter().copied());
        out.names.codatas.extend(codatas.iter().copied());
        out.names.derives.extend(derives.iter().cloned());
        out.uniques = out.uniques.start.min(uniques.start)..out.uniques.end.max(uniques.end);
        out.constants.extend(constants.iter().cloned());
        out.ctors.extend(ctors.iter().cloned());
        out.datas.extend(datas.iter().cloned());
        out.dtors.extend(dtors.iter().cloned());
        out.codatas.extend(codata_types.iter().cloned());
        out.positive_params.extend(positive_params.iter().cloned());
        out.covariant_params.extend(covariant_params.iter().cloned());
        out.seqs.extend(seqs.iter().cloned());
        out.effects.extend(effects.iter().cloned());
        out.ops.extend(ops.iter().cloned());
        out.natives.extend(natives.iter().cloned());
        out.around.extend(around.iter().copied());
        out.families.extend(families.iter().cloned());
        out.lets.extend(lets);
        out.rec_defs.extend(rec_defs);
        out.body = body;
        out.main = *main;
        out.symbols.extend(symbols.iter().cloned());
        out.hints.extend(hints.iter().copied());
        out.traits.extend(traits.iter().copied());
        out.instance_fields.extend(instance_fields);
        out.fixities.extend(fixities.iter().cloned());
        out.embedded.extend(embedded.iter().cloned());
    }
    out.symbols.sort();
    out
}

/// A package with its metavariables solved away, in its code and in its
/// instances' fields.
fn solved(mut p: CompiledPackage) -> CompiledPackage {
    p.lets = p.lets.iter().map(|(u, n, rhs)| (*u, n.clone(), zonk(&p, rhs))).collect();
    p.rec_defs = p.rec_defs.iter().map(|d| RecDef { core: zonk(&p, &d.core), ty: d.ty.as_ref().map(|ty| zonk(&p, ty)), ..d.clone() }).collect();
    p.body = p.body.as_ref().map(|(b, ty)| (zonk(&p, b), zonk(&p, ty)));
    p.instance_fields = p.instance_fields.iter().map(|(u, fs)| (*u, fs.iter().map(|f| f.as_ref().map(|c| zonk(&p, c))).collect())).collect();
    p.meta_solutions = Vec::new();
    p
}

/// A term with every metavariable in it replaced by its solution (see
/// [`Core::zonked`]).
fn zonk(p: &CompiledPackage, core: &Rc<Core>) -> Rc<Core> {
    core.zonked(&p.meta_solutions)
}
