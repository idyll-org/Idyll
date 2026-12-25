//! `README.md`'s Idyll is what it says it is: every ```` ```idris ```` block
//! in it is a whole program, and checks as shown with nothing to say.
//!
//! The block under *Known gaps* is there because it checks and should not.
//! When the checker refuses it, this fails: take the gap out of the README.

use idyllic::pipeline::{self, Options};
use idyllic_diagnostics::OutputStyle;

/// The fenced `idris` blocks of `markdown`, each with the line it starts on.
fn programs(markdown: &str) -> Vec<(usize, String)> {
    let mut programs = Vec::new();
    let mut lines = markdown.lines().enumerate();
    while let Some((at, line)) = lines.next() {
        if line == "```idris" {
            let block: Vec<&str> = lines.by_ref().map(|(_, l)| l).take_while(|l| *l != "```").collect();
            programs.push((at + 2, block.join("\n") + "\n"));
        }
    }
    programs
}

#[test]
fn every_program_in_the_readme_checks() {
    let programs = programs(&include_str!("../../../README.md").replace("\r\n", "\n"));
    assert!(programs.len() >= 2, "only found {} programs; has the format changed?", programs.len());
    for (line, src) in programs {
        let out = pipeline::check(&src, &Options { debug: false, style: OutputStyle::PLAIN, live: false });
        let said: Vec<String> = out.diagnostics.iter().map(|d| format!("{}: {:?}", d.message, d.labels)).collect();
        assert!(said.is_empty(), "README.md:{line}\n{src}\n{said:#?}");
    }
}
