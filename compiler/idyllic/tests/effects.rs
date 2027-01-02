//! Effects (phase 2 of the roadmap): rows on arrows, `Div` and the
//! termination checker behind it, the rule that nothing with effects gets
//! into a type, and matching on erased values their types decide.

use idyllic::runtime::Runtime;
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
fn a_row_is_a_types_argument() {
    // `Box {Ask}` gives the row `{Ask}` for `Box`'s effect, though braces
    // after a name are an implicit argument elsewhere: `Box` takes none,
    // and takes an effect, as an alias of the row is given
    let boxed = "effect Ask where\n  ask : () -> Int\n\neffect Log where\n  log : () -> ()\n\n\
                 record Box (e : Effect) = { run : () -> Int ! e }\n\n";
    accepts(&format!(
        "{boxed}asking : Box {{Ask}}\nasking = Box {{ run = \\(u : ()) -> ask () }}\n\n\
         effect Asking = {{Ask}}\n\nsame : Box Asking\nsame = asking\n\n\
         bare : Box Ask\nbare = asking\n"
    ));
    // several effects, and a row with a tail, are rows to the parser
    accepts(&format!(
        "{boxed}both : Box {{Ask, Log}}\nboth = Box {{ run = \\(u : ()) -> let _ = log () in ask () }}\n\n\
         open : {{e : Effect}} -> Box {{Ask | e}}\nopen = Box {{ run = \\(u : ()) -> ask () }}\n"
    ));
    // what the row allows is what the record's function may do
    rejects(
        &format!("{boxed}asking : Box {{Ask}}\nasking = Box {{ run = \\(u : ()) -> let _ = log () in ask () }}\n"),
        &["type mismatch: expected Box Ask, but this has type Box {Ask, Log | {}}"],
    );
    // and an implicit argument is still one where one is taken
    rejects(&format!("{boxed}Box {{Int}}\n"), &["type mismatch: expected Effect, but this has type Type"]);
}

#[test]
fn an_effects_argument_may_be_a_tuple() {
    let st = "effect St (s : Type) where\n  peek : () -> s\n\n";
    accepts(&format!("{st}first : () -> Int ! St (Int, Bool)\nfirst u = case peek () of\n  (n, _) -> n\n"));
    accepts(&format!("{st}unit : () -> () ! {{St (), Div}}\nunit u = peek ()\n"));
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

/// A stream whose tail is a function that says it may not end: what calls
/// the definition again only in such a function is a call made where `Div`
/// is allowed, which the definition need not say of itself.
const STREAM: &str = "record Stream = { head : Int, tail : () -> Stream ! Div }\n\n";
const NATS: &str = "nats : Int -> Stream\nnats n = Stream { head = n, tail = \\u -> nats (n + 1) }\n\n";

#[test]
fn a_recursion_only_in_a_lambda_that_says_div_needs_no_div_of_its_own() {
    assert_eq!(value(&format!("{STREAM}{NATS}(((nats 3).tail ()).tail ()).head")), "5 : Int");
    // a constant, and a definition in a `where`, as well
    accepts(&format!("{STREAM}ones : Stream\nones = Stream {{ head = 1, tail = \\u -> ones }}\n\n((ones.tail ()).tail ()).head"));
    accepts(&format!(
        "{STREAM}from : Int -> Stream\nfrom n = go n\n  where\n    go : Int -> Stream\n    go k = Stream {{ head = k, tail = \\u -> go (k + 1) }}\n\n(from 1).head"
    ));
    // a tail that does not say so is no such lambda
    rejects(
        "record Pure = { first : Int, rest : () -> Pure }\n\ncount : Int -> Pure\ncount n = Pure { first = n, rest = \\u -> count (n + 1) }\n",
        &["count may not terminate: no argument gets smaller on every round of its recursion, so it has the effect Div"],
    );
    // nor is a call outside one, beside it or with nothing between
    rejects(
        &format!("{STREAM}loop : Int -> Stream\nloop n = Stream {{ head = (loop n).head, tail = \\u -> loop n }}\n"),
        &["loop may not terminate: no argument gets smaller on every round of its recursion, so it has the effect Div"],
    );
    rejects(
        &format!("{STREAM}spinS : Int -> Stream\nspinS n = spinS (n + 1)\n"),
        &["spinS may not terminate: no argument gets smaller on every round of its recursion, so it has the effect Div"],
    );
    // and running one has the effect `Div`, which a pure definition is not
    // allowed
    rejects(
        "record Later = { force : () -> Int ! Div }\n\nf : Int -> Int\nf n = (Later { force = \\u -> f n }).force ()\n",
        &["effects not allowed: this has the effects Div, but its type allows none"],
    );
    // such a definition ends, but is not unfolded in a type, where what is
    // in the lambda would unfold for ever
    let same = "data Same : Int -> Int -> Type where\n  Refl : Same n n\n\n";
    let got = diags(&run(&format!("{STREAM}{NATS}{same}zero : Same ((nats 0).head) 0\nzero = Same.Refl\n")));
    assert!(got.iter().any(|e| e.starts_with("type mismatch")), "{got:#?}");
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

// `handle` is a keyword only where it starts a handler, `handle e with ..`,
// and a name everywhere else: a function, a parameter, a field, an
// operation, a qualified name. `handle x` alone is the function `handle`
// applied to `x`.
#[test]
fn handle_is_a_name_where_it_starts_no_handler() {
    let handle_fn = "handle : Int -> Int\nhandle n = n + 1\n\n";
    assert_eq!(value(&format!("{handle_fn}handle 2")), "3 : Int");
    assert_eq!(value(&format!("{handle_fn}let x = handle 2\n    y = handle (handle x)\nin x + y")), "8 : Int");
    // a handler whose expression and clauses call the function `handle`
    assert_eq!(
        value(&format!("{ASK}{SUM3}{handle_fn}handle (handle (sum3 ())) with\n  ask _ k -> k (handle 9)\n")),
        "31 : Int"
    );
    assert_eq!(value(&format!("{ASK}{SUM3}{handle_fn}handle handle 1 + sum3 () with\n  ask _ k -> k 1\n")), "5 : Int");
    // a parameter, a `let`, and an argument after an operator
    assert_eq!(value("apply : (Int -> Int) -> Int -> Int\napply handle x = handle x\n\napply (\\n -> n * 2) 5"), "10 : Int");
    assert_eq!(value("let handle = 3 in handle + 1"), "4 : Int");
    // a field
    assert_eq!(
        value("record Conn = { handle : Int, port : Int }\n\nc : Conn\nc = Conn { handle = 3, port = 4 }\n\nc.handle * c.port"),
        "12 : Int"
    );
    // a qualified name
    assert_eq!(value("module M where\n  @pub\n  handle : Int -> Int\n  handle n = n * 3\n\nM.handle 2"), "6 : Int");
    // an operation, handled by a clause of its name
    let port = "effect Port where\n  handle : Int -> Int\n\n";
    assert_eq!(value(&format!("{port}handle handle 5 + handle 1 with\n  handle n k -> k (n * 2)\n")), "12 : Int");
}

#[test]
fn a_handler_answers_its_operations() {
    assert_eq!(value(&format!("{ASK}{SUM3}handle sum3 () with\n  ask _ k -> k 10\n")), "30 : Int");
}

// A handler answering millions of operations keeps to the stack it began
// with, on both of Idyll's runtimes: each `ask` is answered and the body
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
               run s0 = ((handle counter () with\n  return x -> \\(s : [] Int) -> x\n  \
               get _ k -> \\(s : [] Int) -> k s s\n  put s2 k -> \\(s : [] Int) -> k () s2) : (s : [] Int) -> Int) s0\n\n\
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
    // streams, in small: `from` yields for ever, and the handler
    // stops resuming it after five
    let src = "effect Yield where\n  \
               yield : (x : [] Int) -> ()\n\
               \n\
               from : (n : [] Int) -> () ! {Yield, Div}\n\
               from n = let u = yield n in from (n + 1)\n\
               \n\
               first : () -> (start : [] Int) -> List Int ! Div\n\
               first u start = ((handle from 0 with\n  \
               return v -> \\(n : [] Int) -> Nil\n  \
               yield x k -> \\(n : [] Int) -> if n == 0 then Nil else x :: k () (n - 1)) : (n : [] Int) -> List Int ! Div) start\n\
               \n\
               first () 5\n";
    assert_eq!(value(src), "#[0, 1, 2, 3, 4] : List Int");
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
    let out = accepts("let u = writeLine \"hello\" in println 42\n");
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
               count n = if n == 0 then writeLine \"liftoff\" else let u = println n in count (n - 1)\n\n\
               main : () -> () ! Eff\nmain () = let u = writeOutput \"counting: \" in count 2\n";
    let out = accepts(src);
    assert!(out.ran_main);
    assert_eq!(out.printed, "counting: 2\n1\nliftoff\n");
    // what is shown is what it printed, and nothing of its `()`
    assert_eq!(out.display("m", src, OutputStyle::PLAIN), "counting: 2\n1\nliftoff");
    // with no signature, its effects are inferred, and they are the console's
    let out = accepts("main () = writeLine \"hi\"\n");
    assert_eq!((out.ran_main, out.printed.as_str()), (true, "hi\n"));
}

#[test]
fn a_program_gives_up_with_abort() {
    // unhandled, `abort` writes its message as an error and exits with 1,
    // after whatever was printed before
    let src = "main : () -> () ! Eff\nmain () = let u = writeLine \"before\" in abort \"gave up\"\n";
    let out = accepts(src);
    assert_eq!(out.evaluation, Some(Evaluation::Exited(1)));
    assert_eq!((out.printed.as_str(), out.errors.as_str()), ("before\n", "gave up\n"));
    // it gives any type, and a function that may give up says so
    let half = "half : (n : [] Int) -> Int ! Abort\nhalf n = if n % 2 == 0 then n / 2 else abort \"odd\"\n\n";
    let out = accepts(half);
    assert!(out.decls.contains(&("half".into(), "(n : Int) -> Int ! Abort".into())), "{:?}", out.decls);
    // and like any effect it can be handled
    assert_eq!(value(&format!("{half}handle half 7 with\n  abort m k -> let u = writeError m in 0 - 1\n")), "-1 : Int");
    assert_eq!(value(&format!("{half}handle half 8 with\n  abort m k -> let u = writeError m in 0 - 1\n")), "4 : Int");
    // `writeError` writes to standard error
    let out = accepts("main () = writeError \"careful\\n\"\n");
    assert_eq!((out.printed.as_str(), out.errors.as_str()), ("", "careful\n"));
}

#[test]
fn what_uses_a_definition_with_effects_has_them() {
    // a definition that is no function runs once, before what uses it, and
    // may never have a value: so its effects are part of its type, worked
    // out where it has no signature...
    let boom = "data Void\n\nboom = (Std.Collections.Array.getOrAbort #[;] 0 : Void)\n\n";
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
    rejects(&format!("{ASK}main () = println (ask ())\n"), &[&wrong("() -> () ! {Console, Ask}")]);
}

#[test]
fn a_handler_of_ones_own_can_take_the_console() {
    // counting what is written (`writeLine` is the prelude's, over
    // `writeOutput`), and passing each on to the runtime
    let src = "greet : () -> () ! Console\ngreet () = let u = writeLine \"hello\" in writeLine \"world\"\n\n\
               handle greet () with\n  \
                 return _ -> 0\n  \
                 writeOutput s k -> let u = writeOutput s in 1 + k ()\n  \
                 writeError s k -> let u = writeError s in k ()\n  \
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
    assert_eq!(value("args ()\n"), "#[]");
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
                Ok s -> writeLine s\n       \
                Err e -> fail e\n"
    );
    let out = accepts(&src);
    assert_eq!(out.printed, "first line\n");
    let listed = format!(
        "case readDir \"{dir}\" of\n  Ok names -> names\n  Err e -> #[e]\n"
    );
    assert_eq!(accepts(&listed).evaluation, Some(Evaluation::Value("#[\"a.txt\"]".into())));
    let gone = format!("let r = removeDirAll \"{dir}\" in exists \"{dir}\"\n");
    assert_eq!(accepts(&gone).evaluation, Some(Evaluation::Value("False".into())));
}

#[test]
fn exit_and_a_failed_test_end_the_program() {
    let out = accepts("main () = let u = writeLine \"bye\" in exit 3\n");
    assert_eq!((out.printed.as_str(), &out.evaluation), ("bye\n", &Some(Evaluation::Exited(3))));
    // a program that says why on standard error and exits 1 itself is not
    // stopped by its runtime, though a stop is said the same way
    let out = accepts("main () = let u = writeError \"usage: it\\n\" in exit 1\n");
    assert_eq!((&out.evaluation, out.errors.as_str()), (&Some(Evaluation::Exited(1)), "usage: it\n"));
    // a U+001F of the program's own is kept, and is not taken for an exit
    let out = accepts(
        "main () = let u = writeOutput (\"a\" ++ Std.Char.toString (Std.Char.fromCode 31) ++ \"b\\n\") in let x = 10 / (Std.Collections.Array.length (argv ()) * 0) in writeLine (showInt x)\n",
    );
    assert_eq!(out.printed, "a\u{1f}b\n");
    assert!(matches!(&out.evaluation, Some(Evaluation::Stopped(_))), "{:?}", out.evaluation);
    // and what it says on standard error is left as it says it
    let out = accepts("main () = writeError \"x\\n\\n\\n\"\n");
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
    assert_eq!(accepts(src).evaluation, Some(Evaluation::Value("#[#[3, 4], #[6, 8]]".into())));
    // and a resumption handed to a function polymorphic in its row: that
    // row's variable, made in the clause, is pruned of the clause's binders
    let search = "effect Search where\n  @many choose : Int -> Int -> Int\n\n\
                  each : (lo : [] Int) -> (hi : [] Int) -> (k : [] (Int -> List a ! {Div | e})) -> List a ! {Div | e}\n\
                  each lo hi k = if hi < lo then Nil else Std.Collections.List.append (k lo) (each (lo + 1) hi k)\n\n\
                  all : (body : () -> a ! {Search, Div | e}) -> List a ! {Div | e}\n\
                  all body = handle body () with\n  return x -> x :: Nil\n  choose lo hi k -> each lo hi k\n\n\
                  all (\\() -> let a = choose 1 2 in let b = choose a 2 in (a, b))";
    assert_eq!(accepts(search).evaluation, Some(Evaluation::Value("#[(1, 1), (1, 2), (2, 2)]".into())));
    // which also lets an argument's type be found from how it is used
    assert_eq!(ty("(\\f -> f 1) (\\n -> True)"), "Bool");
}

/// Two effects, a handler of one, a function polymorphic in its row, and
/// two functions with an effect each.
const PARTS: &str = "effect E where\n  op : Int -> Int\n\n\
                     effect F where\n  scoped : () -> ()\n\n\
                     scope : (body : () -> a ! {F | e}) -> a ! e\n\
                     scope body = handle body () with\n  scoped u k -> k ()\n\n\
                     mapL : {a b : Type} -> (f : (a -> b ! e)) -> (xs : List a) -> List b ! e\n\
                     mapL f Nil = Nil\nmapL f (x :: xs) = f x :: mapL f xs\n\n\
                     cat : List Int -> Int ! E\ncat xs = op 0\n\n\
                     keep : Int -> Int ! F\nkeep x = x\n\n";

/// A local lambda whose body calls a function polymorphic in its row, with
/// a pure function for it, leaves that row to be found: it was a
/// metavariable applied to the lambda's own binder, and each application
/// put its argument there (`?0 k 3`), which nothing could then solve, nor
/// merge with another application's ("this has the effects ?0 k 3, but its
/// type allows none"). The row is the lambda's, whatever it is applied to.
#[test]
fn a_local_lambdas_row_is_not_one_for_each_argument() {
    // the prelude's `|>`, applied once to a literal
    let pipe = "g : Int -> Int\ng k =\n  let f = \\(n : Int) -> n |> (\\x -> x + 1) in\n  f 3\n\ng 1";
    assert_eq!(value(pipe), "4 : Int");
    // to a variable already in scope (`?0 parts k k` was not a pattern)
    accepts(&format!("{PARTS}poly : List Int -> Int -> List Int\npoly parts k =\n  let f = \\(n : Int) -> mapL (\\z -> z + n) parts in\n  f k\n"));
    // to a function, without a `let`, and twice
    accepts(&format!("{PARTS}poly : List Int -> List Int\npoly parts = (\\(pick : Int -> Int) -> mapL pick parts) (\\z -> z + 1)\n"));
    accepts(&format!(
        "{PARTS}poly : List Int -> (List Int, List Int)\npoly parts =\n  let all = \\(pick : Int -> Int) -> mapL pick parts in\n  (all (\\z -> z + 1), all (\\z -> z + 2))\n"
    ));
    // curried: neither binder is in the row
    accepts(&format!(
        "{PARTS}poly : List Int -> Int -> List Int\npoly parts k =\n  let f = \\(pick : Int -> Int) -> \\(n : Int) -> mapL (\\z -> pick z + n) parts in\n  let a = f (\\z -> z * 2) 3 in\n  f (\\z -> z) (k + 1)\n"
    ));
    // the row found from what it does, where it is used, still (said as it
    // is without the lambda)
    accepts(&format!(
        "{PARTS}poly : List Int -> Int ! E\npoly parts =\n  let all = \\(pick : Int -> Int) -> cat (mapL pick parts) in\n  all (\\z -> z + 1) + all (\\z -> z + 2)\n"
    ));
    rejects(
        &format!("{PARTS}poly : List Int -> Int\npoly parts =\n  let all = \\(pick : Int -> Int) -> cat (mapL pick parts) in\n  all (\\z -> z + 1)\n"),
        &["effects not allowed: this has the effects {E | ?0 parts}, but its type allows none"],
    );
    // but a binder that is an effect may be in the row
    let effect = "g : List Int -> List Int ! Div\ng xs =\n  let f = \\(r : Effect) -> \\(h : Int -> Int) -> mapL h xs in\n  \
                  let f2 : (r : Effect) -> (Int -> Int) -> List Int ! r = f in\n  f2 Div (\\z -> z + 1)\n";
    accepts(&format!("{PARTS}{effect}"));
}

/// A handler's body that applies such a lambda again and again, and puts
/// what it gets in a record: the lambda's row meets the handler's.
#[test]
fn a_local_lambda_applied_in_a_handlers_body_has_one_row() {
    let fields = ["a", "b", "c", "d", "e", "f", "g", "h"];
    let record = format!("record R = {{ {} }}\n\n", fields.iter().map(|x| format!("{x}2 : Int")).collect::<Vec<_>>().join(", "));
    let lets: String = fields.iter().enumerate().map(|(i, x)| format!("    let {x} = all (\\z -> z + {i}) in\n")).collect();
    let made = fields.iter().map(|x| format!("{x}2 = {x}")).collect::<Vec<_>>().join(", ");
    let top = format!(
        "top : List Int -> R ! {{E, Abort}}\ntop parts =\n  scope (\\(u : ()) ->\n    \
         let all = \\(pick : Int -> Int) -> keep (cat (mapL pick parts)) in\n{lets}    R {{ {made} }})\n"
    );
    accepts(&format!("{PARTS}{record}{top}"));
}

/// The diagnostics of checking `src`, if it is done within a time and a
/// memory far beyond what it takes. A check that is not stops the tests
/// here, rather than go on taking memory.
fn checked_within_bounds(src: String) -> Vec<String> {
    use std::time::{Duration, Instant};
    let check = |src: &str| diags(&pipeline::check(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false }));
    // (the standard library compiled first, so as not to count it)
    check("x = 1\n");
    let rss = || std::fs::read_to_string("/proc/self/statm").ok().and_then(|s| s.split_whitespace().nth(1)?.parse::<u64>().ok()).map(|pages| pages * 4096);
    let (most_time, most_memory) = (Duration::from_secs(20), rss().unwrap_or(0) + (1 << 30));
    let (done, finished) = std::sync::mpsc::channel();
    let shown = src.clone();
    std::thread::Builder::new().stack_size(64 << 20).spawn(move || done.send(check(&src))).expect("a thread");
    let start = Instant::now();
    loop {
        match finished.recv_timeout(Duration::from_millis(50)) {
            Ok(diagnostics) => return diagnostics,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => panic!("{shown}\nthe check panicked"),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
        if start.elapsed() > most_time || rss().is_some_and(|now| now > most_memory) {
            eprintln!("{shown}\nchecking this took more than {most_time:?}, or 1 GB more memory: stopping");
            std::process::exit(1);
        }
    }
}

/// Such a row, applied to a function defined by a chain of local ones,
/// each calling the one before twice, was written out with the argument
/// unfolded in it, every time a row was built: 2^15 calls deep here, more
/// than a minute. Now it is not in the row at all.
#[test]
fn a_local_lambdas_row_does_not_spell_out_its_argument() {
    let mut chain = String::from("    let p0 = \\(z : Int) -> z + 1 in\n");
    for i in 1..16 {
        chain += &format!("    let p{i} = \\(z : Int) -> p{} (p{} z) in\n", i - 1, i - 1);
    }
    let src = format!(
        "{PARTS}top : List Int -> Int ! E\ntop parts =\n  scope (\\(u : ()) ->\n{chain}    \
         let all = \\(pick : Int -> Int) -> keep (cat (mapL pick parts)) in\n    all p15)\n"
    );
    assert_eq!(checked_within_bounds(src), Vec::<String>::new());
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
    assert_eq!(accepts(src).evaluation, Some(Evaluation::Value("((), #[1, 2])".into())));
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
    accepts(&format!("{store}threaded : (u : ()) -> (start : Int) -> Int ! Div\nthreaded u start = (({handler}) : (s : Int) -> Int ! Div) start\n\nthreaded () 3\n"));
}

#[test]
fn a_row_has_one_of_each_effect() {
    let state = "effect St (s : Type) where\n  get : () -> s\n  put : s -> ()\n\n";
    let twice = "a row has one St at most: this has both St Int and St String, and a handler of either would answer the operations of both";
    // written: an operation is told apart by its name, so a handler of
    // either would answer both
    rejects(&format!("{state}both : () -> Int ! {{St String, St Int}}\nboth u = get {{Int}} () + 1\n"), &[twice]);
    // worked out, from what a body does
    rejects(
        &format!("{state}mixed = \\(u : ()) -> if get {{Bool}} () then get {{Int}} () else 0\n"),
        &["a row has one St at most: this has both St Bool and St Int, and a handler of either would answer the operations of both"],
    );
    // two type variables that may be different types
    rejects(
        &format!("{state}two : {{s t : Type}} -> () -> () ! {{St s, St t}}\ntwo u = ()\n"),
        &["a row has one St at most: this has both St s and St t, and a handler of either would answer the operations of both"],
    );
    // two that can be one are made so
    let out = accepts(&format!("{state}same = \\(u : ()) -> let b = put (get ()) in get {{Int}} ()\n"));
    assert!(out.decls.contains(&("same".into(), "(u : ()) -> Int ! St Int".into())), "{:?}", out.decls);
    // and one state of a pair does what two would
    let src = format!(
        "{state}both : () -> Int ! St (Pair String Int)\nboth u = case get () of\n  (s, n) -> n + 1\n\n\
         handle both () with\n  get _ k -> k (\"text\", 41)\n  put p k -> k ()\n"
    );
    assert_eq!(value(&src), "42 : Int");
}

// A row variable beside an effect stands for effects without it, so that a
// row has one of each: what says so is the signature that binds it, and a
// handler answers only what its row variables are known to lack, as every
// use of that signature gives it such a row.
#[test]
fn a_handler_answers_no_more_than_its_row_variables_are_known_to_lack() {
    let state = "effect St (s : Type) where\n  get : () -> s\n  put : s -> ()\n\n";
    let run = "threadSt : {s a : Type} -> (body : () -> a ! {St s | e}) -> (start : s) -> a ! e\n\
               threadSt body start = ((handle body () with\n  \
                 return x -> \\(st : s) -> x\n  \
                 get u k -> \\(st : s) -> k st st\n  \
                 put new k -> \\(st : s) -> k () new) : (st : s) -> a ! e) start\n\n\
               runSt : {s a : Type} -> (init : s) -> (body : () -> a ! {St s | e}) -> a ! e\n\
               runSt init body = threadSt body init\n\n";
    let answers = |e: &str| {
        format!("this handler would also answer what {e} does: {e} may stand for effects that include St, at other parameters than this handler's, and a handler answers an operation by its name")
    };
    // a handler around a function whose row says nothing of St: a caller
    // may give it one of St String, which this one would answer with Ints
    rejects(
        &format!("{state}poly : (f : () -> Int ! e) -> Int ! e\npoly f = handle f () with\n  get u k -> k 1\n  put n k -> k ()\n"),
        &[&answers("e")],
    );
    // the same with a St of the handler's own beside it
    rejects(
        &format!("{state}counting : (f : () -> Int ! e) -> Int ! e\ncounting f = handle get {{Int}} () + f () with\n  get u k -> k 1\n  put n k -> k ()\n"),
        &[&answers("e")],
    );
    // a row variable the signature puts beside St has none: its handler is
    // fine, and so is a use of it that says the same
    let src = format!(
        "{state}{run}user : (g : () -> Int ! {{St String | r}}) -> Int ! r\nuser g = runSt \"abc\" g\n\n\
         runSt 40 (\\u -> let n = get () in user (\\v -> Std.String.byteLength (get ()) + n - 1))"
    );
    assert_eq!(value(&src), "42 : Int");
    // a use of it that says nothing of its own row variable may be given
    // one with a St in it
    rejects(
        &format!("{state}{run}user : (g : () -> Int ! r) -> Int ! r\nuser g = runSt \"abc\" (\\u -> Std.String.byteLength (get ()) + g ())\n"),
        &["nothing says r has no St in it: this puts r beside St, and a row has one St at most"],
    );
    // and a row given for one that is beside a St of another type is that
    // twice, wherever it goes
    let twice = "a row has one St at most: this has both St Int and St String, and a handler of either would answer the operations of both";
    rejects(
        &format!(
            "{state}{run}g : (h : () -> Int ! r) -> () -> Int ! {{St String | r}}\ng h u = Std.String.byteLength (get ()) + h ()\n\n\
             outer : () -> Int\nouter u = runSt 5 (\\v -> runSt \"s\" (g (\\w -> get () + 1)))\n"
        ),
        &[twice, twice],
    );
    // a handler of an effect its body's row has none of, and no row
    // variable, does nothing, and is fine
    assert_eq!(value(&format!("{state}handle 3 with\n  get u k -> k 1\n  put n k -> k ()")), "3 : Int");
}

#[test]
fn a_handler_of_fs_may_look_at_a_path_before_passing_it_on() {
    // what the file system's operations take is plain data: a handler may
    // use it as often as it likes, or not at all
    let src = "held : {a : Type} -> (String -> Bool) -> (() -> a ! Runtime) -> a ! Runtime\n\
               held readable act = handle act () with\n  \
                 return x -> x\n  \
                 readToString p k -> k (if readable p then readToString p else Err (p ++ \" refused\"))\n  \
                 readBytes p k -> k (if readable p then readBytes p else Err p)\n  \
                 writeString p t k -> k (writeString p t)\n  \
                 writeBytes p bs k -> k (if Std.Collections.Array.length bs == 0 then Ok () else writeBytes p bs)\n  \
                 appendString p t k -> k (appendString p t)\n  \
                 removeFile p k -> k (removeFile p)\n  \
                 createDir p k -> k (createDir p)\n  \
                 createDirAll p k -> k (createDirAll p)\n  \
                 removeDir p k -> k (removeDir p)\n  \
                 removeDirAll p k -> k (removeDirAll p)\n  \
                 rename a b k -> k (rename a b)\n  \
                 copy a b k -> k (copy a b)\n  \
                 listDir p k -> k (listDir p)\n  \
                 exists p k -> k False\n  \
                 isFile p k -> k (isFile p)\n  \
                 isDir p k -> k (isDir p)\n  \
                 metadata p k -> k (metadata p)\n\n\
               held (\\(p : String) -> False) (\\(u : ()) -> readToString \"/nowhere\")\n";
    assert_eq!(value(src), "Err \"/nowhere refused\" : Result String String");
}

// A clause's parameters may be annotated as a lambda's binders are: each is
// held to its operation's type and grade, as a lambda's binder is to the
// function type wanted.
const SINK: &str = "effect Sink where\n  put : (x : [1] Int) -> Int\n  say : (s : [] String) -> (n : [0..1] Int) -> ()\n\n";
const QUIET: &str = "quiet : {a : Type} -> (() -> a ! Sink) -> a\nquiet act = handle act () with\n";

#[test]
fn a_clauses_parameters_may_be_annotated_as_a_lambdas_binders_are() {
    let src = format!(
        "{SINK}{QUIET}  return (r : a) -> r\n  put (x : [1] Int) (k : [1] (y : [1] Int) -> a) -> k (x * 2)\n  \
         say (s : String) (_ : [0..1] Int) k -> k ()\n\n\
         quiet (\\(u : ()) -> let w = say \"hi\" 3 in put 21)\n"
    );
    assert_eq!(value(&src), "42 : Int");
    // several names under one annotation, and a type that mentions the
    // argument before
    let pick = "effect Pick where\n  pick : (t : Type) -> (x : [] t) -> (y : [] t) -> t\n\n";
    let src = format!("{pick}handle pick Int 1 2 + pick Int 3 4 with\n  pick (t : Type) (x y : [] t) k -> k y\n");
    assert_eq!(value(&src), "6 : Int");
    // the resumption's, which says how often it resumes
    let src = format!(
        "{SINK}handle put 1 with\n  return r -> r\n  put x (k : [0] (y : [1] Int) -> Int) -> x + 100\n  say s n k -> k ()\n"
    );
    assert_eq!(value(&src), "101 : Int");
}

#[test]
fn a_clauses_annotation_must_be_its_operations() {
    // a grade other than the operation's: an argument it takes once may
    // not be dropped, as a function's may not
    rejects(
        &format!("{SINK}{QUIET}  return r -> r\n  put (_ : [0] Int) k -> k 0\n  say s n k -> k ()\n"),
        &["binder grade does not match the expected function type: _ is written with grade 0, but the type says 1"],
    );
    rejects(
        &format!("{SINK}{QUIET}  return r -> r\n  put x k -> k x\n  say (s : [1] String) n k -> k ()\n"),
        // (and the body is held to what was written, as a lambda's is)
        &[
            "binder grade does not match the expected function type: s is written with grade 1, but the type says 0..∞",
            "usage mismatch: s has grade 1, but is used never",
        ],
    );
    // another type
    rejects(
        &format!("{SINK}{QUIET}  return r -> r\n  put (x : String) k -> k 0\n  say s n k -> k ()\n"),
        &[
            "binder annotation does not match the expected argument type: expected Int, but the binder says String",
            "usage mismatch: x has grade 1, but is used never",
        ],
    );
    // `return`'s is used once
    rejects(
        &format!("{SINK}{QUIET}  return (r : [0] a) -> r\n  put x k -> k x\n  say s n k -> k ()\n"),
        &[
            "binder grade does not match the expected function type: r is written with grade 0, but the type says 1",
            "usage mismatch: r has grade 0, but is used once",
        ],
    );
    // and a resumption written to resume twice is still one of an
    // operation resumed at most once
    rejects(
        &format!("{SINK}{QUIET}  return r -> r\n  put x (k : [2] (y : [1] Int) -> a) -> let z = k 0 in k x\n  say s n k -> k ()\n"),
        &["put is resumed more than once: this clause may resume put more than once, and Sink declares it to be resumed at most once"],
    );
}

#[test]
fn an_argument_used_otherwise_than_its_operation_says_is_told_where_to_allow_it() {
    // the grade is the operation's, so what would allow the use is in its
    // type, not on the clause's binder
    let helps = |src: &str| -> Vec<String> { run(src).diagnostics.iter().flat_map(|d| d.help.clone()).collect() };
    let dropped = format!("{SINK}{QUIET}  return r -> r\n  put _ k -> k 0\n  say s n k -> k ()\n");
    rejects(&dropped, &["usage mismatch: _ has grade 1, but is used never"]);
    assert_eq!(
        helps(&dropped),
        ["put's type gives this argument the grade 1, and a clause for put must use it so; to use it never, give it a grade that allows that in put's type, as (x : [] ..) does"]
    );
    let twice = format!("{SINK}{QUIET}  return r -> r\n  put x k -> k (x + x)\n  say s n k -> k ()\n");
    assert_eq!(
        helps(&twice),
        ["put's type gives this argument the grade 1, and a clause for put must use it so; to use it 2 times, give it a grade that allows that in put's type, as (x : [] ..) does"]
    );
    // as a lambda's binder's grade is its own, it is told to write it there
    let lam = "@linear\nf = \\(x : Int) -> 5\n";
    assert_eq!(helps(lam), ["x is linear; write (x : [0] ..) if it is meant to be unused"]);
}

#[test]
fn a_handler_of_fs_may_drop_the_bytes_it_is_given() {
    // `writeBytes` takes its bytes at `[]`, so a handler refusing it may
    // leave them unused, with `_` or a binder that says so
    for bytes in ["_", "(_ : [] Array UInt8)", "(bs : [] Array UInt8)"] {
        let src = format!(
            "refuse : {{a : Type}} -> (() -> a ! Fs) -> a ! Fs\n\
             refuse act = handle act () with\n  \
               return x -> x\n  \
               readToString p k -> k (readToString p)\n  \
               readBytes p k -> k (readBytes p)\n  \
               writeString p t k -> k (writeString p t)\n  \
               writeBytes p {bytes} k -> k (Err (p ++ \" refused\"))\n  \
               appendString p t k -> k (appendString p t)\n  \
               removeFile p k -> k (removeFile p)\n  \
               createDir p k -> k (createDir p)\n  \
               createDirAll p k -> k (createDirAll p)\n  \
               removeDir p k -> k (removeDir p)\n  \
               removeDirAll p k -> k (removeDirAll p)\n  \
               rename a b k -> k (rename a b)\n  \
               copy a b k -> k (copy a b)\n  \
               listDir p k -> k (listDir p)\n  \
               exists p k -> k (exists p)\n  \
               isFile p k -> k (isFile p)\n  \
               isDir p k -> k (isDir p)\n  \
               metadata p k -> k (metadata p)\n\n\
             refuse (\\(u : ()) -> writeBytes \"/nowhere\" #[1; 2])\n"
        );
        assert_eq!(value(&src), "Err \"/nowhere refused\" : Result String ()", "{bytes}");
    }
}

#[test]
fn a_pure_function_passed_to_map_in_an_effectful_body_stays_pure() {
    // `unbox`'s result, `a`, was first taken for the `b ! e` that `mapMaybe`
    // wants of its function; the `Maybe (Box T)` given then fits the
    // `Maybe (Box a)` wanted, as a data type holds its parameters, and `a`
    // was a computation with whatever effects the body has, here `Ask`, as
    // Scythe's `M.map token (unwrap ..)` was in a test (`! Test`). A data
    // type's parameter is a value's type: `e` is none.
    let src = "effect Ask where\n  ask : () -> Int\n\n\
               data Box a = Box a\n\n\
               unbox : {a : Type} -> Box a -> a\nunbox (Box t) = t\n\n\
               data T = A | B\n\n\
               mapMaybe : {a b : Type} -> (f : (a -> b ! e)) -> (m : Maybe a) -> Maybe b ! e\n\
               mapMaybe f Nothing = Nothing\nmapMaybe f (Just x) = Just (f x)\n\n\
               given : Maybe (Box T) -> Maybe (Box T)\ngiven m = m\n\n\
               direct : () -> Maybe T ! Ask\ndirect u = mapMaybe unbox (Just (Box T.A))\n\n\
               called : () -> Maybe T ! Ask\ncalled u = mapMaybe unbox (given (Just (Box T.A)))\n\n\
               unbox2 : Box a -> a\nunbox2 (Box t) = t\n\n\
               unwritten : () -> Maybe T ! Ask\nunwritten u = mapMaybe unbox2 (given (Just (Box T.A)))\n\n\
               handle called () with\n  ask _ k -> k 1\n";
    assert_eq!(ty(src), "Maybe T");
}
