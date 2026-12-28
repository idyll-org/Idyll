//! Thunks (`Std.Thunk`) as the reference interpreter runs them: `delay`
//! puts a function of `()` off, and `force` runs it the first time, keeping
//! what it gave for every time after.

use idyllic::pipeline::{self, Options};
use idyllic_diagnostics::OutputStyle;
use idyllic_world::World;

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// What `src` comes to, and in how many steps.
fn run(src: &str) -> (String, u64) {
    let out = pipeline::compile(src, &OPTIONS);
    assert!(!out.has_errors(), "{src}\n{:?}", out.diagnostics.iter().map(|d| d.message.clone()).collect::<Vec<_>>());
    let checked = out.checked.as_ref().expect("checked");
    let mut world = World::captured();
    match idyll_eval::evaluate_in(checked, 100_000_000, &mut world) {
        Some(Ok(o)) => (o.answer.unwrap_or_else(|| "<value>".into()), o.steps),
        other => panic!("{src}\nran to {other:?}"),
    }
}

/// The errors `src` is refused with.
fn refused(src: &str) -> Vec<String> {
    let out = pipeline::compile(src, &OPTIONS);
    assert!(out.has_errors(), "{src}\nwas accepted");
    out.diagnostics.iter().map(|d| d.message.clone()).collect()
}

const COSTLY: &str = "\
use Std.Thunk (Thunk, delay, force)

@terminating
spin : Int -> Int
spin n
  | n == 0 = 7
  | otherwise = spin (n - 1)

";

#[test]
fn a_thunk_is_worked_out_once() {
    let (once, a) = run(&format!("{COSTLY}let t = delay (\\u -> spin 10000) in force t\n"));
    let (twice, b) = run(&format!("{COSTLY}let t = delay (\\u -> spin 10000) in force t + force t\n"));
    assert_eq!((once.as_str(), twice.as_str()), ("7", "14"));
    // the second force is a few steps, not ten thousand more
    assert!(b - a < 50, "{a} steps once, {b} twice");
}

#[test]
fn nothing_is_worked_out_until_it_is_forced() {
    let (v, put_off) = run(&format!("{COSTLY}let t = delay (\\u -> spin 10000) in 1\n"));
    let (_, plain) = run(&format!("{COSTLY}1\n"));
    assert_eq!(v, "1");
    assert!(put_off - plain < 50, "{put_off} steps, against {plain}");
}

const FIBS: &str = "\
use Std.Thunk (Thunk, delay, force, fix)

data Fibs where
  Cell : Int -> Thunk Fibs -> Fibs
use Fibs.*

nth : Int -> Fibs -> Int
nth n (Cell x rest)
  | n <= 0 = x
  | otherwise = nth (n - 1) (force rest)

zipAdd : Fibs -> Fibs -> Fibs
zipAdd (Cell a s) (Cell b t) = Cell (a + b) (delay (\\u -> zipAdd (force s) (force t)))

later : Fibs -> Fibs
later (Cell x rest) = force rest

-- (tied through a thunk: a definition that refers to itself is worked out
-- again wherever it is used)
fibs : () -> Fibs ! Div
fibs u = force (fix (\\self -> Cell 0 (delay (\\v -> Cell 1 (delay (\\w -> zipAdd (force self) (later (force self))))))))

fibsFrom : Int -> Int -> Fibs
fibsFrom a b = Cell a (delay (\\u -> fibsFrom b (a + b)))

";

// Hughes' `fibs = 0 : 1 : zipWith (+) fibs (tail fibs)`: each number made
// once, from the two kept before it, so twice as far is about twice the work
#[test]
fn a_knot_tied_through_thunks_shares_what_it_has_made() {
    let (_, start) = run(&format!("{FIBS}0\n"));
    let (v, a) = run(&format!("{FIBS}nth 25 (fibs ())\n"));
    let (w, b) = run(&format!("{FIBS}nth 50 (fibs ())\n"));
    assert_eq!((v.as_str(), w.as_str()), ("75025", "12586269025"));
    let (a, b) = (a - start, b - start);
    assert!(b < 3 * a, "{a} steps to the 25th, {b} to the 50th");
    let (x, _) = run(&format!("{FIBS}nth 50 (fibsFrom 0 1)\n"));
    assert_eq!(x, "12586269025");
}

// a call put off by `delay` is observed once more than the thunk is, as a
// call in a `cocase`'s method is: `fibsFrom` needs nothing said
#[test]
fn a_call_put_off_is_productive() {
    let src = "use Std.Thunk (Thunk, delay, force)\n\n\
               data Nats where\n  Next : Int -> Thunk Nats -> Nats\nuse Nats.*\n\n\
               nats : Int -> Nats\nnats n = Next n (delay (\\u -> nats (n + 1)))\n\n\
               case nats 3 of\n  Next x rest -> x\n";
    assert_eq!(run(src).0, "3");
    let bad = "use Std.Thunk (Thunk, delay, force)\n\n\
               bad : Thunk Int\nbad = delay (\\u -> force bad)\n\n0\n";
    let errors = refused(bad);
    assert!(errors.iter().any(|e| e.contains("terminate")), "{errors:?}");
}

// a thunk is shared, so what it puts off captures nothing linear; and a
// thunk of a linear type is linear itself, forced at most once
#[test]
fn nothing_linear_is_handed_out_twice() {
    let head = "use Std.Thunk (Thunk, delay, force)\nuse Std.Collections.Mut.Array (MArray, marrayNew, marrayFreeze)\n\n";
    let captured = format!("{head}keep : (x : [1] Int) -> Thunk Int\nkeep x = delay (\\u -> x)\n\n0\n");
    let errors = refused(&captured);
    assert!(errors.iter().any(|e| e.contains("usage mismatch")), "{errors:?}");
    let twice = format!(
        "{head}both : Thunk (MArray Int) -> (Array Int, Array Int)\nboth t = (marrayFreeze (force t), marrayFreeze (force t))\n\n0\n"
    );
    let errors = refused(&twice);
    assert!(errors.iter().any(|e| e.contains("linear value used more than once")), "{errors:?}");
    let once = format!(
        "{head}one : Thunk (MArray Int) -> Array Int\none t = marrayFreeze (force t)\n\n\
         arrayLen (one (delay (\\u -> marrayNew 3 0)))\n"
    );
    assert_eq!(run(&once).0, "3");
}

// a thunk holds a function, which no compact region holds
#[test]
fn no_region_holds_a_thunk() {
    let src = "use Std.Thunk (Thunk, delay)\nuse Std.Compact (Compact, make)\n\n\
               held : Compact (Thunk Int)\nheld = make (delay (\\u -> 1))\n\n0\n";
    let errors = refused(src);
    assert!(errors.iter().any(|e| e.contains("thunk")), "{errors:?}");
}
