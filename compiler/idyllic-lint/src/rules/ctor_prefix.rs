//! `ctor-prefix`: constructors don't repeat their type's name (docs/
//! STYLE.md, Chris, 2026-10-02, 2026-10-16 and 2026-12-23).
//!
//! Fires when two or more of a data type's constructors share a prefix P
//! and taking P off leaves a name that starts upper case: P is the type's
//! name (`TermVar`), its initials or its first letter (`VPub` and `VPriv` on
//! `Vis`), or `Mk` (`MkTerm`). A constructor may share its type's name, as
//! `Pair` does. Quiet where only one has the prefix, where what is left
//! would start lower case (`Square` on `Shape`), and where it would be
//! another constructor's name.
//!
//! The fix renames each constructor everywhere it is written. It is offered
//! only for a type that is not `@pub` (renaming a public constructor breaks
//! every package that uses it: Chris's decision 7), only where the package
//! writes the constructors in this file alone, and only where no name in
//! the file is written as the new one. A `use` of another module's names
//! can still bring one in, so the fix is unsafe, and `--fix` checks the
//! package after it.

use crate::syntax::{self, kids, tokens};
use crate::Context;
use idyllic_diagnostics::{Applicability, Diagnostic, Edit, Fix};
use idyllic_format::tree::{Branch, Kind, Syntax};
use idyllic_span::Span;
use std::collections::HashSet;

pub fn check(cx: &Context<'_>, out: &mut Vec<Diagnostic>) {
    let src = cx.text;
    let mut all = Vec::new();
    tokens(cx.tree, &mut all);
    let written: HashSet<&str> = all.iter().filter(|t| t.0 == Kind::Upper).map(|t| &src[t.1..t.2]).collect();
    items(cx, cx.tree, &written, out);
}

fn items(cx: &Context<'_>, s: &Syntax, written: &HashSet<&str>, out: &mut Vec<Diagnostic>) {
    let Syntax::Branch(b) = s else { return };
    if b.kind == Kind::Item {
        let public = kids(b).iter().any(|k| syntax::branch(k).is_some_and(|a| a.kind == Kind::AttrLine && syntax::text(k, cx.text).starts_with("@pub")));
        for k in kids(b) {
            if let Some(d) = syntax::branch(k).filter(|d| d.kind == Kind::DataDecl) {
                data(cx, d, public, written, out);
            }
        }
    }
    for k in &b.kids {
        items(cx, k, written, out);
    }
}

/// A constructor's name, as the bytes it covers.
fn ctor_name(src: &str, ctor: &Syntax) -> Option<(usize, usize)> {
    let mut toks = Vec::new();
    // (past an attribute on it, `@token("+")`)
    let plain = syntax::branch(ctor)?.kids.iter().find(|k| k.kind() == Kind::PlainCtor)?;
    tokens(plain, &mut toks);
    toks.first().filter(|t| t.0 == Kind::Upper).map(|t| (t.1, t.2)).filter(|&(f, t)| !src[f..t].contains('.'))
}

fn data(cx: &Context<'_>, d: &Branch, public: bool, written: &HashSet<&str>, out: &mut Vec<Diagnostic>) {
    let src = cx.text;
    let k = kids(d);
    if !k.first().is_some_and(|t| syntax::is_token(t, src, "data")) {
        return;
    }
    let Some(ty) = k.get(1).filter(|t| t.kind() == Kind::Upper).map(|t| syntax::text(t, src)) else { return };
    // the constructors: `= A | B`, or a block of signatures under `where`
    let mut ctors: Vec<(usize, usize)> = Vec::new();
    for part in &k {
        let Some(p) = syntax::branch(part) else { continue };
        let wanted = match p.kind {
            Kind::Ctors => Kind::Ctor,
            Kind::CtorSigs => Kind::CtorSig,
            _ => continue,
        };
        ctors.extend(kids(p).iter().filter(|c| c.kind() == wanted).filter_map(|c| ctor_name(src, c)));
    }
    if ctors.len() < 2 {
        return;
    }
    let names: Vec<&str> = ctors.iter().map(|&(f, t)| &src[f..t]).collect();
    let initials: String = ty.chars().filter(|c| c.is_uppercase()).collect();
    let first: String = ty.chars().take(1).collect();
    let mut prefixes = vec![ty.to_string(), initials, first, "Mk".to_string()];
    prefixes.dedup();
    for p in prefixes {
        let stripped: Vec<(usize, &str)> = names
            .iter()
            .enumerate()
            .filter(|(_, n)| n.len() > p.len() && n.starts_with(p.as_str()) && n[p.len()..].starts_with(|c: char| c.is_uppercase()))
            .map(|(i, n)| (i, &n[p.len()..]))
            .collect();
        if stripped.len() < 2 {
            continue;
        }
        // (one would be another constructor, or two would be one)
        let rest: HashSet<&str> = stripped.iter().map(|(_, r)| *r).collect();
        if rest.len() < stripped.len() || stripped.iter().any(|(_, r)| names.contains(r)) {
            continue;
        }
        let renamed: Vec<String> = stripped.iter().map(|(i, r)| format!("`{}` to `{r}`", names[*i])).collect();
        let (f, t) = ctors[stripped[0].0];
        let mut d = Diagnostic::warning(format!("the constructors of `{ty}` repeat `{p}`: {}", renamed.join(", ")))
            .label(Span::new(f, t), format!("`{ty}.{}` says it already", stripped[0].1));
        for (i, _) in &stripped[1..] {
            let (f, t) = ctors[*i];
            d = d.label(Span::new(f, t), "and this");
        }
        if public {
            d = d.help(format!("`{ty}` is `@pub`: renaming its constructors breaks every package that uses them, so there is no fix"));
        } else {
            match rename(cx, &ctors, &stripped, written) {
                Some(edits) => {
                    d = d.fix(Fix { title: "Rename the constructors".into(), applicability: Applicability::Unsafe, edits });
                }
                None => d = d.help("rename them with your editor's rename (or `idyll rename`), which changes every module that writes them"),
            }
        }
        out.push(d);
        return;
    }
}

/// Each place each constructor is written, renamed: if the package writes
/// them in this file alone, and the new names are written nowhere in it.
fn rename(cx: &Context<'_>, ctors: &[(usize, usize)], stripped: &[(usize, &str)], written: &HashSet<&str>) -> Option<Vec<Edit>> {
    let mut edits = Vec::new();
    for (i, new) in stripped {
        if written.contains(new) {
            return None;
        }
        let (f, t) = ctors[*i];
        for at in cx.facts.uses_in_file(Span::new(f, t))? {
            edits.push(Edit { span: at, text: new.to_string() });
        }
    }
    edits.sort_by_key(|e| e.span.start);
    edits.dedup_by_key(|e| e.span.start);
    Some(edits)
}
