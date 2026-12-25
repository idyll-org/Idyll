//! The two machines of the back end's papers, held to the specification on
//! every program the compiler lowers today.
//!
//! Each program of the test corpora, and each entry of the tutorial's REPL
//! sessions, is compiled as it is now and run four ways, which have to agree:
//!
//! | | what it is | what a disagreement points at |
//! |---|---|---|
//! | the CEK machine (`idyll_eval`) | Core run directly: the specification | nothing: it is the answer |
//! | the Cut reference interpreter (Glade's `cut::interp`) | Cut run by cut elimination, as `docs/CUT.md` says it means | the lowering of Core to Cut |
//! | the AxCut machine (Glade's `axcut::machine`), as written | Cut lowered to AxCut (Schuster et al., _Compiling Classical Sequent Calculus to Stock Hardware_, OOPSLA 2025) and run, every binder held to its representation | the lowering to AxCut, or Cut that holds a value at the wrong representation |
//! | the AxCut machine, optimized | the same, after `cut::lower::optimized` (specializing, inlining, tail calls under a constructor) | those passes |
//!
//! Glade and Silo, which run what ships, are held to the same answers by
//! `tests/spec.rs` and by the Cut corpus. These machines are where a
//! disagreement is easiest to read: they run the IRs as they are written, so
//! a miscompile shows as the first rule that does not apply rather than as a
//! wrong number at the end. And, unlike the checked-in corpus, what is run here
//! is the Cut the compiler writes today, so a new feature is checked the day
//! it lowers.
//!
//! The interpreter is held to everything a program prints and answers, and to
//! how it ends. The machine prints straight to standard output, so it is held
//! to the answer of a program that prints nothing and ends normally. A program
//! that uses random numbers or the clock is held to how it ended, and one the
//! specification cannot finish in its budget of steps is left out, as the
//! corpus leaves it out.

use idyll_eval::EvalError;
use idyllic::pipeline::{self, Mode, Options, Output};
use idyllic_diagnostics::OutputStyle;
use idyllic_world::World;
use std::path::Path;

/// Steps the specification is given, as `tests/spec.rs` gives them.
const FUEL: u64 = 5_000_000;

/// Steps the AxCut machine is given.
const MACHINE_FUEL: u64 = 500_000_000;

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

#[path = "../../compiler/idyllic/tests/support/tutorial_examples.rs"]
#[allow(dead_code)]
mod tutorial_examples;

/// The programs the AxCut machine is known to disagree on, each named by a
/// line of its source (a name by its place in a corpus or the tutorial moves
/// when another program is added before it) and with why. An entry no
/// failing program has fails the test, as one no program has at all does, so
/// that the list is only ever what is wrong today.
const MACHINE_KNOWN_FAILURES: &[(&str, &str)] = &[
    ("-- a local signature still waiting for what its number is, and one that is not", ERASED_AS_TYPED),
    ("-- what waits for a proof does nothing until it has one: a native, a function and a lambda, each with only erased arguments to come", ERASED_AS_TYPED),
    ("-- a function of an erased argument is one wherever it goes: between others, where the result may be a function, a constructor with an erased field, a function whose result is made after its first argument", ERASED_AS_TYPED),
    ("-- what is called with something to free where its parameter is erased frees it", ERASED_AS_TYPED),
    ("-- a number in a local signature, a constructor's or an operation's is read there, and the rest of it is as it would be without", ERASED_AS_TYPED),
    ("(\\(n : [0] Int) -> 5) (6 * 7)", ERASED_AS_TYPED),
];

/// Whether `src` has `line` as one of its lines.
fn has_line(src: &str, line: &str) -> bool {
    src.lines().any(|l| l.trim() == line)
}

const ERASED_AS_TYPED: &str = "an erased parameter of a function that is a value is bound at its \
     type's representation, and its callers give it `()`";

/// What the specification says a program does.
struct Spec {
    /// What it writes to standard output: what it printed, then its answer.
    output: String,
    /// Its answer, as its Cut's `answer str` writes it.
    answer: Option<String>,
    /// Whether it printed anything on the way.
    printed: bool,
    /// Its exit status.
    status: i64,
    /// Whether only how it ended can be expected again.
    nondeterministic: bool,
}

/// What the specification makes of `out`, when it ends within its budget.
fn spec(out: &Output) -> Option<Spec> {
    let checked = out.checked.as_ref()?;
    let mut world = World::captured();
    let result = idyll_eval::evaluate_in(checked, FUEL, &mut world);
    let printed = world.into_output();
    let (answer, status) = match result? {
        Ok(o) => (o.answer.filter(|_| !out.ran_main), 0),
        Err(EvalError::Exited(code)) => (None, i64::from(code)),
        // a program stopped by an error of its own, or that runs out of
        // steps, pins nothing down
        Err(_) => return None,
    };
    let cut = out.cut.as_deref()?;
    let nondeterministic =
        ["Random.", "Entropy.", "Time.now", "Time.monotonic"].iter().any(|op| cut.contains(&format!("perform idyll:Prelude/{op}")));
    Some(Spec {
        output: format!("{printed}{}", answer.as_deref().unwrap_or("")),
        answer,
        printed: !printed.is_empty(),
        status,
        nondeterministic,
    })
}

/// What one program came to, on each machine.
#[derive(Default)]
struct Tally {
    compared: usize,
    on_the_machine: usize,
    unhandled: usize,
    failures: Vec<String>,
    machine_failures: Vec<(String, String, String)>,
}

/// `p` lowered to AxCut and run: its answer as text, or why it has none. On
/// a thread of its own with a big stack, as the lowering recurses.
fn on_the_machine(p: cut::Program) -> Result<String, String> {
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(move || {
            let lowered = cut::lower::lower(&p).map_err(|e| format!("does not lower: {e}"))?;
            let answered = match axcut::machine::Machine::run(&lowered, MACHINE_FUEL) {
                Ok(axcut::machine::Value::Str(s)) => Ok(s.to_string()),
                Ok(v) => Err(format!("answers {v}, not a string")),
                Err(e) => Err(e.msg),
            };
            answered
        })
        .expect("a thread starts")
        .join()
        .unwrap_or_else(|_| Err("the machine panicked".into()))
}

/// Hold program `name`'s run on each machine to what the specification says.
fn check(name: &str, src: &str, out: &Output, tally: &mut Tally) {
    if out.has_errors() {
        return;
    }
    let Some(want) = spec(out) else { return };
    let Some(text) = out.cut.as_deref() else { return };
    tally.compared += 1;
    let program = match cut::parse(text) {
        Ok(p) => p,
        Err(e) => {
            tally.failures.push(format!("{name}: its Cut does not read: {e}\n{src}"));
            return;
        }
    };
    // the reference interpreter
    let ran = cut::interp::run(&program, &cut::interp::Options::default());
    match &ran {
        Ok(got) if got.status == want.status && (want.nondeterministic || got.output == want.output) => {}
        Ok(got) => tally.failures.push(format!(
            "{name}: the Cut interpreter printed {:?} with status {}, the specification {:?} with status {}\n{src}",
            got.output, got.status, want.output, want.status
        )),
        Err((e, got)) => tally.failures.push(format!("{name}: the Cut interpreter stops: {e} (after printing {:?})\n{src}", got.output)),
    }
    // the AxCut machine, on what it can be held to
    let Some(answer) = want.answer.as_deref() else { return };
    if want.printed || want.nondeterministic || want.status != 0 || program.answer != cut::Answer::Str {
        return;
    }
    tally.on_the_machine += 1;
    let optimized = cut::lower::optimized(&program);
    for (how, p) in [("as written", program), ("optimized", optimized)] {
        match on_the_machine(p) {
            Ok(got) if got == answer => {}
            Ok(got) => tally.machine_failures.push((name.into(), src.into(), format!("{how}, answers {got:?}, the specification {answer:?}"))),
            // the machine performs what is printed and nothing else of the
            // world: a program that asks more of it is one for a runtime
            Err(e) if e.starts_with("unhandled effect") => {
                tally.unhandled += 1;
                return;
            }
            Err(e) => tally.machine_failures.push((name.into(), src.into(), format!("{how}, stops: {e}"))),
        }
    }
}

fn read(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).replace("\r\n", "\n")
}

#[test]
fn every_program_runs_on_the_papers_machines_as_the_specification_says() {
    let mut tally = Tally::default();
    let mut sources = Vec::new();
    for corpus in ["handwritten", "exhaustive", "tutorial"] {
        let text = read(&format!("../compiler/idyllic/tests/corpus/{corpus}.txt"));
        for (i, src) in text.split("\n%%%\n").enumerate() {
            let name = format!("{corpus}-{i:04}");
            check(&name, src, &pipeline::compile(src, &OPTIONS), &mut tally);
            sources.push(src.to_string());
        }
    }
    let mut session = pipeline::Session::default();
    let mut block = 0;
    for ex in tutorial_examples::examples(&read("../TUTORIAL.md")) {
        if ex.block != block {
            session.reset();
            block = ex.block;
        }
        let entered = session.enter_in(&ex.source, &OPTIONS, Mode::Lower);
        let name = format!("tutorial-md-{:04}", ex.line);
        check(&name, &entered.source, &entered.output, &mut tally);
        sources.push(entered.source.clone());
    }

    // the machine's known failures, held to being what fails today
    let mut known = 0;
    let mut failures = tally.failures;
    for (name, src, why) in &tally.machine_failures {
        match MACHINE_KNOWN_FAILURES.iter().find(|(line, _)| has_line(src, line)) {
            Some(_) => known += 1,
            None => failures.push(format!("{name}: the AxCut machine, {why}\n{src}")),
        }
    }
    for (line, why) in MACHINE_KNOWN_FAILURES {
        if !sources.iter().any(|src| has_line(src, line)) {
            failures.push(format!("{line}\n  listed as known to fail ({why}), and no longer compiled: take it off the list"));
        } else if !tally.machine_failures.iter().any(|(_, src, _)| has_line(src, line)) {
            failures.push(format!("{line}\n  agrees on the AxCut machine, and is listed as known to fail: take it off the list"));
        }
    }
    eprintln!(
        "{} programs compared on the Cut interpreter; {} held to their answers on the AxCut machine, \
         as written and optimized ({} perform what it does not, {known} runs known to fail)",
        tally.compared, tally.on_the_machine, tally.unhandled
    );
    assert!(failures.is_empty(), "{} disagree:\n\n{}", failures.len(), failures.join("\n\n"));
    assert!(tally.compared >= 300, "only {} programs were compared; are the corpora being read?", tally.compared);
}
