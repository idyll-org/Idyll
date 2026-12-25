//! `unused-binder`: a type names an argument only when it uses the name
//! (docs/STYLE.md, Chris, 2026-12-24).
//!
//! Fires on an explicit binder in a function type, `(x : a) -> b`, when
//! nothing after its arrow writes `x`: `a -> b` says the same. The names are
//! read off the tree, not asked of the renamer, so a later binder of the
//! same name, or a field or a path that happens to be written `x`, keeps it
//! quiet; it may stay quiet where the name could go, never the other way.
//!
//! Quiet on what may need its name:
//!
//! - an implicit or `auto` binder, `{a : Type}`, `{auto d : Show a}`: its
//!   name is in scope in the equations under the signature too;
//! - a binder with a grade, `(x : [0] a)`: the grade needs the parentheses,
//!   and the parser has no binder without a name (`(_ : [0] a)` is read as
//!   an annotation).
//!
//! The fix takes the name and its colon out, and the parentheses too where
//! the type stands on its own left of an arrow (`(x : Maybe a)` to `Maybe a`,
//! but `(f : a -> a)` to `(a -> a)`). Its edits are only those bytes, so the
//! binders inside a domain, `(f : ((x : a) -> a))`, are fixed in the same
//! run. A group, `(x y : a)`, is written out a binder at a time. A name in a
//! type is not part of the program, so the fix is safe; the corpus check
//! holds it to that.

use crate::syntax::{self, is_token, kids, tokens, unwrap};
use crate::Context;
use idyllic_diagnostics::{Applicability, Diagnostic, Edit, Fix};
use idyllic_format::tree::{Branch, Kind, Syntax};
use idyllic_span::Span;

pub fn check(cx: &Context<'_>, out: &mut Vec<Diagnostic>) {
    walk(cx.text, cx.tree, out);
}

fn walk(src: &str, s: &Syntax, out: &mut Vec<Diagnostic>) {
    let Syntax::Branch(b) = s else { return };
    if b.kind == Kind::Op {
        if let Some(d) = arrow(src, b) {
            out.push(d);
        }
    }
    for k in &b.kids {
        walk(src, k, out);
    }
}

/// An explicit binder, `(x y : a)`: its names, and the type after the colon.
struct Binder<'t> {
    paren: &'t Branch,
    names: Vec<(usize, usize)>,
    ty: &'t Syntax,
}

fn binder<'t>(src: &str, s: &'t Syntax) -> Option<Binder<'t>> {
    let paren = syntax::branch(unwrap(s)).filter(|p| p.kind == Kind::Paren)?;
    let [open, inner, close] = kids(paren)[..] else { return None };
    if !is_token(open, src, "(") || !is_token(close, src, ")") {
        return None;
    }
    let inner = syntax::branch(inner).filter(|i| i.kind == Kind::Op)?;
    let [lhs, annot] = kids(inner)[..] else { return None };
    let annot = syntax::branch(annot).filter(|a| a.kind == Kind::Annot)?;
    let [colon, ty] = kids(annot)[..] else { return None };
    if !is_token(colon, src, ":") {
        return None;
    }
    // the names: `x`, or `x y`, each a name of one lower-case token
    let mut names = Vec::new();
    let lhs = syntax::branch(lhs).filter(|c| c.kind == Kind::Chain)?;
    let [app] = kids(lhs)[..] else { return None };
    let parts: Vec<&Syntax> = match syntax::branch(app) {
        Some(a) if a.kind == Kind::App => kids(a),
        _ => vec![app],
    };
    for part in parts {
        let mut toks = Vec::new();
        tokens(part, &mut toks);
        match toks[..] {
            [(Kind::Lower, f, t)] if part.kind() == Kind::Name => names.push((f, t)),
            _ => return None,
        }
    }
    // (a grade, `(x : [0] a)`, needs the name)
    let mut toks = Vec::new();
    tokens(ty, &mut toks);
    if toks.first().map_or(true, |t| &src[t.1..t.2] == "[") {
        return None;
    }
    Some(Binder { paren, names, ty })
}

/// `b`, an operator node, when it is a binder and an arrow, `(x : a) -> b`,
/// with a name the arrow's side never writes.
fn arrow(src: &str, b: &Branch) -> Option<Diagnostic> {
    let [dom, cod] = kids(b)[..] else { return None };
    let cod = syntax::branch(cod).filter(|c| c.kind == Kind::Arrow)?;
    if !kids(cod).first().is_some_and(|t| is_token(t, src, "->")) {
        return None;
    }
    let bind = binder(src, dom)?;
    let mut later = Vec::new();
    tokens(&Syntax::Branch(cod.clone()), &mut later);
    let written = |name: &str| later.iter().any(|t| t.0 == Kind::Lower && &src[t.1..t.2] == name);
    let unused: Vec<(usize, usize)> = bind.names.iter().copied().filter(|&(f, t)| !written(&src[f..t])).collect();
    unused.first()?;
    let shown: Vec<String> = unused.iter().map(|&(f, t)| format!("`{}`", &src[f..t])).collect();
    let message = match shown.as_slice() {
        [one] => format!("{one} is named, but nothing later in the type uses it"),
        [rest @ .., last] => format!("{} and {last} are named, but nothing later in the type uses them", rest.join(", ")),
        [] => unreachable!("one at least"),
    };
    let mut d = Diagnostic::warning(message);
    for &(f, t) in &unused {
        d = d.label(Span::new(f, t), "written nowhere after this arrow");
    }
    let paren = &bind.paren;
    let (from, to) = (paren.from, syntax::end(&Syntax::Branch((*paren).clone())));
    let (ty_from, ty_to) = (syntax::start(bind.ty), syntax::end(bind.ty));
    let commented = syntax::comments(paren, src).iter().any(|&(f, _)| f < ty_from || f >= ty_to);
    if commented {
        return Some(d.help("a comment sits in the binder: move it, and the fix can be made"));
    }
    let ty_text = &src[ty_from..ty_to];
    let bare = stands_alone(src, bind.ty);
    let edits = if bind.names.len() == 1 {
        if bare {
            vec![Edit { span: Span::new(from, ty_from), text: String::new() }, Edit { span: Span::new(ty_to, to), text: String::new() }]
        } else {
            vec![Edit { span: Span::new(from + 1, ty_from), text: String::new() }]
        }
    } else {
        // a group, written out a binder at a time, the named ones kept
        // together: `(x y z : a)`, `y` used, to `a -> (y : a) -> a`
        if ty_text.contains(':') {
            return Some(d.help("the binders' type has binders of its own: write the group a binder at a time, and the fix can be made"));
        }
        let alone = if bare { ty_text.to_string() } else { format!("({ty_text})") };
        let mut pieces: Vec<String> = Vec::new();
        let mut kept: Vec<&str> = Vec::new();
        for &(f, t) in &bind.names {
            if unused.contains(&(f, t)) {
                if !kept.is_empty() {
                    pieces.push(format!("({} : {ty_text})", kept.join(" ")));
                    kept.clear();
                }
                pieces.push(alone.clone());
            } else {
                kept.push(&src[f..t]);
            }
        }
        if !kept.is_empty() {
            pieces.push(format!("({} : {ty_text})", kept.join(" ")));
        }
        vec![Edit { span: Span::new(from, to), text: pieces.join(" -> ") }]
    };
    let title = if unused.len() == 1 { format!("Drop the name {}", shown[0]) } else { format!("Drop the names {}", shown.join(", ")) };
    Some(d.fix(Fix { title, applicability: Applicability::Safe, edits }))
}

/// Whether a type may stand left of an arrow without parentheses: one
/// operand, an application or a name, with no arrow, constraint, effects
/// or operator in it.
fn stands_alone(src: &str, ty: &Syntax) -> bool {
    let Some(op) = syntax::branch(ty).filter(|o| o.kind == Kind::Op) else { return false };
    let [chain] = kids(op)[..] else { return false };
    let Some(chain) = syntax::branch(chain).filter(|c| c.kind == Kind::Chain) else { return false };
    let [one] = kids(chain)[..] else { return false };
    let one = unwrap(one);
    let _ = src;
    match one {
        Syntax::Leaf(_) => false,
        Syntax::Branch(x) => match x.kind {
            Kind::Name | Kind::Paren | Kind::BoxA | Kind::SeqA | Kind::Braced | Kind::RecordLit | Kind::TypeA | Kind::Hole => true,
            Kind::App => kids(x).iter().all(|k| matches!(k.kind(), Kind::Name | Kind::Paren | Kind::BoxA | Kind::SeqA | Kind::Braced | Kind::TypeA | Kind::Number | Kind::StrLit | Kind::CharLit | Kind::DotA)),
            _ => false,
        },
    }
}
