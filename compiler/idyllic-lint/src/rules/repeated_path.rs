//! `repeated-path`: `use` a module whose full path is written more than
//! once (docs/STYLE.md, Chris, 2026-12-21).
//!
//! Counts the names a file writes with a module's whole path in front,
//! `Std.Collections.Array.all`, by the module the renamer resolved, not by
//! text: `V.getOr` after `use Std.Collections.Vector as V` is short already,
//! and `Term.Var` names a type's constructor. A path of one segment,
//! `Net.read` inside Std, is as short as an alias, and is left alone. Two or
//! more from one module fire, at the first.
//!
//! The fix adds a `use` and shortens each: it brings the names into scope,
//! `use M (a, b)`, where there are at most four and no other name in the
//! file is written the same; otherwise it gives the module an alias: its
//! last segment, or that segment's first letter, or each segment's, the
//! first written nowhere else in the file. Choosing a name is taste, so the
//! fix is unsafe.

use crate::allow::last_before_blank;
use crate::syntax::{self, kids};
use crate::Context;
use idyllic_diagnostics::{Applicability, Diagnostic, Edit, Fix};
use idyllic_format::tree::{Kind, Syntax};
use idyllic_span::Span;
use std::collections::{BTreeMap, HashSet};

/// A name written with its module's whole path: where, the module, and the
/// name.
struct Written {
    from: usize,
    to: usize,
    name: String,
}

pub fn check(cx: &Context<'_>, out: &mut Vec<Diagnostic>) {
    let src = cx.text;
    let mut leaves = Vec::new();
    syntax::tokens(cx.tree, &mut leaves);
    let mut by: BTreeMap<String, Vec<Written>> = BTreeMap::new();
    let mut others: HashSet<&str> = HashSet::new();
    for &(kind, from, to) in &leaves {
        let t = &src[from..to];
        let Some(dot) = qualified(t) else {
            if matches!(kind, Kind::Lower | Kind::Upper) {
                others.insert(t);
            }
            continue;
        };
        let (path, name) = (&t[..dot], &t[dot + 1..]);
        let Some(module) = cx.facts.module_of(Span::new(from + dot + 1, to)) else { continue };
        // (a path of one segment, `Net.read`, is as short as an alias)
        if module == path && path.contains('.') {
            by.entry(module).or_default().push(Written { from, to, name: name.to_string() });
        }
    }
    for (module, uses) in by {
        if uses.len() < 2 {
            continue;
        }
        let first = &uses[0];
        let mut d = Diagnostic::warning(format!("`{module}` is written in full {} times: `use` it", uses.len()))
            .label(Span::new(first.from, first.to), "written in full here");
        for u in &uses[1..] {
            d = d.label(Span::new(u.from, u.to), "and here");
        }
        if let Some(fix) = fix(cx, &module, &uses, &others) {
            d = d.fix(fix);
        }
        out.push(d);
    }
}

/// Where the last `.` before a name is, if `t` is a qualified name, `M.N.x`.
fn qualified(t: &str) -> Option<usize> {
    let dot = t.rfind('.')?;
    let ok = t.chars().next().is_some_and(|c| c.is_uppercase())
        && dot + 1 < t.len()
        && t.split('.').all(|s| !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '\''));
    ok.then_some(dot)
}

fn fix(cx: &Context<'_>, module: &str, uses: &[Written], others: &HashSet<&str>) -> Option<Fix> {
    let mut names: Vec<&str> = uses.iter().map(|u| u.name.as_str()).collect();
    names.sort();
    names.dedup();
    // an alias: the last segment, or its first letter, or each segment's
    let last = module.rsplit('.').next()?;
    let initials: String = module.split('.').filter_map(|s| s.chars().next()).collect();
    let candidates = [last.to_string(), last.chars().take(1).collect(), initials];
    let (line, short): (String, Box<dyn Fn(&Written) -> String>) = if names.len() <= 4 && names.iter().all(|n| !others.contains(n)) {
        (format!("use {module} ({})", names.join(", ")), Box::new(|u: &Written| u.name.clone()))
    } else {
        let alias = candidates.into_iter().find(|a| !others.contains(a.as_str()))?;
        (format!("use {module} as {alias}"), Box::new(move |u: &Written| format!("{alias}.{}", u.name)))
    };
    let mut edits = vec![insertion(cx, &line)?];
    edits.extend(uses.iter().map(|u| Edit { span: Span::new(u.from, u.to), text: short(u) }));
    Some(Fix { title: format!("Add `{line}` and shorten each"), applicability: Applicability::Unsafe, edits })
}

/// Where a new top-level `use` goes: after the file's last one, or else at
/// the top, after any attribute that is the module's.
fn insertion(cx: &Context<'_>, line: &str) -> Option<Edit> {
    let src = cx.text;
    let Syntax::Branch(file) = cx.tree else { return None };
    let items: Vec<&idyllic_format::tree::Branch> = file.kids.iter().filter_map(|k| syntax::branch(k).filter(|b| b.kind == Kind::Item)).collect();
    let is_use = |b: &idyllic_format::tree::Branch| kids(b).iter().any(|k| k.kind() == Kind::UseDecl);
    if let Some(last) = items.iter().rev().find(|b| is_use(b)) {
        let at = syntax::end(&Syntax::Branch((*last).clone()));
        return Some(Edit { span: Span::new(at, at), text: format!("\n{line}") });
    }
    let first = items.first()?;
    let at = match last_before_blank(src, &first.kids) {
        // past the module's attributes and the blank line after them
        Some(j) => first.kids[j + 1..].iter().find(|k| !k.is_trivia()).map_or(first.from, syntax::start),
        None => first.from,
    };
    Some(Edit { span: Span::new(at, at), text: format!("{line}\n\n") })
}
