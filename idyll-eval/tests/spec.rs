//! The reference interpreter is the specification: every program the
//! compiler runs must come to the answer the interpreter computes.
//!
//! What is checked, for every well-typed program in the corpus:
//!
//! * the program, lowered to Cut and run on Glade, Idyll's bytecode VM, as
//!   every Idyll program is run, agrees with the interpreter;
//! * its Cut holds each value as what takes it says one is, seen without
//!   running it and as it runs;
//! * and the interpreter never gets stuck: a program that type checks has
//!   somewhere to go at every step.
//!
//! Agreement is on the answer as the REPL shows it, on there being nothing
//! to show (a function, a type), and on what was printed. A program that
//! ends itself agrees on its exit code, and one stopped by an error of its
//! own (dividing by zero, a failed test) on being stopped: Glade words the
//! error its own way. Neither side can decide whether a program stops: the
//! interpreter gets a generous budget of steps, and a program that exhausts
//! it is taken to diverge, which whatever Glade does agrees with. A program
//! that uses random numbers or the clock agrees only on how it ended.
//!
//! The corpus is the compiler's test corpus and every REPL session in the
//! tutorial.  (Not the benchmarks: they are sized for native code, and would
//! only ever run out of fuel here.) It needs `glade` on the path, as
//! running any Idyll program does.

use idyllic::pipeline::{self, Evaluation, Options, Output, Session};
use idyllic_cut::run::Outcome;
use idyllic_diagnostics::OutputStyle;
use idyllic_world::World;
use std::path::Path;

/// Steps the interpreter is given.
const FUEL: u64 = 5_000_000;

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// An answer, as both sides give it.
#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Shown(String),
    Opaque,
    Diverges,
    /// the program ended itself, with `exit`, and this code
    Exited(i32),
    /// an error of the program's own stopped it
    Stopped,
    /// what was printed on the way to the answer
    Printed(String, Box<Answer>),
}

fn answer(printed: String, shown: Option<String>) -> Answer {
    printing(printed, shown.map_or(Answer::Opaque, Answer::Shown))
}

fn printing(printed: String, answer: Answer) -> Answer {
    if printed.is_empty() {
        answer
    } else {
        Answer::Printed(printed, Box::new(answer))
    }
}

/// How it ended, without what was printed on the way.
fn ending(answer: Answer) -> Answer {
    match answer {
        Answer::Printed(_, answer) => ending(*answer),
        other => other,
    }
}

/// The same, with what it came to, if a value, left unshown.
fn unanswered(answer: Answer) -> Answer {
    match answer {
        Answer::Shown(_) => Answer::Opaque,
        Answer::Printed(printed, answer) => Answer::Printed(printed, Box::new(unanswered(*answer))),
        other => other,
    }
}

fn reference(out: &Output) -> Result<Option<Answer>, String> {
    let Some(checked) = &out.checked else { return Ok(None) };
    use idyll_eval::EvalError;
    let mut world = World::captured();
    let result = idyll_eval::evaluate_in(checked, FUEL, &mut world);
    let printed = world.into_output();
    match result {
        None => Ok(None),
        Some(Ok(o)) => Ok(Some(answer(printed, o.answer))),
        Some(Err(EvalError::OutOfFuel)) => Ok(Some(Answer::Diverges)),
        Some(Err(EvalError::Exited(code))) => Ok(Some(printing(printed, Answer::Exited(code)))),
        Some(Err(EvalError::TestFailed(_) | EvalError::Stopped(_))) => Ok(Some(printing(printed, Answer::Stopped))),
        Some(Err(e)) => Err(e.to_string()),
    }
}

/// Hold one program's run on Glade to the specification.  Returns whether
/// there was anything to compare.
fn check(what: &str, src: &str, out: &Output, failures: &mut Vec<String>) -> bool {
    if out.has_errors() {
        return false;
    }
    let spec = match reference(out) {
        Ok(Some(spec)) => spec,
        Ok(None) => return false,
        Err(why) => {
            failures.push(format!("{what}: the reference interpreter got {why}
{src}"));
            return true;
        }
    };
    if spec == Answer::Diverges {
        return true;
    }
    if let Some(why) = out.cut.as_deref().and_then(|cut| ill_held(src, cut)) {
        failures.push(format!("{what}: {why}\n{src}"));
        return true;
    }
    // a program run for its `main` answers nothing on Glade, which the
    // interpreter shows as `main`'s `()`
    let spec = if out.ran_main { unanswered(spec) } else { spec };
    let ran = match &out.evaluation {
        Some(Evaluation::Value(v)) => answer(out.printed.clone(), Some(v.clone())),
        Some(Evaluation::Opaque) => answer(out.printed.clone(), None),
        Some(Evaluation::TimedOut(_)) => Answer::Diverges,
        Some(Evaluation::Exited(code)) => printing(out.printed.clone(), Answer::Exited(*code)),
        Some(Evaluation::Stopped(_)) => printing(out.printed.clone(), Answer::Stopped),
        other => {
            failures.push(format!("{what}: the pipeline gave {other:?}
{src}"));
            return true;
        }
    };
    // what a random number, secure bytes or the clock gave cannot be expected again (the
    // interpreter's world is seeded, Glade's is not): only how it ended can
    let nondeterministic = out.cut.as_deref().is_some_and(|cut| {
        ["Random.", "Entropy.", "Time.now", "Time.monotonic"].iter().any(|op| cut.contains(&format!("perform idyll:Prelude/{op}")))
    });
    let (ran, spec) = if nondeterministic { (ending(ran), ending(spec)) } else { (ran, spec) };
    if ran != spec {
        failures.push(format!("{what}: Glade gave {ran:?}, the specification {spec:?}
{src}"));
    }
    true
}

fn read(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).replace("\r\n", "\n")
}

fn report(checked: usize, at_least: usize, failures: Vec<String>) {
    eprintln!("compared {checked} programs");
    assert!(failures.is_empty(), "{} of {checked} disagree:\n\n{}", failures.len(), failures.join("\n\n"));
    assert!(checked >= at_least, "only {checked} programs were compared; is the corpus being read?");
}

#[test]
fn the_compiler_test_corpus() {
    // what does not end is stopped sooner than a REPL entry is
    std::env::set_var("IDYLL_TIMEOUT", "5");
    let (mut checked, mut failures) = (0, Vec::new());
    for corpus in ["handwritten", "exhaustive", "tutorial"] {
        let text = read(&format!("../compiler/idyllic/tests/corpus/{corpus}.txt"));
        for (i, src) in text.split("\n%%%\n").enumerate() {
            let out = pipeline::run(src, &OPTIONS);
            checked += usize::from(check(&format!("{corpus} #{i}"), src, &out, &mut failures));
        }
    }
    report(checked, 50, failures);
}

/// `secureBytes` is the operating system's in the interpreter too, in a
/// captured world, whose `Random` is seeded: two draws of 16 bytes agreeing
/// by chance is a 2^-128 event. A handler answers in its place, and Glade
/// agrees with the interpreter on what it answers.
#[test]
fn secure_bytes_are_the_systems_and_a_handler_answers_instead() {
    let src = "use Std.Random (secureToken)\n\n(arrayLen (secureBytes 16), stringByteLength (secureToken 8), secureToken 8 == secureToken 8)\n";
    let out = pipeline::run(src, &OPTIONS);
    assert_eq!(reference(&out), Ok(Some(Answer::Shown("(16, 16, False)".into()))));
    let mut failures = Vec::new();
    check("secure", src, &out, &mut failures);
    assert!(failures.is_empty(), "{failures:#?}");
    let handled = "use Std.Random (secureToken)\nuse Std.Bytes (stringToBytes)\n\n\
                   handle secureToken 2 with\n  return t -> t\n  secureBytes n k -> k (stringToBytes \"AB\")\n";
    let out = pipeline::run(handled, &OPTIONS);
    assert_eq!(reference(&out), Ok(Some(Answer::Shown("\"4142\"".into()))));
    check("handled", handled, &out, &mut failures);
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Where each engine could have gone its own way: an empty array popped
/// stops the program on the interpreter, on Glade and on the Cut test
/// machine (`idyllic_cut::run`) alike; and `floor` of a finite `Float` past
/// `Int`'s range is the nearest `Int`, on the interpreter and on Glade.
#[test]
fn the_edges_of_arrays_and_floor_agree_with_glade() {
    let mut failures = Vec::new();
    let pop = "arrayLen (arrayPop (arrayFromList (Nil : List Int)))\n";
    let out = pipeline::run(pop, &OPTIONS);
    assert_eq!(reference(&out), Ok(Some(Answer::Stopped)));
    assert!(check("an empty array popped", pop, &out, &mut failures));
    let cut = idyllic_cut::parse::program(out.cut.as_deref().expect("its Cut")).expect("its Cut reads back");
    let (_, ended) = idyllic_cut::run::run(&cut, 100_000);
    assert!(matches!(ended, Outcome::Stopped(_)), "the Cut test machine: {ended:?}");
    let floor = "(floor 100000000000000000000000000000.0, floor (0.0 - 100000000000000000000000000000.0))\n";
    let out = pipeline::run(floor, &OPTIONS);
    assert_eq!(reference(&out), Ok(Some(Answer::Shown("(9223372036854775807, -9223372036854775808)".into()))));
    assert!(check("floor past Int's range", floor, &out, &mut failures));
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Compact regions (`Std.Compact`): the interpreter copies nothing, but
/// checks what goes in and counts what Glade's region would hold, so the
/// two agree on what comes back, on what a region's size does, and on
/// refusing a cell where the type did not say.
#[test]
fn compact_regions_agree_with_glade() {
    let uses = "use Std.Compact (make, get, add, size)\nuse Std.Collections.List (range, length)\nuse Std.Num.Nat (fromInt)\n\n";
    let programs = [
        "let xs = range 1 (fromInt 300) in let c = make xs in let before = size c in let more = add c (0 :: get c) in \
         (get c == xs, length (get more), size c > before, size c == size more, size (make 42), before, size more)"
            .to_string(),
        "let inner = make (Just \"x\") in case get (make (inner, #[1; 2])) of\n  (i, a) -> (get i, a)".to_string(),
        "data Box a = Box a\n\nsized : {a : Type} -> (x : [] a) -> Int\nsized x = size (make (Box x))\n\n\
         f : () -> Int ! Mut\nf u = sized (newRef 1)\n\nf ()"
            .to_string(),
    ];
    let mut failures = Vec::new();
    for (i, p) in programs.iter().enumerate() {
        let src = format!("{uses}{p}\n");
        let out = pipeline::run(&src, &OPTIONS);
        assert!(!out.has_errors(), "{src}\n{:#?}", out.diagnostics);
        assert!(check(&format!("compact #{i}"), &src, &out, &mut failures), "{src}");
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// What is wrong with the Cut `text`, if anything: each value is held as
/// what takes it says one is (`idyllic_cut::check`), and is as the program
/// runs, on a machine that looks at how each is (`idyllic_cut::run`). The
/// runtimes take a value at its word, and may answer rightly by luck. `src` is
/// what it was made of, which says if it has a call that never happens.
fn ill_held(src: &str, text: &str) -> Option<String> {
    let cut = match idyllic_cut::parse::program(text) {
        Ok(cut) => cut,
        Err(why) => return Some(format!("its Cut does not read back: {why}")),
    };
    let wrong = held::wrong(src, &cut);
    if !wrong.is_empty() {
        return Some(wrong.join("; "));
    }
    match idyllic_cut::run::run(&cut, 2_000_000).1 {
        Outcome::Wrong(why) => Some(why),
        _ => None,
    }
}

/// The programs of type families, where how a value is held is told by other
/// values: each that lowers holds every one as what takes it does, and comes
/// to what the interpreter says, on a machine that looks. (Glade and Silo run
/// front/'s Cut of them, which is the same: see `front.rs`.)
#[test]
fn the_programs_of_type_families() {
    let (mut checked, mut unfinished, mut failures) = (0, 0, Vec::new());
    let both = ["families", "idioms"].map(|c| read(&format!("../compiler/idyllic/tests/corpus/{c}.txt"))).join("\n%%%\n");
    for src in both.split("\n%%%\n") {
        let what = src.lines().next().unwrap_or("");
        let out = pipeline::compile(src, &OPTIONS);
        if out.has_errors() {
            failures.push(format!("{what}: does not check"));
            continue;
        }
        let spec = match reference(&out) {
            Ok(Some(spec)) => spec,
            Ok(None) => continue,
            Err(why) => {
                failures.push(format!("{what}: the reference interpreter got {why}"));
                continue;
            }
        };
        let Some(mut program) = out.checked else { continue };
        // (what is refused is said why in `cut.rs`)
        let Ok(cut) = idyllic_cut::lower::lower(&mut program, "Main") else { continue };
        checked += 1;
        if let Some(why) = ill_held(src, &cut.to_string()) {
            failures.push(format!("{what}: {why}\n{src}"));
            continue;
        }
        let (printed, outcome) = idyllic_cut::run::run(&cut, 20_000_000);
        let spec = if src.starts_with("-- type only: ") { unanswered(spec) } else { spec };
        let ran = match outcome {
            Outcome::Done(shown) => answer(printed, shown),
            Outcome::Exited(code) => printing(printed, Answer::Exited(code as i32)),
            Outcome::Stopped(_) => printing(printed, Answer::Stopped),
            // (no end in sight, or an operation of the world's that is not
            // there to do)
            _ => {
                unfinished += 1;
                continue;
            }
        };
        if ran != spec {
            failures.push(format!("{what}: the Cut gave {ran:?}, the specification {spec:?}\n{src}"));
        }
    }
    eprintln!("{unfinished} of them not run to an end");
    report(checked, 250, failures);
}

// only the source of each example is wanted here, not what it shows
#[allow(dead_code)]
#[path = "../../compiler/idyllic/tests/support/tutorial_examples.rs"]
mod tutorial_examples;

#[path = "../../compiler/idyllic/tests/support/held.rs"]
mod held;

/// Each fenced block of the tutorial is a REPL session, and each example in
/// it is entered into that session, as the tutorial's own test does.
#[test]
fn every_tutorial_session() {
    std::env::set_var("IDYLL_TIMEOUT", "5");
    let (mut checked, mut failures) = (0, Vec::new());
    let mut session = Session::default();
    let mut block = 0;
    for ex in tutorial_examples::examples(&read("../TUTORIAL.md")) {
        if ex.block != block {
            session.reset();
            block = ex.block;
        }
        let entered = session.enter(&ex.source, &OPTIONS);
        let what = format!("TUTORIAL.md:{}", ex.line);
        checked += usize::from(check(&what, &entered.source, &entered.output, &mut failures));
    }
    report(checked, 40, failures);
}

/// Other programs run, and the input read by the byte (`Std.Process`,
/// `readExact`): the interpreter runs them as Glade does, and their Cut
/// holds what it makes and takes apart as the runtime's tuples.
#[test]
fn programs_that_run_programs() {
    let programs = [
        "use Std.Process (Output, run)\n\n\
         case run \"sh\" #[\"-c\", \"echo out; echo err >&2; exit 3\"] of\n  \
           Ok out -> (out.status, out.stdout, out.stderr)\n  \
           Err why -> (0 - 1, why, \"\")\n",
        "use Std.Process (Output, runCommand, command, withArgs, withDir, withEnv)\n\n\
         case runCommand (command \"sh\" |> withArgs #[\"-c\", \"pwd; echo $GREETING\"] |> withDir \"/\" |> withEnv \"GREETING\" \"hi\") of\n  \
           Ok out -> out.stdout\n  \
           Err why -> why\n",
        "use Std.Process (run)\n\ncase run \"idyll-no-such-program\" Nil of\n  Ok out -> False\n  Err why -> True\n",
        "use Std.Process (runInherit)\n\nrunInherit \"sh\" #[\"-c\", \"echo inherited; exit 4\"]\n",
        "use Std.Console (withStdin)\n\nwithStdin \"abcdef\" (\\(u : ()) -> (readExact 2, readExact 3, readExact 2))\n",
        "readExact 4\n",
        // a file's bytes, and what is known of it
        "let w = writeBytes \"/tmp/idyll-eval-bytes.bin\" (Std.Bytes.stringToBytes \"\\0hi\") in case (readBytes \"/tmp/idyll-eval-bytes.bin\", metadata \"/tmp/idyll-eval-bytes.bin\") of\n  \
           (Ok b, Ok m) -> (w, Std.Bytes.bytesToHex b, m.isFile, m.isDir, m.len)\n  \
           _ -> (w, \"\", False, False, 0)\n",
        "(currentDir () == \"\", currentExe () == \"\")\n",
    ];
    let (mut checked, mut failures) = (0, Vec::new());
    for (i, src) in programs.iter().enumerate() {
        let out = pipeline::run(src, &OPTIONS);
        assert!(!out.has_errors(), "{src}\n{:#?}", out.diagnostics);
        checked += usize::from(check(&format!("#{i}"), src, &out, &mut failures));
    }
    report(checked, programs.len(), failures);
}
