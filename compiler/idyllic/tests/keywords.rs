//! A keyword is never a name, but where the language says it is: a
//! reserved word is refused wherever a name is bound, and a soft one is a
//! name everywhere it does no keyword's work (`idyllic_lexer::keyword`).
//! `otherwise` is neither: it is the prelude's value (`Std.Bool`), and a
//! name that hides it is warned of (`matching.rs`).

use idyllic::pipeline::{self, Evaluation, Options};
use idyllic_diagnostics::{OutputStyle, Severity};
use idyllic_lexer::keyword::{Soft, RESERVED};

/// The reserved words the layout pass gives back as names where they do no
/// keyword's work.
const NAMES_TOO: &[&str] = &["of", "handle"];

fn run(src: &str) -> pipeline::Output {
    pipeline::run(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false })
}

fn errors(out: &pipeline::Output) -> usize {
    out.diagnostics.iter().filter(|d| d.severity == Severity::Error).count()
}

/// The places a name is bound, each in a program that comes to 2: a
/// parameter, a `let`, a `where`, a lambda's and a pattern's.
fn binders(w: &str) -> [String; 5] {
    [
        format!("f : Int -> Int\nf {w} = 2\n\nf 1\n"),
        format!("f : Int\nf = let {w} = 1 in 2\n\nf\n"),
        format!("f : Int\nf = g\n  where {w} = 1\n        g = 2\n\nf\n"),
        format!("(\\{w} -> 2) 1\n"),
        format!("case Just 1 of\n  Just {w} -> 2\n  Nothing -> 3\n"),
    ]
}

#[test]
fn a_reserved_word_is_refused_as_a_name() {
    for w in RESERVED.iter().filter(|w| !NAMES_TOO.contains(w)) {
        for src in binders(w) {
            assert!(errors(&run(&src)) > 0, "`{w}` was taken as a name:\n{src}");
        }
    }
}

#[test]
fn a_soft_keyword_is_a_name_where_it_does_no_keyword_s_work() {
    for w in Soft::ALL.iter().map(|k| k.word()).chain(NAMES_TOO.iter().copied()) {
        for src in binders(w) {
            let out = run(&src);
            assert_eq!(errors(&out), 0, "`{w}` was refused as a name:\n{src}\n{:#?}", out.diagnostics);
            assert!(matches!(&out.evaluation, Some(Evaluation::Value(v)) if v.to_string() == "2"), "{src}\n{:?}", out.evaluation);
        }
    }
}

#[test]
fn otherwise_is_no_keyword() {
    assert!(!RESERVED.contains(&"otherwise"));
    assert_eq!(Soft::of("otherwise"), None);
}
