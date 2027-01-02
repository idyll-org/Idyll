//! A function that holds what may be used at most once is itself called at
//! most once (`linear.rs`): a lambda over a mutable array, a function given
//! an array and not all its arguments, a clause's lambda over a
//! continuation resumed at most once. Each program here once got one array
//! twice, and wrote through one name what the other then read (README,
//! *Known gaps*, until 2026-12-28).
//!
//! Here, not in the corpora: IdyllBoot/ does not hold to this yet, and the
//! corpora are what it is compared on.

use idyllic::pipeline::{self, Evaluation, Options};
use idyllic_diagnostics::OutputStyle;

const OPTS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

const ARRAY: &str = "use Std.Collections.Mut.Array as M\n\n";

/// The value of a program, which must check and run.
fn value(src: &str) -> String {
    let src = format!("{ARRAY}{src}");
    let out = pipeline::run(&src, &OPTS);
    let errors: Vec<String> = out.diagnostics.iter().map(|d| format!("{}: {:?}", d.message, d.labels)).collect();
    assert!(errors.is_empty(), "{src}\n{errors:#?}");
    match out.evaluation {
        Some(Evaluation::Value(v)) => v,
        other => panic!("{src}\nran to {other:?}"),
    }
}

/// The messages and labels of a program that does not check.
fn rejected(src: &str) -> Vec<String> {
    let src = format!("{ARRAY}{src}");
    let out = pipeline::run(&src, &OPTS);
    assert!(out.has_errors(), "{src}\nchecked");
    out.diagnostics
        .iter()
        .map(|d| match d.labels.first() {
            Some(l) => format!("{}: {}", d.message, l.message),
            None => d.message.clone(),
        })
        .collect()
}

fn refused_as(src: &str, message: &str) {
    let said = rejected(src);
    assert!(said.iter().any(|s| s.starts_with(message)), "{src}\n{said:#?}");
}

const HOLD: &str = "hold : M.Array Int -> () -> M.Array Int\nhold m u = m\n\n";

const TWICE: &str = "(M.freeze (M.write (get ()) 0 1), M.freeze (get ()))";

// --- partial applications ------------------------------------------------------

#[test]
fn a_function_given_an_array_and_not_all_its_arguments_is_called_once() {
    // README's program
    refused_as(&format!("{HOLD}let get = hold (M.new 2 0)\nin {TWICE}\n"), "a linear value used more than once");
    // called once, it is as it was
    assert_eq!(value(&format!("{HOLD}let get = hold (M.new 2 0)\nin M.freeze (M.write (get ()) 0 1)\n")), "#[1; 0]");
    // and its own parameters are its own: a call given all of them is plain
    assert_eq!(value(&format!("{HOLD}M.freeze (hold (M.new 2 0) ())\n")), "#[0; 0]");
}

#[test]
fn a_function_to_be_called_once_is_not_given_where_one_may_be_called_more() {
    let twice = "twice : (() -> M.Array Int) -> (Array Int, Array Int)\n\
                 twice f = (M.freeze (M.write (f ()) 0 1), M.freeze (f ()))\n\n";
    refused_as(&format!("{HOLD}{twice}twice (hold (M.new 2 0))\n"), "a function that may be called only once");
    // a parameter that calls it once takes it
    let once = "once : (f : [1] (() -> M.Array Int)) -> Array Int\nonce f = M.freeze (f ())\n\n";
    assert_eq!(value(&format!("{HOLD}{once}once (hold (M.new 2 0))\n")), "#[0; 0]");
}

// --- lambdas -------------------------------------------------------------------

#[test]
fn a_lambda_out_of_the_let_that_made_its_array_is_called_once() {
    refused_as(&format!("let get = (let m = M.new 2 0 in \\(u : ()) -> m)\nin {TWICE}\n"), "a linear value used more than once");
    assert_eq!(value("let get = (let m = M.new 2 0 in \\(u : ()) -> m)\nin M.freeze (get ())\n"), "#[0; 0]");
}

#[test]
fn a_function_that_returns_a_lambda_over_its_own_array_is_refused() {
    let mk = "mk : () -> () -> M.Array Int\nmk u =\n  let m = M.new 2 0\n  in \\v -> m\n\n";
    refused_as(&format!("{mk}let get = mk ()\nin {TWICE}\n"), "a function that may be called only once");
    // (written so, it is `hold`: its own parameters, and given one of them
    // it is to be called once)
    let keep = "keep : M.Array Int -> () -> M.Array Int\nkeep m = \\u -> m\n\n";
    refused_as(&format!("{keep}let get = keep (M.new 2 0)\nin {TWICE}\n"), "a linear value used more than once");
}

#[test]
fn a_local_function_over_an_array_from_outside_it_is_called_once() {
    let mk = "mk : M.Array Int -> () -> M.Array Int\nmk m =\n  let get u = m\n  in get\n\n";
    refused_as(&format!("{mk}let get = mk (M.new 2 0)\nin {TWICE}\n"), "a function that may be called only once");
    // one with a signature is one to be called once too: called once, it is fine
    let local = |body: &str| format!("f : M.Array Int -> Array Int\nf m =\n  let {{ get : () -> M.Array Int; get u = m }}\n  in {body}\n\nf (M.new 2 0)\n");
    assert_eq!(value(&local("M.freeze (M.write (get ()) 0 1)")), "#[1; 0]");
    refused_as(&local("let a = M.freeze (get ()) in M.freeze (get ())"), "a linear value used more than once");
    // and the array it holds is said to be used twice, where it is, and the
    // function is not said to be too (as IdyllBoot says it)
    let said = rejected("f : (m : [1] M.Array Int) -> (Array Int, Array Int)\nf m = let g = \\(u : ()) -> m in (M.freeze (g ()), M.freeze (g ()))\n\nf (M.new 2 0)\n");
    assert_eq!(said.len(), 1, "{said:#?}");
    assert!(said[0].contains("m is of type"), "{said:#?}");
}

#[test]
fn a_lambda_over_an_array_called_once_where_it_is_made_is_fine() {
    assert_eq!(value("let\n  m = M.new 2 0\n  get = \\(u : ()) -> m\nin M.freeze (get ())\n"), "#[0; 0]");
    // and called twice there, it was refused already, and still is
    refused_as(
        &format!("let\n  m = M.new 2 0\n  get = \\(u : ()) -> m\nin {TWICE}\n"),
        "a linear value used more than once",
    );
}

// --- codata --------------------------------------------------------------------

#[test]
fn a_cocase_over_an_array_is_refused() {
    let wrap = "codata Getter where\n  Get : Getter -> M.Array Int\n\n\
                wrap : M.Array Int -> Getter\nwrap m = cocase\n  Get -> m\n\n";
    refused_as(&format!("{wrap}M.freeze (Getter.Get (wrap (M.new 2 0)))\n"), "a function that may be called only once");
}

// --- continuations ---------------------------------------------------------------

const ASK: &str = "effect Ask where\n  ask : () -> Int\n\n\
                   body : () -> Array Int ! Ask\nbody u =\n  let m = M.new 2 0\n  in M.freeze (M.write m 0 (ask ()))\n\n";

#[test]
fn a_lambda_over_a_continuation_resumed_once_is_called_once() {
    let threaded = "threaded : (() -> Array Int ! Ask) -> Int -> Array Int\n\
                    threaded b =\n  handle b () with\n    return x -> \\(n : Int) -> x\n    ask u k -> \\(n : Int) -> k n n\n\n";
    refused_as(&format!("{ASK}{threaded}let f = threaded body\nin (f 1, f 2)\n"), "a function that may be called only once");
    // a handle given its state at once, as Std's are
    let applied = "threaded : (() -> Array Int ! Ask) -> Int -> Array Int\n\
                   threaded b n =\n  (handle b () with\n    return x -> \\(s : Int) -> x\n    ask u k -> \\(s : Int) -> k s s)\n    n\n\n";
    assert_eq!(value(&format!("{ASK}{applied}threaded body 7\n")), "#[7; 0]");
}

// --- what a lambda holds, by its type ---------------------------------------------

#[test]
fn a_lambda_over_a_function_or_a_value_held_to_a_use_is_called_once() {
    let mismatch = "type mismatch";
    // a function the caller may give called once
    let wrap = "wrap : (f : [1] (() -> M.Array Int)) -> (() -> M.Array Int, Int)\nwrap f = (\\(u : ()) -> f (), 0)\n\n";
    refused_as(&format!("{HOLD}{wrap}case wrap (hold (M.new 2 0)) of\n  (get, n) -> {TWICE}\n"), mismatch);
    // a value of a type the caller may make linear
    let generic = "wrap : {a : Type} -> (x : [1] a) -> (() -> a, Int)\nwrap x = (\\(u : ()) -> x, 0)\n\n";
    refused_as(&format!("{generic}case wrap (M.new 2 0) of\n  (get, n) -> {TWICE}\n"), mismatch);
    // and in a constructor, whose type says what it holds
    let stored = "wrap : M.Array Int -> Maybe (() -> M.Array Int)\nwrap m = Just (\\(u : ()) -> m)\n\n";
    refused_as(&format!("{stored}wrap (M.new 2 0)\n"), mismatch);
}

#[test]
fn a_function_applied_where_it_is_written_may_be_said_to_be_one_that_may_be_called_again() {
    // (as Std's state handlers are: the type is the function's, and it is
    // called the once it is applied)
    let threaded = "threaded : (() -> Array Int ! Ask) -> Int -> Array Int\n\
                    threaded b n =\n  ((handle b () with\n    return x -> \\(s : Int) -> x\n    ask u k -> \\(s : Int) -> k s s) : Int -> Array Int)\n    n\n\n";
    assert_eq!(value(&format!("{ASK}{threaded}threaded body 3\n")), "#[3; 0]");
    // a clause that gives back what resuming gave, the function itself
    let resumed = "threaded : (() -> Array Int ! Ask) -> Int -> Array Int\n\
                   threaded b n =\n  ((handle b () with\n    return x -> \\(s : Int) -> x\n    ask u k -> k 5) : Int -> Array Int)\n    n\n\n";
    assert_eq!(value(&format!("{ASK}{resumed}threaded body 3\n")), "#[5; 0]");
    // and so where `|>` applies it, which calls what it is given the once
    let piped = "threaded : (() -> Array Int ! Ask) -> Int -> Array Int\n\
                 threaded b n =\n  n |> ((handle b () with\n    return x -> \\(s : Int) -> x\n    ask u k -> \\(s : Int) -> k s s) : Int -> Array Int)\n\n";
    assert_eq!(value(&format!("{ASK}{piped}threaded body 4\n")), "#[4; 0]");
    // and one that holds nothing may be called again, given part of what it takes
    let pick = "pick : Int -> Bool\npick = ((\\(u : Int) -> \\(n : Int) -> n > 0) : Int -> Int -> Bool) 0\n\n";
    assert_eq!(value(&format!("{pick}(pick 3, pick 0)\n")), "(True, False)");
    // not where it is kept
    let kept = "threaded : (() -> Array Int ! Ask) -> Int -> Array Int\n\
                threaded b =\n  ((handle b () with\n    return x -> \\(s : Int) -> x\n    ask u k -> \\(s : Int) -> k s s) : Int -> Array Int)\n\n";
    refused_as(&format!("{ASK}{kept}threaded body 3\n"), "a function that may be called only once");
}
