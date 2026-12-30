//! Closing a declaration: an unknown does not outlive the declaration it
//! arose in.
//!
//! What checking a declaration leaves open (a metavariable, a search, a
//! number, a question unification could not answer) is settled or reported
//! at its end, before anything after it is checked: for a definition, once
//! its body is (with the others of its recursive group, and everything
//! local to them); for what has nothing but a type, a constructor, an
//! operation, a native or a data type's kind, once the type is. So what a
//! later declaration says never changes what an earlier one means, and
//! everything in scope is known ([`Checker::close_definition`],
//! [`Checker::close_type`]).
//!
//! Why: much of what is checked about a declaration is a judgement on it as
//! it is, made once. A data type with an unknown in a field is strictly
//! positive whatever the unknown is, until something after it finds it to
//! be the type itself to the left of an arrow; a function that does not
//! call itself but for what an unknown in it is found to be ends, until
//! then. Either is a proof of anything. So what judges a declaration does it
//! once it is closed: strict positivity and the size of fields, whether a
//! recursion ends, and what looked at a type that was not known yet, the
//! universe and the row a solution is in ([`Checker::check_solutions`]) and
//! whether a value used twice is linear ([`Checker::check_undecided`]).
//! Whether equations cover every case is as it was found: a case is
//! dismissed only where two constructors differ, and nothing found of what
//! is in them makes them the same.

use super::core::{Core, Lvl};
use super::termination::Counted;
use super::value::{vvar, VTy, Value};
use super::{Checker, Ctx, MetaEntry, MetaOrigin, TypeErrorKind};
use idyllic_hir::NodeId;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// A member of a recursive group inside another definition: what is said of
/// it if it is not seen to end, which is asked again once the definition it
/// is in is closed.
#[derive(Clone)]
pub(super) struct Nested {
    pub unique: usize,
    pub name: String,
    pub node: NodeId,
    /// the context its group was defined in, and its group's members
    pub ctx: Ctx,
    pub group: Rc<Vec<(usize, Rc<Core>)>>,
    pub ty: VTy,
    /// whether its group has been judged, having nothing unknown in it
    pub judged: bool,
}

/// A member of a recursive group at the top level: its unique, its name, where
/// it is and its type.
pub(super) type Member = (usize, String, NodeId, VTy);

impl Checker {
    /// The end of a top-level definition: what it left open settled, as far
    /// as anything says what it is.
    pub(super) fn settle_definition(&mut self) {
        // what was put off, found; a number nothing said the type of, read
        // at its default; a grade being worked out, at `[]`
        self.settle_deferred();
        self.settle_rest(&HashSet::new());
        self.retry_postponed(false);
        self.report_holes();
        self.report_goals();
        self.retry_postponed(true);
        self.close_opened();
        self.close_rows();
    }

    /// The same, and the rest reported; and then the definition is judged,
    /// before anything after it has it in scope. `top` is its recursive
    /// group, if it is in one, in `ctx`: whether that is seen to end, as far
    /// as what is inside it is concerned.
    /// `views` are those of its instances that have a part left out (see
    /// [`Checker::without_div_parts`]), without it.
    pub(super) fn close_definition(&mut self, ctx: &Ctx, top: &[Member], views: &[(usize, Rc<Core>)]) -> bool {
        self.settle_definition();
        self.report_unsolved_metas();
        self.judge_closed(ctx, top, views)
    }

    /// The end of a type in `ctx` that nothing follows, a signature's (which
    /// may bind what it leaves out, if `binds`) or a field's or a kind: the
    /// same, what is left out being said of the type.
    pub(super) fn close_type(&mut self, ctx: &Ctx, binds: bool) {
        self.settle_deferred();
        self.settle_rest(&HashSet::new());
        self.retry_postponed(false);
        self.report_goals();
        self.retry_postponed(true);
        self.close_opened();
        self.close_rows();
        let open: Vec<_> = (self.closed..self.metas.len()).filter(|&m| matches!(self.metas[m], MetaEntry::Unsolved(_))).collect();
        self.report_unsaid(open, binds);
        // (a `_` something in it filled in)
        self.report_holes();
        self.judge_closed(ctx, &[], &[]);
    }

    /// A type just closed, `core`, with what was found of it in its place:
    /// `value` read back, if there was anything to find.
    pub(super) fn known_core(&self, lvl: Lvl, core: Rc<Core>, value: &VTy) -> Rc<Core> {
        if super::elab::unknown_in(&core) { self.quote(lvl, value.clone()) } else { core }
    }

    /// What every declaration comes to, once what it left open is settled:
    /// what was decided of something not known then, decided again; and then
    /// nothing is unknown, and what is defined inside it is judged.
    fn judge_closed(&mut self, ctx: &Ctx, top: &[Member], views: &[(usize, Rc<Core>)]) -> bool {
        self.check_solutions();
        self.check_linear_wants();
        self.check_row_wants();
        self.given_before.clear();
        self.check_undecided();
        self.closed = self.metas.len();
        if let Some(what) = self.still_open() {
            debug_assert!(false, "{what} outlived its declaration");
            self.error(NodeId(0), TypeErrorKind::Outlived(what));
        }
        self.judge_nested(ctx, top, views)
    }

    /// Something left open in what has been closed, if anything is: nothing
    /// ever should be.
    pub(super) fn still_open(&self) -> Option<String> {
        let mut from = self.settled.get().min(self.closed);
        while from < self.closed && matches!(self.metas[from], MetaEntry::Solved(..)) {
            from += 1;
        }
        self.settled.set(from);
        let unsolved = self.metas.range(from..self.closed).find_map(|e| match e {
            MetaEntry::Unsolved(info) => Some(match &info.origin {
                MetaOrigin::Hole => "a `_`".to_string(),
                MetaOrigin::Inferred(desc) => desc.clone(),
            }),
            MetaEntry::Solved(..) => None,
        });
        unsolved.or_else(|| {
            let waiting = [
                ("a question", self.postponed.len()),
                ("an overloaded name", self.deferred.len()),
                ("a search", self.deferred_autos.len()),
                ("a number", self.deferred_literals.len()),
                ("a grade", self.inferred.len()),
            ];
            waiting.into_iter().find(|(_, n)| *n > 0).map(|(what, _)| what.to_string())
        })
    }

    /// What each metavariable since the last declaration was solved with,
    /// held to the universe and the kind of row it was to be in: one solved
    /// with another still to be found was as large as that turned out.
    fn check_solutions(&mut self) {
        for m in self.closed..self.metas.len() {
            let MetaEntry::Solved(value, info) = &self.metas[m] else { continue };
            // a type is what a value has, and a computation is no value: a
            // variable for one is never `Int ! Abort`, as what uses it would
            // say nothing of what it does
            let (mut at, mut what) = (0, self.force(value.clone()));
            while let Value::Lam(_, body) = &*what {
                what = self.force(self.apply(body, vvar(at, "_")));
                at += 1;
            }
            if let Value::Comp(_, row) = &*what {
                if !self.row_is_empty(row) && !self.row_has_error(row) {
                    let node = info.node;
                    let effects = self.quote(at, self.shown_row(row.clone()));
                    self.error(node, TypeErrorKind::EffectNotAllowed { effects, allowed: Rc::new(Core::Row(Vec::new(), Vec::new())) });
                    continue;
                }
            }
            if info.ty.is_none() {
                continue;
            }
            if let Some(kind) = self.universe_violation(info, value).or_else(|| self.row_kind_violation(info, value)) {
                let node = info.node;
                self.error(node, kind);
            }
        }
    }

    /// What is defined inside a declaration that is now closed: each
    /// recursive group in it judged, if something in it was unknown when it
    /// was checked; and then every recursion that goes through more than one
    /// group, as `f` does calling a local `h` that calls `f`, which neither's
    /// own calls show. `top` is the declaration's own group, if it is a
    /// recursive one, in `ctx`. Whether none of the second goes through that
    /// and may not end.
    ///
    /// A type has terms in it, and so may have any of this, as a definition
    /// does: a constructor's, an operation's, a native's.
    fn judge_nested(&mut self, ctx: &Ctx, top: &[Member], views: &[(usize, Rc<Core>)]) -> bool {
        let nested = std::mem::take(&mut self.nested);
        let mark = std::mem::replace(&mut self.rec_closed, self.rec_defs.len());
        if nested.is_empty() {
            return true;
        }
        let mut failed: HashSet<usize> = HashSet::new();
        for n in nested.iter().filter(|n| !n.judged) {
            if failed.contains(&n.unique) || self.terminating.contains(&n.unique) {
                continue;
            }
            let ended = self.ends(&n.ctx, &n.group);
            if !ended.ends {
                failed.extend(n.group.iter().map(|(u, _)| *u));
                self.may_not_end(n.ctx.lvl, (n.unique, &n.name, n.node), &n.ty, &n.group, ended.counted);
            }
        }
        let all: Vec<(usize, Lvl, &VTy)> = (nested.iter().map(|n| (n.unique, n.ctx.lvl, &n.ty)))
            .chain(top.iter().map(|(u, _, _, ty)| (*u, ctx.lvl, ty)))
            .collect();
        let arity = |s: &Self, u: usize| s.rec_defs[mark..].iter().find(|d| d.unique == u).map_or(0, |d| super::termination::arity(&d.core));
        // (nothing is said of one that says it may not end, or that is
        // vouched for; with nothing to be said of any, none is looked at)
        if all.iter().all(|(u, lvl, ty)| self.terminating.contains(u) || self.declares_div(*lvl, (*ty).clone(), arity(self, *u))) {
            for n in nested.iter().filter(|n| !self.terminating.contains(&n.unique)) {
                self.transparent.remove(&n.unique);
                self.unfoldings += 1;
            }
            return top.iter().all(|(u, ..)| self.terminating.contains(u));
        }
        // each definition as a function of everything around it, closed but
        // for what is at the top level, and so every call of it given that
        let base = ctx.lvl;
        let at: HashMap<usize, Lvl> = nested.iter().map(|n| (n.unique, n.ctx.lvl)).collect();
        let seen = |d: &super::RecDef| views.iter().find(|(u, _)| *u == d.unique).map_or(&d.core, |(_, v)| v).clone();
        let defs: Vec<(usize, Lvl, Rc<Core>)> = self.rec_defs[mark..].iter().map(|d| (d.unique, d.lvl, seen(d))).collect();
        let lifted: Vec<(usize, Rc<Core>)> = defs
            .iter()
            .map(|(u, lvl, core)| {
                let given = self.without_around_of(&self.zonk(core), &|v| at.contains_key(&v)).transform(0, &|c, d| {
                    let Core::Opaque(v, _) = &**c else { return None };
                    let around = *at.get(v)?;
                    Some((base..around).fold(c.clone(), |f, l| Rc::new(Core::App(f, Rc::new(Core::Var(lvl + d - l - 1, "_".into()))))))
                });
                (*u, (base..*lvl).fold(given, |body, _| Rc::new(Core::Lam("_".into(), body))))
            })
            .collect();
        // the groups calls go round, of definitions in more than one
        let home = |u: usize| nested.iter().find(|n| n.unique == u).map_or(usize::MAX, |n| n.group[0].0);
        // (none of them unfolding, which would hide a call)
        let unfolding: Vec<(usize, super::termination::Unfold)> =
            lifted.iter().filter_map(|(u, _)| Some((*u, self.transparent.remove(u)?))).collect();
        self.unfoldings += 1;
        // (what one is given it may call: a function around it, say, which is
        // given it as everything around it is)
        let place: HashMap<usize, usize> = lifted.iter().enumerate().map(|(i, (u, _))| (*u, i)).collect();
        // (each part once, as the bodies share theirs: see `quote_shared`)
        let named = |c: &Rc<Core>| -> Vec<usize> {
            let mut found = Vec::new();
            c.each_node(&mut |c| {
                if let Core::Opaque(u, _) = &**c {
                    found.extend(place.get(u).copied());
                }
            });
            found
        };
        let mut calls = vec![Vec::new(); lifted.len()];
        // (with what is shared kept so, and no data of literals computed:
        // see `Checker::judging`)
        let judged = |group: &[(usize, Rc<Core>)]| super::judging::Group::of(ctx, group, &lifted);
        let bodies: Vec<Rc<Core>> = self.judging(judged(&lifted), || {
            self.sharing(|| self.consing(|| lifted.iter().map(|(_, core)| self.quote(base, self.eval(&ctx.env, core))).collect()))
        });
        for (i, body) in bodies.iter().enumerate() {
            calls[i].extend(named(body));
            body.each_node(&mut |c| {
                if let Core::App(_, given) = &**c {
                    if let Core::Opaque(u, _) = &**super::elab::head_of(c) {
                        if let Some(&to) = place.get(u) {
                            calls[to].extend(named(given));
                        }
                    }
                }
            });
        }
        // (what is vouched for ends, whatever it calls, and vouches for
        // nothing it goes round with)
        let vouched: Vec<bool> = lifted.iter().map(|(u, _)| self.terminating.contains(u)).collect();
        for (i, of) in calls.iter_mut().enumerate() {
            of.retain(|&to| !vouched[i] && !vouched[to]);
        }
        let mut opaque: HashSet<usize> = HashSet::new();
        for round in super::positivity::strongly_connected(&calls) {
            let members: Vec<usize> = round.iter().map(|&i| lifted[i].0).collect();
            let across = members.iter().any(|u| home(*u) != home(members[0]));
            if !across || members.iter().any(|u| failed.contains(u)) {
                continue;
            }
            let silent = members.iter().all(|u| {
                all.iter().find(|(v, ..)| v == u).is_some_and(|(_, lvl, ty)| self.declares_div(*lvl, (*ty).clone(), arity(self, *u)))
            });
            let counted = if silent {
                Counted::No
            } else {
                let group: Vec<(usize, &Rc<Core>, usize)> =
                    round.iter().map(|&i| (lifted[i].0, &bodies[i], super::termination::arity(&lifted[i].1))).collect();
                let nats: Vec<Vec<Option<usize>>> = round.iter().map(|&i| self.nat_params(&lifted[i].1)).collect();
                let ended = self.all_end(base, &group, &nats);
                if ended.ends {
                    continue;
                }
                let members: Vec<(usize, Rc<Core>)> = round.iter().map(|&i| lifted[i].clone()).collect();
                if self.follow(ctx, judged(&members), &lifted) {
                    continue;
                }
                // (what counts may be under a test in another of them)
                match ended.counted {
                    Counted::No | Counted::Observed | Counted::NatDown => ended.counted,
                    _ => Counted::Apart,
                }
            };
            opaque.extend(&members);
            for u in members.iter().filter(|_| !silent) {
                let own: Vec<(usize, Rc<Core>)> = self.rec_defs[mark..].iter().filter(|d| d.unique == *u).map(|d| (*u, d.core.clone())).collect();
                if let Some(n) = nested.iter().find(|n| n.unique == *u) {
                    self.may_not_end(n.ctx.lvl, (*u, &n.name, n.node), &n.ty, &own, counted);
                } else if let Some((_, name, node, ty)) = top.iter().find(|(v, ..)| v == u) {
                    self.may_not_end(base, (*u, name, *node), ty, &own, counted);
                }
            }
        }
        // what goes round without being seen to end is never unfolded
        self.transparent.extend(unfolding.into_iter().filter(|(u, _)| !opaque.contains(u)));
        self.unfoldings += 1;
        !top.iter().any(|(u, ..)| opaque.contains(u))
    }

    /// What an instance's type says it is of, `Show (List a)`; `None` if it
    /// is no instance's.
    pub(super) fn instance_said(&self, mut lvl: Lvl, ty: &VTy) -> Option<Rc<Core>> {
        let mut ty = self.force(ty.clone());
        while let Value::Pi { name, icit: idyllic_ast::Icit::Auto | idyllic_ast::Icit::Implicit, cod, .. } = &*ty.clone() {
            ty = self.force(self.apply(cod, vvar(lvl, name.clone())));
            lvl += 1;
        }
        matches!(&*ty, Value::Opaque(t, ..) if self.traits.contains(t)).then(|| self.quote(lvl, ty))
    }

    /// A definition not seen to end reported, unless its type says so or it
    /// is vouched for, or it has been.
    pub(super) fn may_not_end(&mut self, lvl: Lvl, (unique, name, node): (usize, &str, NodeId), ty: &VTy, members: &[(usize, Rc<Core>)], counted: Counted) {
        let said = |e: &super::TypeError| e.node == node && matches!(e.kind, TypeErrorKind::MayNotTerminate(..));
        if self.terminating.contains(&unique) || self.errors.iter().any(said) {
            return;
        }
        let Some((_, core)) = members.iter().find(|(u, _)| *u == unique) else { return };
        if let Some(of) = self.instance_said(lvl, ty) {
            self.error(node, TypeErrorKind::InstanceMayNotTerminate(of));
        } else if !self.declares_div(lvl, ty.clone(), super::termination::arity(core)) {
            self.error(node, TypeErrorKind::MayNotTerminate(name.to_string(), counted));
        }
    }

    /// `core` with what each metavariable in it was solved with in its
    /// place.
    pub(super) fn zonk(&self, core: &Rc<Core>) -> Rc<Core> {
        core.transform(0, &|c, _| match &**c {
            Core::Meta(m) => match &self.metas[*m] {
                MetaEntry::Solved(v, info) => Some(self.zonk(&self.solution(v, info))),
                MetaEntry::Unsolved(_) => None,
            },
            _ => None,
        })
    }
}
