//! Write every program of the test corpora that runs, as the Cut it is
//! lowered to, with what running it gives: the corpus the Cut
//! repository's reference interpreter, and Glade and Silo, check themselves
//! against (the back end's steps 3 and 4).
//!
//! ```sh
//! cargo run --release --example cut_corpus -- <directory>
//! ```
//!
//! Each program is two files: `NAME.cut`, the Cut and nothing else, as
//! `docs/CUT.md` has it (it has no comments); and `NAME.expect`, the Idyll
//! source (`-- |` lines), what running it printed (`prints:`, a line each),
//! what its answer is written as (`answer:`, which the Cut's `answer str`
//! prints), and how it ended (`exit:`); and `nondeterministic` if it uses
//! random numbers or the clock, when only how it ended can be checked. What
//! is expected is what the reference interpreter, Idyll's specification,
//! computes: it lives here, beside the interpreter, so that no runtime is
//! checked against itself. Programs with handlers of their own go in
//! `handlers/`, those whose only effects are the world's in `world/`, and
//! the rest in `pure/`; one that does not lower is listed, with why, in
//! `not-lowered.txt`.

use corpora::{FUEL, OPTIONS};
use idyll_eval::EvalError;
use idyllic::pipeline::{self, Mode};
use idyllic_world::World;
use std::path::PathBuf;

#[path = "../tests/support/corpora.rs"]
#[allow(dead_code)]
mod corpora;

#[path = "../../compiler/idyllic/tests/support/tutorial_examples.rs"]
#[allow(dead_code)]
mod tutorial_examples;

/// What is written of a program.
enum Written {
    /// nothing: it does not check, or running it comes to no answer
    Nothing,
    /// why it does not lower
    NotLowered(String),
    /// the group it goes in, its Cut, and what to expect
    Cut { group: usize, cut: String, expect: String },
}

const GROUPS: [&str; 3] = ["pure", "world", "handlers"];

fn main() {
    let Some(dir) = std::env::args().nth(1).map(PathBuf::from) else {
        eprintln!("usage: cut_corpus <directory>");
        std::process::exit(2);
    };
    // what was written before goes first: a program the corpora no longer
    // give (or give under another name, as a tutorial example moved) is gone
    for group in GROUPS {
        for entry in std::fs::read_dir(dir.join(group)).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "cut" || e == "expect") {
                std::fs::remove_file(&path).expect("the file can be removed");
            }
        }
    }
    let mut written: Vec<(String, Written)> = Vec::new();
    for corpus in ["handwritten", "tutorial", "families", "idioms"] {
        written.extend(corpora::each(corpora::corpus(corpus), |p| (p.name.clone(), what_is_written(&p.source))));
    }
    // and every entry of the tutorial's sessions that checks, as the program
    // the session has made by then
    let sessions = corpora::each(corpora::sessions(), |entries: &Vec<corpora::Program>| {
        corpora::in_session(entries, |session, entry| {
            let entered = session.enter_in(&entry.source, &OPTIONS, Mode::Lower);
            // (compiled whole: an entry's own Cut names the session's earlier
            // ones as packages of theirs)
            let made = if entered.output.has_errors() { Written::Nothing } else { what_is_written(&entered.source) };
            (entry.name.clone(), made)
        })
    });
    written.extend(sessions.into_iter().flatten());
    let mut counts = [0; 3];
    let mut not_lowered = String::new();
    for group in GROUPS {
        std::fs::create_dir_all(dir.join(group)).expect("the directory can be made");
    }
    for (name, made) in &written {
        match made {
            Written::Nothing => {}
            Written::NotLowered(why) => not_lowered.push_str(&format!("{name}: {why}\n")),
            Written::Cut { group, cut, expect } => {
                let at = dir.join(GROUPS[*group]);
                std::fs::write(at.join(format!("{name}.cut")), cut).expect("the file can be written");
                std::fs::write(at.join(format!("{name}.expect")), expect).expect("the file can be written");
                counts[*group] += 1;
            }
        }
    }
    std::fs::write(dir.join("not-lowered.txt"), &not_lowered).expect("the file can be written");
    let [pure, world, handlers] = counts;
    println!(
        "{pure} pure programs, {world} with the world's effects, {handlers} with handlers, in {}; {} not lowered",
        dir.display(),
        not_lowered.lines().count()
    );
}

/// Program `src`, if it runs to an answer: its Cut, and what to expect.
fn what_is_written(src: &str) -> Written {
    let out = pipeline::compile(src, &OPTIONS);
    if out.has_errors() {
        return Written::Nothing;
    }
    let Some(checked) = &out.checked else { return Written::Nothing };
    let mut world = World::captured();
    let result = idyll_eval::evaluate_in(checked, FUEL, &mut world);
    let printed = world.into_output();
    let (answer, exit) = match result {
        Some(Ok(o)) => (o.answer.filter(|_| !out.ran_main && !corpora::type_only(src)), 0),
        Some(Err(EvalError::Exited(code))) => (None, code),
        // (a program that runs out of steps, or stops, pins nothing down;
        // one that only declares has nothing to run)
        _ => return Written::Nothing,
    };
    let Some(cut) = &out.cut else { return Written::NotLowered(out.not_lowered.join("; ")) };
    let group = match (cut.contains("handle {"), cut.contains("perform ")) {
        (true, _) => 2,
        (false, true) => 1,
        (false, false) => 0,
    };
    let mut expect = String::new();
    for line in src.trim_end().lines() {
        expect.push_str(&format!("-- | {line}\n"));
    }
    for line in printed.lines() {
        expect.push_str(&format!("prints: {line}\n"));
    }
    // the last line printed, when no newline ends it, is followed by the
    // answer on the same line of output
    if !printed.is_empty() && !printed.ends_with('\n') {
        expect.push_str("unterminated\n");
    }
    if let Some(answer) = answer {
        expect.push_str(&format!("answer: {answer}\n"));
    }
    expect.push_str(&format!("exit: {exit}\n"));
    // what a random number or the clock gave cannot be expected again: only
    // how it ended can
    if ["Random.", "Entropy.", "Time.now", "Time.monotonic"].iter().any(|op| cut.contains(&format!("perform idyll:Prelude/{op}"))) {
        expect.push_str("nondeterministic\n");
    }
    Written::Cut { group, cut: cut.clone(), expect }
}
