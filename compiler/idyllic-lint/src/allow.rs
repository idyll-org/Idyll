//! `@allow("rule")`: a lint turned off where it is written.
//!
//! On its own line above a declaration, it is that declaration's: the item
//! it is on, and the equations after a signature that define the same
//! name. At the top of a file with a blank line after it, as `@linear` is
//! written, it is the whole module's:
//!
//! ```idris
//! @allow("repeated-path")
//!
//! @allow("guards")
//! step : Int -> Int
//! step n = if n < 0 then 0 else n
//! ```
//!
//! Over a local definition, in a `where` or a `let`, it is that
//! definition's, in the same way.
//!
//! There is no comment form, `-- lint: allow`: a mistyped comment does
//! nothing, and a mistyped attribute is reported (`unknown-lint`).

use crate::rules;
use idyllic_diagnostics::Diagnostic;
use idyllic_format::tree::{Branch, Kind, Syntax};
use idyllic_span::Span;

/// Where each rule is turned off in a file.
#[derive(Debug, Default)]
pub struct Allowed {
    /// The rules the whole module allows.
    module: Vec<String>,
    /// Each declaration's: the bytes it covers, and the rules it allows.
    declarations: Vec<(usize, usize, Vec<String>)>,
    /// An `@allow` of a name no rule has, reported as such.
    pub unknown: Vec<Diagnostic>,
}

impl Allowed {
    pub fn of(text: &str, tree: &Syntax) -> Allowed {
        let mut found = Allowed::default();
        if let Syntax::Branch(file) = tree {
            found.scan(text, &file.kids, true);
        }
        found
    }

    /// Whether `rule` is allowed at byte `at`.
    pub fn allows(&self, rule: &str, at: usize) -> bool {
        self.module.iter().any(|r| r == rule)
            || self.declarations.iter().any(|(from, to, rs)| (*from..*to).contains(&at) && rs.iter().any(|r| r == rule))
    }

    fn scan(&mut self, text: &str, kids: &[Syntax], top: bool) {
        // (a top-level item's attribute lines are the item's; a local
        // definition's, in a `where` or a `let`, are its line's)
        let items: Vec<&Branch> = kids
            .iter()
            .filter_map(|k| match k {
                Syntax::Branch(b) if matches!(b.kind, Kind::Item | Kind::Line) => Some(b),
                _ => None,
            })
            .collect();
        for (i, item) in items.iter().enumerate() {
            // which of its attribute lines are the module's: those up to the
            // last one with a blank line after it, in the file's first item
            let module_until = if top && i == 0 { last_before_blank(text, &item.kids) } else { None };
            let mut own = Vec::new();
            for (j, kid) in item.kids.iter().enumerate() {
                let Syntax::Branch(line) = kid else { continue };
                if line.kind != Kind::AttrLine {
                    continue;
                }
                let Some(names) = self.allow_names(text, line) else { continue };
                if module_until.is_some_and(|m| j <= m) {
                    self.module.extend(names);
                } else {
                    own.extend(names);
                }
            }
            if !own.is_empty() {
                let mut to = branch_end(item);
                if let Some(name) = item_name(text, item) {
                    for next in &items[i + 1..] {
                        if item_name(text, next).as_deref() != Some(name.as_str()) {
                            break;
                        }
                        to = branch_end(next);
                    }
                }
                self.declarations.push((item.from, to, own));
            }
        }
        // what is inside them: a module's items, a `where`'s definitions
        for kid in kids {
            match kid {
                Syntax::Branch(b) if b.kind != Kind::AttrLine => self.scan(text, &b.kids, false),
                _ => {}
            }
        }
    }

    /// The rules an attribute line names, if it is an `@allow`; each name no
    /// rule has is reported.
    fn allow_names(&mut self, text: &str, line: &Branch) -> Option<Vec<String>> {
        let name = line.kids.iter().find(|k| matches!(k.kind(), Kind::Lower | Kind::Upper))?;
        if name.text(text) != "allow" {
            return None;
        }
        let mut names = Vec::new();
        let mut strings = Vec::new();
        leaves(&Syntax::Branch(line.clone()), &mut |l| {
            let t = &text[l.0..l.1];
            if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
                strings.push((l, t[1..t.len() - 1].to_string()));
            }
        });
        for ((from, to), rule) in strings {
            if rules::rule(&rule).is_some() {
                names.push(rule);
            } else {
                let known: Vec<&str> = rules::RULES.iter().map(|r| r.name).collect();
                self.unknown.push(
                    Diagnostic::warning(format!("no lint is called `{rule}`"))
                        .code("unknown-lint")
                        .label(Span::new(from, to), "`@allow` names a lint")
                        .help(format!("the lints are {}", known.join(", "))),
                );
            }
        }
        Some(names)
    }
}

/// The index, among `kids`, of the last attribute line with a blank line
/// between it and what comes after it.
pub(crate) fn last_before_blank(text: &str, kids: &[Syntax]) -> Option<usize> {
    let mut last = None;
    for (j, kid) in kids.iter().enumerate() {
        if kid.kind() != Kind::AttrLine {
            if !kid.is_trivia() {
                break;
            }
            continue;
        }
        let blank = kids[j + 1..]
            .iter()
            .take_while(|k| k.is_trivia())
            .any(|k| k.kind() == Kind::Space && k.text(text).matches('\n').count() >= 2);
        if blank {
            last = Some(j);
        }
    }
    last
}

/// The name an item declares or defines: the first name in it after its
/// attributes (`f` of `f : Int -> Int` and of `f x = x`, `T` of `data T`).
fn item_name(text: &str, item: &Branch) -> Option<String> {
    let first = item.kids.iter().find(|k| !k.is_trivia() && !matches!(k.kind(), Kind::AttrLine | Kind::UseAttr))?;
    let mut name = None;
    first_leaf(first, &mut |kind, from, to| {
        if name.is_none() && matches!(kind, Kind::Lower | Kind::Upper) {
            name = Some(text[from..to].to_string());
        }
    });
    name
}

fn first_leaf(s: &Syntax, f: &mut impl FnMut(Kind, usize, usize)) {
    match s {
        Syntax::Leaf(l) => f(l.kind, l.from, l.to),
        Syntax::Branch(b) => b.kids.iter().for_each(|k| first_leaf(k, f)),
    }
}

/// Every token under `s` that is not trivia, as the bytes it covers.
fn leaves(s: &Syntax, f: &mut impl FnMut((usize, usize))) {
    match s {
        Syntax::Leaf(l) if !l.kind.is_trivia() => f((l.from, l.to)),
        Syntax::Leaf(_) => {}
        Syntax::Branch(b) => b.kids.iter().for_each(|k| leaves(k, f)),
    }
}

/// Where a node ends: its last token's end.
pub fn end(s: &Syntax) -> usize {
    match s {
        Syntax::Leaf(l) => l.to,
        Syntax::Branch(b) => branch_end(b),
    }
}

pub fn branch_end(b: &Branch) -> usize {
    b.kids.last().map_or(b.from, end)
}
