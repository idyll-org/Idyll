//! `idyll lint`: the code shapes the style guide's section 2 asks for and
//! `idyll fmt` can't make, because the formatter never adds, removes or
//! reorders a token. An `if` chain that should be guards, a chained
//! `let ... in let`, a full path written twice, a prefixed constructor.
//!
//! One rule engine behind the command line (`idyll lint`), the language
//! server (diagnostics and quick fixes) and CI. Each rule is one rule of
//! docs/STYLE.md, and links back to it ([`rules`]). The rules read the
//! formatter's lossless tree ([`idyllic_format::tree`]), because the parser
//! turns `if` into `case` and keeps no comments; a rule that needs names or
//! types asks the caller through [`Facts`].
//!
//! Every fix is labelled [`Applicability::Safe`] or `Unsafe`, as clippy and
//! ruff do, and [`fixed`] applies them: the edits, the file read again, and
//! set out as `idyll fmt` would. Whether the package still checks is the
//! caller's to ask, as it alone can run the checker.
//!
//! A lint is turned off for a package by its `Idyll.toml`'s `[lint]` table
//! ([`Config`]), and for a declaration or a module by `@allow("rule")`
//! ([`allow`]). docs/LINT.md has all of it.

pub mod allow;
pub mod config;
pub mod fix;
pub mod rules;
mod syntax;

pub use config::{Config, Level};
pub use fix::{fixed, Fixed};
pub use idyllic_diagnostics::{Applicability, Diagnostic, Edit, Fix, Severity};
pub use rules::{Rule, RULES};

use idyllic_format::tree::Syntax;
use idyllic_span::Span;

/// What a rule may ask beyond the tree: what the renamer and the checker
/// know of the file. The command line and the language server answer from
/// the package analysed; with nothing analysed, [`NoFacts`] knows nothing,
/// and a rule that needs a fact stays quiet.
pub trait Facts {
    /// The type of the expression `span` covers, as the checker writes it,
    /// `Int`.
    fn type_at(&self, _span: Span) -> Option<String> {
        None
    }

    /// The module the name written at `span` (just the name, its path left
    /// out) is from, as a `use` writes it: `Std.Collections.Array`.
    fn module_of(&self, _span: Span) -> Option<String> {
        None
    }

    /// The type the name written at `span` (just the name, its path left
    /// out) is declared with, as the checker has it for its definition:
    /// `{a : Type} -> List a` for a polymorphic `none`, where [`type_at`]
    /// says `List Int` where it is used. `None` for a name with no type of
    /// its own (a lambda's parameter), or where nothing is known.
    ///
    /// [`type_at`]: Facts::type_at
    fn declared_type(&self, _span: Span) -> Option<String> {
        None
    }

    /// Every place the name bound at `binder` is written, in this file (its
    /// binding among them, each just the name, its path left out); `None`
    /// if the package writes it anywhere else too.
    fn uses_in_file(&self, _binder: Span) -> Option<Vec<Span>> {
        None
    }

    /// Whether the grade `[]` written at `span` could be left out, its
    /// binder having it anyway and every type staying as it is.
    fn grade_unneeded(&self, _span: Span) -> Option<bool> {
        None
    }
}

/// No facts: only what the tree shows.
pub struct NoFacts;

impl Facts for NoFacts {}

/// What a rule is given: the file, its tree, and the facts about it.
pub struct Context<'a> {
    pub text: &'a str,
    pub tree: &'a Syntax,
    pub facts: &'a dyn Facts,
}

/// What became of linting a file.
#[derive(Debug, Default)]
pub struct Outcome {
    /// What the rules found, in the order of the file, each named by its
    /// rule (`Diagnostic::code`), and the attributes `@allow` names that no
    /// rule has.
    pub diagnostics: Vec<Diagnostic>,
    /// Why the file was not linted, if it was not: it does not parse, or the
    /// formatter's grammar can't read it (a grammar macro's examples, say).
    pub skipped: Option<String>,
}

/// Lint `text` (one file) with the rules `config` turns on.
pub fn lint(text: &str, facts: &dyn Facts, config: &Config) -> Outcome {
    let tree = match idyllic_format::tree_of(text) {
        Ok(tree) => tree,
        Err(problems) => {
            let why = problems.first().map_or_else(|| "it does not parse".to_string(), |p| p.message.clone());
            return Outcome { diagnostics: Vec::new(), skipped: Some(why) };
        }
    };
    lint_tree(text, &tree, facts, config)
}

/// [`lint`], with the tree already read.
pub fn lint_tree(text: &str, tree: &Syntax, facts: &dyn Facts, config: &Config) -> Outcome {
    let allowed = allow::Allowed::of(text, tree);
    let mut diagnostics = allowed.unknown.clone();
    let cx = Context { text, tree, facts };
    for rule in RULES {
        let level = config.level(rule.name);
        if level == Level::Allow {
            continue;
        }
        let Some(check) = rule.check else { continue };
        let mut found = Vec::new();
        check(&cx, &mut found);
        for mut d in found {
            if allowed.allows(rule.name, d.primary_span().start) {
                continue;
            }
            d.code = Some(rule.name.to_string());
            if level == Level::Deny && d.severity == Severity::Warning {
                d.severity = Severity::Error;
            }
            d.help.push(format!("see docs/STYLE.md, {}", rule.style));
            diagnostics.push(d);
        }
    }
    diagnostics.sort_by_key(|d| (d.primary_span().start, d.code.clone()));
    Outcome { diagnostics, skipped: None }
}
