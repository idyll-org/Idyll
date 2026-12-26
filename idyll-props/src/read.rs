//! Reading a program as far as its tokens or its syntax, written so that two
//! readings can be compared: no spans, and nothing named after where it is.

use idyllic_diagnostics::Diagnostic;
use idyllic_lexer::token::Token;
use idyllic_span::{LineIndex, Spanned};

/// The compiler's own differential harness: `parsed`, `tokens`.
#[path = "../../compiler/idyllic/tests/support/differential.rs"]
#[allow(dead_code)]
mod harness;
#[path = "../../compiler/idyllic/tests/support/tutorial_examples.rs"]
#[allow(dead_code)]
mod tutorial_examples;

pub use harness::first_difference;

/// What the parser makes of `src`, spans left out; `None` if it does not
/// parse.
pub fn syntax(src: &str) -> Option<String> {
    let dump = harness::parsed(src);
    (dump != "(error)").then(|| unplaced(&dump))
}

/// The tokens of `src`, the layout's among them.
pub fn tokens(src: &str) -> String {
    harness::tokens(src)
}

/// A dump with what is named after where it is in the text -- an instance
/// with no name of its own, `#instance@<offset>`; `_ = e`'s; a section's
/// parameter; what a lambda matches -- named alike.
pub fn unplaced(dump: &str) -> String {
    let mut out = String::with_capacity(dump.len());
    let mut rest = dump;
    let marks = ["#instance@", "#_@", "#section@", "#match@"];
    while let Some((at, mark)) = marks.iter().filter_map(|m| rest.find(m).map(|at| (at, m))).min() {
        let (head, tail) = rest.split_at(at + mark.len());
        out.push_str(head);
        rest = tail.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    out.push_str(rest);
    out
}

/// What each pass of the front end said of `src`, as far as parsing it.
pub struct Front {
    pub lexed: idyllic_lexer::LexOutput,
    pub tokens: Vec<Spanned<Token>>,
    pub diagnostics: Vec<Diagnostic>,
}

/// `src` lexed, laid out and parsed, whatever is wrong with it.
pub fn front(src: &str) -> Front {
    let lexed = idyllic_lexer::tokenize(src);
    let laid = idyllic_layout::layout(&LineIndex::new(src), &lexed.tokens);
    let mut diagnostics = lexed.diagnostics.clone();
    diagnostics.extend(laid.errors.iter().map(|e| e.to_diagnostic()));
    if let Err(problems) = idyllic_parser::parse(src.len(), &laid.tokens) {
        diagnostics.extend(problems);
    }
    Front { lexed, tokens: laid.tokens, diagnostics }
}
