//! The two machines of the back end's papers, held to the specification on
//! every program the compiler lowers today.
//!
//! Each program of the test corpora, and each entry of the tutorial's REPL
//! sessions, is compiled as it is now and run four ways, which have to agree
//! (a test for each corpus, all on the same threads: `support/corpora.rs`):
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

use corpora::{Program, FUEL, OPTIONS};
use idyll_eval::EvalError;
use idyllic::pipeline::{self, Mode, Output};
use idyllic_world::World;

/// Steps the AxCut machine is given.
const MACHINE_FUEL: u64 = 500_000_000;

#[path = "support/corpora.rs"]
#[allow(dead_code)]
mod corpora;

#[path = "../../compiler/idyllic/tests/support/tutorial_examples.rs"]
#[allow(dead_code)]
mod tutorial_examples;

#[path = "../../compiler/idyllic/tests/support/conformance.rs"]
#[allow(dead_code)]
mod conformance;

/// The programs the AxCut machine is known to disagree on, each named by a
/// line of its source (a name by its place in a corpus or the tutorial moves
/// when another program is added before it) and with why. An entry whose
/// program agrees fails the test of the corpus that has it, and one no corpus
/// has fails `every_known_failure_is_a_program_there_is`, so that the list is
/// only ever what is wrong today.
const MACHINE_KNOWN_FAILURES: &[(&str, Known)] = &[
    ("-- a local signature still waiting for what its number is, and one that is not", ERASED_AS_TYPED),
    ("-- what waits for a proof does nothing until it has one: a native, a function and a lambda, each with only erased arguments to come", ERASED_AS_TYPED),
    ("-- a function of an erased argument is one wherever it goes: between others, where the result may be a function, a constructor with an erased field, a function whose result is made after its first argument", ERASED_AS_TYPED),
    ("-- what is called with something to free where its parameter is erased frees it", ERASED_AS_TYPED),
    ("-- a number in a local signature, a constructor's or an operation's is read there, and the rest of it is as it would be without", ERASED_AS_TYPED),
    ("(\\(n : [0] Int) -> 5) (6 * 7)", ERASED_AS_TYPED),
    ("-- m_f", ERASED_AS_TYPED),
    ("-- m_i", ERASED_AS_TYPED),
    ("-- erased-arg-family", ERASED_AS_TYPED),
    ("-- erased-field-family", ERASED_AS_TYPED),
    ("-- erased-index-only", ERASED_AS_TYPED),
    ("-- erased-op", ERASED_AS_TYPED),
    ("-- erased-partial", ERASED_AS_TYPED),
    ("-- erased-record-given", ERASED_AS_TYPED),
    ("-- erased-wrap", ERASED_AS_TYPED),
    ("-- erased-any", ERASED_AS_TYPED),
    ("-- constructor-of-fn", ERASED_AS_TYPED),
    ("-- given-fn-partial-call", ERASED_AS_TYPED),
    // (spec/conformance/14-cut/an-erased-argument-is-not-computed.idl)
    ("(\\(n : [0] Int) -> 5) (1 / 0)", ERASED_AS_TYPED),
    // (spec/conformance/11-elaboration/auto-proof-search.idl: the erased
    // `auto` proof, given as `()` where the proof's data is declared)
    ("minus (S m) (S n) @{LTE.Succ p} = minus m n @{p}", ERASED_AS_TYPED),
    ("-- given-fn-iterated", ERASED_AS_TYPED),
    ("-- erased-in-closure", ERASED_AS_TYPED),
    ("-- vd", UNIT_AS_ANY),
    ("-- wb", UNIT_AS_ANY),
    ("-- wc", UNIT_AS_ANY),
    ("-- wh", UNIT_AS_ANY),
    ("-- schema-rows", UNIT_AS_ANY),
    ("-- generic-optional-callback: a call that never happens", FLOOR_AS_FLOAT),
    ("use Std.Char (isDigit, isSpace, digitToInt, code, fromCode)", INDEX_OF_AS_REF),
    (r#"(kind 'a' ++ " " ++ kind '\n' ++ " " ++ kind '\'' ++ " " ++ kind 'z', Std.Char.code 'é', Std.String.fromCharArray (Std.String.toCharArray "héllo, wörld"), Std.Collections.Array.length (Std.String.toCharArray "héllo"), Std.String.byteLength "héllo", Std.String.byteOrStop "abc" 2, Std.String.slice "hello" 1 4, Std.String.slice "héllo" 0 2, Std.String.compareBytes "apple" "apricot", Std.String.search "a,b,c" "," 2, Std.String.fromCharArray #[Std.Char.fromCode 955; 'x'], 'q', '\'', '"', '\n')"#, INDEX_OF_AS_REF),
    ("-- JSON: read (by the scanner, or by the grammar where the scanner gives up), looked into, and written out", INDEX_OF_AS_REF),
    ("-- spec: §14.9.7 stringIndexOf", INDEX_OF_AS_REF),
];

/// One thing the machine is known to stop at.
struct Known {
    why: &'static str,
    /// what it says of the value it stops at, one of these: an entry lets a
    /// program off for this and nothing else, and never for a wrong answer
    says: &'static [&'static str],
}

const ERASED_AS_TYPED: Known = Known {
    why: "an erased parameter of a function that is a value is bound at its type's representation, and its \
          callers give it `()`",
    says: &["but holds ()"],
};

/// `hd : {b : Bool} -> (Int, F b) -> Int`, where `F True = ()`, is the
/// smallest: it takes the pair apart as an `i64` and an `any`, and is given
/// `Pair(1, unit)`. Nothing looks at a `()`, so the runtimes answer rightly.
const UNIT_AS_ANY: Known = Known {
    why: "a `()` whose type is worked out from a value is given bare where an `any` is taken, which is in a box, \
          or in a box where a `unit` is",
    says: &["but holds ()", "is declared Bits(4) but holds data"],
};

/// `f x = floor x` is the smallest. Glade's, in `answer_of` of its
/// `crates/cut/src/lower.rs`, and not in the Cut.
const FLOOR_AS_FLOAT: Known = Known {
    why: "what `floor` gives a continuation that is a name is declared a float, and is an integer",
    says: &["is declared Float but holds Int"],
};

/// `search s t i = stringIndexOf s t i`, `Std.String.search`, is the
/// smallest: the primitive gives its answer to a continuation that is a
/// name, and Glade's `answer_of`, in its `crates/cut/src/lower.rs`, has no
/// line for `stringIndexOf`, so the integer is declared a reference. Glade
/// holds a tagged value there, so the runtimes answer rightly.
const INDEX_OF_AS_REF: Known = Known {
    why: "what `stringIndexOf` gives a continuation that is a name is declared a reference, and is an integer",
    says: &["is declared Ref but holds Int"],
};

/// Whether `src` has `line` as one of its lines.
fn has_line(src: &str, line: &str) -> bool {
    src.lines().any(|l| l.trim() == line)
}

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

/// What the specification makes of `src`, compiled to `out`, when it ends
/// within its budget.
fn spec(src: &str, out: &Output) -> Option<Spec> {
    let checked = out.checked.as_ref()?;
    let mut world = World::captured();
    let result = idyll_eval::evaluate_in(checked, FUEL, &mut world);
    let printed = world.into_output();
    let (answer, status) = match result? {
        Ok(o) => (o.answer.filter(|_| !out.ran_main && !corpora::type_only(src)), 0),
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

/// What programs came to, on each machine.
#[derive(Default)]
struct Tally {
    compared: usize,
    on_the_machine: usize,
    unhandled: usize,
    failures: Vec<String>,
    machine_failures: Vec<(String, String, String)>,
}

impl Tally {
    /// This and `other` together.
    fn and(mut self, other: Tally) -> Tally {
        self.compared += other.compared;
        self.on_the_machine += other.on_the_machine;
        self.unhandled += other.unhandled;
        self.failures.extend(other.failures);
        self.machine_failures.extend(other.machine_failures);
        self
    }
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
    let Some(want) = spec(src, out) else { return };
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
    let optimized = cut::lower::optimized(&program);
    for (how, p) in [("as written", program), ("optimized", optimized)] {
        match on_the_machine(p) {
            Ok(got) if got == answer => {}
            Ok(got) => tally.machine_failures.push((name.into(), src.into(), format!("{how}, answers {got:?}, the specification {answer:?}"))),
            // the machine performs what is printed and nothing else of the
            // world: a program that asks more of it is one for a runtime. (An
            // effect of the program's own that nothing handles is a handler
            // lost.)
            Err(e) if e.strip_prefix("unhandled effect ").is_some_and(|op| text.contains(&format!("perform idyll:Prelude/{}", op.trim()))) => {
                tally.unhandled += 1;
                return;
            }
            Err(e) => tally.machine_failures.push((name.into(), src.into(), format!("{how}, stops: {e}"))),
        }
    }
    tally.on_the_machine += 1;
}

/// Hold what the programs of `sources` came to, all told, to no more being
/// wrong than [`MACHINE_KNOWN_FAILURES`] has of them, and no less; and to at
/// least so many having been compared, on the interpreter and on the machine.
fn hold(sources: &[String], tallies: Vec<Tally>, (at_least, on_the_machine): (usize, usize)) {
    let tally = tallies.into_iter().fold(Tally::default(), Tally::and);
    let mut known = 0;
    let mut failures = tally.failures;
    for (name, src, why) in &tally.machine_failures {
        match MACHINE_KNOWN_FAILURES.iter().find(|(line, known)| has_line(src, line) && known.says.iter().any(|says| why.contains(says))) {
            Some(_) => known += 1,
            None => failures.push(format!("{name}: the AxCut machine, {why}\n{src}")),
        }
    }
    for (line, known) in MACHINE_KNOWN_FAILURES.iter().filter(|(line, _)| sources.iter().any(|src| has_line(src, line))) {
        if !tally.machine_failures.iter().any(|(_, src, _)| has_line(src, line)) {
            failures.push(format!("{line}\n  agrees on the AxCut machine, and is listed as known to fail ({}): take it off the list", known.why));
        }
    }
    eprintln!(
        "{} programs compared on the Cut interpreter; {} held to their answers on the AxCut machine, \
         as written and optimized ({} perform what it does not, {known} runs known to fail)",
        tally.compared, tally.on_the_machine, tally.unhandled
    );
    corpora::none_disagree(&failures, tally.compared);
    assert!(tally.compared >= at_least, "only {} programs were compared; is the corpus being read?", tally.compared);
    assert!(tally.on_the_machine >= on_the_machine, "only {} programs were held to their answers on the AxCut machine", tally.on_the_machine);
}

/// Hold every program of one corpus to the specification.
fn hold_corpus(name: &str, at_least: (usize, usize)) {
    let sources: Vec<String> = corpora::corpus(name).into_iter().map(|p| p.source).collect();
    let tallies = corpora::each(corpora::corpus(name), |p| {
        let mut tally = Tally::default();
        check(&p.name, &p.source, &pipeline::compile(&p.source, &OPTIONS), &mut tally);
        tally
    });
    hold(&sources, tallies, at_least);
}

#[test]
fn the_handwritten_programs() {
    hold_corpus("handwritten", (145, 128));
}

#[test]
fn the_tutorials_older_programs() {
    hold_corpus("tutorial", (38, 29));
}

#[test]
fn the_programs_of_type_families() {
    hold_corpus("families", (325, 320));
}

#[test]
fn the_idioms_of_dependent_types() {
    hold_corpus("idioms", (95, 95));
}

/// Each entry of each of the tutorial's sessions, as the program the session
/// has made by then.
#[test]
fn every_tutorial_session() {
    let entered = corpora::each(corpora::sessions(), |entries: &Vec<Program>| {
        corpora::in_session(entries, |session, entry| {
            let entered = session.enter_in(&entry.source, &OPTIONS, Mode::Lower);
            let mut tally = Tally::default();
            check(&entry.name, &entered.source, &entered.output, &mut tally);
            (entered.source, tally)
        })
    });
    let (sources, tallies): (Vec<_>, Vec<_>) = entered.into_iter().flatten().unzip();
    hold(&sources, tallies, (175, 130));
}

/// Each conformance program of the specification (`spec/conformance/`) that
/// runs, compiled as `idyll run` compiles a file: a package of one module,
/// with Std. What its Cut is lowered to is what Glade and Silo compile
/// (spec §17.8), so this holds the lowering to Cut's meaning (Requirement
/// 17.8.2) on the programs the specification is written with. A program
/// whose header names a divergence of the Rust compiler's is left out: it is
/// an expected failure of `compiler/idyllic/tests/spec_conformance.rs`, and
/// its entry says what is wrong.
#[test]
fn the_specifications_conformance_programs() {
    use idyllic::pipeline::PackageSource;
    let programs: Vec<conformance::Program> = runnable_conformance_programs();
    let sources: Vec<String> = programs.iter().map(|p| p.source.clone()).collect();
    let tallies = corpora::each(programs, |p: &conformance::Program| {
        let mut tally = Tally::default();
        let package = PackageSource::single("Main", &p.path.to_string_lossy(), &p.source);
        check(&p.name, &p.source, &pipeline::compile_package(&package, &OPTIONS), &mut tally);
        tally
    });
    hold(&sources, tallies, (250, 100));
}

/// The conformance programs that run, but those that name a divergence of
/// the Rust compiler's.
fn runnable_conformance_programs() -> Vec<conformance::Program> {
    conformance::programs()
        .into_iter()
        .filter(|p| matches!(&p.header, Ok(h) if h.divergences.is_empty() || h.boot_only))
        .filter(|p| {
            matches!(
                p.header,
                Ok(conformance::Header {
                    expect: conformance::Expect::Value(_) | conformance::Expect::Output(_) | conformance::Expect::Stop(_) | conformance::Expect::Exit(..),
                    ..
                })
            )
        })
        .collect()
}

#[test]
fn every_known_failure_is_a_program_there_is() {
    let corpora = ["handwritten", "tutorial", "families", "idioms"].into_iter().flat_map(corpora::corpus);
    let conformance = runnable_conformance_programs().into_iter().map(|p| Program { name: p.name, source: p.source });
    let programs: Vec<Program> = corpora.chain(corpora::sessions().into_iter().flatten()).chain(conformance).collect();
    let gone: Vec<&str> =
        MACHINE_KNOWN_FAILURES.iter().map(|(line, _)| *line).filter(|line| !programs.iter().any(|p| has_line(&p.source, line))).collect();
    assert!(gone.is_empty(), "listed as known to fail, and no longer in any corpus: take them off the list\n{}", gone.join("\n"));
}
