//! An unknown does not outlive the declaration it arose in: what is left open
//! at the end of one is settled or reported there, and what judges it does so
//! once it is closed.

use idyllic::pipeline::{self, Options};
use idyllic_diagnostics::{OutputStyle, Severity};

#[path = "support/front.rs"]
#[allow(dead_code)]
mod harness;
#[path = "support/tutorial_examples.rs"]
#[allow(dead_code)]
mod tutorial_examples;

fn errors(src: &str) -> Vec<String> {
    let out = pipeline::run(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false });
    out.diagnostics.iter().filter(|d| d.severity == Severity::Error).map(|d| format!("{}: {}", d.message, d.labels.first().map_or("", |l| l.message.as_str()))).collect()
}

fn says(src: &str, expected: &[&str]) {
    assert_eq!(errors(src), expected, "{src}");
}

const VOID: &str = "data Void\n\n";

/// A field's unknown is closed with its constructor, before positivity is
/// asked: nothing after it makes it the type the field is of.
#[test]
fn a_fields_unknown_is_not_found_by_a_later_use() {
    let app = "app : D -> Void\napp (D.MkD f) = f (D.MkD f)\n\nbad : Void\nbad = app (D.MkD app)\n";
    let got = errors(&format!("{VOID}data D = MkD (_ -> Void)\n\n{app}"));
    assert_eq!(got[0], "the signature leaves something out: nothing in it says what `_` is, of type `Type`");
    let hidden = "data G : {a : Type} -> Type where\n  MkG : {a : Type} -> a -> G {(a)}\n\n";
    says(&format!("{VOID}{hidden}data D = MkD (G -> Void)\n"), &["the signature leaves something out: nothing in it says the implicit argument a, of type `Type`"]);
    // a row is none
    let row = "effect Ask (a : Type) where\n  ask : () -> a\n\ndata H : {e : Effect} -> Type where\n  MkH : {e : Effect} -> (() -> Void ! e) -> H {(e)}\n\n\
               data D : {a : Type} -> a -> Type where\n  MkD : H -> D x\n\nun : D 3 -> H {Ask (D 3)}\nun (D.MkD h) = h\n";
    says(&format!("{VOID}{row}"), &["type mismatch: expected H (Ask (D Int 3)), but this has type H {}"]);
}

/// Nor is a definition's, by a proof after it: it would be found to call
/// itself once it had been seen to end.
#[test]
fn a_definitions_unknown_is_not_found_by_a_later_proof() {
    let src = "data Nat = Z | S Nat\n\ndata Eq : Void -> Void -> Type where\n  Refl : {x : Void} -> Eq x x\n\ngetv : {v : [] Void} -> Void\ngetv {v} = v\n\n\
               f : Nat -> Void\nf n = getv\n\ng : Nat -> Void\ng Nat.Z = f Nat.Z\ng (Nat.S n) = g n\n\ntie : (n : Nat) -> Eq (f n) (g n)\ntie n = Eq.Refl\n";
    says(&format!("{VOID}{src}"), &["unsolved metavariable: could not infer the implicit argument v"]);
    // a type a definition with no signature leaves open
    says("same = \\x -> x\n\na : Int\na = same 3\n", &["unsolved metavariable: could not infer the type of the binder x"]);
    // inside one definition it may be, and then whether it ends is asked again
    let local = "data Nat = Z | S Nat\n\ndata Eq : Void -> Void -> Type where\n  Refl : {x : Void} -> Eq x x\n\ngetv : {v : [] Void} -> Void\ngetv {v} = v\n\n\
                 bad : Void\nbad =\n  let f : Nat -> Void\n      f n = getv\n      g : Nat -> Void\n      g Nat.Z = f Nat.Z\n      g (Nat.S n) = g n\n      \
                 tie : (n : Nat) -> Eq (f n) (g n)\n      tie n = Eq.Refl\n   in f Nat.Z\n";
    let got = errors(&format!("{VOID}{local}"));
    assert_eq!(got.len(), 1, "{got:#?}");
    assert!(got[0].starts_with("g may not terminate"), "{got:#?}");
}

/// A recursion that goes through a local definition is in neither's own
/// calls.
#[test]
fn a_recursion_through_a_local_definition_is_seen() {
    let nat = "data Nat = Z | S Nat\n\n";
    let through = "f : Nat -> Void\nf n = h n\n  where\n    h : Nat -> Void\n    h Nat.Z = f n\n    h (Nat.S m) = h m\n";
    let got = errors(&format!("{VOID}{nat}{through}"));
    assert_eq!(got.iter().map(|e| e.split(':').next().unwrap()).collect::<Vec<_>>(), ["h may not terminate", "f may not terminate"]);
    // what is around it is as it is at each call, so this ends
    let ack = "ack : Nat -> Nat -> Nat\nack Nat.Z n = Nat.S n\nack (Nat.S m) n = go n\n  where\n    go : Nat -> Nat\n    go Nat.Z = ack m (Nat.S Nat.Z)\n    go (Nat.S k) = ack m (go k)\n";
    says(&format!("{nat}{ack}"), &[]);
}

/// What was looked at before its type was known is looked at again: whether a
/// value used twice is linear, and how large a type is.
#[test]
fn what_a_type_turned_out_to_be_is_judged() {
    let dup = "use Std.Collections.MArray (MArray, new, write, freeze)\n\nf : Int -> (Array Int, Array Int)\nf n =\n  let dup = \\x -> (x, x)\n   in case dup (new 2 0) of\n        (a, b) -> (freeze a, freeze b)\n";
    let used: Vec<String> = errors(dup);
    assert!(used.iter().any(|e| e.starts_with("a linear value used more than once: x is of type MArray Int")), "{used:#?}");
    says("f : Int -> (Int, Int)\nf n = let dup = \\x -> (x, x) in dup n\n", &[]);
    let p = "data P : {a : Type} -> a -> Type where\n  MkP : {a : Type} -> {x : a} -> P x\n\ndata P1 : {a : Type 1} -> a -> Type where\n  MkP1 : {a : Type 1} -> {x : a} -> P1 x\n\n\
             lift : {a : Type} -> {x : a} -> P x -> P1 x\nlift p = P1.MkP1\n\nboth : {b : Type 1} -> {y : b} -> P1 y -> P1 y -> Int\nboth p q = 1\n\n\
             bad : Int\nbad = both (lift P.MkP) (P1.MkP1 {Type} {Int})\n";
    assert!(errors(p)[0].starts_with("universe too large: the implicit argument a must be a type in Type"), "{:#?}", errors(p));
}

/// An effect is a tree of its operations, and one calculation is made of those
/// and the data types: what an operation gives back is to the left of an arrow
/// in it, and a circle through such a place can loop without recursion.
#[test]
fn a_circle_through_data_types_and_effects_is_seen() {
    let ask = "effect Ask (a : Type) where\n  ask : () -> a\n\n";
    let thunk = "data Thunk (e : Effect) = T (() -> Void ! e)\n\n";
    // an effect's parameter is used as its operations use it
    says(
        &format!("{VOID}{ask}data D = MkD (() -> Void ! Ask D)\n"),
        &["D is not strictly positive: it appears inside Ask, whose parameter is not strictly positive, in this field of MkD"],
    );
    says(
        &format!("{VOID}{ask}data F (a : Type) = MkF (() -> Void ! Ask a)\n\ndata D = MkD (F D)\n"),
        &["D is not strictly positive: it appears inside F, whose parameter is not strictly positive, in this field of MkD"],
    );
    let state = "effect State (s : Type) where\n  get : () -> s\n  put : s -> ()\n\n";
    says(
        &format!("{state}data Obj = Obj Int (() -> () ! State Obj)\n"),
        &["Obj is not strictly positive: it appears inside State, whose parameter is not strictly positive, in this field of Obj"],
    );
    // by what its operations give back
    says(
        &format!("{VOID}effect E where\n  get : () -> D\n\ndata D = MkD (() -> Void ! E)\n"),
        &["D is not strictly positive: it appears in what get gives back, which a handler supplies"],
    );
    says(&format!("{VOID}{thunk}effect E where\n  get : () -> Thunk E\n"), &["E is not strictly positive: it appears in what get gives back, which a handler supplies"]);
    // in more than one step, through a data type and an effect between
    says(
        &format!("{VOID}{thunk}effect A where\n  a : () -> Thunk B\n\neffect B where\n  b : Thunk C -> ()\n\neffect C where\n  c : Thunk A -> ()\n"),
        &["B is not strictly positive: it appears in what a gives back, which a handler supplies"],
    );
    says(
        &format!("{VOID}data D = MkD (() -> Void ! E1)\n\neffect E1 where\n  one : (() -> Void ! E2) -> ()\n\neffect E2 where\n  two : () -> D\n"),
        &["D is not strictly positive: it appears in what two gives back, which a handler supplies"],
    );
    // to the left of an arrow in what one takes
    says(&format!("{VOID}effect E where\n  put : ((() -> Void ! E) -> Void) -> Void\n"), &["E is not strictly positive: it appears to the left of an arrow in what put takes"]);
    // and in an index, which whoever matches finds out
    let is = "data Is : Effect -> Type where\n  IsA : Is (Ask X)\n\ndata X : Type where\n  MkX : {e : Effect} -> Is e -> (() -> Void ! e) -> X\n";
    says(&format!("{VOID}{ask}{is}"), &["X is not strictly positive: it appears in an index of what IsA makes"]);
    let all = "data All (a : Type) : List a -> Type where\n  None : All a Nil\n  Some : {x : a} -> {xs : List a} -> All a xs -> All a (x :: xs)\n\ndata Rose : Type where\n  Node : (xs : List Rose) -> All Rose xs -> Rose\n";
    says(all, &[]);
    // the circle is named
    let out = pipeline::run(
        &format!("{VOID}{thunk}effect A where\n  get : () -> Thunk B\n\neffect B where\n  put : (() -> Void ! A) -> Void\n"),
        &Options { debug: false, style: OutputStyle::PLAIN, live: false },
    );
    assert_eq!(out.diagnostics[0].help.last().map(String::as_str), Some("A has B in it, which has A in it"));
}

/// What an operation takes is a field of its effect's tree: a task to fork, an
/// event with what to do about it, a widget with its callback.
#[test]
fn an_operation_may_take_what_performs_its_effect() {
    let fine = [
        "data Task = Task (() -> () ! Sched)\n\neffect Sched where\n  fork : Task -> ()\n  yield : () -> ()\n\n\
         hello : () -> () ! Sched\nhello () = let _ = fork (Task.Task (\\_ -> yield ())) in yield ()\n",
        "effect Sched where\n  fork : (() -> () ! Sched) -> ()\n",
        "data Event = Key Int | Timer Int (() -> () ! Loop)\n\neffect Loop where\n  post : Event -> ()\n  quit : () -> ()\n",
        "record Button = { label : String, onClick : () -> () ! Ui }\n\neffect Ui where\n  show : Button -> ()\n",
        "data Value = Num Int | Later (() -> Value ! Trace)\n\neffect Trace where\n  trace : Value -> ()\n",
        "effect Yield (a : Type) where\n  yield : a -> ()\n\ndata Gen (a : Type) = Gen (() -> () ! Yield a)\n\ndata Tree = Leaf Int | Node (Gen Tree)\n",
        "effect Log where\n  log : String -> ()\n\nrecord Runner = { run : () -> Int ! Log, next : Int -> Int ! Div }\n\ndata Stream = Cons Int (() -> Stream ! Div)\n\ndata Prog (a : Type) = Ret a | Act (() -> Prog a ! Log)\n",
    ];
    for src in fine {
        says(src, &[]);
    }
}

/// A type has terms in it, and what is defined inside one is held to what it
/// is in a definition.
#[test]
fn what_is_defined_inside_a_type_is_judged() {
    let pre = "data Void\n\ndata Nat = Z | S Nat\n\ndata P : Void -> Type where\n  Q : {v : Void} -> P v\n\n";
    let ty = "P (let { f : Nat -> Void; f n = (let { h : Nat -> Void; h Nat.Z = f n; h (Nat.S m) = h m } in h n) } in f Nat.Z)";
    // (a kind, which no constructor is declared before)
    let kind = "(let { f : Int -> Type; f n = (let { h : Int -> Type; h m = if m <= 0 then f n else h (m - 1) } in h n) } in f 3)";
    for decl in [
        format!("data R : Void -> Type where\n  MkR : {ty} -> R v\n"),
        format!("data R = MkR ({ty})\n"),
        format!("data R : {kind} -> Type where\n  MkR : {{p : {kind}}} -> Int -> R p\n"),
        format!("data R (p : {kind}) = MkR Int\n"),
        format!("record R = {{ field : {ty} }}\n"),
        format!("effect E where\n  op : () -> {ty}\n"),
        format!("trait T (a : Type) where\n  t : a -> {ty}\n"),
        format!("g : {ty} -> Int\ng p = 3\n"),
        format!("g = \\(p : {ty}) -> 3\n"),
    ] {
        let got = errors(&format!("{pre}{decl}"));
        let kinds: Vec<&str> = got.iter().map(|e| e.split(':').next().unwrap()).collect();
        assert!(kinds.contains(&"h may not terminate") && kinds.contains(&"f may not terminate"), "{decl}\n{got:#?}");
    }
    // (an effect's parameter has fewer names yet)
    let got = errors("effect E (p : (let { f : Int -> Type; f n = (let { h : Bool -> Type; h True = f n; h False = f n } in h True) } in f 3)) where\n  op : () -> Int\n");
    assert!(got.iter().any(|e| e.starts_with("f may not terminate")), "{got:#?}");
    // what is wrong in a type is found with it, before what comes after it
    let got = errors(&format!("{pre}effect E where\n  op : () -> {ty}\n  other : Int\n"));
    let kinds: Vec<&str> = got.iter().map(|e| e.split(':').next().unwrap()).collect();
    assert_eq!(kinds, ["h may not terminate", "f may not terminate", "other is not an operation's type"]);
    // a `let` in one is in order, as anywhere
    says("data Nat = Z | S Nat\n\ndata P : Nat -> Type where\n  MkP : P (let { g : Nat -> Nat; g n = f n; f : Nat -> Nat; f n = n } in g Nat.Z)\n", &[]);
}

/// Nothing is said of what values a type has before its constructors are: so
/// not that it has none.
#[test]
fn a_type_is_not_matched_on_before_its_constructors() {
    let src = "data Void\n\ndata Nat = Z | S Nat\n\ndata A : (Nat -> Void) -> Type where\n  MkA : {f : Nat -> Void} -> A f\n\n\
               data B : A (let { f : Nat -> Void; f n impossible } in f) -> Type where\n  MkB : Int -> B A.MkA\n";
    says(src, &["not impossible: some values match these patterns"]);
}

/// What a definition is given it may call; and what is seen to end unfolds
/// after it is judged as it did before.
#[test]
fn a_local_definition_calls_what_it_is_given_and_unfolds_after() {
    let nat = "data Nat = Z | S Nat\n\n";
    let given = "f : Nat -> Void\nf n = h f n\n  where\n    h : (Nat -> Void) -> Nat -> Void\n    h g Nat.Z = g (Nat.S Nat.Z)\n    h g (Nat.S m) = h g m\n";
    let got = errors(&format!("{VOID}{nat}{given}"));
    assert!(got.iter().any(|e| e.starts_with("f may not terminate")), "{got:#?}");
    // (or what is around it, which it is given as everything there is)
    let around = "f : Nat -> Void\nf n =\n  let g = \\m -> f m\n      h : Nat -> Void\n      h Nat.Z = g n\n      h (Nat.S m) = h m\n   in h n\n";
    let got = errors(&format!("{VOID}{nat}{around}"));
    assert!(got.iter().any(|e| e.starts_with("f may not terminate")), "{got:#?}");
    let eq = "data Eq : Nat -> Nat -> Type where\n  Refl : {x : Nat} -> Eq x x\n\n";
    let twice = "g = let { d : Nat -> Nat; d Nat.Z = Nat.Z; d (Nat.S n) = Nat.S (Nat.S (d n)) } in \\(x : Nat) -> d x\n\np : Eq (g (Nat.S Nat.Z)) (Nat.S (Nat.S Nat.Z))\np = Eq.Refl\n";
    says(&format!("{nat}{eq}{twice}"), &[]);
    // a definition that says it may not end is not looked at, nor unfolded
    let div = "f : Nat -> Int ! Div\nf n = h n\n  where\n    h : Nat -> Int ! Div\n    h Nat.Z = f n\n    h (Nat.S m) = h m\n";
    says(&format!("{nat}{div}"), &[]);
    // and one that does not is said not to once
    let twice = "f : Nat -> Int\nf n = f n + h n\n  where\n    h : Nat -> Int\n    h Nat.Z = f n\n    h (Nat.S m) = h m\n";
    assert_eq!(errors(&format!("{nat}{twice}")).len(), 2);
}

/// A `let` in a catch-all equation is checked once for each constructor the
/// equation is left with, each time under other variables. Its definitions are
/// others each time: what is found of one of them is found of that one, which
/// constant it is in what was put off, whether it ends and how it unfolds.
#[test]
fn a_local_definition_checked_again_is_another() {
    let data = "data T = A | B | C Int Int\n\nuse T.*\n\ndata Nat = Z | S Nat\n\nuse Nat.*\n\n";
    // it ends by a round through `f`, in which `n` is another variable for
    // each, one further in where the constructor has fields
    let round = "f : T -> Nat -> Int\nf A n = 3\nf t n = h n\n  where\n    h : Nat -> Int\n    h Z = 0\n    h (S m) = f A m + f t m\n";
    says(&format!("{data}{round}"), &[]);
    // and does not where that gets no smaller, said of each of the two once
    let endless = round.replace("f A m + f t m", "f t (S m)");
    let got = errors(&format!("{data}{endless}"));
    assert_eq!(got.iter().filter(|e| e.starts_with("h may not terminate")).count(), 1, "{got:#?}");
    assert_eq!(got.len(), 2, "{got:#?}");
    // nor by itself
    let alone = "f : T -> Int -> Int\nf A n = 3\nf t n = h n\n  where\n    h : Int -> Int\n    h i = if i == n then 0 else h (i + 2)\n";
    let got = errors(&format!("{data}{alone}"));
    assert_eq!(got.len(), 1, "{got:#?}");
    // one inside another, and each in a catch-all
    let inside = "f : T -> T -> Nat -> Int\nf A u n = 3\nf t u n = g u n\n  where\n    g : T -> Nat -> Int\n    g B m = 1\n    g v m = h m\n      \
                  where\n        h : Nat -> Int\n        h Z = 0\n        h (S k) = f t v k + f A u k\n";
    says(&format!("{data}{inside}"), &[]);
    // it computes in a type by what `t` is for it, and not for the last of
    // them: `x` is `S Z`, and was proved to be `Z`
    let same = "data Same : Nat -> Nat -> Type where\n  Refl : {x : Nat} -> Same x x\n\ntag : T\ntag = B\n\nx : Nat\nx = case tag of\n  A -> Z\n  t ->\n    \
                let g : Nat -> Nat\n        g Z = case t of { B -> S Z; _ -> Z }\n        g (S k) = g k\n     in g (S Z)\n\n";
    let data = data.replace("C Int Int", "C");
    says(&format!("{data}{same}p : Same x (S Z)\np = Same.Refl\n"), &[]);
    let got = errors(&format!("{data}{same}p : Same x Z\np = Same.Refl\n"));
    assert_eq!(got.len(), 1, "{got:#?}");
    assert!(got[0].starts_with("type mismatch"), "{got:#?}");
}

/// A name nothing declares, in a signature, is a variable of it, and what
/// calling one does is not known: it is said so, though what it would do may
/// be told by what is bound further in.
#[test]
fn what_an_unknown_function_does_in_a_type_is_said() {
    let nat = "data Nat = Z | S Nat\n\ndata Same : Nat -> Nat -> Type where\n  Refl : {x : Nat} -> Same x x\n\n";
    let got = errors(&format!("{nat}p : (n k : Nat) -> Same (plsu n k) n\np n k = Same.Refl\n"));
    assert!(got.iter().any(|e| e.starts_with("a type must be pure: computing this type has the effects")), "{got:#?}");
}

/// The type of an operation, and of a native, is closed with it: what comes
/// after does not say what it leaves out.
#[test]
fn an_operations_and_a_natives_unknown_is_their_own() {
    says("effect E where\n  op : (x : _) -> Int\n\nt : () -> Int ! E\nt u = op 3\n", &["the signature leaves something out: nothing in it says what `_` is, of type `Type`"]);
    let native = "@native\narrayLen : {a : Type} -> (xs : [0..1] _) -> Int\n\nn : Array Int -> Int\nn xs = arrayLen {Int} xs\n";
    let package = pipeline::PackageSource::single("Std", "Lib.idl", native);
    let out = pipeline::check_package_with(&package, pipeline::Deps::default(), &Options { debug: false, style: OutputStyle::PLAIN, live: false }, false);
    let said: Vec<&str> = out.diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(said, ["the signature leaves something out"]);
}

/// What a function that nothing is known of does is charged to what calls it,
/// once it is known; and a type is never what a computation has.
#[test]
fn an_unknown_functions_effects_are_charged() {
    let bx = "data Bx a = B a\n\nbx : {a : Type} -> a -> Bx a\nbx x = Bx.B x\n\n";
    let late = "h = \\f -> let y = bx (f ()) in let g = (f : () -> Int ! Abort) in 5\n\nfive : Int\nfive = h (\\u -> abort \"no\")\n";
    says(&format!("{bx}{late}"), &["effects not allowed: this has the effects Abort, but its type allows none"]);
    let run = "run : {b : Type} -> (() -> b) -> Int\nrun f = let x = f () in 3\n\nbad : () -> Int ! Abort\nbad u = abort \"no\"\n\nfive : Int\nfive = run bad\n";
    says(run, &["effects not allowed: this has the effects Abort, but its type allows none"]);
    says("h = \\f -> let y = f () in 5\n\nfive : Int\nfive = h (\\u -> 3)\n", &["unsolved metavariable: could not infer the result type of this function"]);
}

/// Being `main` is part of a declaration: it takes `()`.
#[test]
fn main_takes_unit_where_nothing_says() {
    for src in ["main _ = printInt 3\n", "main x = printInt 3\n", "main x = case x of\n  () -> printInt 3\n", "main = \\_ -> printInt 3\n"] {
        says(src, &[]);
    }
    assert!(errors("main x = printInt x\n")[0].starts_with("main has the wrong type"));
    says("other _ = printInt 3\n\nmain () = other ()\n", &["unsolved metavariable: could not infer the type of the binder _"]);
}

/// A function that is no `case` at its head is compiled as it is written, not
/// as it computes, which would be for ever.
#[test]
fn a_recursion_under_what_it_gives_is_compiled() {
    let tr = "data Tr = L | N Tr Tr\n\n";
    says(&format!("{tr}f : Tr -> Int\nf x = let h y = (case x of {{ Tr.L -> 1; Tr.N a b -> f a }}) in h 3\n"), &[]);
    says(&format!("{tr}f : Tr -> Int\nf x = 1 + (case x of {{ Tr.L -> 1; Tr.N a b -> f a }})\n"), &[]);
}

/// A signature is generalised over what it leaves open whether or not it
/// mentions a variable, and with a number in it, at the top or not.
#[test]
fn every_signature_is_generalised_alike() {
    let p = "data P : {a : Type} -> a -> Type where\n  MkP : {a : Type} -> {x : a} -> P x\n\n";
    says(&format!("{p}u : Int\nu = f (P.MkP {{Bool}} {{True}}) P.MkP + f (P.MkP {{Int}} {{2}}) P.MkP\n  where\n    f : P x -> P 3 -> Int\n    f p q = 1\n"), &[]);
    says(&format!("{p}data C : {{a : Type}} -> a -> Type where\n  MkC : P x -> P 3 -> C x\n\neffect E where\n  op : P x -> P 3 -> Int\n"), &[]);
    let perm = "data Perm : {a : Type} -> List a -> List a -> Type where\n  PNil : Perm Nil Nil\n\nn : Perm {Int} Nil Nil\nn = Perm.PNil\n\ns : Perm {String} Nil Nil\ns = Perm.PNil\n";
    says(perm, &[]);
}

/// What an error says to write can be written, and is about what is wrong.
#[test]
fn advice_is_of_what_is_wrong_and_can_be_written() {
    let help = |src: &str| -> Vec<String> {
        pipeline::run(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false }).diagnostics.into_iter().flat_map(|d| d.help).collect()
    };
    let eq = "data Eq : {a : Type} -> a -> a -> Type where\n  Refl : {a : Type} -> {x : a} -> Eq x x\n\nsym : Eq x y -> Eq y x\nsym p = p\n";
    assert_eq!(help(eq), Vec::<String>::new());
    let k = "data H : {a : Type} -> a -> Type where\n  MkH : {a : Type} -> {x : a} -> H x\n\ndata K : {a : Type} -> {x : a} -> H x -> Type where\n  MkK : {a : Type} -> {x : a} -> {h : H x} -> K h\n\n\
             data Q : {a : Type} -> (x : a) -> {h : H x} -> {k : K h} -> Type where\n  MkQ : {a : Type} -> {x : a} -> {h : H x} -> {k : K h} -> Q x {(h)} {(k)}\n\nf : Q x -> Int\nf q = 1\n";
    let said = help(k);
    assert!(!said.is_empty() && said.iter().all(|h| !h.contains('?') && !h.contains('_')), "{said:#?}");
}

/// In every program of the corpora, nothing is left unknown: every
/// metavariable is solved, and no type another package would see has one.
/// (The checker says so itself as it goes; this asks from outside.)
#[test]
fn nothing_in_the_corpora_outlives_its_declaration() {
    let prelude = harness::program(pipeline::PRELUDE).expect("the prelude parses");
    let std = idyllic::stdlib::compiled();
    let mut checked = 0;
    for (name, src) in harness::corpus() {
        let Some(p) = harness::program(&src) else { continue };
        let uses_std = src.contains("Std");
        let renamed = if uses_std {
            let modules = [idyllic_rename::ModuleSource { path: Vec::new(), program: &p }];
            let first = std.uniques.end.max(idyllic_builtins::FIRST_USER_UNIQUE);
            idyllic_rename::rename_package("Main", &modules, &prelude, &[("Std", &std.names)], first, false)
        } else {
            idyllic_rename::rename_module(&p, &prelude)
        };
        if !renamed.errors.is_empty() {
            continue;
        }
        let spans = renamed.spans.clone();
        let module = idyllic_scc::scc_module(renamed.module);
        let deps: Vec<&idyllic_typecheck::packages::CompiledPackage> = if uses_std { vec![&*std] } else { Vec::new() };
        let result = idyllic_typecheck::check_module(&module, spans.len(), false, &deps);
        let open = result.metas.iter().filter(|m| matches!(m, idyllic_typecheck::MetaEntry::Unsolved(_))).count();
        assert_eq!(open, 0, "{name} leaves {open} unknown");
        let internal = result.errors.iter().map(|e| e.to_diagnostic(&spans).message).find(|m| m.starts_with("internal error"));
        assert_eq!(internal, None, "{name}");
        for c in result.compiled.iter().flat_map(|c| &c.constants) {
            assert!(!format!("{}", c.ty).contains('?') || !result.errors.is_empty(), "{name}: {} : {}", c.name, c.ty);
        }
        checked += 1;
    }
    assert!(checked > 300, "only {checked} programs were checked");
}

/// A name nothing has, applied in a signature, is said to be one, once: not
/// that a type has effects, which is what is not known of it.
#[test]
fn a_function_a_signature_misspells_is_not_in_scope() {
    let p = "data Nat = Z | S Nat\n\ndata Eq : {a : Type} -> a -> a -> Type where\n  Refl : {a : Type} -> {x : a} -> Eq x x\n\nplus : Nat -> Nat -> Nat\nplus n m = m\n\n";
    says(&format!("{p}f : (n k : Nat) -> Eq (plsu n k) n\nf n k = Eq.Refl\n"), &["name not in scope: plsu: used here"]);
    says(&format!("{p}foo : f a -> f a\nfoo x = x\n"), &["name not in scope: f: used here"]);
    says(&format!("{p}data V : Nat -> Type where\n  C : {{n m : Nat}} -> V n -> V m -> V (plsu n m)\n"), &["name not in scope: plsu: used here"]);
    // (one that is given no argument is any there is)
    says(&format!("{p}f : (n : Nat) -> Eq k n -> Nat\nf n p = n\n"), &[]);
}
