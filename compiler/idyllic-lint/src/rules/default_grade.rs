//! `default-grade`: the grade `[]` is written only where the binder wouldn't
//! have it anyway (docs/STYLE.md, Chris, 2026-12-25).
//!
//! Fires on a binder that says `[]`, `(x : [] a)`, when the checker finds
//! that it would have that grade saying nothing. Only the checker knows: a
//! definition's own parameter has its grade worked out from the body, so
//! `[]` on one used once makes the type looser, and is kept; a linear
//! module's default is `[1]`; an implicit argument's is `[0]`. It checks each
//! definition again without its `[]`s and compares the grades
//! ([`crate::Facts::grade_unneeded`]), so this is quiet where the file has
//! an error, or was not checked.
//!
//! The fix takes `[]` out. Every type stays as it was, so it is safe; the
//! corpus check holds it to that. Where that leaves a name nothing uses,
//! `(x : a) -> b`, `unused-binder` has the rest to say.

use crate::syntax::{self, branch, is_token, kids, tokens};
use crate::Context;
use idyllic_diagnostics::{Applicability, Diagnostic, Edit, Fix};
use idyllic_format::tree::{Branch, Kind, Syntax};
use idyllic_span::Span;

pub fn check(cx: &Context<'_>, out: &mut Vec<Diagnostic>) {
    walk(cx, cx.tree, out);
}

fn walk(cx: &Context<'_>, s: &Syntax, out: &mut Vec<Diagnostic>) {
    let Some(b) = branch(s) else { return };
    if b.kind == Kind::Op {
        out.extend(binder(cx, b));
    }
    for k in &b.kids {
        walk(cx, k, out);
    }
}

/// `b`, when it is a binder's inside, `x y : [] a`, whose `[]` is unneeded.
fn binder(cx: &Context<'_>, b: &Branch) -> Option<Diagnostic> {
    let src = cx.text;
    let [names, annot] = kids(b)[..] else { return None };
    let annot = branch(annot).filter(|a| a.kind == Kind::Annot)?;
    let [colon, ty] = kids(annot)[..] else { return None };
    if !is_token(colon, src, ":") {
        return None;
    }
    let mut toks = Vec::new();
    tokens(ty, &mut toks);
    let [open, close, next, ..] = toks[..] else { return None };
    if &src[open.1..open.2] != "[" || &src[close.1..close.2] != "]" {
        return None;
    }
    let grade = Span::new(open.1, close.2);
    if cx.facts.grade_unneeded(grade) != Some(true) {
        return None;
    }
    let mut named = Vec::new();
    tokens(names, &mut named);
    // (`{auto d : [] Show a}`)
    let auto = named.len() > 1 && &src[named[0].1..named[0].2] == "auto";
    let shown: Vec<String> = named[usize::from(auto)..].iter().map(|t| format!("`{}`", &src[t.1..t.2])).collect();
    let (last, rest) = shown.split_last()?;
    let message = match rest {
        [] => format!("{last} has the grade `[]` without it being written"),
        _ => format!("{} and {last} have the grade `[]` without it being written", rest.join(", ")),
    };
    let d = Diagnostic::warning(message).label(grade, "this can be left out");
    if syntax::comments(annot, src).iter().any(|&(f, _)| f >= grade.start && f < next.1) {
        return Some(d.help("a comment comes after the grade: move it, and the fix can be made"));
    }
    let edits = vec![Edit { span: Span::new(grade.start, next.1), text: String::new() }];
    Some(d.fix(Fix { title: "Leave out `[]`".into(), applicability: Applicability::Safe, edits }))
}
