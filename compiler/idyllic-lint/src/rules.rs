//! The rules: one for each rule of section 2 of docs/STYLE.md, by the name
//! `@allow`, `Idyll.toml`'s `[lint]` table and an editor know it by.
//!
//! A rule's check is `None` until it is built: its name is known (so
//! `@allow("ctor-prefix")` is no mistake), and it finds nothing. The order
//! is the style guide's.

use crate::Context;
use idyllic_diagnostics::Diagnostic;

mod compare_plus_one;
mod ctor_prefix;
mod default_grade;
mod guards;
mod let_chain;
mod pipe;
mod repeated_path;
mod unused_binder;

/// Where the style guide is, for a link from a rule to the rule it checks.
pub const STYLE_URL: &str = "https://github.com/idyll-org/Idyll/blob/master/docs/STYLE.md";

pub type Check = fn(&Context<'_>, &mut Vec<Diagnostic>);

pub struct Rule {
    /// `guards`: what `@allow` and `[lint]` name it by.
    pub name: &'static str,
    /// What it asks for, a line.
    pub summary: &'static str,
    /// The heading of the style guide's rule it checks, as written there.
    pub style: &'static str,
    /// That heading's anchor, in [`STYLE_URL`].
    pub anchor: &'static str,
    pub check: Option<Check>,
}

impl Rule {
    /// The style guide's rule, as a link.
    pub fn url(&self) -> String {
        format!("{STYLE_URL}#{}", self.anchor)
    }
}

pub const RULES: &[Rule] = &[
    Rule {
        name: "let-chain",
        summary: "one `let` block, not a chain of `let ... in let`",
        style: "\"One `let` block, not a chain of `let ... in let`\"",
        anchor: "one-let-block-not-a-chain-of-let--in-let",
        check: Some(let_chain::check),
    },
    Rule {
        name: "guards",
        summary: "a definition whose whole body is an `if` chain takes guards",
        style: "\"Guards over `if` and `case`\"",
        anchor: "guards-over-if-and-case",
        check: Some(guards::check),
    },
    Rule {
        name: "repeated-path",
        summary: "`use` a module whose full path is written more than once",
        style: "\"`use` a path you need more than once\"",
        anchor: "use-a-path-you-need-more-than-once",
        check: Some(repeated_path::check),
    },
    Rule {
        name: "ctor-prefix",
        summary: "constructors don't repeat their type's name",
        style: "\"Constructors are not prefixed\"",
        anchor: "constructors-are-not-prefixed",
        check: Some(ctor_prefix::check),
    },
    // (no check: the parser already refuses a lower-case destructor, so a
    // file with one is not read, and there is nothing left to find)
    Rule {
        name: "codata-case",
        summary: "codata destructors are upper case",
        style: "\"Codata destructors are upper case\"",
        anchor: "codata-destructors-are-upper-case",
        check: None,
    },
    Rule {
        name: "compare-plus-one",
        summary: "`x < y + 1` on `Int` is `x <= y`",
        style: "\"`x < y + 1` is `x <= y`\"",
        anchor: "x--y--1-is-x--y",
        check: Some(compare_plus_one::check),
    },
    Rule {
        name: "pipe",
        summary: "a chain of calls on one value is written with `|>`",
        style: "\"Pipes for a chain of calls on one value\"",
        anchor: "pipes-for-a-chain-of-calls-on-one-value",
        check: Some(pipe::check),
    },
    Rule {
        name: "unused-binder",
        summary: "a type names an argument only when a later part of it uses the name",
        style: "\"A type names an argument only when it uses the name\"",
        anchor: "a-type-names-an-argument-only-when-it-uses-the-name",
        check: Some(unused_binder::check),
    },
    Rule {
        name: "default-grade",
        summary: "the grade `[]` is written only where the binder wouldn't have it anyway",
        style: "\"`[]` is written only where it says something\"",
        anchor: "-is-written-only-where-it-says-something",
        check: Some(default_grade::check),
    },
];

/// The rule called `name`.
pub fn rule(name: &str) -> Option<&'static Rule> {
    RULES.iter().find(|r| r.name == name)
}
