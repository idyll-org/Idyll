//! Thunks (`Std.Thunk`) lowered to Cut: a thunk is one of the runtime's
//! cells holding a closure of `()`, the one it was made with until it is
//! forced and one that gives what that gave from then on, so Glade and Silo
//! need nothing of their own for it.
//!
//! What runs is run here by `idyllic_cut::run`, the reference interpreter of
//! Cut, which needs no runtime.

use idyllic::pipeline::{self, Evaluation, Options};
use idyllic_cut::{parse, run};
use idyllic_diagnostics::OutputStyle;

const OPTS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// A program that must check: its Cut.
fn cut(src: &str) -> String {
    let out = pipeline::compile(src, &OPTS);
    let d: Vec<String> = out.diagnostics.iter().map(|d| d.message.clone()).collect();
    assert!(d.is_empty(), "{src}\n{d:#?}");
    match &out.cut {
        Some(cut) => cut.clone(),
        None => panic!("{src}\nnot lowered: {:?}", out.not_lowered),
    }
}

/// What a program prints as its answer, run by Cut's reference interpreter
/// with `fuel` steps.
fn answer(src: &str, fuel: usize) -> String {
    let cut = cut(src);
    let program = parse::program(&cut).unwrap_or_else(|e| panic!("{cut}\n{e:?}"));
    match run::run(&program, fuel) {
        (_, run::Outcome::Done(Some(answer))) => answer.trim_start_matches(|c: char| !c.is_ascii_graphic() || c == '\u{1}').to_string(),
        other => panic!("{src}\nran to {other:?}"),
    }
}

const FIBS: &str = "\
use Std.Thunk (Thunk, delay, force, fix)

data Fibs where
  Cell : Int -> Thunk Fibs -> Fibs
use Fibs.*

nth : Int -> Fibs -> Int
nth n (Cell x rest)
  | n < 1 = x
  | otherwise = nth (n - 1) (force rest)

zipAdd : Fibs -> Fibs -> Fibs
zipAdd (Cell a s) (Cell b t) = Cell (a + b) (delay (\\u -> zipAdd (force s) (force t)))

later : Fibs -> Fibs
later (Cell x rest) = force rest

fibs : () -> Fibs ! Div
fibs u = force (fix (\\self -> Cell 0 (delay (\\v -> Cell 1 (delay (\\w -> zipAdd (force self) (later (force self))))))))

";

#[test]
fn a_thunk_is_a_cell_of_a_closure() {
    let src = "use Std.Thunk (Thunk, delay, force)\n\nlet t = delay (\\u -> 20 + 1) in force t + force t\n";
    let lowered = cut(src);
    assert!(lowered.contains("#force") && lowered.contains("prim newRef("), "{lowered}");
    assert_eq!(answer(src, 1_000_000), "42");
}

// put off, a number that is never asked for is never worked out: it would
// divide by zero
#[test]
fn what_is_not_forced_is_not_run() {
    let src = "use Std.Thunk (Thunk, delay, force)\n\nlet t = delay (\\u -> 1 / 0) in 5\n";
    assert_eq!(answer(src, 1_000_000), "5");
}

// worked out again at each look, the 60th would take billions of steps; kept,
// it takes thousands
#[test]
fn a_knot_tied_through_thunks_is_shared_on_cut() {
    assert_eq!(answer(&format!("{FIBS}nth 60 (fibs ())\n"), 3_000_000), "1548008755920");
}

#[test]
fn a_thunk_maps_and_is_ready() {
    let src = "use Std.Thunk as T\n\nT.force (T.map (\\x -> x * 2) (T.ready 21))\n";
    assert_eq!(answer(src, 1_000_000), "42");
}

// numbers, floats and a knot, each held at its own representation in the
// runtime's cell (on CI, where Glade is)
#[test]
fn it_runs_on_the_runtime() {
    let programs = [
        ("use Std.Thunk (Thunk, delay, force)\n\nlet t = delay (\\u -> 20 + 1) in force t + force t\n".to_string(), "42"),
        ("use Std.Thunk (Thunk, delay, force)\n\nlet t = delay (\\u -> 1.5) in force t + force t\n".to_string(), "3.0"),
        (format!("{FIBS}nth 60 (fibs ())\n"), "1548008755920"),
    ];
    for (src, want) in programs {
        let out = pipeline::run(&src, &OPTS);
        assert!(out.diagnostics.is_empty(), "{src}\n{:?}", out.diagnostics.iter().map(|d| d.message.clone()).collect::<Vec<_>>());
        match &out.evaluation {
            Some(Evaluation::Value(v)) => assert_eq!(v, want, "{src}"),
            Some(Evaluation::Failed(why)) if why.contains("needs `glade`") => {}
            other => panic!("{src}\nran to {other:?}"),
        }
    }
}

// with `delay` and `force` put in by the checker, the same cells: a stream
// whose tail is kept, run by Cut's interpreter and on the runtime
#[test]
fn delay_and_force_put_in_lower_as_written_ones_do() {
    let src = "use Std.Thunk (Thunk)\n\n\
               data Stream a = Cons a (Thunk (Stream a))\nuse Stream.*\n\n\
               nats : Int -> Stream Int\nnats n = Cons n (nats (n + 1))\n\n\
               nth : Int -> Stream a -> a\nnth n (Cons x t)\n  | n < 1 = x\n  | otherwise = nth (n - 1) t\n\n\
               nth 30 (nats 12)\n";
    assert!(cut(src).contains("#delay"));
    assert_eq!(answer(src, 1_000_000), "42");
    let out = pipeline::run(src, &OPTS);
    match &out.evaluation {
        Some(Evaluation::Value(v)) => assert_eq!(v, "42"),
        Some(Evaluation::Failed(why)) if why.contains("needs `glade`") => {}
        other => panic!("ran to {other:?}"),
    }
}
