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
    /// the recursive definition it is inside of, if any
    pub inside: Option<usize>,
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
    pub(super) fn close_definition(&mut self, ctx: &Ctx, top: &[Member]) -> bool {
        self.settle_definition();
        self.report_unsolved_metas();
        self.judge_closed(ctx, top)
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
        self.judge_closed(ctx, &[]);
    }

    /// A type just closed, `core`, with what was found of it in its place:
    /// `value` read back, if there was anything to find.
    pub(super) fn known_core(&self, lvl: Lvl, core: Rc<Core>, value: &VTy) -> Rc<Core> {
        if super::elab::unknown_in(&core) { self.quote(lvl, value.clone()) } else { core }
    }

    /// What every declaration comes to, once what it left open is settled:
    /// what was decided of something not known then, decided again; and then
    /// nothing is unknown, and what is defined inside it is judged.
    fn judge_closed(&mut self, ctx: &Ctx, top: &[Member]) -> bool {
        self.check_solutions();
        self.check_linear_wants();
        self.check_undecided();
        self.closed = self.metas.len();
        if let Some(what) = self.still_open() {
            debug_assert!(false, "{what} outlived its declaration");
            self.error(NodeId(0), TypeErrorKind::Outlived(what));
        }
        self.judge_nested(ctx, top)
    }

    /// Something left open in what has been closed, if anything is: nothing
    /// ever should be.
    pub(super) fn still_open(&self) -> Option<String> {
        let unsolved = self.metas[..self.closed].iter().find_map(|e| match e {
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
    /// `@terminating` vouches for what it is on, with what is defined inside
    /// that, which is part of it, and for nothing else: one that is not
    /// marked is judged with all that it goes round with, those that are
    /// marked among them, as a group at the top level is. Where all of a
    /// recursion is marked, what there is of it inside is judged without
    /// what the mark is on: that ends, so only what goes round without it
    /// may not.
    ///
    /// A type has terms in it, and so may have any of this, as a definition
    /// does: a constructor's, an operation's, a native's.
    fn judge_nested(&mut self, ctx: &Ctx, top: &[Member]) -> bool {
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
            }
            return top.iter().all(|(u, ..)| self.terminating.contains(u));
        }
        // each definition as a function of everything around it, closed but
        // for what is at the top level, and so every call of it given that
        let base = ctx.lvl;
        let at: HashMap<usize, Lvl> = nested.iter().map(|n| (n.unique, n.ctx.lvl)).collect();
        let defs: Vec<(usize, Lvl, Rc<Core>)> = self.rec_defs[mark..].iter().map(|d| (d.unique, d.lvl, d.core.clone())).collect();
        let lifted: Vec<(usize, Rc<Core>)> = defs
            .iter()
            .map(|(u, lvl, core)| {
                let given = self.without_around(&self.zonk(core)).transform(0, &|c, d| {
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
        // (what one is given it may call: a function around it, say, which is
        // given it as everything around it is)
        let place: HashMap<usize, usize> = lifted.iter().enumerate().map(|(i, (u, _))| (*u, i)).collect();
        let named = |c: &Rc<Core>| -> Vec<usize> {
            let found = std::cell::RefCell::new(Vec::new());
            c.transform(0, &|c, _| {
                if let Core::Opaque(u, _) = &**c {
                    found.borrow_mut().extend(place.get(u).copied());
                }
                None
            });
            found.into_inner()
        };
        let calls = std::cell::RefCell::new(vec![Vec::new(); lifted.len()]);
        let bodies = self.computing(ctx, &lifted);
        for (i, body) in bodies.iter().enumerate() {
            calls.borrow_mut()[i].extend(named(body));
            body.transform(0, &|c, _| {
                if let Core::App(_, given) = &**c {
                    if let Core::Opaque(u, _) = &**super::elab::head_of(c) {
                        if let Some(&to) = place.get(u) {
                            let given = named(given);
                            calls.borrow_mut()[to].extend(given);
                        }
                    }
                }
                None
            });
        }
        let calls = calls.into_inner();
        let mut opaque: HashSet<usize> = HashSet::new();
        let marked = |u: usize| {
            let mut at = Some(u);
            while let Some(u) = at.filter(|u| !self.terminating.contains(u)) {
                at = nested.iter().find(|n| n.unique == u).and_then(|n| n.inside);
            }
            at.is_some()
        };
        let vouched: HashSet<usize> = lifted.iter().map(|(u, _)| *u).filter(|u| marked(*u)).collect();
        // a round of calls, or where all of it is vouched for, what goes round
        // in it without those that are marked
        let rounds = |round: Vec<usize>| {
            let is_marked = |i: &usize| self.terminating.contains(&lifted[*i].0);
            if !round.iter().all(|&i| vouched.contains(&lifted[i].0)) || !round.iter().any(is_marked) {
                return vec![round];
            }
            let rest: HashSet<usize> = round.into_iter().filter(|i| !is_marked(i)).collect();
            let within = |(i, to): (usize, &Vec<usize>)| if rest.contains(&i) { to.iter().copied().filter(|j| rest.contains(j)).collect() } else { Vec::new() };
            let within: Vec<Vec<usize>> = calls.iter().enumerate().map(within).collect();
            super::positivity::strongly_connected(&within).into_iter().filter(|r| r.iter().all(|i| rest.contains(i))).collect()
        };
        let rounds: Vec<Vec<usize>> = super::positivity::strongly_connected(&calls).into_iter().flat_map(rounds).collect();
        for round in rounds {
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
                let group: Vec<(usize, Rc<Core>)> = round.iter().map(|&i| lifted[i].clone()).collect();
                let ended = self.all_end(ctx, &group);
                if ended.ends {
                    continue;
                }
                // (what counts may be under a test in another of them)
                if matches!(ended.counted, Counted::Down | Counted::Up) { Counted::Apart } else { ended.counted }
            };
            opaque.extend(&members);
            for u in members.iter().filter(|u| !silent && (!vouched.contains(u) || members.iter().all(|u| vouched.contains(u)))) {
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
        !top.iter().any(|(u, ..)| opaque.contains(u))
    }

    /// A definition not seen to end reported, unless its type says so or it
    /// is vouched for, or it has been.
    pub(super) fn may_not_end(&mut self, lvl: Lvl, (unique, name, node): (usize, &str, NodeId), ty: &VTy, members: &[(usize, Rc<Core>)], counted: Counted) {
        let said = |e: &super::TypeError| e.node == node && matches!(e.kind, TypeErrorKind::MayNotTerminate(..) | TypeErrorKind::InstanceMayNotTerminate(..));
        if self.terminating.contains(&unique) || self.errors.iter().any(said) {
            return;
        }
        let Some((_, core)) = members.iter().find(|(u, _)| *u == unique) else { return };
        if !self.declares_div(lvl, ty.clone(), super::termination::arity(core)) {
            let kind = match self.trait_record(core) {
                Some(_) if name.contains("#instance") => TypeErrorKind::InstanceMayNotTerminate(self.instance_head(lvl, ty.clone()), counted),
                Some(_) => TypeErrorKind::InstanceMayNotTerminate(name.to_string(), counted),
                None => TypeErrorKind::MayNotTerminate(name.to_string(), counted),
            };
            self.error(node, kind);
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
