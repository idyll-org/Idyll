//! `compare-plus-one`: `x < y + 1` on `Int` is `x <= y` (Chris's decision
//! 2, 2026-12-24).
//!
//! Fires on `a < b + 1`, `a + 1 <= b`, `a <= b - 1` and `a > b - 1` when
//! the checker says `a` is an `Int`, and the comparison stands alone in its
//! operator chain (or beside `and`, `or` or a pipe, which bind more loosely).
//! Quiet on `Float`, where the two differ, and with no facts from the
//! checker.
//!
//! `Int` wraps (`wrapping_add` in `idyllic-builtins`): where `b` is the
//! largest `Int`, `b + 1` is the smallest, and `a < b + 1` is false where
//! `a <= b` is true. So the fix is safe only where what is given or taken
//! the 1 is a literal that does not wrap, and unsafe otherwise.

use crate::syntax::{self, kids, text};
use crate::Context;
use idyllic_diagnostics::{Applicability, Diagnostic, Edit, Fix};
use idyllic_format::tree::{Kind, Syntax};
use idyllic_span::Span;

pub fn check(cx: &Context<'_>, out: &mut Vec<Diagnostic>) {
    walk(cx, cx.tree, out);
}

fn walk(cx: &Context<'_>, s: &Syntax, out: &mut Vec<Diagnostic>) {
    let Syntax::Branch(b) = s else { return };
    if b.kind == Kind::Chain {
        chain(cx, &kids(b), out);
    }
    for k in &b.kids {
        walk(cx, k, out);
    }
}

/// The operators that bind more loosely than a comparison, which may stand
/// beside one.
const LOOSER: &[&str] = &["and", "or", "|>", "<|"];

/// A link's operator and its operand.
fn op<'t>(src: &str, s: &'t Syntax) -> Option<(String, &'t Syntax)> {
    let b = syntax::branch(s).filter(|b| b.kind == Kind::Link)?;
    let [o, operand] = kids(b)[..] else { return None };
    Some((text(o, src).to_string(), operand))
}

fn chain(cx: &Context<'_>, parts: &[&Syntax], out: &mut Vec<Diagnostic>) {
    let src = cx.text;
    let op = |s| op(src, s);
    for i in 0..parts.len() {
        // the first operand is the chain's first, or a looser link's operand
        let (first, before_ok) = if i == 0 {
            (parts[0], true)
        } else {
            match op(parts[i]) {
                Some((o, operand)) => (operand, LOOSER.contains(&o.as_str())),
                None => continue,
            }
        };
        if !before_ok || i + 2 >= parts.len() {
            continue;
        }
        let (Some((o1, second)), Some((o2, third))) = (op(parts[i + 1]), op(parts[i + 2])) else { continue };
        let after_ok = parts.get(i + 3).is_none_or(|p| op(p).is_some_and(|(o, _)| LOOSER.contains(&o.as_str())));
        if !after_ok {
            continue;
        }
        // which of the four, what it is, and which operand the 1 is given to
        let (written, to, one, bumped, lhs, rhs) = match (o1.as_str(), o2.as_str()) {
            ("<", "+") => ("a < b + 1", "<=", third, second, first, second),
            ("+", "<=") => ("a + 1 <= b", "<", second, first, first, third),
            ("<=", "-") => ("a <= b - 1", "<", third, second, first, second),
            (">", "-") => ("a > b - 1", ">=", third, second, first, second),
            _ => continue,
        };
        if text(one, src) != "1" || [first, second, third].iter().any(|p| text(p, src).is_empty()) {
            continue;
        }
        let a = syntax::unwrap(first);
        if cx.facts.type_at(Span::new(syntax::start(a), syntax::end(a))).as_deref() != Some("Int") {
            continue;
        }
        let up = o2 == "+" || o1 == "+";
        let safe = literal(text(bumped, src)).is_some_and(|n| if up { n < i64::MAX } else { n > i64::MIN });
        let from = syntax::start(first);
        let end = syntax::end(parts[i + 2]);
        let new = format!("{} {to} {}", text(lhs, src), text(rhs, src));
        let what = written.replace('a', "x").replace('b', "y");
        let mut d = Diagnostic::warning(format!("`{what}` on `Int` is `x {to} y`"))
            .label(Span::new(from, end), format!("this is `{new}`"))
            .fix(Fix {
                title: format!("Write `{new}`"),
                applicability: if safe { Applicability::Safe } else { Applicability::Unsafe },
                edits: vec![Edit { span: Span::new(from, end), text: new.clone() }],
            });
        if !safe {
            d = d.help("unsafe: `Int` wraps, so at the largest `Int` (or, taking 1, the smallest) the two differ");
        }
        out.push(d);
    }
}

/// The integer a literal writes, if it is one.
fn literal(t: &str) -> Option<i64> {
    let t = t.replace('_', "");
    if let Some(hex) = t.strip_prefix("0x") {
        return i64::from_str_radix(hex, 16).ok();
    }
    t.parse().ok()
}
