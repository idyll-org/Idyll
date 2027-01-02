//! The reference interpreter is the specification: every program the
//! compiler runs must come to the answer the interpreter computes.
//!
//! What is checked, for every well-typed program in the corpus:
//!
//! * the program, lowered to Cut and run on Glade, Idyll's bytecode VM, as
//!   every Idyll program is run, agrees with the interpreter;
//! * its Cut holds each value as what takes it says one is, seen without
//!   running it and as it runs, and comes to the same on the machine that
//!   looks (`idyllic_cut::run`);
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
//! The corpus is the compiler's test corpora and every REPL session in the
//! tutorial, a test for each, all on the same threads (`support/corpora.rs`).
//! (Not the benchmarks: they are sized for native code, and would only ever
//! run out of fuel here.) It needs `glade` on the path, as running any Idyll
//! program does, and `silo` for the programs that stop. (The corpora on Silo
//! are `scripts/cut-corpus.py`'s, from what `examples/cut_corpus.rs` writes.)

use corpora::{Program, FUEL, OPTIONS};
use idyllic::pipeline::{self, Evaluation, Output, PackageSource};
use idyllic::runtime::{Runtime, ANSWER_MARK};
use idyllic_cut::lower::EXIT_MARK;
use idyllic_cut::run::Outcome;
use idyllic_world::World;

/// Steps the machine that looks at how each value is held is given.
const CUT_FUEL: usize = 20_000_000;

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

/// What holding programs to the specification came to.
#[derive(Default)]
struct Tally {
    /// those there was something to compare of
    compared: usize,
    /// and those whose Cut, run on the machine that looks at how each value
    /// is held, came to an end
    looked_at: usize,
    failures: Vec<String>,
}

impl Tally {
    /// This and `other` together.
    fn and(mut self, other: Tally) -> Tally {
        self.compared += other.compared;
        self.looked_at += other.looked_at;
        self.failures.extend(other.failures);
        self
    }

    /// Nothing disagrees, and at least so many programs were compared, and
    /// so many looked at.
    fn hold(self, compared: usize, looked_at: usize) {
        eprintln!("compared {} programs, {} of them on the machine that looks", self.compared, self.looked_at);
        corpora::none_disagree(&self.failures, self.compared);
        assert!(self.compared >= compared, "only {} programs were compared; is the corpus being read?", self.compared);
        assert!(self.looked_at >= looked_at, "only {} programs were looked at as they ran", self.looked_at);
    }
}

/// Hold one program's run on `runtime` to the specification, and its Cut on
/// the machine that looks.
fn check_on(runtime: Runtime, what: &str, src: &str, out: &Output, tally: &mut Tally) {
    if out.has_errors() {
        return;
    }
    let spec = match reference(out) {
        Ok(Some(spec)) => spec,
        Ok(None) => return,
        Err(why) => {
            tally.compared += 1;
            tally.failures.push(format!("{what}: the reference interpreter got {why}\n{src}"));
            return;
        }
    };
    tally.compared += 1;
    if spec == Answer::Diverges {
        return;
    }
    // a program run for its `main` answers nothing on Glade, which the
    // interpreter shows as `main`'s `()`; nor does one whose answer its Cut
    // cannot write out
    let spec = if out.ran_main || corpora::type_only(src) { unanswered(spec) } else { spec };
    // what a random number, secure bytes or the clock gave cannot be expected again (the
    // interpreter's world is seeded, Glade's is not): only how it ended can
    let nondeterministic = out.cut.as_deref().is_some_and(|cut| {
        ["Random.", "Entropy.", "Time.now", "Time.monotonic"].iter().any(|op| cut.contains(&format!("perform idyll:Prelude/{op}")))
    });
    let spec = if nondeterministic { ending(spec) } else { spec };
    let same = |ran: Answer| if nondeterministic { ending(ran) == spec } else { ran == spec };
    match out.cut.as_deref().map(|cut| looked_at(src, cut)) {
        Some(Err(why)) => tally.failures.push(format!("{what}: {why}\n{src}")),
        Some(Ok(Some(ran))) => {
            tally.looked_at += 1;
            let gave = format!("{what}: its Cut gave {ran:?}, the specification {spec:?}\n{src}");
            if !same(ran) {
                tally.failures.push(gave);
            }
        }
        Some(Ok(None)) | None => {}
    }
    let ran = match &out.evaluation {
        Some(Evaluation::Value(v)) => answer(out.printed.clone(), Some(v.clone())),
        Some(Evaluation::Opaque) => answer(out.printed.clone(), None),
        Some(Evaluation::TimedOut(_)) => Answer::Diverges,
        Some(Evaluation::Exited(code)) => printing(out.printed.clone(), Answer::Exited(*code)),
        Some(Evaluation::Stopped(_)) => printing(out.printed.clone(), Answer::Stopped),
        other => {
            tally.failures.push(format!("{what}: the pipeline gave {other:?}\n{src}"));
            return;
        }
    };
    let gave = format!("{what}: {} gave {ran:?}, the specification {spec:?}\n{src}", runtime.name());
    if !same(ran) {
        tally.failures.push(gave);
    }
}

/// Hold one program's run on Glade, `out`, to the specification.  Returns
/// whether there was anything to compare.
fn check(what: &str, src: &str, out: &Output, failures: &mut Vec<String>) -> bool {
    let mut tally = Tally::default();
    check_on(Runtime::Glade, what, src, out, &mut tally);
    failures.extend(tally.failures);
    tally.compared > 0
}

fn report(checked: usize, at_least: usize, failures: Vec<String>) {
    Tally { compared: checked, looked_at: 0, failures }.hold(at_least, 0);
}

/// Run on Glade, and hold to the specification, every program of one corpus.
/// Those that say `-- refused` are not lowered, and `cut.rs` says why.
fn hold_corpus(name: &str, compared: usize, looked_at: usize) {
    stop_sooner();
    let tallies = corpora::each(corpora::corpus(name), |p: &Program| {
        let mut tally = Tally::default();
        let out = pipeline::run(&p.source, &OPTIONS);
        if p.has_to_check() && out.has_errors() {
            tally.failures.push(format!("{}: does not check\n{}", p.name, p.source));
        } else if p.is_refused() {
            if out.cut.is_some() {
                tally.failures.push(format!("{}: is not refused by the lowering\n{}", p.name, p.source));
            }
        } else {
            check_on(Runtime::Glade, &p.name, &p.source, &out, &mut tally);
        }
        tally
    });
    tallies.into_iter().fold(Tally::default(), Tally::and).hold(compared, looked_at);
}

/// What does not end is stopped sooner than a REPL entry is, in the tests
/// that run many programs. (Once, before any thread of theirs reads it.)
fn stop_sooner() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| std::env::set_var("IDYLL_TIMEOUT", "10"));
}

#[test]
fn the_handwritten_programs() {
    hold_corpus("handwritten", 150, 128);
}

#[test]
fn the_tutorials_older_programs() {
    hold_corpus("tutorial", 40, 38);
}

/// The programs of type families, where how a value is held is told by other
/// values.
#[test]
fn the_programs_of_type_families() {
    hold_corpus("families", 330, 298);
}

#[test]
fn the_idioms_of_dependent_types() {
    hold_corpus("idioms", 96, 89);
}

/// `exhaustive.txt` is every small layout of tokens, for the parser. No
/// machine is given it, since none of it is a program that checks.
#[test]
fn no_layout_of_tokens_is_a_program_to_run() {
    let checks = corpora::each(corpora::corpus("exhaustive"), |p| !pipeline::compile(&p.source, &OPTIONS).has_errors());
    assert!(checks.len() >= 500, "only {} layouts; is the corpus being read?", checks.len());
    let programs = corpora::corpus("exhaustive").into_iter().zip(checks).filter(|(_, checks)| *checks);
    let found: Vec<String> = programs.map(|(p, _)| format!("{}:\n{}", p.name, p.source)).collect();
    assert!(found.is_empty(), "these check, so put them in handwritten.txt for the machines to run:\n{}", found.join("\n\n"));
}

/// Programs that an error of their own stops, or that exit, which the corpora
/// have few of: as the specification says on Glade and on Silo, what they had
/// printed included. (`scripts/cut-corpus.py` runs on Silo only those that
/// come to an answer or exit.)
#[test]
fn programs_that_stop_or_exit_do_so_on_both_runtimes() {
    let programs = [
        ("Int, by zero", "1 / 0\n"),
        ("Int, the rest of it by zero", "1 % 0\n"),
        ("a sized number, by zero", "(1 : UInt8) / 0\n"),
        ("having printed", "let u = writeOutput \"before\" in 1 / 0\n"),
        ("an index past the end", "main () = let a = Std.Collections.Array.getOrAbort (Std.Collections.Array.fromList #[1, 2]) 2 in writeLine (showInt a)\n"),
        ("a code point that is no character", "charFromCode 55296\n"),
        ("the floor of no number", "floor (0.0 / 0.0)\n"),
        ("fail", "main () = let u = writeLine \"before\" in fail \"two is not three\"\n"),
        ("an empty array popped", "Std.Collections.Array.length (Std.Collections.Array.withoutLast (Std.Collections.Array.fromList (Nil : List Int)))\n"),
        ("in a function called back", "use Std.Collections.List (map)\n\nmap (\\x -> 6 / x) #[3, 0]\n"),
        ("exit, having printed", "let u = writeOutput \"before\" in exit 3\n"),
        ("exit 1, which is not being stopped", "main () = let u = writeLine \"bye\" in exit 1\n"),
    ];
    let runs: Vec<_> = programs.into_iter().flat_map(|p| [(p, Runtime::Glade), (p, Runtime::Silo)]).collect();
    let count = runs.len();
    let tallies = corpora::each(runs, |((what, src), runtime)| {
        let mut tally = Tally::default();
        let out = pipeline::run_package_on(&PackageSource::single("Main", "main.idl", src), &OPTIONS, Vec::new(), *runtime);
        if !matches!(out.evaluation, Some(Evaluation::Stopped(_) | Evaluation::Exited(_))) {
            tally.failures.push(format!("{what}: neither stops nor exits: {:?}\n{src}\n{:#?}", out.evaluation, out.diagnostics));
        }
        check_on(*runtime, what, src, &out, &mut tally);
        tally
    });
    tallies.into_iter().fold(Tally::default(), Tally::and).hold(count, count - 4);
}

/// `secureBytes` is the operating system's in the interpreter too, in a
/// captured world, whose `Random` is seeded: two draws of 16 bytes agreeing
/// by chance is a 2^-128 event. A handler answers in its place, and Glade
/// agrees with the interpreter on what it answers.
#[test]
fn secure_bytes_are_the_systems_and_a_handler_answers_instead() {
    let src = "use Std.Random (secureToken)\n\n(Std.Collections.Array.length (secureBytes 16), stringByteLength (secureToken 8), secureToken 8 == secureToken 8)\n";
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
    let pop = "Std.Collections.Array.length (Std.Collections.Array.withoutLast (Std.Collections.Array.fromList (Nil : List Int)))\n";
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
         f : () -> Int ! Mut\nf u = sized (Std.Ref.new 1)\n\nf ()"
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

/// What the Cut `text` comes to on a machine that looks at how each value is
/// held as it runs (`idyllic_cut::run`), if it gets to an end there: it does
/// few of the world's operations. `Err` is what is wrong with how its values
/// are held, there or before it runs (`idyllic_cut::check`). The runtimes
/// take a value at its word, and may answer rightly by luck. `src` is what it
/// was made of, which says if it has a call that never happens.
fn looked_at(src: &str, text: &str) -> Result<Option<Answer>, String> {
    let cut = idyllic_cut::parse::program(text).map_err(|why| format!("its Cut does not read back: {why}"))?;
    let wrong = held::wrong(src, &cut);
    if !wrong.is_empty() {
        return Err(wrong.join("; "));
    }
    // (a program that is run marks its answer, and that it exits)
    let (printed, outcome) = idyllic_cut::run::run(&cut, CUT_FUEL);
    match outcome {
        Outcome::Wrong(why) => Err(why),
        Outcome::Done(shown) => Ok(Some(answer(printed, shown.map(|s| s.trim_start_matches(ANSWER_MARK).to_string())))),
        Outcome::Exited(code) => Ok(Some(printing(printed.trim_end_matches(EXIT_MARK).to_string(), Answer::Exited(code as i32)))),
        Outcome::Stopped(_) => Ok(Some(printing(printed, Answer::Stopped))),
        Outcome::Unfinished | Outcome::Unsupported(_) => Ok(None),
    }
}

// only the source of each example is wanted here, not what it shows
#[allow(dead_code)]
#[path = "../../compiler/idyllic/tests/support/tutorial_examples.rs"]
mod tutorial_examples;

#[path = "../../compiler/idyllic/tests/support/held.rs"]
mod held;

#[path = "support/corpora.rs"]
mod corpora;

/// Each fenced block of the tutorial is a REPL session, and each example in
/// it is entered into that session, as the tutorial's own test does.
#[test]
fn every_tutorial_session() {
    stop_sooner();
    let tallies = corpora::each(corpora::sessions(), |entries: &Vec<Program>| {
        corpora::in_session(entries, |session, entry| {
            let entered = session.enter(&entry.source, &OPTIONS);
            let mut tally = Tally::default();
            check_on(Runtime::Glade, &entry.name, &entered.source, &entered.output, &mut tally);
            tally
        })
    });
    tallies.into_iter().flatten().fold(Tally::default(), Tally::and).hold(180, 170);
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
