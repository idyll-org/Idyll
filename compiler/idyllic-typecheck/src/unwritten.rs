//! Which grades `[]` need not have been written: whether each binder that
//! says `[]` would have it, saying nothing. `idyll lint`'s rule
//! `default-grade` asks (docs/LINT.md); nothing else of the checker does,
//! and what a program means never depends on what is found here.
//!
//! What a binder that says nothing has is not one thing: a parameter of a
//! definition has its grade worked out from the body, one of a linear type
//! is linear, an implicit argument is erased, and only what is left has the
//! default. So rather than say when `[]` is that, a definition is checked
//! once more, on a copy of the checker as it was before it, with every `[]`
//! in it taken as not written, and each binder's grade looked at: one that
//! came to anything else needs its `[]`, and the definition is checked again
//! with those kept, until all the others come to `[]`. Every definition
//! after it was checked against the type as written, which is then the type
//! it has without them. In a recursive group, or one definition inside
//! another, a `[]` that is needed only because another is kept may be said
//! to be needed though it alone could go; never the other way round.
//!
//! What is declared by a type alone (a field, an operation, a method, a
//! native) has no body to work a grade out from, and is judged as its type
//! is checked: `[]` is unneeded where it is the default. A constructor's own
//! fields and the value a destructor observes have defaults of their own,
//! and keep theirs ([`Checker::keep_written`]).

use super::elab::{LetWrap, Pending};
use super::grade::Grade;
use super::value::Value;
use super::{Checker, Ctx};
use idyllic_hir::{self as hir, Icit, NodeId, TermKind};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// The `[]`s met, while a package is checked for an editor or a linter.
#[derive(Clone, Default)]
pub(super) struct Unwritten {
    /// Each `[]` that has been judged, by the node of the grade: whether it
    /// is what the binder would have without it. (A signature can be checked
    /// in more than one place, a trait's method's in its default's too: it
    /// is unneeded only if it is in all of them.)
    pub judged: HashMap<NodeId, bool>,
    /// Those met since the definition being checked was started, each with
    /// whether the default is `[]` where it is.
    met: Vec<(NodeId, bool)>,
    /// While a definition is tried without them: those left out, and what
    /// each one's binder came to have.
    left_out: Option<Rc<HashSet<NodeId>>>,
    came_to: Vec<(NodeId, Rc<Value>)>,
}

impl Unwritten {
    /// How much has been noted, to go [back](Self::roll_back) to: a grade
    /// noted since may mention what is forgotten.
    pub fn mark(&self) -> (usize, usize) {
        (self.met.len(), self.came_to.len())
    }

    pub fn roll_back(&mut self, (met, came_to): (usize, usize)) {
        self.met.truncate(met);
        self.came_to.truncate(came_to);
    }
}

/// `[]`, written: a range from none to any number.
fn is_any(ann: &hir::GradeAnn) -> bool {
    let TermKind::Range(lo, hi) = &ann.subject.kind else { return false };
    ann.in_type.is_none() && matches!(lo.kind, TermKind::Lit(idyllic_ast::Lit::Int(0))) && matches!(hi.kind, TermKind::Inf)
}

impl Checker {
    /// The grades written on a binder, as they are to be read: none, for a
    /// `[]` being tried without, whose node is given beside.
    pub(super) fn as_written<'h>(&self, ann: Option<&'h hir::GradeAnn>) -> (Option<&'h hir::GradeAnn>, Option<NodeId>) {
        let left_out = self.unwritten.as_ref().and_then(|u| u.left_out.as_ref());
        match (ann, left_out) {
            (Some(a), Some(out)) if out.contains(&a.subject.id) => (None, Some(a.subject.id)),
            _ => (ann, None),
        }
    }

    /// A binder's grade is `grade`, where its `[]` (`left_out`) was read as
    /// not written.
    pub(super) fn note_came_to(&mut self, left_out: Option<NodeId>, grade: &Rc<Value>) {
        if let (Some(id), Some(u)) = (left_out, &mut self.unwritten) {
            u.came_to.push((id, grade.clone()));
        }
    }

    /// A binder's grades were read as written: note a `[]` among them, and
    /// whether the binder would have it by default.
    pub(super) fn note_written(&mut self, ann: Option<&hir::GradeAnn>, default: impl FnOnce(&mut Self) -> bool) {
        let Some(ann) = ann.filter(|a| self.unwritten.is_some() && is_any(a)) else { return };
        let default = default(self);
        if let Some(u) = self.unwritten.as_mut().filter(|u| u.left_out.is_none()) {
            u.met.push((ann.subject.id, default));
        }
    }

    /// The first `arrows` explicit arrows of `sig` have a default of their
    /// own, which is not `[]`.
    pub(super) fn keep_written(&mut self, sig: &hir::Term, arrows: usize) {
        let Some(u) = &mut self.unwritten else { return };
        let (mut t, mut left) = (sig, arrows);
        while let TermKind::Pi(_, icit, ann, _, cod) = &t.kind {
            if *icit == Icit::Explicit {
                if left == 0 {
                    break;
                }
                left -= 1;
                if let Some(ann) = ann {
                    u.judged.insert(ann.subject.id, false);
                }
            }
            t = cod;
        }
    }

    fn judge(&mut self, id: NodeId, unneeded: bool) {
        if let Some(u) = &mut self.unwritten {
            let all = u.judged.entry(id).or_insert(true);
            *all &= unneeded;
        }
    }

    /// Judge what was met outside any definition, by the default: in a
    /// `linear` module, none is `[]`.
    pub(super) fn judge_declared(&mut self, linear: bool) {
        let met = self.unwritten.as_mut().map(|u| std::mem::take(&mut u.met)).unwrap_or_default();
        for (id, unneeded) in met {
            self.judge(id, unneeded && !linear);
        }
    }

    /// Forget what was met: it is to be met again where it is judged.
    pub(super) fn forget_met(&mut self) {
        if let Some(u) = &mut self.unwritten {
            u.met.clear();
        }
    }

    /// Judge what was met in the top-level `group`, which has been checked:
    /// `before` is the checker as it was, and `check` checks it.
    pub(super) fn judge_group(&mut self, before: Checker, ctx: &Ctx, group: &hir::BindGroup, check: impl Fn(&mut Checker, &Ctx, &hir::BindGroup) -> (Ctx, Pending, LetWrap)) {
        let met = self.unwritten.as_mut().map(|u| std::mem::take(&mut u.met)).unwrap_or_default();
        if met.is_empty() {
            return;
        }
        let mut out: HashSet<NodeId> = met.iter().map(|&(id, _)| id).collect();
        // (one that does not check says nothing of what it needs)
        if self.errors.len() > before.errors.len() {
            out.clear();
        }
        while !out.is_empty() {
            let mut tried = before.clone();
            if let Some(u) = &mut tried.unwritten {
                u.left_out = Some(Rc::new(out.clone()));
                u.came_to.clear();
            }
            check(&mut tried, ctx, group);
            // (one tried without them that takes too much work to check)
            if self.forget_work() {
                out.clear();
                break;
            }
            let came_to = tried.unwritten.as_mut().map(|u| std::mem::take(&mut u.came_to)).unwrap_or_default();
            let mut same: HashSet<NodeId> = came_to.iter().map(|&(id, _)| id).collect();
            for (id, grade) in &came_to {
                if tried.constant(grade) != Some(Grade::ANY) {
                    same.remove(id);
                }
            }
            let settled = same.len() == out.len();
            if settled && tried.errors.len() > before.errors.len() {
                same.clear();
            }
            out = same;
            if settled {
                break;
            }
        }
        for (id, _) in met {
            self.judge(id, out.contains(&id));
        }
    }
}
