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

/// A type in the effects of a function is asked for by it, so it is no more
/// strictly positive there than in an argument.
#[test]
fn a_type_in_an_effect_is_not_strictly_positive() {
    let ask = "effect Ask (a : Type) where\n  ask : () -> a\n\n";
    says(&format!("{VOID}{ask}data D = MkD (() -> Void ! Ask D)\n"), &["D is not strictly positive: it appears in an effect in this field of MkD"]);
    // by what its operations mention
    says(&format!("{VOID}effect E where\n  get : () -> D\n\ndata D = MkD (() -> Void ! E)\n"), &["D is not strictly positive: it appears in an effect in this field of MkD"]);
    // by a parameter used so
    says(
        &format!("{VOID}{ask}data F (a : Type) = MkF (() -> Void ! Ask a)\n\ndata D = MkD (F D)\n"),
        &["D is not strictly positive: it appears inside F, whose parameter is not strictly positive, in this field of MkD"],
    );
    // and an effect needs no data type to come round to itself
    says(
        &format!("{VOID}data Thunk (e : Effect) = T (() -> Void ! e)\n\neffect E where\n  get : () -> Thunk E\n"),
        &["get gives back a computation with its own effect: what this gives may perform E, which get is an operation of"],
    );
    // functions with effects are as fine as they were
    says("effect Log where\n  log : String -> ()\n\nrecord Runner = { run : () -> Int ! Log, next : Int -> Int ! Div }\n\ndata Stream = Cons Int (() -> Stream ! Div)\n\ndata Prog (a : Type) = Ret a | Act (() -> Prog a ! Log)\n", &[]);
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
