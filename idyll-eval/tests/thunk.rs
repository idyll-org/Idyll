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

const STREAM: &str = "\
use Std.Thunk (Thunk)

data Stream a = Cons a (Thunk (Stream a))
use Stream.*

tail : Stream a -> Stream a
tail (Cons x t) = t

nats : Int -> Stream Int
nats n = Cons n (nats (n + 1))

map : (a -> b) -> Stream a -> Stream b
map f (Cons x t) = Cons (f x) (map f t)

nth : Int -> Stream a -> a
nth n (Cons x t)
  | n < 1 = x
  | otherwise = nth (n - 1) t

";

// the module's own example: a knot tied with `fix`, each number made once
#[test]
fn a_knot_needs_no_delay_or_force_written() {
    let src = format!(
        "{STREAM}use Std.Thunk (fix, force)\n\n\
         zipWith : (a -> b -> c) -> Stream a -> Stream b -> Stream c\n\
         zipWith f (Cons x s) (Cons y t) = Cons (f x y) (zipWith f s t)\n\n\
         knot : Thunk (Stream Int) -> Stream Int\n\
         knot self = Cons 0 (Cons 1 (zipWith (\\x y -> x + y) self (tail self)))\n\n\
         fibs : () -> Stream Int ! Div\nfibs u = force (fix knot)\n\n"
    );
    let (v, steps) = run(&format!("{src}nth 50 (fibs ())\n"));
    let (_, start) = run(&format!("{src}0\n"));
    assert_eq!(v, "12586269025");
    assert!(steps - start < 20_000, "{} steps", steps - start);
}

// as Idris does: where a `Thunk a` is wanted, an `a` is put off, and where
// an `a` is, a `Thunk a` is forced; `nats` is productive with nothing said
#[test]
fn delay_and_force_are_put_in_where_the_types_say() {
    assert_eq!(run(&format!("{STREAM}nth 5 (map (\\x -> x * 10) (nats 1))\n")).0, "60");
    assert_eq!(run(&format!("{STREAM}case tail (nats 7) of\n  Cons x t -> x\n")).0, "8");
}

// a function of yours that takes a thunk skips what it does not look at,
// as `and` does
#[test]
fn an_argument_put_off_is_never_worked_out_if_not_looked_at() {
    let src = format!(
        "{COSTLY}myAnd : Bool -> Thunk Bool -> Bool\nmyAnd a b\n  | a = force b\n  | otherwise = False\n\n"
    );
    let (v, lazy) = run(&format!("{src}myAnd False (spin 100000 == 7)\n"));
    let (_, plain) = run(&format!("{src}False\n"));
    assert_eq!(v, "False");
    assert!(lazy - plain < 100, "{lazy} steps, against {plain}");
    assert_eq!(run(&format!("{src}myAnd True (spin 10 == 7)\n")).0, "True");
}

// a thunk of a function is applied, and one of data matched, as what it holds
#[test]
fn a_thunk_is_forced_where_what_it_holds_is_used() {
    let src = "use Std.Thunk (Thunk, delay)\n\n\
               twice : Thunk (Int -> Int) -> Int\ntwice f = f (f 1)\n\n\
               first : Thunk (List Int) -> Int\nfirst xs = case xs of\n  y :: ys -> y\n  Nil -> 0\n\n\
               twice (\\x -> x + 3) + first (5 :: Nil)\n";
    assert_eq!(run(src).0, "12");
}

// what is put off captures nothing linear, and does nothing
#[test]
fn what_cannot_be_put_off_is_not() {
    let linear = format!("{STREAM}keep : (x : [1] Int) -> Thunk Int\nkeep x = x\n\n0\n");
    let errors = refused(&linear);
    assert!(errors.iter().any(|e| e.contains("usage mismatch")), "{errors:?}");
    let effect = "use Std.Thunk (Thunk)\nuse Std.Console (writeLine)\n\n\
                  later : () -> Thunk () ! Console\nlater u = writeLine \"now\"\n\n0\n";
    assert!(!refused(effect).is_empty());
}
