//! `let-chain`: one `let` block, not a chain of `let ... in let` (docs/
//! STYLE.md, Chris, 2026-12-24).
//!
//! Fires where the body after a `let` block's `in` is itself a `let`, with
//! nothing but layout between, and the blocks can be one: the fix makes one
//! block of as many of the chain's blocks as can be. Quiet where joining
//! would change what the program means:
//!
//! - **Shadowing**: a later block binds a name an earlier one binds.
//! - **Capture**: a block's declarations are one group, so joined, an
//!   earlier line would see a later block's names. The rule stays quiet if
//!   a later block binds any name written anywhere in the earlier ones,
//!   which covers a parameter or a type variable of the same name; it asks
//!   no renamer, so it may stay quiet where joining would have been fine.
//! - **Unboxing**, `let [x] = e`, which takes a single binding.
//!
//! No fix where a comment sits between the blocks, or a block is written
//! in braces.

use crate::syntax::{self, column, is_token, kids, reindent, text, tokens, unwrap};
use crate::Context;
use idyllic_diagnostics::{Applicability, Diagnostic, Edit, Fix};
use idyllic_format::tree::{Branch, Kind, Syntax};
use idyllic_span::Span;
use std::collections::HashSet;

pub fn check(cx: &Context<'_>, out: &mut Vec<Diagnostic>) {
    walk(cx.text, cx.tree, out);
}

fn walk(src: &str, s: &Syntax, out: &mut Vec<Diagnostic>) {
    let Syntax::Branch(b) = s else { return };
    if b.kind == Kind::LetE {
        if let Some(rest) = chain(src, b, out) {
            // what the chain could not take in, as a chain of its own
            walk(src, rest, out);
            return;
        }
    }
    for k in &b.kids {
        walk(src, k, out);
    }
}

/// A `let` block: its lines, and its body after `in`.
struct Block<'t> {
    node: &'t Branch,
    lines: Vec<&'t Branch>,
    body: &'t Syntax,
    /// laid out by its lines, not written in braces
    laid: bool,
}

fn block<'t>(src: &str, b: &'t Branch) -> Option<Block<'t>> {
    let k = kids(b);
    let (first, last) = (k.first()?, k.last()?);
    if !is_token(first, src, "let") || k.len() < 3 || !is_token(k[k.len() - 2], src, "in") {
        return None;
    }
    let laid = matches!(k.get(1), Some(Syntax::Leaf(l)) if l.kind == Kind::OpenLaid);
    let lines = k[1..k.len() - 2].iter().filter_map(|l| syntax::branch(l).filter(|l| l.kind == Kind::Line)).collect();
    Some(Block { node: b, lines, body: last, laid })
}

/// The names a line binds: a definition's name, or every name in a pattern.
fn binds(src: &str, line: &Branch) -> Vec<String> {
    let Some(lhs) = kids(line).first().copied() else { return Vec::new() };
    let mut toks = Vec::new();
    // a signature's: the name before its `:`
    let signature = match lhs {
        Syntax::Branch(op) => match kids(op)[..] {
            [name, Syntax::Branch(annot)] if annot.kind == Kind::Annot => Some(name),
            _ => None,
        },
        Syntax::Leaf(_) => None,
    };
    tokens(signature.unwrap_or(lhs), &mut toks);
    let lower: Vec<String> = toks.iter().filter(|t| t.0 == Kind::Lower).map(|t| src[t.1..t.2].to_string()).collect();
    if syntax::is_function_line(line) || toks.first().is_some_and(|t| t.0 == Kind::Lower) {
        lower.into_iter().take(1).collect()
    } else {
        lower
    }
}

/// Every name written in a block's lines.
fn written(src: &str, lines: &[&Branch]) -> HashSet<String> {
    let mut toks = Vec::new();
    for l in lines {
        tokens(&Syntax::Branch((*l).clone()), &mut toks);
    }
    toks.iter().filter(|t| t.0 == Kind::Lower).map(|t| src[t.1..t.2].to_string()).collect()
}

/// Whether a line unboxes, `[x] = e`.
fn unboxes(line: &Branch) -> bool {
    kids(line).first().is_some_and(|lhs| syntax::branch(unwrap(lhs)).is_some_and(|b| matches!(b.kind, Kind::BoxA | Kind::SeqA)))
}

/// Report the chain that starts at `b`, if it is one, and give back what it
/// could not take in: the `let` its joined blocks end at, to look at again.
fn chain<'t>(src: &str, b: &'t Branch, out: &mut Vec<Diagnostic>) -> Option<&'t Syntax> {
    let first = block(src, b)?;
    let mut blocks = vec![first];
    let mut seen: HashSet<String> = written(src, &blocks[0].lines);
    loop {
        let last = blocks.last().expect("one");
        let Some(next_b) = syntax::branch(last.body).filter(|n| n.kind == Kind::LetE) else { break };
        let Some(next) = block(src, next_b) else { break };
        let names: Vec<String> = next.lines.iter().flat_map(|l| binds(src, l)).collect();
        let boxed = last.lines.iter().chain(&next.lines).any(|l| unboxes(l));
        if boxed || names.iter().any(|n| seen.contains(n)) || next.lines.is_empty() {
            break;
        }
        seen.extend(written(src, &next.lines));
        blocks.push(next);
    }
    if blocks.len() < 2 {
        return None;
    }
    let inner = &blocks[1];
    let at = syntax::start(&Syntax::Branch(inner.node.clone()));
    let mut d = Diagnostic::warning("a `let ... in let` chain: one `let` block says it")
        .label(Span::new(at, at + 3), "this `let` can join the block before it");
    let body = blocks.last().expect("two").body;
    let from = b.from;
    let to = syntax::start(body);
    let commented = syntax::comments(b, src).iter().any(|&(f, _)| f >= from && f < to && !blocks.iter().flat_map(|bl| &bl.lines).any(|l| f >= l.from && f < syntax::end(&Syntax::Branch((*l).clone()))));
    if commented {
        d = d.help("a comment sits between the blocks: move it, and the fix can be made");
    } else if blocks.iter().all(|bl| bl.laid) {
        if let Some(text) = joined(src, b, &blocks) {
            d = d.fix(Fix { title: "Join the `let` blocks".into(), applicability: Applicability::Safe, edits: vec![Edit { span: Span::new(from, to), text }] });
        }
    }
    out.push(d);
    Some(body)
}

/// The blocks as one, a line each a level in from the `let`, and `in` under
/// it: what replaces the bytes from the first `let` to the body.
fn joined(src: &str, b: &Branch, blocks: &[Block<'_>]) -> Option<String> {
    let base = column(src, b.from);
    let ind = base + 2;
    let mut out = String::from("let");
    for l in blocks.iter().flat_map(|bl| &bl.lines) {
        let line = Syntax::Branch((*l).clone());
        let t = reindent(text(&line, src), column(src, l.from), ind)?;
        out.push_str(&format!("\n{}{t}", " ".repeat(ind)));
    }
    out.push_str(&format!("\n{}in ", " ".repeat(base)));
    Some(out)
}
