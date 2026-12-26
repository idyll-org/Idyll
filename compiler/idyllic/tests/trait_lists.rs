//! Several traits wanted at once, `(C a, D b) => t`: read as the chain
//! `C a => D b => t` is, an auto binder with no name for each, in order.

use idyllic::pipeline::{self, Evaluation, Options};
use idyllic_diagnostics::OutputStyle;

#[path = "support/tutorial_examples.rs"]
#[allow(dead_code)]
mod tutorial_examples;

#[path = "support/differential.rs"]
#[allow(dead_code)]
mod harness;
use harness::parsed;

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

fn value(src: &str) -> String {
    let out = pipeline::run(src, &OPTIONS);
    let said: Vec<String> = out.diagnostics.iter().map(|d| d.message.clone()).collect();
    assert!(said.is_empty(), "{src}\n{said:#?}");
    match out.evaluation {
        Some(Evaluation::Value(v)) => v,
        other => panic!("{src}\n{other:?}"),
    }
}

/// `list` reads, and as `chain` does.
fn same(list: &str, chain: &str) {
    let (l, c) = (parsed(list), parsed(chain));
    assert_ne!(c, "(error)", "{chain}");
    assert_eq!(l, c, "{list}");
}

#[test]
fn a_list_of_traits_is_read_as_their_chain() {
    same("f : (Eq a, Show a) => a -> a", "f : Eq a => Show a => a -> a");
    same("f : {a b : Type} -> (Eq a, Show b, Ord a) => a -> b ! Div", "f : {a b : Type} -> Eq a => Show b => Ord a => a -> b ! Div");
    same("instance (Eq a, Eq b) => Eq (P a b) where\n  eq x y = True", "instance Eq a => Eq b => Eq (P a b) where\n  eq x y = True");
    same("instance both : (Eq a, Eq b) => Eq (P a b) where\n  eq x y = True", "instance both : Eq a => Eq b => Eq (P a b) where\n  eq x y = True");
    same("trait (Eq a, Show a) => Ord a where\n  le : a -> a -> Bool", "trait Eq a => Show a => Ord a where\n  le : a -> a -> Bool");
}

#[test]
fn a_list_may_stand_wherever_a_constraint_can() {
    // in an argument's type, after another constraint, before one, over
    // several lines, and in a local signature
    same("f : ((Eq a, Show a) => a -> a) -> b", "f : (Eq a => Show a => a -> a) -> b");
    same("f : Ord a => (Eq a, Show a) => a", "f : Ord a => Eq a => Show a => a");
    same("f : (Eq a, Show a) => Ord a => a", "f : Eq a => Show a => Ord a => a");
    same("f\n   : (Eq a,\n      Show a)\n  => a", "f : Eq a => Show a => a");
    same("x = let f : (Eq a, Show a) => a\n        f = g\n    in f", "x = let f : Eq a => Show a => a\n        f = g\n    in f");
}

#[test]
fn a_trait_alone_in_parentheses_is_that_trait() {
    same("f : (Eq a) => a", "f : Eq a => a");
    same("instance (Eq a) => Eq (List a) where\n  eq x y = True", "instance Eq a => Eq (List a) where\n  eq x y = True");
}

#[test]
fn a_list_in_a_list_is_its_traits_in_order() {
    same("f : ((Eq a, Show a), Ord a) => a", "f : Eq a => Show a => Ord a => a");
    same("f : (Eq a, (Show a, Ord a)) => a", "f : Eq a => Show a => Ord a => a");
}

#[test]
fn a_tuple_a_trait_is_of_stays_a_tuple() {
    same("f : (Eq (a, b), Show a) => a", "f : Eq (a, b) => Show a => a");
}

#[test]
fn a_tuple_before_an_arrow_is_still_a_tuple() {
    let taken = parsed("f : (Eq a, Show a) -> a");
    assert_ne!(taken, "(error)");
    assert_ne!(taken, parsed("f : Eq a -> Show a -> a"));
    assert_eq!(value("first : {a b : Type} -> (a, b) -> a\nfirst (x, y) = x\n\nfirst (1, \"a\")\n"), "1");
}

#[test]
fn a_list_ends_without_a_comma_as_a_tuple_does() {
    let messages = |src: &str| pipeline::run(src, &OPTIONS).diagnostics.iter().map(|d| d.message.clone()).collect::<Vec<_>>();
    let list = messages("f : {a : Type} -> (PartialEq a, Debug a,) => a -> a\nf x = x\n");
    assert!(!list.is_empty());
    assert_eq!(list, messages("f : {a : Type} -> (a, a,) -> a\nf x = f x\n"));
}

#[test]
fn a_function_an_instance_and_a_trait_that_want_a_list_run() {
    let traits = "trait Name a where\n  name : a -> String\n\ntrait Size a where\n  size : a -> Int\n\n\
                  instance Name Int where\n  name n = \"int\"\n\ninstance Size Int where\n  size n = n\n\n\
                  instance Name Bool where\n  name b = \"bool\"\n\ninstance Size Bool where\n  size b = 1\n\n";
    let both = "both : {a b : Type} -> (Name a, Size b) => a -> b -> (String, Int)\nboth x y = (name x, size y)\n\n";
    assert_eq!(value(&format!("{traits}{both}both True 7\n")), "(\"bool\", 7)");
    let pair = "instance (Size a, Size b) => Size (a, b) where\n  size (x, y) = size x + size y\n\n";
    assert_eq!(value(&format!("{traits}{pair}size (True, (4, False))\n")), "6");
    // both superclasses of a trait are found from it
    let sub = "trait (Name a, Size a) => Both a where\n  extra : a -> Int\n\ninstance Both Int where\n  extra n = n + 1\n\n\
               all : {a : Type} -> Both a => a -> (String, Int, Int)\nall x = (name x, size x, extra x)\n\n";
    assert_eq!(value(&format!("{traits}{sub}all 3\n")), "(\"int\", 3, 4)");
}

/// A type as the checker shows it.
fn shown(ty: &str) -> String {
    let out = pipeline::run(&format!("f : {ty}\nf = 1\n"), &OPTIONS);
    let said: Vec<String> = out.diagnostics.iter().map(|d| d.message.clone()).collect();
    assert!(!out.has_errors(), "{ty}\n{said:#?}");
    out.decls.last().expect("a definition").1.clone()
}

#[test]
fn a_type_is_shown_with_the_traits_it_wants_as_a_list() {
    let list = "{a : Type} -> (PartialEq a, Debug a, Display (a, a)) => Int";
    assert_eq!(shown(list), list);
    assert_eq!(shown("{a : Type} -> PartialEq a => Debug a => Display (a, a) => Int"), list);
    // one alone, ones apart, and one with a name are as they were
    for ty in [
        "{a : Type} -> Debug a => Int",
        "{a : Type} -> Debug a => {b : Type} -> Debug b => Int",
        "{a : Type} -> (Debug a, PartialEq a) => {auto d : Display a} -> Int",
    ] {
        assert_eq!(shown(ty), ty);
    }
    // an auto argument that is a tuple, which only a name for one can make,
    // is not a list: that would be read as its traits
    let named = |ty: &str| {
        let out = pipeline::run(&format!("Both : Type -> Type\nBoth a = (Debug a, PartialEq a)\n\nf : {ty}\nf = 1\n"), &OPTIONS);
        assert!(!out.has_errors(), "{ty}");
        out.decls.last().expect("a definition").1.clone()
    };
    assert_eq!(named("{a : Type} -> Both a => Int"), "{a : Type} -> {auto _ : (Debug a, PartialEq a)} -> Int");
    assert_eq!(
        named("{a : Type} -> Debug a => Display a => Both a => PartialEq a => Int"),
        "{a : Type} -> (Debug a, Display a) => {auto _ : (Debug a, PartialEq a)} -> PartialEq a => Int"
    );
    // and in an argument's type, a list is inside what the argument is
    let out = pipeline::run("f : {a : Type} -> ((Debug a, PartialEq a) => a) -> Int\nf g = 1\n", &OPTIONS);
    let ty = &out.decls.last().expect("a definition").1;
    assert!(ty.contains(" (Debug a, PartialEq a) => a) -> Int"), "{ty}");
}
