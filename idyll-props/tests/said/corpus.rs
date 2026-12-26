//! What is said of every program of the corpora: of one it takes, the types
//! of its declarations and of its expression; of one it refuses, each error,
//! with its place and its words. The corpora are otherwise compared, one
//! engine with another, and a program that began to be refused, or was
//! refused in other words or in another place, went unseen.

use crate::{in_parallel, quoted, snapshot, unplaced, OPTIONS};
use idyll_props::seeds::{self, Seed, CORPORA};
use idyllic::pipeline;
use idyllic_diagnostics::{Diagnostic, Severity};
use idyllic_span::{LineIndex, SourceMap, Span};
use std::fmt::Write;

pub fn names() -> impl Iterator<Item = String> {
    CORPORA.iter().map(|c| format!("corpus-{c}"))
}

/// Where a label is: its line and columns, in the program; in another file,
/// which one, as where in it is moved by any change to it.
fn place(span: Span, sources: &SourceMap) -> String {
    let Some((file, at)) = sources.locate(span.start) else { return "nowhere".to_string() };
    let file = sources.file(file);
    if !std::ptr::eq(file, &sources.files()[0]) {
        return format!("in {}", file.name);
    }
    let index = LineIndex::new(&file.text);
    let ((line, from), (last, to)) = (index.line_col(at), index.line_col(at + span.len()));
    if line == last {
        format!("{line}:{from}-{to}")
    } else {
        format!("{line}:{from}-{last}:{to}")
    }
}

/// `text`, its lines after the first set in by `by`.
fn set_in(text: &str, by: usize) -> String {
    text.replace('\n', &format!("\n{}", " ".repeat(by)))
}

/// A diagnostic: a line for its message, each label and each help.
fn told(d: &Diagnostic, sources: &SourceMap) -> String {
    let severity = match d.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Hint => "hint",
    };
    let mut out = format!("{severity}: {}\n", d.message);
    for l in &d.labels {
        // (what the parser would have taken is another list with every form
        // the grammar gains, in hundreds of these: `read-parser` has it)
        let message = match d.message.as_str() {
            "parse error" => l.message.split(" expected ").next().unwrap_or_default(),
            _ => &l.message,
        };
        let _ = writeln!(out, "  {} {}", place(l.span, sources), set_in(message, 4));
    }
    for h in &d.help {
        let _ = writeln!(out, "  help: {}", set_in(h, 4));
    }
    out
}

/// A program, and what is said of it.
fn verdict(seed: &Seed) -> String {
    let out = pipeline::check(&seed.text, &OPTIONS);
    let mut said = String::new();
    for d in &out.diagnostics {
        said += &told(d, &out.sources);
    }
    if !out.has_errors() {
        for (name, ty) in &out.decls {
            let _ = writeln!(said, "{name} : {}", set_in(ty, 2));
        }
        if let Some(ty) = &out.body_type {
            let _ = writeln!(said, ": {}", set_in(ty, 2));
        }
    }
    quoted(&seed.text) + &unplaced(&said)
}

/// One corpus, all of it, a blank line after each program.
fn hold(name: &str) {
    let programs = seeds::corpus(name);
    snapshot(&format!("corpus-{name}"), &in_parallel(&programs, verdict).join("\n"));
}

#[test]
fn what_is_said_of_handwritten() {
    hold("handwritten");
}

#[test]
fn what_is_said_of_families() {
    hold("families");
}

#[test]
fn what_is_said_of_idioms() {
    hold("idioms");
}

#[test]
fn what_is_said_of_exhaustive() {
    hold("exhaustive");
}

#[test]
fn what_is_said_of_tutorial() {
    hold("tutorial");
}
