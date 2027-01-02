//! `idyllic --verify` (docs/LOW.md, "Step 3, as begun"): the obligations of
//! `@extract` functions, each `read`, `write`, `index` and `update` in
//! bounds and, asked for, no overflow, given to an SMT solver.
//!
//! What is generated is checked without a solver. What is proved needs one
//! (`z3`, `cvc5`, or what `IDYLL_SOLVER` names); with none, those tests say
//! so and pass, as the extraction's do without a C compiler.

use idyllic::pipeline::{self, Options, PackageSource};
use idyllic_diagnostics::OutputStyle;
use idyllic_verify::check::{self, Report, Status};
use idyllic_verify::solver::Solver;
use idyllic_verify::vc::{self, Generated, Kind};
use std::path::{Path, PathBuf};
use std::time::Duration;

const OPTS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

fn solver() -> Option<Solver> {
    let s = Solver::find();
    if s.is_none() {
        eprintln!("no SMT solver (z3, cvc5, or IDYLL_SOLVER) to run: skipped");
    }
    s
}

fn low() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/low")
}

/// tests/low/Kernels.idl, read from its file, so that places are in it.
fn kernels() -> PackageSource {
    let path = low().join("Kernels.idl");
    let text = std::fs::read_to_string(&path).expect("the kernels");
    PackageSource::single("Kernels", "Kernels.idl", &text)
}

fn generated(package: &PackageSource, dir: &Path, overflow: bool) -> Generated {
    idyllic::verify::generate(package, dir, &OPTS, &vc::Options { overflow }).unwrap_or_else(|why| panic!("not generated:\n{why}"))
}

fn report(g: &Generated, solver: &Solver) -> Report {
    check::check(g, solver, Duration::from_secs(20)).expect("the solver answers")
}

/// A one-module program, written here.
fn inline(src: &str, overflow: bool) -> Generated {
    let package = PackageSource::single("Inline", "Inline.idl", src);
    generated(&package, &std::env::temp_dir(), overflow)
}

/// What became of each obligation of `function`, in order of place.
fn of(r: &Report, function: &str) -> Vec<(Kind, Status)> {
    let mut out: Vec<_> = r.checked.iter().filter(|c| c.obligation.function == function).collect();
    out.sort_by_key(|c| c.obligation.place.as_ref().map(|p| p.start));
    out.into_iter().map(|c| (c.obligation.kind.clone(), c.status.clone())).collect()
}

fn kinds(g: &Generated, function: &str) -> Vec<Kind> {
    g.obligations.iter().filter(|o| o.function == function).map(|o| o.kind.clone()).collect()
}

/// Each read, write, index and update of the kernels is an obligation, at
/// the place it was written; loops only the fragment calls may assume what
/// their calls give them, the others nothing.
#[test]
fn the_kernels_obligations_are_where_they_were_written() {
    let g = generated(&kernels(), &low(), false);
    assert_eq!(g.obligations.len(), 16, "{:#?}", g.obligations.iter().map(|o| (&o.function, &o.kind)).collect::<Vec<_>>());
    assert_eq!(kinds(&g, "scheduleFrom"), [Kind::Bounds("read"), Kind::Bounds("read"), Kind::Bounds("read"), Kind::Bounds("read"), Kind::Bounds("write")]);
    assert_eq!(kinds(&g, "pastTheEnd"), [Kind::Bounds("read")]);
    assert_eq!(kinds(&g, "swapFrom").len(), 4);
    assert!(g.obligations.iter().all(|o| !matches!(o.kind, Kind::Overflow(..))));
    // each where it was written
    let mut files = std::collections::HashMap::new();
    let past = g.obligations.iter().find(|o| o.function == "pastTheEnd").expect("pastTheEnd's read");
    let (at, what) = check::locate(past.place.as_ref().expect("a place"), &mut files);
    assert!(at.starts_with("Kernels.idl:") && what == "read b n", "{at}: {what}");
    // marked, or not recursive: called from anywhere
    let open = |name: &str| g.functions.iter().find(|f| f.name == name).expect(name).open;
    assert!(open("schedule") && open("pastTheEnd") && open("sigma0"));
    assert!(!open("scheduleFrom") && !open("sumFrom"));
}

/// Every index the loops' tests give is proved, and so are the reads of
/// SHA-256's schedule, from `t >= 16`, which every call of `scheduleFrom`
/// establishes; the read past the end is not, with the counterexample.
#[test]
fn the_kernels_are_proved_but_the_read_past_the_end() {
    let Some(z) = solver() else { return };
    let g = generated(&kernels(), &low(), false);
    let r = report(&g, &z);
    let text = check::render(&r);
    assert_eq!(r.count(|s| *s == Status::Proved), 15, "{text}");
    assert!(r.assumed.iter().any(|a| a.function == "scheduleFrom" && a.facts == ["t >= 16"]), "{text}");
    assert!(of(&r, "scheduleFrom").iter().all(|(_, s)| *s == Status::Proved), "{text}");
    let past = of(&r, "pastTheEnd");
    assert!(matches!(&past[..], [(Kind::Bounds("read"), Status::Failed(cx))] if cx.iter().any(|(x, _)| x == "n")), "{text}");
    assert!(text.contains("read in bounds: read b n: FAILED, as when n = "), "{text}");
    assert!(text.contains("16 obligations: 15 proved, 1 failed, 0 unknown"), "{text}");
}

/// The worked example: its one `read`, from the end (`len - 1 - i`), is
/// proved by the loop's test, with nothing to assume.
#[test]
fn the_buffers_example_is_proved() {
    let Some(z) = solver() else { return };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/Buffers");
    let package = pipeline::load_package(&dir).expect("the example");
    let r = report(&generated(&package, &dir, false), &z);
    let text = check::render(&r);
    assert_eq!(r.checked.len(), 6, "{text}");
    assert_eq!(r.count(|s| *s == Status::Proved), 6, "{text}");
    assert!(text.contains("src/Main.idl:82:41: reverseFrom: read in bounds: read src (len - 1 - i): proved"), "{text}");
}

const SCHEDULE: &str = "use Std.Low (Mem, Buffer, read, malloc, free)

@extract
run : (n : UInt32) -> UInt32 ! Mem
run n =
  let b = malloc (n : UInt32) 64
      s = from b 16
      u = free b
  in s

@terminating
from : (w : Buffer UInt32 64) -> (t : UInt32) -> UInt32 ! Mem
from w t
  | t < 64 = read w (t - 2) + from w STEP
  | otherwise = 0
";

fn schedule(step: &str, public: bool) -> Generated {
    let src = SCHEDULE.replace("STEP", step);
    let src = if public { src.replace("@terminating\nfrom", "@pub\n@terminating\nfrom") } else { src };
    inline(&src, false)
}

/// What a loop assumes is what every call of it establishes, itself
/// included: `t >= 16` is, stepping up, and is not, stepping down, nor for
/// a loop another package may call.
#[test]
fn a_loop_assumes_only_what_every_call_establishes() {
    let Some(z) = solver() else { return };
    let up = report(&schedule("(t + 1)", false), &z);
    assert_eq!(of(&up, "from"), [(Kind::Bounds("read"), Status::Proved)], "{}", check::render(&up));
    let down = report(&schedule("(t - 20)", false), &z);
    assert!(down.assumed.iter().all(|a| a.function != "from"), "{}", check::render(&down));
    assert!(matches!(&of(&down, "from")[..], [(_, Status::Failed(_))]), "{}", check::render(&down));
    let public = report(&schedule("(t + 1)", true), &z);
    assert!(public.assumed.is_empty(), "{}", check::render(&public));
    assert!(matches!(&of(&public, "from")[..], [(_, Status::Failed(_))]), "{}", check::render(&public));
}

/// A read one past what the test covers fails, where `i + 1` is `len`.
#[test]
fn a_read_the_test_does_not_cover_fails_with_a_counterexample() {
    let Some(z) = solver() else { return };
    let g = inline(
        "use Std.Low (Mem, Buffer, read)

@extract
next : {len : [] UInt32} -> (b : Buffer UInt32 len) -> (i : UInt32) -> UInt32 ! Mem
next b i
  | i < len = read b (i + 1)
  | otherwise = 0
",
        false,
    );
    let r = report(&g, &z);
    let [(Kind::Bounds("read"), Status::Failed(cx))] = &of(&r, "next")[..] else { panic!("{}", check::render(&r)) };
    let get = |x: &str| cx.iter().find(|(y, _)| y == x).map(|(_, v)| v.parse::<u64>().expect("a number")).expect(x);
    assert_eq!(get("i") + 1, get("len"), "{cx:?}");
}

/// Overflow is checked only when asked for: `i + 1` below a length does not
/// overflow, and `i * i` may.
#[test]
fn overflow_is_checked_when_asked_for() {
    let src = "use Std.Low (Mem, Buffer, index)

@extract
@terminating
squares : {len : [] UInt32} -> (b : Buffer UInt32 len) -> (i : UInt32) -> UInt32 ! Mem
squares b i =
  case holds (i < len) of
    Just ok -> index b i ok + i * i + squares b (i + 1)
    Nothing -> 0
";
    assert_eq!(kinds(&inline(src, false), "squares"), [Kind::Bounds("index")]);
    let g = inline(src, true);
    assert_eq!(g.obligations.iter().filter(|o| matches!(o.kind, Kind::Overflow(..))).count(), 4);
    let Some(z) = solver() else { return };
    let r = report(&g, &z);
    let status = |op: &str, proved: bool| r.checked.iter().any(|c| matches!(c.obligation.kind, Kind::Overflow(o, _) if o == op) && (c.status == Status::Proved) == proved);
    assert!(status("*", false), "{}", check::render(&r));
    // `i + 1`, under `i < len`
    assert!(status("+", true), "{}", check::render(&r));
}

/// What a branch found (a read in bounds, past it) holds in that branch
/// only: a read after the test, on both paths, is not proved by it.
#[test]
fn what_a_branch_found_stays_in_the_branch() {
    let Some(z) = solver() else { return };
    let g = inline(
        "use Std.Low (Mem, Buffer, read)

@extract
twice : {len : [] UInt32} -> (b : Buffer UInt32 len) -> (i : UInt32) -> (c : Bool) -> UInt32 ! Mem
twice b i c =
  let x = if c then read b i else read b (i + 1)
  in x + read b (i + 2)
",
        false,
    );
    let r = report(&g, &z);
    let got = of(&r, "twice");
    assert!(matches!(&got[..], [(_, Status::Failed(_)), (_, Status::Failed(_)), (_, Status::Failed(_))]), "{}", check::render(&r));
}
