//! Effects (phase 2 of the roadmap): rows on arrows, `Div` and the
//! termination checker behind it, the rule that nothing with effects gets
//! into a type, and matching on erased values their types decide.

use idyllic::meadow::Runtime;
use idyllic::pipeline::{self, Evaluation, Options};
use idyllic_diagnostics::OutputStyle;

fn run(src: &str) -> pipeline::Output {
    pipeline::run(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false })
}

fn diags(out: &pipeline::Output) -> Vec<String> {
    out.diagnostics
        .iter()
        .map(|d| match d.labels.first() {
            Some(l) => format!("{}: {}", d.message, l.message),
            None => d.message.clone(),
        })
        .collect()
}

fn accepts(src: &str) -> pipeline::Output {
    let out = run(src);
    assert!(out.diagnostics.is_empty(), "{src}\nunexpected diagnostics: {:#?}", diags(&out));
    out
}

fn rejects(src: &str, expected: &[&str]) {
    assert_eq!(diags(&run(src)), expected, "{src}");
}

fn ty(src: &str) -> String {
    accepts(src).body_type.unwrap_or_else(|| panic!("{src}\nno body type"))
}

const NAT: &str = "data Nat = Z | S Nat\n\nuse Nat.*\n\n";
const SPIN: &str = "spin : Int -> Int ! Div\nspin n = spin n\n\n";

// ---------------------------------------------------------------------------
// Rows
// ---------------------------------------------------------------------------

#[test]
fn a_row_goes_after_an_arrow() {
    assert_eq!(ty("Int -> Int ! Div"), "Type");
    assert_eq!(ty("Int -> Int -> Int ! Div"), "Type");
    // `Effect` is a type like `Grade`
    assert_eq!(ty("{e : Effect} -> (Int -> Int ! e) -> Int ! e"), "Type");
    assert_eq!(ty("Int -> Int ! {Div}"), "Type");
    // an empty row is no row at all
    assert_eq!(ty("(Int -> Int ! {}) : Type"), "Type");
    // a recursive definition's type is a function's
    rejects("xs : Int ! Div\nxs = xs\n", &["effects belong to a function type: write this after an arrow, as in a -> b ! e"]);
}

#[test]
fn a_row_is_a_set() {
    accepts("f : Int -> Int ! {Div, Div}\nf = \\(n : Int) -> n\n\ng : Int -> Int ! Div\ng = f\n");
}

#[test]
fn a_lambdas_row_is_what_its_body_does() {
    assert_eq!(ty(&format!("{SPIN}\\(n : Int) -> spin n")), "(n : Int) -> Int ! Div");
    assert_eq!(ty(&format!("{SPIN}\\(n : Int) -> n")), "(n : Int) -> Int");
}

#[test]
fn a_signature_with_no_row_allows_none() {
    rejects(
        &format!("{SPIN}f : Int -> Int\nf n = spin n\n"),
        &["effects not allowed: this has the effects Div, but its type allows none"],
    );
    accepts(&format!("{SPIN}f : Int -> Int ! Div\nf n = spin n\n"));
    // a definition that is not a function says it with its type
    rejects(&format!("{SPIN}x : Int\nx = spin 0\n"), &["effects not allowed: this has the effects Div, but its type allows none"]);
    accepts(&format!("{SPIN}x : Int ! Div\nx = spin 0\n"));
}

#[test]
fn a_row_variable_takes_what_it_is_given() {
    let apply = "apply : (f : a -> b ! e) -> a -> b ! e\napply f x = f x\n\n";
    // pure where the function is pure
    accepts(&format!("{apply}pure : Int -> Int\npure n = apply (\\(x : Int) -> x) n\n"));
    // and with the function's effects where it has some
    rejects(
        &format!("{SPIN}{apply}f : Int -> Int\nf n = apply spin n\n"),
        &["effects not allowed: this has the effects Div, but its type allows none"],
    );
    accepts(&format!("{SPIN}{apply}f : Int -> Int ! Div\nf n = apply spin n\n"));
}

// ---------------------------------------------------------------------------
// Div
// ---------------------------------------------------------------------------

/// Two functions with different effects, given to one with one row for
/// both: the row is what they do between them. A function with fewer
/// effects fits where more are allowed, and a row variable is not fixed by
/// the first thing it meets.
#[test]
fn functions_with_different_effects_compose() {
    let effects = "effect Ask where\n  ask : () -> Int\n\neffect Log where\n  log : Int -> ()\n\n\
                   compose : {a b c : Type} -> {r s : Grade} -> (f : (y : [s] b) -> c ! e) -> (g : [s] ((x : [r] a) -> b ! e)) -> (x : [s * r] a) -> c ! e\n\
                   compose f g x = f (g x)\n\n";
    let named = "addAsk : Int -> Int ! Ask\naddAsk n = n + ask ()\n\nlogged : Int -> Int ! Log\nlogged n = let u = log n in n\n\n";
    // named, as they are; wrapped in lambdas; and with rows of their own
    accepts(&format!("{effects}{named}both : Int -> Int ! {{Ask, Log}}\nboth n = compose logged addAsk n\n"));
    accepts(&format!("{effects}{named}both : Int -> Int ! {{Ask, Log}}\nboth n = compose (\\y -> logged y) (\\x -> addAsk x) n\n"));
    let open = "addAsk : Int -> Int ! {Ask | e}\naddAsk n = n + ask ()\n\nlogged : Int -> Int ! {Log | e}\nlogged n = let u = log n in n\n\n";
    accepts(&format!("{effects}{open}both : Int -> Int ! {{Ask, Log}}\nboth n = compose logged addAsk n\n"));
    // with no signature, the row found is what they do, and no more
    let out = accepts(&format!("{effects}{named}both n = compose logged addAsk n\n\nboth"));
    assert_eq!(out.body_type.as_deref(), Some("(n : Int) -> Int ! {Ask, Log}"));
    // and what they do is still checked against what is allowed
    rejects(
        &format!("{effects}{named}both : Int -> Int ! Log\nboth n = compose logged addAsk n\n"),
        &["effects not allowed: this has the effects {Ask, Log}, but its type allows Log"],
    );
    // A row variable of kind `Effect` still takes no effect resumed more
    // than once, however it is filled, and says so once; one bound at
    // `Effect []` takes it.
    let choose = "effect Choose where\n  @many flip : () -> Bool\n\npick : Int -> Int ! Choose\npick n = if flip () then n else 0\n\n";
    rejects(
        &format!("{effects}{named}{choose}both : Int -> Int ! {{Ask, Choose}}\nboth n = compose pick addAsk n\n"),
        &["these effects may be resumed more than once: the implicit argument e stands for effects resumed at most once, and Choose has an operation declared @many"],
    );
    accepts(&format!(
        "{effects}{named}{choose}composeM : {{e : Effect []}} -> (f : b -> c ! e) -> (g : a -> b ! e) -> (x : a) -> c ! e\n\
         composeM f g x = f (g x)\n\nboth : Int -> Int ! {{Ask, Choose}}\nboth n = composeM pick addAsk n\n"
    ));
}

#[test]
fn a_recursion_the_checker_cannot_see_end_needs_div() {
    rejects(
        "count : (n : [] Int) -> Int\ncount n = if n == 0 then 0 else count (n - 1)\n",
        &["count may not terminate: no argument gets smaller on every round of its recursion, so it has the effect Div"],
    );
    let src = "count : (n : [] Int) -> Int ! Div\ncount n = if n == 0 then 0 else count (n - 1)\n\ncount 10\n";
    assert_eq!(accepts(src).evaluation, Some(Evaluation::Value("0".into())));
}

#[test]
fn structural_recursion_is_total() {
    accepts(&format!("{NAT}double : Nat -> Nat\ndouble Z = Z\ndouble (S n) = S (S (double n))\n"));
}

#[test]
fn a_program_may_diverge() {
    let opts = Options { debug: false, style: OutputStyle::PLAIN, live: false };
    let out = pipeline::run_within(&format!("{SPIN}spin 0\n"), &opts, std::time::Duration::from_secs(2));
    assert!(matches!(out.evaluation, Some(Evaluation::TimedOut(_))), "{:?}", out.evaluation);
}

// ---------------------------------------------------------------------------
// Nothing with effects gets into a type
// ---------------------------------------------------------------------------

#[test]
fn a_type_is_pure() {
    let vec = "data Vec : Nat -> Type -> Type where\n  Nil : Vec Z a\n  Cons : a -> Vec n a -> Vec (S n) a\n\nuse Vec.*\n\n";
    let spin = "spinN : Nat -> Nat ! Div\nspinN n = spinN n\n\n";
    rejects(
        &format!("{NAT}{vec}{spin}f : Vec (spinN Z) Int -> Int\nf v = 0\n"),
        &["a type must be pure: computing this type has the effects Div"],
    );
}

#[test]
fn a_type_cannot_depend_on_an_argument_with_effects() {
    let vec = "data Vec : Nat -> Type -> Type where\n  Nil : Vec Z a\n  Cons : a -> Vec n a -> Vec (S n) a\n\nuse Vec.*\n\n";
    let spin = "spinN : Nat -> Nat ! Div\nspinN n = spinN n\n\n";
    let len = "len : (n : Nat) -> (v : [0] Vec n Int) -> Nat\nlen n v = n\n\n";
    rejects(
        &format!("{NAT}{vec}{spin}{len}g : Nat ! Div\ng = len (spinN Z) Nil\n"),
        &["a type cannot depend on this: the result type mentions this argument, which has the effects Div"],
    );
    // bound to a variable first, it is fine: the type sees the variable
    accepts(&format!(
        "{NAT}{vec}{spin}{len}g : Nat ! Div\ng = let m = spinN Z in m\n"
    ));
}

#[test]
fn an_erased_argument_is_pure() {
    rejects(
        &format!("{SPIN}(\\(n : [0] Int) -> 5) (spin 0)"),
        &["an erased argument must be pure: this has the effects Div, but it is never run, so they could not happen"],
    );
}

#[test]
fn a_let_with_effects_is_opaque_to_the_types() {
    let vec = "data Vec : Nat -> Type -> Type where\n  Nil : Vec Z a\n  Cons : a -> Vec n a -> Vec (S n) a\n\nuse Vec.*\n\n";
    let spin = "spinN : Nat -> Nat ! Div\nspinN n = spinN n\n\n";
    let rep = "rep : (n : Nat) -> Vec n Int\nrep Z = Nil\nrep (S k) = Cons 0 (rep k)\n\n";
    rejects(
        &format!("{NAT}{vec}{spin}{rep}let m = spinN Z in rep m"),
        &["a type cannot depend on this: the type of this depends on m, whose definition has effects"],
    );
}

// ---------------------------------------------------------------------------
// Matching on what is erased
// ---------------------------------------------------------------------------

const EQ: &str = "data Eq : Nat -> Nat -> Type where\n  Refl : Eq x x\n\nuse Eq.*\n\n";

#[test]
fn an_erased_proof_can_be_matched_on() {
    let vec = "data Vec : Nat -> Type -> Type where\n  Nil : Vec Z a\n  Cons : a -> Vec n a -> Vec (S n) a\n\nuse Vec.*\n\n";
    let src = format!(
        "{NAT}{vec}{EQ}transport : (p : [0] Eq n m) -> Vec n a -> Vec m a\ntransport Refl v = v\n\n\
         transport Refl (Cons 1 Nil)\n"
    );
    let out = accepts(&src);
    assert_eq!(out.evaluation, Some(Evaluation::Value("Cons 1 Nil".into())));
    // and nothing is looked at: no case on the proof, in the program's own
    // code (the prelude's has cases of its own)
    let cut = out.cut.expect("lowered");
    let own = &cut[cut.find("def idyll:Main/transport").expect("transport is lowered")..];
    let own = &own[..own.find("\n\n").unwrap_or(own.len())];
    assert!(!own.contains("case {"), "{own}");
}

#[test]
fn an_erased_value_with_a_choice_cannot_be_matched_on() {
    rejects(
        &format!("{NAT}f : (m : [0] Nat) -> Int\nf Z = 0\nf (S n) = 1\n"),
        &["usage mismatch: m has grade 0, but is used once"],
    );
}

#[test]
fn an_erased_value_of_an_empty_type_is_impossible() {
    let fin = "data Fin : Nat -> Type where\n  FZ : Fin (S n)\n  FS : Fin n -> Fin (S n)\n\nuse Fin.*\n\n";
    accepts(&format!("{NAT}{fin}noFin : (i : [0] Fin Z) -> Int\nnoFin i impossible\n"));
}

// ---------------------------------------------------------------------------
// The program's own effects, and handlers
// ---------------------------------------------------------------------------

fn value(src: &str) -> String {
    let out = accepts(src);
    match (out.evaluation, out.body_type) {
        (Some(Evaluation::Value(v)), Some(ty)) => format!("{v} : {ty}"),
        other => panic!("{src}\nexpected a value, got {other:?}"),
    }
}

const ASK: &str = "effect Ask where\n  ask : () -> Int\n\n";
const SUM3: &str = "sum3 : () -> Int ! Ask\nsum3 u = ask () + ask () + ask ()\n\n";

#[test]
fn an_operation_is_a_function_with_its_effect() {
    let out = accepts(ASK);
    assert!(out.decls.contains(&("ask".into(), "() -> Int ! Ask".into())), "{:?}", out.decls);
    assert!(out.decls.contains(&("Ask".into(), "Effect".into())), "{:?}", out.decls);
    let state = "effect State (s : Type) where\n  get : () -> s\n  put : s -> ()\n\n";
    let out = accepts(state);
    assert!(out.decls.contains(&("put".into(), "{s : Type} -> s -> () ! State s".into())), "{:?}", out.decls);
}

// `let _ = e in body` runs `e` for what it does, in order, and names
// nothing: there is no `do`, as an effect is no monad to bind through.
#[test]
fn let_underscore_runs_an_operation_for_what_it_does() {
    let tick = "effect Tick where\n  tick : Int -> ()\n\n";
    let three = "three : () -> () ! Tick\nthree u =\n  let _ = tick 1\n      _ = tick 2\n  in let _ = tick 3 in ()\n\n";
    let run = "(handle three () with\n  return _ -> \\(s : Int) -> s\n  tick n k -> \\(s : Int) -> k () (s * 10 + n)) 0\n";
    assert_eq!(value(&format!("{tick}{three}{run}")), "123 : Int");
}

#[test]
fn a_handler_answers_its_operations() {
    assert_eq!(value(&format!("{ASK}{SUM3}handle sum3 () with\n  ask _ k -> k 10\n")), "30 : Int");
}

// A handler answering millions of operations keeps to the stack it began
// with, on both of Meadow's runtimes: each `ask` is answered and the body
// resumed, and nothing either leaves behind piles up. (On Silo a frame was
// left behind each time, and the stack ran out between 400 thousand
// operations and a million.)
#[test]
fn a_handler_answers_millions_of_operations_in_the_stack_it_began_with() {
    let src = format!(
        "{ASK}sumAsks : (n : [] Int) -> (acc : [] Int) -> Int ! {{Ask, Div}}\n\
         sumAsks n acc = if n == 0 then acc else sumAsks (n - 1) (acc + ask ())\n\n\
         handle sumAsks 3000000 0 with\n  ask _ k -> k 1\n"
    );
    let package = pipeline::PackageSource::single("Main", "src/Main.idl", &src);
    let opts = Options { debug: false, style: OutputStyle::PLAIN, live: false };
    for runtime in [Runtime::Glade, Runtime::Silo] {
        let out = pipeline::run_package_on(&package, &opts, Vec::new(), runtime);
        assert!(
            matches!(&out.evaluation, Some(Evaluation::Value(v)) if v == "3000000"),
            "on {runtime:?}: {:?} {:?}",
            out.evaluation,
            diags(&out)
        );
    }
}

#[test]
fn a_handler_need_not_resume() {
    let fail = "effect Fail where\n  fail : () -> Int\n\n\
                safeDiv : (a : [] Int) -> (b : [] Int) -> Int ! Fail\n\
                safeDiv a b = if b == 0 then fail () else a / b\n\n";
    let src = |a: u32, b: u32| format!("{fail}handle safeDiv {a} {b} with\n  return x -> x + 1\n  fail _ k -> 0\n");
    assert_eq!(value(&src(7, 0)), "0 : Int");
    assert_eq!(value(&src(7, 2)), "4 : Int");
}

#[test]
fn a_handler_can_resume_more_than_once() {
    let src = "effect Choose where\n  @many flip : () -> Bool\n\n\
               pick : () -> Int ! Choose\npick u = if flip () then 1 else 10\n\n\
               handle pick () with\n  flip _ k -> k True + k False\n";
    assert_eq!(value(src), "11 : Int");
}

#[test]
fn only_an_operation_marked_many_is_resumed_more_than_once() {
    // unmarked, an operation is resumed at most once: once, or never
    let coin = "effect Coin where\n  toss : () -> Bool\n\n";
    rejects(
        &format!("{coin}handle (if toss () then 1 else 2) with\n  toss _ k -> k True + k False\n"),
        &["toss is resumed more than once: this clause may resume toss more than once, and Coin declares it to be resumed at most once"],
    );
    assert_eq!(value(&format!("{coin}handle (if toss () then 1 else 2) with\n  toss _ k -> k True\n")), "1 : Int");
    assert_eq!(value(&format!("{coin}handle (if toss () then 1 else 2) with\n  toss _ k -> 0\n")), "0 : Int");
    // a resumption whose use depends on the argument is at most once too
    assert_eq!(
        value(&format!("{coin}handle (if toss () then 1 else 2) with\n  toss _ k -> if False then 0 else k False\n")),
        "2 : Int"
    );
    // the mark is part of what a compiled package says of its operations
    let out = accepts("effect Choose where\n  @many flip : () -> Bool\n  pickOne : () -> Int\n\n");
    let ops = &out.checked.as_ref().expect("checked").ops;
    let many: Vec<(&str, bool)> = {
        let mut v: Vec<(&str, bool)> =
            ops.values().map(|o| (o.name.as_str(), o.many)).filter(|(n, _)| ["flip", "pickOne"].contains(n)).collect();
        v.sort();
        v
    };
    assert_eq!(many, [("flip", true), ("pickOne", false)]);
}

#[test]
fn a_row_variable_takes_effects_resumed_at_most_once_unless_it_says_otherwise() {
    let choose = "effect Choose where\n  @many flip : () -> Bool\n\n";
    let ask = "effect Ask where\n  ask : () -> Int\n\n";
    // an effect with an operation resumed more than once has the other kind
    let out = accepts(&format!("{choose}{ask}"));
    assert!(out.decls.contains(&("Choose".into(), "Effect []".into())), "{:?}", out.decls);
    assert!(out.decls.contains(&("Ask".into(), "Effect".into())), "{:?}", out.decls);
    // a row variable a signature binds for you is `Effect`
    let twice = "twice : (f : [] (() -> Int ! e)) -> Int ! e\ntwice f = f () + f ()\n\n";
    let out = accepts(twice);
    assert!(out.decls.contains(&("twice".into(), "{e : Effect} -> (f : () -> Int ! e) -> Int ! e".into())), "{:?}", out.decls);
    // so it takes `Ask`, and not `Choose`
    let pick_ask = "pickA : () -> Int ! Ask\npickA u = ask ()\n\n";
    assert_eq!(value(&format!("{ask}{twice}{pick_ask}handle twice pickA with\n  ask _ k -> k 5\n")), "10 : Int");
    let pick = "pick : () -> Int ! Choose\npick u = if flip () then 1 else 10\n\n";
    rejects(
        &format!("{choose}{twice}{pick}handle twice pick with\n  flip _ k -> k True + k False\n"),
        &["these effects may be resumed more than once: the implicit argument e stands for effects resumed at most once, and Choose has an operation declared @many"],
    );
    // unless it says it takes them
    let twice_many = "twiceM : {e : Effect []} -> (f : [] (() -> Int ! e)) -> Int ! e\ntwiceM f = f () + f ()\n\n";
    assert_eq!(value(&format!("{choose}{twice_many}{pick}handle twiceM pick with\n  flip _ k -> k True + k False\n")), "44 : Int");
    // and one that takes them takes the others too
    assert_eq!(value(&format!("{ask}{twice_many}{pick_ask}handle twiceM pickA with\n  ask _ k -> k 5\n")), "10 : Int");
    // an alias has its row's kind
    let out = accepts(&format!("{choose}{ask}effect Both = {{Choose, Ask}}\neffect JustAsk = {{Ask}}\n"));
    assert!(out.decls.contains(&("Both".into(), "Effect []".into())), "{:?}", out.decls);
    assert!(out.decls.contains(&("JustAsk".into(), "Effect".into())), "{:?}", out.decls);
}

#[test]
fn state_is_a_handler_returning_a_function() {
    let src = "effect State (s : Type) where\n  get : () -> s\n  put : (x : [] s) -> ()\n\n\
               counter : () -> Int ! State Int\n\
               counter u =\n  let a = get () in\n  let b = put (a + 1) in\n  let c = get () in\n  c * 10\n\n\
               run : (s : [] Int) -> Int\n\
               run = handle counter () with\n  return x -> \\(s : [] Int) -> x\n  \
               get _ k -> \\(s : [] Int) -> k s s\n  put s2 k -> \\(s : [] Int) -> k () s2\n\n\
               run 4\n";
    assert_eq!(value(src), "50 : Int");
}

#[test]
fn handlers_nest_and_effects_stay_polymorphic() {
    let src = "effect Log where\n  log : Int -> ()\n\n\
               twice : (f : [] (() -> Int ! e)) -> Int ! e\ntwice f = f () + f ()\n\n\
               logged : () -> Int ! {Ask, Log}\nlogged u = let x = log 1 in ask ()\n\n\
               inner : () -> Int ! Log\ninner u = handle twice logged with\n  ask _ k -> let y = log 100 in k 5\n\n\
               handle inner () with\n  return x -> x\n  log n k -> n + k ()\n";
    assert_eq!(value(&format!("{ASK}{src}")), "212 : Int");
}

#[test]
fn a_handled_effect_leaves_the_row() {
    // `inner` would not check if its handler left `Ask` behind
    accepts(&format!("{ASK}{SUM3}f : () -> Int\nf u = handle sum3 () with\n  ask _ k -> k 1\n"));
}

#[test]
fn an_effect_nothing_handles_is_an_error() {
    rejects(&format!("{ASK}ask ()\n"), &["unhandled effects: the program has the effects Ask, and nothing handles them"]);
    rejects(
        &format!("{ASK}f : () -> Int\nf u = ask ()\n"),
        &["effects not allowed: this has the effects Ask, but its type allows none"],
    );
}

#[test]
fn a_handler_handles_one_effect_and_all_of_it() {
    let two = "effect Two where\n  one : () -> Int\n  two : () -> Int\n\n";
    rejects(
        &format!("{two}handle one () with\n  one _ k -> k 1\n"),
        &["the handler does not handle every operation: missing: two"],
    );
    rejects(
        &format!("{ASK}{two}handle ask () with\n  ask _ k -> k 1\n  one _ k -> k 2\n  two _ k -> k 3\n"),
        &["one handler, one effect: this operation belongs to another effect than the clauses before it"],
    );
    rejects(
        &format!("{ASK}handle ask () with\n  ask _ k -> k 1\n  ask _ k -> k 2\n"),
        &["ask is handled twice: this clause can never be taken"],
    );
    rejects(
        &format!("{ASK}f : Int -> Int\nf x = x\n\nhandle ask () with\n  f _ k -> k 1\n"),
        &["f is not an operation: a handler's clauses are for the operations of an effect, and return"],
    );
    rejects(
        &format!("{ASK}handle ask () with\n  ask k -> k 1\n"),
        &["ask's clause names 2 things: ask x k -> .., for its argument and the resumption"],
    );
}

#[test]
fn an_operation_takes_arguments() {
    rejects("effect Bad where\n  bad : Int\n", &["bad is not an operation's type: an operation takes arguments and gives a result, as in a -> b; use () for none"]);
    // as many as its type has arrows; it is performed once it has them all,
    // and can be passed as a function until then
    let calc = "effect Calc where\n  add2 : Int -> Int -> Int\n  neg : Int -> Int\n\n";
    let src = format!(
        "{calc}apply2 : (f : Int -> Int -> Int ! e) -> Int ! e\napply2 f = f 30 4\n\n\
         handle add2 1 (neg 2) + apply2 add2 with\n  add2 a b k -> k (a + b)\n  neg n k -> k (0 - n)\n"
    );
    assert_eq!(accepts(&src).evaluation, Some(Evaluation::Value("33".into())));
    rejects(
        &format!("{calc}handle add2 1 2 with\n  add2 a k -> k a\n  neg n k -> k n\n"),
        &["add2's clause names 3 things: add2 x y k -> .., for its arguments and the resumption"],
    );
}

#[test]
fn a_producer_can_go_on_for_ever_if_its_consumer_stops() {
    // Meadow's streams, in small: `from` yields for ever, and the handler
    // stops resuming it after five
    let src = "effect Yield where\n  \
               yield : (x : [] Int) -> ()\n\
               \n\
               from : (n : [] Int) -> () ! {Yield, Div}\n\
               from n = let u = yield n in from (n + 1)\n\
               \n\
               first : () -> ((n : [] Int) -> List Int ! Div) ! Div\n\
               first u = handle from 0 with\n  \
               return v -> \\(n : [] Int) -> Nil\n  \
               yield x k -> \\(n : [] Int) -> if n == 0 then Nil else x :: k () (n - 1)\n\
               \n\
               first () 5\n";
    assert_eq!(value(src), "0 :: 1 :: 2 :: 3 :: 4 :: Nil : List Int");
}

// ---------------------------------------------------------------------------
// Aliases, the console and main
// ---------------------------------------------------------------------------

const LOG: &str = "effect Log where\n  log : () -> ()\n\n";

#[test]
fn an_effect_alias_names_a_row() {
    let src = format!(
        "{ASK}{LOG}effect App = {{Log, Ask}}\n\n\
         work : () -> Int ! App\nwork u = let v = log () in ask () * 2\n\n\
         twice : (f : [] (() -> Int ! {{App | e}})) -> Int ! {{App | e}}\ntwice f = f () + f ()\n\n\
         handle (handle twice work with {{ ask _ k -> k 21 }}) with\n  log _ k -> k ()\n"
    );
    let out = accepts(&src);
    assert_eq!(out.evaluation, Some(Evaluation::Value("84".into())));
    // it is a definition of a row, and what it names is what is shown
    assert!(out.decls.contains(&("App".into(), "Effect".into())), "{:?}", out.decls);
    assert!(out.decls.contains(&("work".into(), "() -> Int ! {Ask, Log}".into())), "{:?}", out.decls);
}

#[test]
fn an_effect_alias_can_have_parameters() {
    let state = "effect Read (s : Type) where\n  get : () -> s\n\n";
    let src = format!(
        "{state}effect Stateful s = {{Read s, Div}}\n\n\
         count : Int -> Int ! Stateful Int\ncount n = n + get ()\n\n\
         handle count 1 with\n  get _ k -> k 41\n"
    );
    let out = accepts(&src);
    assert!(out.decls.contains(&("Stateful".into(), "(s : Type) -> Effect".into())), "{:?}", out.decls);
    assert_eq!(out.evaluation, Some(Evaluation::Value("42".into())));
}

#[test]
fn the_runtime_handles_the_console() {
    let out = accepts("let u = putStrLn \"hello\" in printInt 42\n");
    assert_eq!(out.printed, "hello\n42\n");
    assert_eq!(out.evaluation, Some(Evaluation::Value("()".into())));
    // and only the console, and divergence: the effects in `Eff`
    rejects(
        &format!("{ASK}ask ()\n"),
        &["unhandled effects: the program has the effects Ask, and nothing handles them"],
    );
}

#[test]
fn a_program_with_a_main_runs_it() {
    let src = "count : (n : [] Int) -> () ! Eff\n\
               count n = if n == 0 then putStrLn \"liftoff\" else let u = printInt n in count (n - 1)\n\n\
               main : () -> () ! Eff\nmain () = let u = putStr \"counting: \" in count 2\n";
    let out = accepts(src);
    assert!(out.ran_main);
    assert_eq!(out.printed, "counting: 2\n1\nliftoff\n");
    // what is shown is what it printed, and nothing of its `()`
    assert_eq!(out.display("m", src, OutputStyle::PLAIN), "counting: 2\n1\nliftoff");
    // with no signature, its effects are inferred, and they are the console's
    let out = accepts("main () = putStrLn \"hi\"\n");
    assert_eq!((out.ran_main, out.printed.as_str()), (true, "hi\n"));
}

#[test]
fn a_program_gives_up_with_abort() {
    // unhandled, `abort` writes its message as an error and exits with 1,
    // after whatever was printed before
    let src = "main : () -> () ! Eff\nmain () = let u = putStrLn \"before\" in abort \"gave up\"\n";
    let out = accepts(src);
    assert_eq!(out.evaluation, Some(Evaluation::Exited(1)));
    assert_eq!((out.printed.as_str(), out.errors.as_str()), ("before\n", "gave up\n"));
    // it gives any type, and a function that may give up says so
    let half = "half : (n : [] Int) -> Int ! Abort\nhalf n = if n % 2 == 0 then n / 2 else abort \"odd\"\n\n";
    let out = accepts(half);
    assert!(out.decls.contains(&("half".into(), "(n : Int) -> Int ! Abort".into())), "{:?}", out.decls);
    // and like any effect it can be handled
    assert_eq!(value(&format!("{half}handle half 7 with\n  abort m k -> let u = putErr m in 0 - 1\n")), "-1 : Int");
    assert_eq!(value(&format!("{half}handle half 8 with\n  abort m k -> let u = putErr m in 0 - 1\n")), "4 : Int");
    // `putErr` writes to standard error
    let out = accepts("main () = putErr \"careful\\n\"\n");
    assert_eq!((out.printed.as_str(), out.errors.as_str()), ("", "careful\n"));
}

#[test]
fn what_uses_a_definition_with_effects_has_them() {
    // a definition that is no function runs once, before what uses it, and
    // may never have a value: so its effects are part of its type, worked
    // out where it has no signature...
    let boom = "data Void\n\nboom = (arrayGet #[;] 0 : Void)\n\n";
    let shown = |src: &str, name: &str| {
        let out = accepts(src);
        out.decls.iter().find(|(x, _)| x == name).unwrap_or_else(|| panic!("no {name}")).1.clone()
    };
    let pure = |label: &str| format!("effects not allowed: this has the effects {label}, but its type allows none");
    let check = |src: &str| diags(&pipeline::check(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false }));
    // ...and a pure definition cannot be made of one, whatever the effect
    // and however it is reached
    for (defs, effect) in [
        (boom, "Abort"),
        ("data Void\n\nboom = (abort \"x\" : Void)\n\n", "Abort"),
        ("data Void\n\nspin : () -> Void ! Div\nspin u = spin u\n\nboom : Void ! Div\nboom = spin ()\n\n", "Div"),
        // (its implicit argument worked out where it is used)
        ("data Void\n\nboom : {a : Type} -> a ! Abort\nboom = abort \"x\"\n\n", "Abort"),
        // (its signature says it may, though it does not)
        ("data Void\n\nboom : Int ! Abort\nboom = 1\n\n", "Abort"),
        // (one of another)
        ("data Void\n\nfirst = (abort \"x\" : Void)\n\nboom = first\n\n", "Abort"),
    ] {
        let of = if defs.contains("Int !") { "Int" } else { "Void" };
        for d in [format!("d : {of}\nd = boom\n"), format!("d : () -> {of}\nd u = boom\n"), format!("d : () -> {of}\nd u = let x = boom in x\n")] {
            assert_eq!(check(&format!("{defs}{d}")), [pure(effect)], "{defs}{d}");
        }
        // one that says so can
        assert!(check(&format!("{defs}d : {of} ! {effect}\nd = boom\n")).is_empty(), "{defs}");
    }
    assert_eq!(check(&format!("{boom}d : List Void\nd = boom :: Nil\n")), [pure("Abort")]);
    // (looked into, as a variable is)
    let record = "data Void\n\nrecord R = { v : Void }\n\nr = R { v = abort \"x\" }\n\n";
    assert_eq!(check(&format!("{record}d : Void\nd = r.v\n")), [pure("Abort")]);
    assert_eq!(check(&format!("{record}d : Void\nd = case r of\n  x -> x.v\n")), [pure("Abort")]);
    // an instance is a constant, with no effects for what finds it to have
    let instance = "data Void\n\ntrait Foo (a : Type) where\n  x : a\n\ninstance Foo Void where\n  x = abort \"no\"\n\nd : Void\nd = x\n";
    assert_eq!(check(instance), [pure("Abort")]);
    // nor can a proof, which is never run
    let erased = format!("{boom}f : (p : [0] Void) -> Int\nf p = 1\n\nf boom\n");
    assert_eq!(check(&erased), ["an erased argument must be pure: this has the effects Abort, but it is never run, so they could not happen"]);
    // nor a type
    assert_eq!(
        check("data IEq : Int -> Int -> Type where\n  IRefl : IEq x x\n\nn : Int ! Abort\nn = abort \"x\"\n\nf : IEq n n -> Int\nf e = 1\n"),
        ["a type must be pure: computing this type has the effects Abort"]
    );
    assert_eq!(shown("half : Int ! Abort\nhalf = if 1 == 1 then 2 else abort \"odd\"\n", "half"), "Int ! Abort");
    assert_eq!(shown("half = if 1 == 1 then 2 else (abort \"odd\" : Int)\n", "half"), "Int ! Abort");
    // a local one's effects are the `let`'s, as ever
    assert!(check("f : Int -> Int ! Abort\nf n = let x = (abort \"no\" : Int) in x + x\n").is_empty());
    // and a program uses one as it likes
    assert_eq!(value("half : Int ! Abort\nhalf = if 1 == 1 then 2 else abort \"odd\"\n\nhalf + half\n"), "4 : Int");
}

#[test]
fn main_is_a_function_of_unit_with_the_runtimes_effects() {
    let wrong = |ty: &str| format!("main has the wrong type: main is {ty}");
    rejects("main : Int\nmain = 3\n", &[&wrong("Int")]);
    rejects("main : () -> Int\nmain () = 3\n", &[&wrong("() -> Int")]);
    rejects(&format!("{ASK}main () = printInt (ask ())\n"), &[&wrong("() -> () ! {Console, Ask}")]);
}

#[test]
fn a_handler_of_ones_own_can_take_the_console() {
    // counting what is written (`putStrLn` is the prelude's, over
    // `putStr`), and passing each on to the runtime
    let src = "greet : () -> () ! Console\ngreet () = let u = putStrLn \"hello\" in putStrLn \"world\"\n\n\
               handle greet () with\n  \
                 return _ -> 0\n  \
                 putStr s k -> let u = putStr s in 1 + k ()\n  \
                 putErr s k -> let u = putErr s in k ()\n  \
                 readLine _ k -> k Nothing\n";
    let out = accepts(src);
    assert_eq!(out.printed, "hello\nworld\n");
    assert_eq!(out.evaluation, Some(Evaluation::Value("2".into())));
}

// ---------------------------------------------------------------------------
// The rest of the world
// ---------------------------------------------------------------------------

/// A path in a directory of this test's own, written as Idyll would.
fn scratch(test: &str) -> String {
    let dir = std::env::temp_dir().join(format!("idyllic-{test}-{}", std::process::id()));
    dir.to_string_lossy().replace('\\', "/")
}

#[test]
fn the_runtime_does_the_worlds_operations() {
    let value = |src: &str| match accepts(src).evaluation {
        Some(Evaluation::Value(v)) => v,
        other => panic!("{src}\n{other:?}"),
    };
    assert_eq!(value("let n = intBetween 1 7 in n < 7\n"), "True");
    assert_eq!(value("exists \"no/such/file\"\n"), "False");
    // a test's world has no input, and no arguments
    assert_eq!(value("readLine ()\n"), "Nothing");
    assert_eq!(value("args ()\n"), "Nil");
    assert_eq!(value("let u = setEnv \"IDYLLIC_TEST_VAR\" \"set\" in getEnv \"IDYLLIC_TEST_VAR\"\n"), "Just \"set\"");
    let t = "let a = monotonic () in let u = sleep 5 in let b = monotonic () in b - a < 5000000\n";
    assert_eq!(value(t), "False");
}

#[test]
fn files_are_written_read_and_listed() {
    let dir = scratch("fs");
    let src = format!(
        "main : () -> () ! Eff\n\
         main () =\n  \
           let a = createDirAll \"{dir}\"\n      \
               b = writeString \"{dir}/a.txt\" \"first\"\n      \
               c = appendString \"{dir}/a.txt\" \" line\"\n  \
           in case readToString \"{dir}/a.txt\" of\n       \
                Ok s -> putStrLn s\n       \
                Err e -> fail e\n"
    );
    let out = accepts(&src);
    assert_eq!(out.printed, "first line\n");
    let listed = format!(
        "case readDir \"{dir}\" of\n  Ok names -> names\n  Err e -> #[e]\n"
    );
    assert_eq!(accepts(&listed).evaluation, Some(Evaluation::Value("\"a.txt\" :: Nil".into())));
    let gone = format!("let r = removeDirAll \"{dir}\" in exists \"{dir}\"\n");
    assert_eq!(accepts(&gone).evaluation, Some(Evaluation::Value("False".into())));
}

#[test]
fn exit_and_a_failed_test_end_the_program() {
    let out = accepts("main () = let u = putStrLn \"bye\" in exit 3\n");
    assert_eq!((out.printed.as_str(), &out.evaluation), ("bye\n", &Some(Evaluation::Exited(3))));
    // a program that says why on standard error and exits 1 itself is not
    // stopped by its runtime, though Meadow says a stop the same way
    let out = accepts("main () = let u = putErr \"usage: it\\n\" in exit 1\n");
    assert_eq!((&out.evaluation, out.errors.as_str()), (&Some(Evaluation::Exited(1)), "usage: it\n"));
    // a U+001F of the program's own is kept, and is not taken for an exit
    let out = accepts(
        "main () = let u = putStr (\"a\" ++ charString (charFromCode 31) ++ \"b\\n\") in let x = 10 / (arrayLen (argv ()) * 0) in putStrLn (showInt x)\n",
    );
    assert_eq!(out.printed, "a\u{1f}b\n");
    assert!(matches!(&out.evaluation, Some(Evaluation::Stopped(_))), "{:?}", out.evaluation);
    // and what it says on standard error is left as it says it
    let out = accepts("main () = putErr \"x\\n\\n\\n\"\n");
    assert_eq!(out.errors, "x\n\n\n");
    let out = accepts("main () = fail \"two is not three\"\n");
    // with the message, as the runtime words it
    assert!(matches!(&out.evaluation, Some(Evaluation::Stopped(why)) if why.contains("two is not three")), "{:?}", out.evaluation);
}

#[test]
fn a_handler_of_ones_own_can_take_one_of_the_worlds_effects() {
    let src = "dice : () -> Int ! Random\ndice () = intBetween 1 7\n\n\
               handle dice () + dice () with\n  \
                 nextInt _ k -> k 4\n  \
                 intBetween lo hi k -> k ((lo + hi) / 2)\n  \
                 nextSeed _ k -> k 0\n";
    assert_eq!(accepts(src).evaluation, Some(Evaluation::Value("8".into())));
}

#[test]
fn a_constructor_does_not_hide_an_effect_of_its_name() {
    // `Div` the constructor is in scope, but in a row a name is an effect's
    let op = "data Op = Add | Div\nuse Op.*\n\n";
    assert_eq!(ty(&format!("{op}count : (n : Int) -> Int ! Div\ncount n = if n == 0 then 0 else count (n - 1)\n\ncount 3")), "Int");
    assert_eq!(ty(&format!("{op}count : (n : Int) -> Int ! {{Div, Console}}\ncount n = if n == 0 then 0 else count (n - 1)\n\ncount 3")), "Int");
    // and outside one, the constructor is what it is
    assert_eq!(ty(&format!("{op}Div")), "Op");
}

#[test]
fn a_row_variable_made_inside_a_lambda_meets_one_made_outside() {
    // the inner `map`'s row is a metavariable over `x`, the outer's is not:
    // the inner one is pruned of `x`, and the two are one
    let src = "use Std.Collections.List (map)\n\n\
               table : (xs : List Int) -> (ys : List Int) -> List (List Int)\n\
               table xs ys = map (\\(x : Int) -> map (\\(y : Int) -> x * y) ys) xs\n\n\
               table #[1, 2] #[3, 4]";
    assert_eq!(accepts(src).evaluation, Some(Evaluation::Value("(3 :: 4 :: Nil) :: (6 :: 8 :: Nil) :: Nil".into())));
    // and a resumption handed to a function polymorphic in its row: that
    // row's variable, made in the clause, is pruned of the clause's binders
    let search = "effect Search where\n  @many choose : Int -> Int -> Int\n\n\
                  each : (lo : [] Int) -> (hi : [] Int) -> (k : [] (Int -> List a ! {Div | e})) -> List a ! {Div | e}\n\
                  each lo hi k = if hi < lo then Nil else Std.Collections.List.append (k lo) (each (lo + 1) hi k)\n\n\
                  all : (body : () -> a ! {Search, Div | e}) -> List a ! {Div | e}\n\
                  all body = handle body () with\n  return x -> x :: Nil\n  choose lo hi k -> each lo hi k\n\n\
                  all (\\() -> let a = choose 1 2 in let b = choose a 2 in (a, b))";
    assert_eq!(accepts(search).evaluation, Some(Evaluation::Value("(1, 1) :: (1, 2) :: (2, 2) :: Nil".into())));
    // which also lets an argument's type be found from how it is used
    assert_eq!(ty("(\\f -> f 1) (\\n -> True)"), "Bool");
}

/// A match on what a resumption answers resumes it once, however many
/// fields the pattern takes apart: the value matched has the tightest grade
/// its fields' uses allow, not the default `[]`, which made `case k () of
/// (x, said) -> ..` "resume more than once".
#[test]
fn matching_a_resumptions_answer_resumes_it_once() {
    let src = "effect Tell where\n  tell : Int -> ()\n\n\
               told : {a : Type} -> (body : (u : ()) -> a ! {Tell | e}) -> (a, List Int) ! e\n\
               told body = handle body () with\n  return x -> (x, Nil)\n  tell n k -> case k () of\n    (x, said) -> (x, n :: said)\n\n\
               told (\\u -> let a = tell 1 in tell 2)";
    assert_eq!(accepts(src).evaluation, Some(Evaluation::Value("((), 1 :: 2 :: Nil)".into())));
    // a field used twice still may be, the value matched taken as often
    assert_eq!(value("pair : () -> (Int, Int)\npair u = (2, 3)\n\ncase pair () of\n  (x, y) -> x + x + y"), "7 : Int");
    // and resuming inside a pattern whose fields are used twice is refused
    rejects(
        "effect Tell where\n  tell : Int -> ()\n\n\
         twice : (body : (u : ()) -> (Int, Int) ! {Tell | e}) -> (Int, Int) ! e\n\
         twice body = handle body () with\n  return x -> x\n  tell n k -> case k () of\n    (x, y) -> (x + x, y)\n\n\
         twice (\\u -> let a = tell 1 in (5, 6))",
        &["tell is resumed more than once: this clause may resume tell more than once, and Tell declares it to be resumed at most once"],
    );
}

// A clause that gives back a function and resumes in it, with nothing to
// give that function's type a row, cannot run the rest of the computation
// there: said as that, not as a question of which handler is meant.
#[test]
fn resuming_where_the_rest_of_the_computation_may_not_run_says_so() {
    let store = "effect Store where\n  load : () -> Int\n  save : Int -> ()\n\n\
                 count : () -> Int ! {Store, Div}\n\
                 count u = let n = load () in if n == 0 then n else let v = save (n - 1) in count ()\n\n";
    let handler = "handle count () with\n  return x -> \\(s : Int) -> x\n  load u k -> \\(s : Int) -> k s s\n  save t k -> \\(s : Int) -> k () t";
    rejects(
        &format!("{store}run : (n : Int) -> Int ! Div\nrun n = ({handler}) n\n"),
        &["resuming this Store handler does what its clauses may not: resuming runs the rest of the handled computation, which has the effects Div"],
    );
    // with a signature, as Std.State's `threaded` has, it is fine
    accepts(&format!("{store}threaded : (u : ()) -> ((s : Int) -> Int ! Div) ! Div\nthreaded u = {handler}\n\nthreaded () 3\n"));
}

const EXN: &str = "effect Exn (e : Type) where\n  throw : {a : Type} -> e -> a\n\n";
const REP: &str = "data Rep : Type -> Type 1 where\n  RI : Rep Int\n  RS : Rep String\n  RL : {a : Type} -> Rep a -> Rep (List a)\nuse Rep.*\n\n";

/// The row a signature gives is looked at again where a match says what is in
/// it: in the equation where `a` is a `List b`, `Exn a` is `Exn (List b)`.
#[test]
fn an_effect_is_what_a_match_says_it_is() {
    let tl = "tl : {a : Type} -> Rep a -> (x : [] a) -> Int ! Exn a\n\
              tl RI x = throw (x + 1)\ntl (RL r) x = case r of { RI -> throw (1 :: x); _ -> throw Nil }\ntl r x = throw x\n\n\
              size : {a : Type} -> Rep a -> (x : [] a) -> Int\n\
              size RI n = n\nsize (RL r) (x :: xs) = size r x + size (RL r) xs\nsize r x = 0\n\n\
              run : {a : Type} -> Rep a -> (x : [] a) -> Int\n\
              run r x = handle tl r x with\n  throw e k -> size r e\n\n";
    assert_eq!(value(&format!("{EXN}{REP}{tl}(run RI 4, run RS \"a\", run (RL RI) (5 :: Nil))")), "(5, 0, 6) : (Int, Int, Int)");
    // a row variable too, and an index
    let row = "effect Log where\n  log : String -> ()\n\ndata Of : Effect -> Type 1 where\n  Logs : Of Log\n  Throws : Of (Exn Int)\nuse Of.*\n\n\
               go : Of e -> Int ! e\ngo Logs = let u = log \"a\" in 1\ngo Throws = throw 3\n";
    accepts(&format!("{EXN}{row}"));
    // and it is that and no other
    rejects(
        &format!("{EXN}{REP}f : {{a : Type}} -> Rep a -> (x : [] a) -> Int ! Exn a\nf (RL r) x = throw (x :: Nil)\nf r x = throw x\n"),
        &["effects not allowed: this has the effects {Exn (List a), Exn a}, but its type allows Exn a"],
    );
    rejects(
        &format!("{EXN}{REP}f : {{a : Type}} -> Rep a -> (x : [] a) -> Int ! Exn Int\nf (RL r) x = throw x\nf r x = 0\n"),
        &["effects not allowed: this has the effects Exn a, but its type allows Exn Int"],
    );
    rejects(
        &format!("{EXN}{REP}f : {{a : Type}} -> Rep a -> (x : [] a) -> Int ! Exn a\nf RI x = throw \"no\"\nf r x = throw x\n"),
        &["effects not allowed: this has the effects {Exn String, Exn a}, but its type allows Exn a"],
    );
}

/// What a `handle` in the function handles is not the row's, though a match
/// says the row has it: a `throw` goes to the nearest handler of `Exn`, and
/// that handler is given an `Int`. (It had been taken for the row, `e`, so that
/// the handler was checked at a type nothing said, here a `String`.)
#[test]
fn an_effect_a_handle_on_the_way_handles_is_not_the_rows() {
    let is = format!("{EXN}effect Log where\n  log : Int -> ()\n\ndata IsE : Effect -> Type 1 where\n  IE : IsE (Exn Int)\n\nafter : () -> Int -> Int\nafter u x = x\n\n");
    let at = |clause: &str| format!("{is}f : {{e : Effect}} -> IsE e -> Int ! e\nf p = handle (case p of {{ IsE.IE -> throw (3 : Int) }}) with\n  throw s k -> {clause}\n\n");
    rejects(&at("stringByteLength s"), &["type mismatch: expected String, but this has type Int"]);
    assert_eq!(value(&format!("{}handle f IsE.IE with {{ throw n k -> n }}", at("100"))), "100 : Int");
    assert_eq!(value(&format!("{}handle f IsE.IE with {{ throw n k -> n }}", at("s + 1"))), "4 : Int");
    // one that handles another effect leaves it the row's
    let passed = "g : {e : Effect} -> IsE e -> Int ! e\ng p = handle after (log 1) (case p of { IsE.IE -> throw (4 : Int) }) with\n  log n k -> k ()\n\n";
    assert_eq!(value(&format!("{is}{passed}handle g IsE.IE with {{ throw n k -> n + 1000 }}")), "1004 : Int");
}

/// A handler whose effect has arguments, and whose body has it only through a
/// variable of the row, `e`, is refused: `e` may be that effect at any
/// argument, and the clause would be given whatever it is (#68's fresh audit,
/// C3 and C4: an `Int` taken for a `String`). Named in the row, it is checked
/// at what it is named at; an effect with no arguments is the same wherever
/// it comes from.
#[test]
fn an_effect_handled_through_a_row_variable_is_refused() {
    let is = format!("{EXN}data IsE : Effect -> Type 1 where\n  IE : IsE (Exn Int)\n\n");
    let said = &["which Exn is handled here is not said: the handled computation has the effects e, and Exn only through a variable of them"];
    // through a function given to it
    rejects(&format!("{is}f : {{e : Effect}} -> (() -> Int ! e) -> Int ! e\nf g = handle g () with\n  throw s k -> 0\n\n"), said);
    // through a helper that a match lets throw an `Int`
    let thrower = "thrower : {e : Effect} -> IsE e -> () -> Int ! e\nthrower p u = case p of { IsE.IE -> throw (3 : Int) }\n\n";
    rejects(&format!("{is}{thrower}f : {{e : Effect}} -> IsE e -> Int ! e\nf p = handle thrower p () with\n  throw s k -> stringByteLength s\n\n"), said);
    // through a local function with a signature
    rejects(&format!("{is}f : {{e : Effect}} -> IsE e -> Int ! e\nf p =\n  let g : () -> Int ! e = \\u -> case p of {{ IsE.IE -> throw (3 : Int) }} in\n  handle g () with\n    throw s k -> stringByteLength s\n\n"), said);
    // named in the row, it is what it is named at
    let named = "h : {e : Effect} -> (() -> Int ! {Exn Int | e}) -> Int ! e\nh g = handle g () with\n  throw s k -> s + 1\n\n";
    assert_eq!(value(&format!("{EXN}{named}h (\\u -> throw (3 : Int))")), "4 : Int");
    // with no arguments, it is the same effect wherever it comes from
    let log = "effect Log where\n  log : Int -> ()\n\nquiet : {e : Effect} -> (() -> Int ! e) -> Int ! e\nquiet g = handle g () with\n  log n k -> k ()\n\n";
    assert_eq!(value(&format!("{log}quiet (\\u -> 7)")), "7 : Int");
}

/// So is what an alternative does that isn't known yet, as what resuming does
/// is not in a handler's clause: that is what it was before the match.
#[test]
fn a_clause_resumes_in_an_alternative() {
    let nat = format!("{EXN}effect Ask where\n  ask : () -> Int\n\ndata Nat = Z | S Nat\nuse Nat.*\n\n");
    let f = "f : (n : [] Nat) -> (c : [] Bool) -> Int\n\
             f n c = handle (1 + ask ()) with\n  ask u k -> case n of { Z -> 9; S Z -> if c then k 2 else 8; S (S m) -> k 3 }\n\n";
    assert_eq!(
        value(&format!("{nat}{f}(f Z True, f (S Z) True, f (S Z) False, f (S (S Z)) True)")),
        "(9, 3, 8, 4) : (Int, Int, Int, Int)"
    );
}

/// What a constructor hides is known only where it is matched, and an effect
/// told by it is not one outside. It had been: the type was read as whatever
/// variable came to be bound in its place further on, here the `a` that what
/// `throw` gives back is of, so that a string was an `Int`.
#[test]
fn an_effect_told_by_what_a_constructor_hides_stays_where_it_is_matched() {
    let pack = format!("{EXN}data Pack : Type 1 where\n  Mk : {{t : Type}} -> t -> Pack\n\n");
    let told = "effects known only in an alternative: an alternative of this has the effects Exn t, and what that is, is known only inside it";
    rejects(
        &format!("{pack}f : Pack -> Int\nf p = handle (1 + (case p of Pack.Mk x -> throw x)) with\n  throw e k -> k e\n\nf (Pack.Mk \"x\")"),
        &[told],
    );
    rejects(&format!("{pack}f : Pack -> Int\nf p = let g = \\(q : Pack) -> (case q of Pack.Mk x -> throw x) in g p\n"), &[told]);
    rejects(
        &format!("{pack}f : Pack -> Int ! Exn Int\nf (Pack.Mk x) = throw x\n"),
        &["effects not allowed: this has the effects Exn t, but its type allows Exn Int"],
    );
    // handled where it is known, it is no effect outside
    assert_eq!(value(&format!("{pack}f : Pack -> Int\nf (Pack.Mk x) = handle (1 + throw x) with\n  throw e k -> 2\n\nf (Pack.Mk \"x\")")), "2 : Int");
}

/// Two effects are one if what they are at is, however it is written: a
/// function's type, or a `case` that waits. (A type of either had been told
/// from another by where it was in memory, or by the whole of what was in
/// scope, written out: without end, for a program of one line.)
#[test]
fn an_effect_is_told_by_what_it_is_at() {
    let result = format!(
        "{EXN}toResult : {{a b : Type}} -> (body : (u : ()) -> b ! Exn a) -> Result a b\n\
         toResult body = handle body () with\n  return x -> Ok x\n  throw e k -> Err e\n\n"
    );
    let f = "f : Int -> Int\nf m = case toResult {(Int -> Int)} {Int} (\\(z : ()) -> throw (\\(v : [] Int) -> v + 1)) of { Ok v -> v; Err g -> g m }\n\nf 3";
    assert_eq!(value(&format!("{result}{f}")), "4 : Int");
    rejects(
        &format!("{EXN}p : (String -> Int) -> Int ! Exn (Int -> Int)\np g = throw g\n"),
        &["effects not allowed: this has the effects Exn (String -> Int), but its type allows Exn (Int -> Int)"],
    );
    let waits = "F : Bool -> Type\nF True = Int\nF False = String\n\n\
                 p : (b : [] Bool) -> (x : [] F b) -> Int ! Exn (case b of { True -> F b; False -> F b })\np b x = throw x\n\n\
                 q : (b : [] Bool) -> (x : [] F b) -> Int ! Exn (case b of { True -> F b; False -> F b })\nq b x = p b x\n";
    rejects(&format!("{EXN}{waits}"), &["effects not allowed: this has the effects Exn (F b), but its type allows Exn (case b of { True -> F b; False -> F b })"]);
}

/// What a function's type binds is told apart from what an effect in its row
/// does, and from what is bound round it; and it is one type whatever it is
/// called.
#[test]
fn an_effect_at_a_type_that_binds_is_one_whatever_it_binds_it_as() {
    let e = "F : Bool -> Type\nF True = Int\nF False = String\n\neffect E (f : Bool -> Type) where\n  e : (b : Bool) -> f b -> Int\n\n";
    let of = |row: &str| format!("((x : [] Bool) -> Int ! {row})");
    let both = of("{E (\\b -> F x), E (\\b -> F b)}");
    accepts(&format!(
        "{EXN}{e}p : {both} -> Int ! Exn {both}\np g = throw g\n\nq : {both} -> Int ! Exn ((y : [] Bool) -> Int ! {{E (\\z -> F z), E (\\x -> F y)}})\nq g = p g\n"
    ));
    let out = run(&format!("{EXN}{e}p : {both} -> Int ! Exn {both}\np g = throw g\n\nq : {both} -> Int ! Exn {}\nq g = p g\n", of("E (\\b -> F x)")));
    assert!(diags(&out).first().is_some_and(|d| d.starts_with("effects not allowed")), "{:#?}", diags(&out));
}

/// A row nothing says anything of has nothing in it, also where a function
/// applied at once has put something in place of a variable it might have
/// been told by.
#[test]
fn what_is_applied_at_once_has_no_effects_that_nothing_says() {
    let ap = "ap : {a b : Type} -> (a -> b ! e) -> a -> b ! e\nap f x = f x\n\n";
    assert_eq!(value(&format!("{ap}f : (x : [] Int) -> Int\nf x = (\\(u : [] Int) -> ap (\\y -> y + u) x) (x * 2)\n\nf 4")), "12 : Int");
    let exn = format!(
        "{EXN}toResult : {{a b : Type}} -> (body : (u : ()) -> b ! {{Exn a | e}}) -> Result a b ! e\n\
         toResult body = handle body () with\n  return x -> Ok x\n  throw e k -> Err e\n\n\
         data Eq (a : Type) : Type -> Type where\n  Refl : Eq a a\n\n"
    );
    // (what is thrown is not said, and that is all that is wrong)
    rejects(
        &format!(
            "{exn}f : {{a b : Type}} -> (e : [] Eq a b) -> (x : [] Int) -> Int\n\
             f e x = (\\(u : [] Int) -> case toResult (\\(z : ()) -> x) of {{ Ok v -> v; Err w -> u }}) (case e of Eq.Refl -> 1)\n"
        ),
        &["unsolved metavariable: could not infer the implicit argument a"],
    );
}
