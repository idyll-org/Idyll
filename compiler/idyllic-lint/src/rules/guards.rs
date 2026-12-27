//! `guards`: a definition whose whole body is an `if` chain takes guards
//! (docs/STYLE.md, "Guards over `if` and `case`", Chris, 2026-12-23).
//!
//! An equation with a parameter, or a `where` equation, whose right-hand
//! side is all an `if` (or a `case` on `True` and `False`), after looking
//! through parentheses; and a `case` alternative whose body is all an `if`,
//! which takes alternative guards. Each `else if` is another guard, and the
//! last `else` is `otherwise`.
//!
//! A warning at two or more `if`s, a hint at one (Chris's decision 1). Quiet
//! where the style guide keeps the `if`: inside a larger expression, an
//! equation that has guards or a `with` already, one with no parameter, and
//! one with a `where` that binds a value, which guards would work out again
//! for each guard; and one that tests a parameter its signature binds by
//! name, `(b : Bool) ->`, as an `if` on it refines a type that depends on
//! it and a guard does not. No fix where a comment sits between the parts.

use crate::syntax::{self, column, is_function_line, is_token, kids, last_column, reindent, text, unparen, unwrap};
use crate::Context;
use idyllic_diagnostics::{Applicability, Diagnostic, Edit, Fix};
use idyllic_format::tree::{Branch, Kind, Syntax};
use idyllic_span::Span;
use std::collections::{HashMap, HashSet};

pub fn check(cx: &Context<'_>, out: &mut Vec<Diagnostic>) {
    let mut binders = HashMap::new();
    signatures(cx.text, cx.tree, &mut binders);
    walk(cx.text, cx.tree, false, None, &binders, out);
}

/// What each signature in the file binds by name: `b` of
/// `f : (b : Bool) -> Of b`, by the name it is the signature of.
type Binders = HashMap<String, HashSet<String>>;

/// A signature line's name and its `: type`.
fn signature(b: &Branch) -> Option<(&Syntax, &Branch)> {
    if b.kind != Kind::Line {
        return None;
    }
    let [Syntax::Branch(op)] = kids(b)[..] else { return None };
    match kids(op)[..] {
        [name, Syntax::Branch(annot)] if annot.kind == Kind::Annot => Some((name, annot)),
        _ => None,
    }
}

fn signatures(src: &str, s: &Syntax, out: &mut Binders) {
    let Syntax::Branch(b) = s else { return };
    if let Some((name, annot)) = signature(b) {
        let mut toks = Vec::new();
        syntax::tokens(name, &mut toks);
        let mut ty = Vec::new();
        syntax::tokens(&Syntax::Branch(annot.clone()), &mut ty);
        let named = out.entry(toks.first().map_or_else(String::new, |t| src[t.1..t.2].to_string())).or_default();
        // `(` or `{`, names, `:`
        for (i, t) in ty.iter().enumerate() {
            if !matches!(&src[t.1..t.2], "(" | "{") {
                continue;
            }
            let names: Vec<&(Kind, usize, usize)> = ty[i + 1..].iter().take_while(|n| n.0 == Kind::Lower).collect();
            if !names.is_empty() && ty.get(i + 1 + names.len()).is_some_and(|c| &src[c.1..c.2] == ":") {
                named.extend(names.iter().map(|n| src[n.1..n.2].to_string()));
            }
        }
    }
    for k in &b.kids {
        signatures(src, k, out);
    }
}

/// Nodes whose lines are inside an expression: a `let`'s, a lambda's.
const EXPRESSION: &[Kind] = &[Kind::Plain, Kind::Guard, Kind::Guards, Kind::AltPlain, Kind::AltGuard, Kind::AltGuards, Kind::IfE, Kind::CaseE, Kind::WithRhs];

/// `outer` is the top-level definition the node is in, by name.
fn walk(src: &str, s: &Syntax, in_expression: bool, outer: Option<&str>, binders: &Binders, out: &mut Vec<Diagnostic>) {
    let Syntax::Branch(b) = s else { return };
    let mut outer = outer;
    if b.kind == Kind::Line && outer.is_none() {
        outer = Some(line_name(src, b));
    }
    match b.kind {
        Kind::Line if !in_expression && is_function_line(b) => {
            // a `where` equation of a definition whose signature binds a
            // name, `(b : [] Bool) ->`, may be lifted where the `if` was a
            // closure: the same program, but not the same Cut
            let local = outer != Some(line_name(src, b));
            let dependent = local && outer.and_then(|o| binders.get(o)).is_some_and(|bs| !bs.is_empty());
            equation(src, b, binders, dependent, out)
        }
        Kind::Alt => alternative(src, b, out),
        _ => {}
    }
    let inside = in_expression || EXPRESSION.contains(&b.kind);
    for k in &b.kids {
        walk(src, k, inside, outer, binders, out);
    }
}

/// The name a line defines or declares: its first.
fn line_name<'s>(src: &'s str, line: &Branch) -> &'s str {
    let mut toks = Vec::new();
    if let Some(first) = kids(line).first() {
        syntax::tokens(first, &mut toks);
    }
    toks.first().map_or("", |t| &src[t.1..t.2])
}

/// The name a condition is, if it is only a name.
fn bare_name<'s>(src: &'s str, cond: &Syntax) -> Option<&'s str> {
    let mut toks = Vec::new();
    syntax::tokens(unparen(cond, src), &mut toks);
    match toks.as_slice() {
        [(Kind::Lower, from, to)] => Some(&src[*from..*to]),
        _ => None,
    }
}

/// The parts of a chain: each condition and what it gives, then what the
/// last `else` gives.
struct Chain<'t> {
    arms: Vec<(&'t Syntax, &'t Syntax)>,
    last: &'t Syntax,
    /// `if` or `case`
    keyword: &'t Syntax,
    is_case: bool,
}

/// `body` as a chain, if it is all an `if`, or (`bool_case`) a `case` on
/// `True` and `False`.
fn chain<'t>(src: &'t str, body: &'t Syntax, bool_case: bool) -> Option<Chain<'t>> {
    let body = unparen(body, src);
    let b = syntax::branch(unwrap(body))?;
    match b.kind {
        Kind::IfE => {
            let mut arms = Vec::new();
            let mut at = b;
            loop {
                let [kw, cond, then, branch, els, rest] = kids(at)[..] else { return None };
                if !is_token(kw, src, "if") || !is_token(then, src, "then") || !is_token(els, src, "else") {
                    return None;
                }
                arms.push((cond, branch));
                match rest {
                    Syntax::Branch(next) if next.kind == Kind::IfE => at = next,
                    last => return Some(Chain { arms, last, keyword: kids(b)[0], is_case: false }),
                }
            }
        }
        Kind::CaseE if bool_case => {
            let k = kids(b);
            if k.len() < 3 || !is_token(k[0], src, "case") || !is_token(k[2], src, "of") {
                return None;
            }
            let alts: Vec<&Branch> = k[3..].iter().filter_map(|a| syntax::branch(a).filter(|a| a.kind == Kind::Alt)).collect();
            let [a, b2] = alts.as_slice() else { return None };
            let arm = |alt: &'t Branch| -> Option<(&'t str, &'t Syntax)> {
                let [pat, rhs] = kids(alt)[..] else { return None };
                let rhs = syntax::branch(rhs).filter(|r| r.kind == Kind::AltPlain)?;
                let [arrow, body] = kids(rhs)[..] else { return None };
                is_token(arrow, src, "->").then_some((text(pat, src).trim(), body))
            };
            let ((pa, ba), (pb, bb)) = (arm(a)?, arm(b2)?);
            let (yes, no) = match (pa, pb) {
                ("True", "False") | ("True", "_") => (ba, bb),
                ("False", "True") => (bb, ba),
                _ => return None,
            };
            Some(Chain { arms: vec![(k[1], yes)], last: no, keyword: k[0], is_case: true })
        }
        _ => None,
    }
}

fn equation(src: &str, line: &Branch, binders: &Binders, unsafe_fix: bool, out: &mut Vec<Diagnostic>) {
    let k = kids(line);
    let (lhs, plain, rest) = match k.as_slice() {
        [lhs, plain, rest @ ..] => (*lhs, *plain, rest),
        _ => return,
    };
    let Some(plain_b) = syntax::branch(plain).filter(|p| p.kind == Kind::Plain) else { return };
    let where_clause = match rest {
        [] => None,
        [Syntax::Branch(w)] if w.kind == Kind::WhereClause => Some(w),
        _ => return,
    };
    let [eq, body] = kids(plain_b)[..] else { return };
    if !is_token(eq, src, "=") {
        return;
    }
    let Some(c) = chain(src, body, true) else { return };
    if where_clause.is_some_and(|w| !where_is_functions(w)) {
        return;
    }
    let mut lhs_tokens = Vec::new();
    syntax::tokens(lhs, &mut lhs_tokens);
    let name = lhs_tokens.first().map_or("", |t| &src[t.1..t.2]);
    let refines = |bound: &HashSet<String>| c.arms.iter().any(|(cond, _)| bare_name(src, cond).is_some_and(|n| bound.contains(n)));
    if binders.get(name).is_some_and(refines) {
        return;
    }
    let ind = column(src, line.from) + 2;
    let commented = gap_comments(src, line, syntax::end(lhs), syntax::end(plain), &c);
    let fix = if commented { None } else { rewrite(src, &c, ind, "=").map(|t| (syntax::end(lhs), syntax::end(plain), t)) };
    let mut d = diagnostic(src, &c, fix, commented);
    if unsafe_fix {
        for f in &mut d.fixes {
            f.applicability = Applicability::Unsafe;
        }
    }
    out.push(d);
}

fn alternative(src: &str, alt: &Branch, out: &mut Vec<Diagnostic>) {
    let [pat, rhs] = kids(alt)[..] else { return };
    let Some(rhs_b) = syntax::branch(rhs).filter(|r| r.kind == Kind::AltPlain) else { return };
    let [arrow, body] = kids(rhs_b)[..] else { return };
    if !is_token(arrow, src, "->") {
        return;
    }
    let Some(c) = chain(src, body, false) else { return };
    let ind = column(src, alt.from) + 2;
    let commented = gap_comments(src, alt, syntax::end(pat), syntax::end(rhs), &c);
    let fix = if commented { None } else { rewrite(src, &c, ind, "->").map(|t| (syntax::end(pat), syntax::end(rhs), t)) };
    out.push(diagnostic(src, &c, fix, commented));
}

fn diagnostic(src: &str, c: &Chain<'_>, fix: Option<(usize, usize, String)>, commented: bool) -> Diagnostic {
    let ifs = c.arms.len();
    let what = if c.is_case { "this `case` on `True` and `False`" } else if ifs == 1 { "this `if`" } else { "this `if` chain" };
    let message = format!("{what} reads better as guards");
    let mut d = if ifs >= 2 { Diagnostic::warning(message) } else { Diagnostic::hint(message) };
    let at = syntax::start(c.keyword);
    let kw = if c.is_case { "case" } else { "if" };
    d = d.label(Span::new(at, at + text(c.keyword, src).len()), format!("the whole body is this `{kw}`"));
    if commented {
        d = d.help("a comment sits between its parts: move it, and the fix can be made");
    }
    if let Some((from, to, text)) = fix {
        d = d.fix(Fix { title: "Write it with guards".into(), applicability: Applicability::Safe, edits: vec![Edit { span: Span::new(from, to), text }] });
    }
    d
}

/// Whether every name a `where` defines is a function: a value would be
/// worked out again for each guard, since a `where` is put around each.
fn where_is_functions(w: &Branch) -> bool {
    kids(w).iter().all(|k| match k {
        Syntax::Leaf(_) => true,
        Syntax::Branch(b) if b.kind == Kind::LaidSemi || b.kind == Kind::WrittenSemi => true,
        // a signature, `g : ..`, or a function
        Syntax::Branch(b) if b.kind == Kind::Line => kids(b).len() == 1 || is_function_line(b),
        _ => false,
    })
}

/// Whether a comment sits in `node` between `from` and `to` outside the
/// chain's conditions and branches: one the rewrite would have to move.
fn gap_comments(src: &str, node: &Branch, from: usize, to: usize, c: &Chain<'_>) -> bool {
    let pieces: Vec<(usize, usize)> =
        c.arms.iter().flat_map(|(a, b)| [a, b]).chain([&c.last]).map(|p| (syntax::start(unparen(p, src)), syntax::end(unparen(p, src)))).collect();
    syntax::comments(node, src).iter().any(|&(f, _)| f >= from && f < to && !pieces.iter().any(|&(s, e)| f >= s && f < e))
}

/// The guards, each on a line `ind` columns in: what replaces the bytes
/// from the end of the left-hand side to the end of the body.
fn rewrite(src: &str, c: &Chain<'_>, ind: usize, arrow: &str) -> Option<String> {
    let pad = " ".repeat(ind);
    let mut out = String::new();
    let piece = |p: &Syntax, out: &str| -> Option<String> {
        // a condition that ends in an `if`, `case`, `let` or lambda keeps
        // its parentheses: bare, it would run on over the guard's arrow
        let bare = unparen(p, src);
        let p = if ends_open(bare) { p } else { bare };
        reindent(text(p, src), column(src, syntax::start(p)), last_column(out))
    };
    let body = |p: &Syntax| -> Option<String> {
        let p = unparen(p, src);
        let t = text(p, src);
        if !t.contains('\n') {
            return Some(format!(" {t}"));
        }
        Some(format!("\n{pad}  {}", reindent(t, column(src, syntax::start(p)), ind + 2)?))
    };
    for (cond, branch) in &c.arms {
        out.push_str(&format!("\n{pad}| "));
        let cond = piece(cond, &out)?;
        out.push_str(&cond);
        out.push_str(&format!(" {arrow}"));
        out.push_str(&body(branch)?);
    }
    out.push_str(&format!("\n{pad}| otherwise {arrow}"));
    out.push_str(&body(c.last)?);
    Some(out)
}

/// Whether `s` ends in an expression that runs on as far as it can, an
/// `if`, `case`, `cocase`, `let`, `handle` or lambda: one that, written
/// before a guard's arrow, would take the arrow as its own.
fn ends_open(s: &Syntax) -> bool {
    let Syntax::Branch(b) = s else { return false };
    if matches!(b.kind, Kind::IfE | Kind::CaseE | Kind::CocaseE | Kind::LetE | Kind::HandleE | Kind::Lam) {
        return true;
    }
    if b.kind == Kind::Paren {
        return false;
    }
    kids(b).into_iter().rev().find(|k| syntax::start(k) < syntax::end(k)).is_some_and(ends_open)
}
