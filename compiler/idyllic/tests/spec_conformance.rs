//! The specification's conformance programs (`spec/conformance/`), each held
//! by the Rust compiler to what its header says (`spec/conformance/README.md`):
//!
//! * `reject [stage]`: the compiler refuses it, and, with a stage, at that
//!   stage ([`refused_at`] says how a refusal's stage is told);
//! * `accept`: it checks;
//! * `value V`: it checks, and the reference interpreter (`idyll_eval`)
//!   comes to `V` as the REPL shows it, and so does Glade;
//! * `output`: it checks, and running it writes exactly the given lines, on
//!   the reference interpreter and on Glade;
//! * `stop` and `exit N`: it checks, and running it is stopped by an error
//!   of its own, or ends itself with that status, on both.
//!
//! Each is compiled as `idyll run` compiles a file: a package of one module,
//! with Std, read from where it is (which `includeStr` reads beside).
//!
//! A program whose header names a divergence (`-- divergence: D-7.3`) and
//! fails is an expected failure: listed, and not a failure of this test. One
//! that names a divergence and passes is listed too, so that the divergence
//! can be closed. Every failure is one line.
//!
//! Glade is wanted on CI (`CI` set), as for every test that runs a program;
//! elsewhere, without `glade`, only the reference interpreter runs them.
//! `IDYLL_SPEC=07-types` runs only the programs whose path has that in it.
//! IdyllBoot/ is held to the same programs in `tests/boot.rs`.
//!
//!   cd compiler && cargo test -p idyllic --test spec_conformance -- --nocapture

use idyllic::pipeline::{self, Evaluation, Options, Output, PackageSource};
use idyllic::runtime::{self, Runtime};
use idyllic_diagnostics::{Diagnostic, OutputStyle};
use std::sync::OnceLock;

#[path = "support/conformance.rs"]
mod conformance;
use conformance::{Expect, Header, Stage};

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// Steps the reference interpreter is given for one program: one that uses
/// them all is taken never to end. (As `idyll-eval/tests/spec.rs` gives.)
const FUEL: u64 = 5_000_000;

/// What became of one program.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Pass,
    /// and why not
    Fail(String),
}

/// What became of one program, against what its header says of it.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Pass,
    Fail(String),
    /// failed, and names a divergence: the divergences, and why it failed
    ExpectedFail(String, String),
    /// passed, though it names a divergence
    UnexpectedPass(String),
}

fn outcome(header: &Header, verdict: Verdict) -> Outcome {
    let tags = header.divergences.join(", ");
    // a divergence of IdyllBoot's alone is no excuse for the Rust compiler
    match (verdict, header.divergences.is_empty() || header.boot_only) {
        (Verdict::Pass, true) => Outcome::Pass,
        (Verdict::Pass, false) => Outcome::UnexpectedPass(tags),
        (Verdict::Fail(why), true) => Outcome::Fail(why),
        (Verdict::Fail(why), false) => Outcome::ExpectedFail(tags, why),
    }
}

/// Whether Glade is there to run programs on: on CI it has to be.
fn glade() -> bool {
    static THERE: OnceLock<bool> = OnceLock::new();
    *THERE.get_or_init(|| {
        let there = std::process::Command::new(runtime::executable(Runtime::Glade)).arg("--version").output().is_ok_and(|o| o.status.success());
        if !there {
            assert!(std::env::var_os("CI").is_none(), "no `glade` to run the conformance programs on, and on CI there has to be");
            eprintln!("no `glade`: the conformance programs are run on the reference interpreter alone");
        }
        there
    })
}

/// The program at `path`, whose text is `src`, as a package of one module
/// (so that `includeStr` reads beside it), with Std.
fn package(path: &std::path::Path, src: &str) -> PackageSource {
    PackageSource::single("Main", &path.to_string_lossy(), src)
}

/// Hold one program to its header.
fn verdict(header: &Header, path: &std::path::Path, src: &str) -> Verdict {
    match &header.expect {
        Expect::Accept => {
            let out = pipeline::compile_package(&package(path, src), &OPTIONS);
            match first_error(&out) {
                None => Verdict::Pass,
                Some(d) => Verdict::Fail(format!("refused, and it should check: {}", said(d))),
            }
        }
        Expect::Reject(stage) => {
            let out = pipeline::compile_package(&package(path, src), &OPTIONS);
            let at = refused_at(src, &out);
            match (stage, at.is_empty()) {
                (_, true) => Verdict::Fail("checks, and it should be refused".into()),
                (None, false) => Verdict::Pass,
                (Some(s), false) if at.contains(s) || (*s == Stage::Type && at.iter().any(|a| a.checker())) => Verdict::Pass,
                (Some(s), false) => {
                    let at: Vec<&str> = at.iter().map(|s| s.name()).collect();
                    let first = first_error(&out).map(said).unwrap_or_default();
                    Verdict::Fail(format!("refused at {}, and it should be at {}: {first}", at.join("/"), s.name()))
                }
            }
        }
        Expect::Value(_) | Expect::Output(_) | Expect::Stop(_) | Expect::Exit(..) => {
            let package = package(path, src);
            let out = if glade() { pipeline::run_package(&package, &OPTIONS, Vec::new()) } else { pipeline::compile_package(&package, &OPTIONS) };
            if let Some(d) = first_error(&out) {
                return Verdict::Fail(format!("refused, and it should run: {}", said(d)));
            }
            let ty = out.body_type.as_deref();
            let mut wrong = Vec::new();
            let mut ran_anywhere = false;
            match reference(&out) {
                Ok(Some(ran)) => {
                    ran_anywhere = true;
                    wrong.extend(differs(&header.expect, &ran, ty).map(|w| format!("the reference interpreter {w}")));
                }
                // (it runs no threads: Glade decides)
                Ok(None) => {}
                Err(why) => wrong.push(format!("the reference interpreter {why}")),
            }
            if glade() {
                ran_anywhere = true;
                match on_glade(&out) {
                    Ok(ran) => wrong.extend(differs(&header.expect, &ran, ty).map(|w| format!("Glade {w}"))),
                    Err(why) => wrong.push(format!("Glade {why}")),
                }
            }
            if !ran_anywhere {
                wrong.push("nothing ran it: it has threads, which the reference interpreter does not run, and there is no `glade`".into());
            }
            if wrong.is_empty() {
                Verdict::Pass
            } else {
                Verdict::Fail(wrong.join("; "))
            }
        }
    }
}

/// How a run ended.
#[derive(Debug)]
enum Ended {
    /// with an answer, as the REPL shows it, if it has one to show
    Answer(Option<String>),
    /// stopped by an error of its own, which says this
    Stopped(String),
    /// by `exit`, with this status
    Exited(i32),
}

/// What a run came to: what it printed, and how it ended.
struct Ran {
    printed: String,
    ended: Ended,
}

/// What the reference interpreter comes to, or none if it cannot run the
/// program: one with threads, which only the runtimes run.
fn reference(out: &Output) -> Result<Option<Ran>, String> {
    use idyll_eval::EvalError;
    let Some(checked) = &out.checked else { return Err("was given nothing checked".into()) };
    let mut world = idyllic_world::World::captured();
    let result = idyll_eval::evaluate_in(checked, FUEL, &mut world);
    let printed = world.into_output();
    let ended = match result {
        None => return Err("had nothing to run".into()),
        Some(Ok(o)) => Ended::Answer(o.answer),
        Some(Err(EvalError::OutOfFuel)) => return Err(format!("did not finish in {FUEL} steps")),
        Some(Err(EvalError::Stopped(why))) if why.contains("threads run only on") => return Ok(None),
        Some(Err(EvalError::Stopped(why) | EvalError::TestFailed(why))) => Ended::Stopped(why),
        Some(Err(EvalError::Exited(code))) => Ended::Exited(code),
        Some(Err(e @ EvalError::Stuck(_))) => return Err(format!("got stuck: {e}")),
    };
    Ok(Some(Ran { printed, ended }))
}

fn on_glade(out: &Output) -> Result<Ran, String> {
    let ended = match &out.evaluation {
        Some(Evaluation::Value(v)) => Ended::Answer(Some(v.clone())),
        Some(Evaluation::Opaque) => Ended::Answer(None),
        Some(Evaluation::Stopped(why)) => Ended::Stopped(why.clone()),
        Some(Evaluation::Exited(code)) => Ended::Exited(*code),
        Some(Evaluation::TimedOut(after)) => return Err(format!("was still running after {} seconds", after.as_secs())),
        Some(Evaluation::Failed(why)) => return Err(format!("could not run it: {why}")),
        None => return Err("had nothing to run".into()),
    };
    Ok(Ran { printed: out.printed.clone(), ended })
}

/// How `ran` differs from what is expected, if it does. A run of `main`
/// answers `()`, which is not compared.
fn differs(expect: &Expect, ran: &Ran, ty: Option<&str>) -> Option<String> {
    let printed: Vec<&str> = ran.printed.lines().collect();
    let print_differs = |lines: &Vec<String>| (printed != *lines).then(|| format!("printed {printed:?}, and it should print {lines:?}"));
    let ended = |e: &Ended| match e {
        Ended::Answer(Some(a)) => match ty {
            Some(t) => format!("answered {a} : {t}"),
            None => format!("answered {a}"),
        },
        Ended::Answer(None) => "answered".into(),
        Ended::Stopped(why) => format!("stopped ({why})"),
        Ended::Exited(code) => format!("exited with {code}"),
    };
    match (expect, &ran.ended) {
        (Expect::Value(v), Ended::Answer(a)) => {
            let forms: Vec<String> = match (a, ty) {
                (Some(a), Some(t)) => vec![a.clone(), format!("{a} : {t}")],
                (Some(a), None) => vec![a.clone()],
                (None, Some(t)) => vec![format!(": {t}")],
                (None, None) => Vec::new(),
            };
            (!forms.iter().any(|f| f == v)).then(|| format!("{}, and it should be {v}", ended(&ran.ended)))
        }
        (Expect::Value(v), e) => Some(format!("{}, and it should answer {v}", ended(e))),
        (Expect::Output(lines), Ended::Answer(_)) => print_differs(lines),
        (Expect::Output(_), e) => Some(format!("{}, and it should finish", ended(e))),
        (Expect::Stop(lines), Ended::Stopped(_)) => lines.as_ref().and_then(print_differs),
        (Expect::Stop(_), e) => Some(format!("{}, and it should be stopped by an error of its own", ended(e))),
        (Expect::Exit(code, lines), Ended::Exited(c)) if c == code => lines.as_ref().and_then(print_differs),
        (Expect::Exit(code, _), e) => Some(format!("{}, and it should exit with {code}", ended(e))),
        (Expect::Accept | Expect::Reject(_), _) => None,
    }
}

fn first_error(out: &Output) -> Option<&Diagnostic> {
    out.diagnostics.iter().find(|d| d.is_error())
}

/// A diagnostic, on one line: its message, and its first label's.
fn said(d: &Diagnostic) -> String {
    match d.labels.first().filter(|l| !l.message.is_empty()) {
        Some(l) => format!("{} ({})", d.message, l.message),
        None => d.message.clone(),
    }
}

/// Where the compiler refused `src` (compiled as `out`): none if it did
/// not. The pipeline reports the passes' diagnostics in pass order, so the
/// stage is the first error's pass: the lexer's and the layout's are told
/// by running those passes again, a macro's or derive's by what it says,
/// the parser's by there being nothing checked, and the checker's from the
/// renamer's by being among what the checker found. The checker's are told
/// apart by what it found ([`checker_stage`]); as the checker is one pass,
/// every stage of what it found is given.
fn refused_at(src: &str, out: &Output) -> Vec<Stage> {
    let Some(first) = first_error(out) else { return Vec::new() };
    let lexed = idyllic_lexer::tokenize(src);
    if lexed.diagnostics.iter().any(Diagnostic::is_error) {
        return vec![Stage::Lex];
    }
    let laid_out = idyllic_layout::layout(&idyllic_span::LineIndex::new(src), &lexed.tokens);
    if laid_out.errors.iter().any(|e| e.to_diagnostic().is_error()) {
        return vec![Stage::Layout];
    }
    if is_macros(&first.message) {
        return vec![Stage::Macro];
    }
    let Some(checked) = &out.checked else { return vec![Stage::Parse] };
    let spans = idyllic_hir::SpanTable::default();
    let found: Vec<(String, Stage)> = checked
        .errors
        .iter()
        .map(|e| (e.to_diagnostic(&spans), checker_stage(&e.kind)))
        .filter(|(d, _)| d.is_error())
        .map(|(d, s)| (d.message, s))
        .collect();
    if !found.iter().any(|(m, _)| *m == first.message) {
        return vec![Stage::Rename];
    }
    let mut stages: Vec<Stage> = Vec::new();
    for (_, s) in found {
        if !stages.contains(&s) {
            stages.push(s);
        }
    }
    stages
}

/// Whether a diagnostic is a macro's or a derive's (`src/macros.rs`,
/// `src/derive.rs`). (`includeStr`'s are the renamer's.)
fn is_macros(message: &str) -> bool {
    let first = message.split_whitespace().next().unwrap_or("");
    let starts = [
        "expanding ",
        "macro ",
        "no macro ",
        "no derive ",
        "two derives named ",
        "the derive ",
        "@derive(",
        "derive ",
        "@cfg goes on",
        "a derive wrote",
    ];
    starts.iter().any(|s| message.starts_with(s))
        || (message.starts_with("what ") && message.contains(" wrote is not Idyll"))
        || first.ends_with('!')
        || first.ends_with("!:")
}

/// The stage of what the checker found, by its kind's name (a kind added
/// later is a type error until it is put here).
fn checker_stage(kind: &idyllic_typecheck::TypeErrorKind) -> Stage {
    let debug = format!("{kind:?}");
    let name = debug.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("");
    const GRADE: &[&str] = &[
        "UsageMismatch",
        "LinearUsage",
        "LinearBox",
        "LinearAcrossMany",
        "LinearInstance",
        "LinearTopLevel",
        "FieldUsage",
        "BinderGradeMismatch",
        "UncheckedInTypeGrade",
        "GradeTooLarge",
        "EmptyRange",
        "NotABox",
    ];
    const EFFECT: &[&str] = &[
        "EffectNotAllowed",
        "EffectTwice",
        "MayHaveEffect",
        "ImpureType",
        "ImpureArgument",
        "EffectfulLetEscapes",
        "EffectEscapes",
        "EffectOutsideArrow",
        "UnhandledEffects",
        "OpSignature",
        "NotAnOperation",
        "HandlerMixesEffects",
        "HandlerHandlesNothing",
        "MissingOperations",
        "DuplicateOperation",
        "ClauseParams",
        "AmbiguousHandler",
        "ResumedEffects",
        "ResumesTooOften",
        "ManyEffectsInRow",
    ];
    const TERMINATION: &[&str] = &["MayNotTerminate", "InstanceMayNotTerminate"];
    const COVERAGE: &[&str] = &["MissingCases", "UnreachableClause", "ImpossibleClause", "NotImpossible", "MissingDestructors"];
    if GRADE.contains(&name) {
        Stage::Grade
    } else if EFFECT.contains(&name) {
        Stage::Effect
    } else if TERMINATION.contains(&name) {
        Stage::Termination
    } else if COVERAGE.contains(&name) {
        Stage::Coverage
    } else {
        Stage::Type
    }
}

/// One line: no newlines, and not too long to read.
fn one_line(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > 400 {
        format!("{}...", s.chars().take(400).collect::<String>())
    } else {
        s
    }
}

/// Every conformance program, held to its header, on as many threads as
/// there are cores: each a job of its own, on a thread with the stack the
/// compiler runs on.
#[test]
fn every_conformance_program() {
    let programs = conformance::programs();
    assert!(!programs.is_empty(), "no conformance programs under {}", conformance::directory().display());
    let _ = glade();
    let names: Vec<String> = programs.iter().map(|p| p.name.clone()).collect();
    let results = in_parallel(programs, |p| match &p.header {
        Err(why) => Outcome::Fail(format!("its header: {why}")),
        Ok(header) => {
            let (src, path) = (p.source.clone(), p.path.clone());
            let header = header.clone();
            match std::panic::catch_unwind(move || verdict(&header, &path, &src)) {
                Ok(v) => outcome(p.header.as_ref().expect("read"), v),
                Err(why) => {
                    let said = why.downcast_ref::<String>().cloned().or_else(|| why.downcast_ref::<&str>().map(|s| s.to_string()));
                    outcome(p.header.as_ref().expect("read"), Verdict::Fail(format!("the compiler panicked: {}", said.unwrap_or_default())))
                }
            }
        }
    });
    let (mut pass, mut fail, mut xfail, mut xpass) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (name, r) in names.iter().zip(results) {
        match r {
            Outcome::Pass => pass.push(name),
            Outcome::Fail(why) => fail.push(format!("FAIL   {name}: {}", one_line(&why))),
            Outcome::ExpectedFail(tags, why) => xfail.push(format!("XFAIL  {name} [{tags}]: {}", one_line(&why))),
            Outcome::UnexpectedPass(tags) => xpass.push(format!("XPASS  {name} [{tags}]: passes; close the divergence or drop the tag")),
        }
    }
    for line in xfail.iter().chain(&xpass) {
        eprintln!("{line}");
    }
    eprintln!(
        "spec conformance: {} programs: {} pass, {} fail, {} expected failures (divergences), {} unexpected passes",
        names.len(),
        pass.len(),
        fail.len(),
        xfail.len(),
        xpass.len()
    );
    assert!(fail.is_empty(), "{} conformance programs fail:\n{}", fail.len(), fail.join("\n"));
}

/// `f` of each of `items`, in order, as many at a time as there are cores,
/// each on a thread with the stack the compiler runs on (`STACK` in its
/// `main.rs`).
fn in_parallel<I: Send + Sync + 'static, T: Send + 'static>(items: Vec<I>, f: fn(&I) -> T) -> Vec<T> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    let items = Arc::new(items);
    let next = Arc::new(AtomicUsize::new(0));
    let results: Arc<Mutex<Vec<Option<T>>>> = Arc::new(Mutex::new((0..items.len()).map(|_| None).collect()));
    let threads = std::thread::available_parallelism().map_or(1, usize::from).min(items.len().max(1));
    let handles: Vec<_> = (0..threads)
        .map(|_| {
            let (items, next, results) = (items.clone(), next.clone(), results.clone());
            let work = move || loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(item) = items.get(i) else { return };
                let made = f(item);
                results.lock().expect("no thread panics holding it")[i] = Some(made);
            };
            std::thread::Builder::new().stack_size(256 << 20).spawn(work).expect("a thread starts")
        })
        .collect();
    for h in handles {
        h.join().expect("a conformance thread");
    }
    let results = std::mem::take(&mut *results.lock().expect("done"));
    results.into_iter().map(|r| r.expect("each is done")).collect()
}

// ---- the header, read (`support/conformance.rs`) ----

fn read(src: &str) -> Result<Header, String> {
    conformance::header(src)
}

#[test]
fn a_header_says_what_a_program_must_come_to() {
    let h = read("-- spec: §7.3.2 T-App\n-- expect: value 42\nf x = x\n\nf 42\n").expect("read");
    assert_eq!(h.spec, vec!["§7.3.2 T-App".to_string()]);
    assert_eq!(h.expect, Expect::Value("42".into()));
    assert!(h.divergences.is_empty());
    assert_eq!(read("-- spec: §1\n-- expect: value 42 : Int\n1\n").expect("read").expect, Expect::Value("42 : Int".into()));
    assert_eq!(read("-- spec: §1\n-- expect: accept\n").expect("read").expect, Expect::Accept);
    assert_eq!(read("-- spec: §1\n-- expect: reject\n").expect("read").expect, Expect::Reject(None));
    for stage in Stage::ALL {
        let src = format!("-- spec: §1\n-- expect: reject {}\n", stage.name());
        assert_eq!(read(&src).expect("read").expect, Expect::Reject(Some(stage)));
    }
}

#[test]
fn output_lines_follow_the_expectation_and_may_be_empty() {
    let h = read("-- spec: §1\n-- expect: output\n-- | hello\n-- |\n-- |   indented\nmain () = ()\n").expect("read");
    assert_eq!(h.expect, Expect::Output(vec!["hello".into(), "".into(), "  indented".into()]));
    assert_eq!(read("-- spec: §1\n-- expect: output\nmain () = ()\n").expect("read").expect, Expect::Output(Vec::new()));
}

#[test]
fn a_program_may_be_expected_to_stop_or_exit_having_printed() {
    assert_eq!(read("-- spec: §1\n-- expect: stop\nmain () = ()\n").expect("read").expect, Expect::Stop(None));
    let h = read("-- spec: §1\n-- expect: stop\n-- | before\nmain () = ()\n").expect("read");
    assert_eq!(h.expect, Expect::Stop(Some(vec!["before".into()])));
    assert_eq!(read("-- spec: §1\n-- expect: exit 3\n").expect("read").expect, Expect::Exit(3, None));
    let h = read("-- spec: §1\n-- expect: exit 1\n-- | before\n").expect("read");
    assert_eq!(h.expect, Expect::Exit(1, Some(vec!["before".into()])));
    for wrong in ["-- spec: §1\n-- expect: exit\n", "-- spec: §1\n-- expect: exit three\n", "-- spec: §1\n-- expect: stop now\n"] {
        assert!(read(wrong).is_err(), "read, and it is wrong:\n{wrong}");
    }
}

#[test]
fn a_byte_order_mark_comes_before_the_header() {
    assert_eq!(read("\u{feff}-- spec: §2\n-- expect: accept\n").expect("read").expect, Expect::Accept);
}

#[test]
fn a_header_names_divergences_and_more_than_one_section() {
    let h = read("-- spec: §7.3.2 T-App\n-- spec: §8.1\n-- expect: accept\n-- divergence: D-7.3, D-8.12\n").expect("read");
    assert_eq!(h.spec.len(), 2);
    assert_eq!(h.divergences, vec!["D-7.3".to_string(), "D-8.12".to_string()]);
    assert!(!h.boot_only);
    // a comment of its own in the header is let be
    assert!(read("-- spec: §1\n-- why this is here\n-- expect: accept\n").is_ok());
}

#[test]
fn a_divergence_of_idyllboot_alone_does_not_excuse_the_rust_compiler() {
    let h = read("-- spec: §10.5\n-- expect: value 1\n-- divergence: D-10.2 (IdyllBoot)\n").expect("read");
    assert_eq!(h.divergences, vec!["D-10.2".to_string()]);
    assert!(h.boot_only);
    assert!(matches!(outcome(&h, Verdict::Pass), Outcome::Pass));
    assert!(matches!(outcome(&h, Verdict::Fail("no".into())), Outcome::Fail(_)));
}

#[test]
fn the_header_ends_at_the_first_line_that_is_no_comment() {
    // (the `-- |` below is in the program, not the header)
    let h = read("-- spec: §1\n-- expect: output\n\n-- | not output\nmain () = ()\n").expect("read");
    assert_eq!(h.expect, Expect::Output(Vec::new()));
    assert!(read("-- spec: §1\nx = 1\n-- expect: accept\n").is_err());
}

#[test]
fn a_wrong_header_is_told() {
    for wrong in [
        "-- expect: accept\n",                              // no spec
        "-- spec: §1\n",                                    // no expect
        "-- spec:\n-- expect: accept\n",                    // a spec of nothing
        "-- spec: §1\n-- expect: accept\n-- expect: accept\n", // two
        "-- spec: §1\n-- expect: value\n",                  // a value of nothing
        "-- spec: §1\n-- expect: reject typing\n",          // no such stage
        "-- spec: §1\n-- expect: refuse\n",                 // no such expectation
        "-- spec: §1\n-- expect: accept\n-- | x\n",         // output, not expected
        "-- spec: §1\n-- expect: output\n-- |x\n",          // `-- |` and no space
        "-- spec: §1\n-- expect: accept\n-- divergence: 7.3\n", // not D-N.k
        "-- spec: §1\n-- expect accept\n",                  // no colon
    ] {
        assert!(read(wrong).is_err(), "read, and it is wrong:\n{wrong}");
    }
}

#[test]
fn a_divergence_turns_a_failure_into_an_expected_one() {
    let plain = read("-- spec: §1\n-- expect: accept\n").expect("read");
    let tagged = read("-- spec: §1\n-- expect: accept\n-- divergence: D-1.1\n").expect("read");
    assert_eq!(outcome(&plain, Verdict::Pass), Outcome::Pass);
    assert_eq!(outcome(&plain, Verdict::Fail("no".into())), Outcome::Fail("no".into()));
    assert_eq!(outcome(&tagged, Verdict::Fail("no".into())), Outcome::ExpectedFail("D-1.1".into(), "no".into()));
    assert_eq!(outcome(&tagged, Verdict::Pass), Outcome::UnexpectedPass("D-1.1".into()));
}

/// The stage a refusal is told at, for one of each the runner tells.
#[test]
fn a_refusal_is_told_at_its_stage() {
    let cases = [
        ("x = \"open\n", Stage::Lex),
        ("x = (1 + 2\n", Stage::Parse),
        ("x : Int\nx = y\n", Stage::Rename),
        ("x : Int\nx = \"one\"\n", Stage::Type),
        ("dup : (x : [1] Int) -> (Int, Int)\ndup x = (x, x)\n", Stage::Grade),
        ("f : Int -> Int\nf x = let u = writeLine \"hi\" in x\n", Stage::Effect),
        ("loop : Int -> Int\nloop n = loop n\n", Stage::Termination),
        ("data C = R | G\n\nuse C.*\n\nf : C -> Int\nf R = 1\n", Stage::Coverage),
        ("x = nothere!(1)\n", Stage::Macro),
        ("x = 1 }\n", Stage::Layout),
    ];
    let mut wrong = Vec::new();
    for (src, stage) in cases {
        let at = refused_at(src, &pipeline::compile(src, &OPTIONS));
        if !at.contains(&stage) {
            wrong.push(format!("{src:?}: told at {at:?}, and it is at {stage:?}"));
        }
    }
    assert!(refused_at("x : Int\nx = 1\n", &pipeline::compile("x : Int\nx = 1\n", &OPTIONS)).is_empty());
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
