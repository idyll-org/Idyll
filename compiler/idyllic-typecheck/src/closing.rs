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
use super::value::VTy;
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
    /// before anything after it has it in scope.
    pub(super) fn close_definition(&mut self) {
        self.settle_definition();
        self.report_unsolved_metas();
        self.judge_closed();
    }

    /// The end of a type that nothing follows, a signature's (which may
    /// bind what it leaves out, if `binds`) or a field's or a kind: the same,
    /// what is left out being said of the type.
    pub(super) fn close_type(&mut self, binds: bool) {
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
        self.judge_closed();
    }

    /// A type just closed, `core`, with what was found of it in its place:
    /// `value` read back, if there was anything to find.
    pub(super) fn known_core(&self, lvl: Lvl, core: Rc<Core>, value: &VTy) -> Rc<Core> {
        if super::elab::unknown_in(&core) { self.quote(lvl, value.clone()) } else { core }
    }

    /// What was decided of something not known then, decided again; and then
    /// nothing is unknown.
    fn judge_closed(&mut self) {
        self.check_solutions();
        self.check_linear_wants();
        self.check_undecided();
        self.closed = self.metas.len();
        if let Some(what) = self.still_open() {
            debug_assert!(false, "{what} outlived its declaration");
            self.error(NodeId(0), TypeErrorKind::Outlived(what));
        }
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
            if info.ty.is_none() {
                continue;
            }
            if let Some(kind) = self.universe_violation(info, value).or_else(|| self.row_kind_violation(info, value)) {
                let node = info.node;
                self.error(node, kind);
            }
        }
    }

    /// A recursive group nested in a definition that is now closed: judged,
    /// if something in it was unknown when it was checked; and then every
    /// recursion that goes through more than one group, as `f` does calling a
    /// local `h` that calls `f`, which neither's own calls show. `top` is the
    /// definition's own group, if it is recursive, in `ctx`, and `mark` where
    /// its recursive definitions start. Whether every one of the second ends.
    pub(super) fn judge_nested(&mut self, ctx: &Ctx, mark: usize, top: &[(usize, String, NodeId, VTy)]) -> bool {
        let nested = std::mem::take(&mut self.nested);
        if nested.is_empty() {
            return true;
        }
        let mut sound = true;
        let mut failed: HashSet<usize> = HashSet::new();
        for n in nested.iter().filter(|n| !n.judged) {
            if failed.contains(&n.unique) || self.terminating.contains(&n.unique) {
                continue;
            }
            let ended = self.ends(&n.ctx, &n.group);
            if !ended.ends {
                failed.extend(n.group.iter().map(|(u, _)| *u));
                self.may_not_end(n.ctx.lvl, (n.unique, &n.name, n.node), &n.ty, &n.group, ended.counted_down);
            }
        }
        // each definition as a function of everything around it, closed but
        // for what is at the top level, and so every call of it given that
        let base = ctx.lvl;
        let at: HashMap<usize, Lvl> = nested.iter().map(|n| (n.unique, n.ctx.lvl)).collect();
        let defs: Vec<(usize, Lvl, Rc<Core>)> = self.rec_defs[mark..].iter().map(|d| (d.unique, d.lvl, d.core.clone())).collect();
        let lifted: Vec<(usize, Rc<Core>)> = defs
            .iter()
            .map(|(u, lvl, core)| {
                let given = self.zonk(core).transform(0, &|c, d| {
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
        for (i, (_, core)) in lifted.iter().enumerate() {
            let body = self.quote(base, self.eval(&ctx.env, core));
            calls.borrow_mut()[i].extend(named(&body));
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
        for round in super::positivity::strongly_connected(&calls) {
            let members: Vec<(usize, Rc<Core>)> = round.iter().map(|&i| lifted[i].clone()).collect();
            let across = members.iter().any(|(u, _)| home(*u) != home(members[0].0));
            let vouched = members.iter().any(|(u, _)| self.terminating.contains(u) || failed.contains(u));
            if !across || vouched {
                continue;
            }
            let ended = self.ends(ctx, &members);
            if ended.ends {
                continue;
            }
            sound = false;
            for (u, _) in &members {
                let n = nested.iter().find(|n| n.unique == *u);
                let arity = self.rec_defs[mark..].iter().find(|d| d.unique == *u).map(|d| d.core.clone()).into_iter().map(|c| (*u, c)).collect::<Vec<_>>();
                match n {
                    Some(n) => self.may_not_end(n.ctx.lvl, (*u, &n.name, n.node), &n.ty.clone(), &arity, ended.counted_down),
                    None => {
                        if let Some((_, name, node, ty)) = top.iter().find(|(v, ..)| v == u) {
                            self.may_not_end(base, (*u, name, *node), ty, &arity, ended.counted_down);
                        }
                    }
                }
            }
        }
        if sound {
            self.transparent.extend(unfolding);
        }
        sound
    }

    /// A definition not seen to end reported, unless its type says so or it
    /// is vouched for.
    pub(super) fn may_not_end(&mut self, lvl: Lvl, (unique, name, node): (usize, &str, NodeId), ty: &VTy, members: &[(usize, Rc<Core>)], counted_down: bool) {
        if self.terminating.contains(&unique) {
            return;
        }
        let Some((_, core)) = members.iter().find(|(u, _)| *u == unique) else { return };
        if !self.declares_div(lvl, ty.clone(), super::termination::arity(core)) {
            self.error(node, TypeErrorKind::MayNotTerminate(name.to_string(), counted_down));
        }
    }

    /// `core` with what each metavariable in it was solved with in its
    /// place.
    fn zonk(&self, core: &Rc<Core>) -> Rc<Core> {
        core.transform(0, &|c, _| match &**c {
            Core::Meta(m) => match &self.metas[*m] {
                MetaEntry::Solved(v, _) => Some(self.zonk(&self.quote(0, v.clone()))),
                MetaEntry::Unsolved(_) => None,
            },
            _ => None,
        })
    }
}
