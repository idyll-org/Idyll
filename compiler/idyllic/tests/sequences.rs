//! Sequence literals, `#[a, b, c]` (the last of phase 1): built with the
//! constructors of whatever `@seq` type is expected, a `List` when nothing
//! says which, and the same form as a pattern; or, at a type with an
//! instance of the prelude's `Sequence` (Std's `Vector`), `fromList` of the
//! list, which is no pattern.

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

/// `value : type`, as the REPL prints it.
fn result(src: &str) -> String {
    let out = run(src);
    assert!(out.diagnostics.is_empty(), "{src}\nunexpected diagnostics: {:#?}", diags(&out));
    match (&out.evaluation, &out.body_type) {
        (Some(Evaluation::Value(v)), Some(ty)) => format!("{v} : {ty}"),
        other => panic!("{src}\nexpected a value, got {other:?}"),
    }
}

fn rejects(src: &str, expected: &[&str]) {
    assert_eq!(diags(&run(src)), expected, "{src}");
}

const VEC: &str = "data Nat = Z | S Nat

use Nat.*

@seq(nil = VNil, cons = VCons)
data Vec : Nat -> Type -> Type where
  VNil : Vec Z a
  VCons : a -> Vec n a -> Vec (S n) a

use Vec.*

";

#[test]
fn with_nothing_to_say_otherwise_a_sequence_is_a_list() {
    assert_eq!(result("#[1, 2, 3]\n"), "1 :: 2 :: 3 :: Nil : List Int");
    assert_eq!(result("#[#[1], #[2, 3]]\n"), "(1 :: Nil) :: (2 :: 3 :: Nil) :: Nil : List (List Int)");
    assert_eq!(result("(#[] : List Bool)\n"), "Nil : List Bool");
}

#[test]
fn an_indexed_family_gets_its_length_for_nothing() {
    let src = format!("{VEC}xs : Vec (S (S Z)) Int\nxs = #[1, 2]\n\nxs\n");
    assert_eq!(result(&src), "VCons 1 (VCons 2 VNil) : Vec (S (S Z)) Int");
    rejects(
        &format!("{VEC}(#[1, 2] : Vec (S Z) Int)\n"),
        &["type mismatch: expected Vec Z Int, but this has type Vec (S Z) Int"],
    );
}

#[test]
fn a_sequence_pattern_takes_apart_the_matched_type() {
    let src = format!(
        "{VEC}\
         sum : Vec n Int -> Int\n\
         sum #[] = 0\n\
         sum (VCons x rest) = x + sum rest\n\n\
         second : (xs : [] List Int) -> Int\n\
         second #[_, y] = y\n\
         second _ = 0\n\n\
         sum #[1, 2, 3] + second #[10, 20] + second #[1]\n"
    );
    assert_eq!(result(&src), "26 : Int");
}

#[test]
fn a_sequence_pattern_can_be_all_a_head_needs() {
    // the Nil case is impossible, and needs no equation
    let src = format!("{VEC}head : (v : [0..1] Vec (S n) a) -> a\nhead #[x] = x\nhead (VCons x _) = x\n\nhead #[7, 8]\n");
    assert_eq!(result(&src), "7 : Int");
}

#[test]
fn an_element_is_checked_against_the_type_it_must_have() {
    // so `id` is instantiated rather than kept whole
    let src = "id : {a : Type} -> a -> a\nid x = x\n\n(#[id, \\x -> x + 1] : List (Int -> Int))\n";
    let out = run(src);
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    assert_eq!(out.body_type.as_deref(), Some("List (Int -> Int)"));
}

#[test]
fn layout_is_suspended_inside_a_sequence() {
    let src = "f : Bool -> List Int\nf b = #[ case b of\n           True -> 1\n           False -> 2\n       , 3\n       ]\n\nf False\n";
    assert_eq!(result(src), "2 :: 3 :: Nil : List Int");
}

#[test]
fn only_a_sequence_type_can_be_built_or_matched() {
    let not = "a sequence literal needs a sequence type: the type wanted here is Int, which #[..] cannot build";
    rejects("(#[1] : Int)\n", &[not]);
    rejects("f : Int -> Int\nf #[] = 0\nf _ = 1\n\nf 3\n", &[not]);
}

#[test]
fn seq_names_the_right_constructors() {
    rejects(
        "@seq(nil = Cons, cons = Nil)\ndata L a = Nil | Cons a (L a)\n\nuse L.*\n\nNil\n",
        &["L cannot be built with #[..]: Cons is the empty sequence, so it has 0 fields; Cons has 2"],
    );
    rejects(
        "data Two = A | B\n\nuse Two.*\n\n@seq(nil = A, cons = B)\ndata L a = Nil | Cons a (L a)\n\nuse L.*\n\nNil\n",
        &["L has no constructor A: used here", "L has no constructor B: used here"],
    );
}

#[test]
fn an_array_is_not_a_sequence() {
    // semicolons make an array, whatever is expected
    assert_eq!(result("#[1; 2]\n"), "#[1; 2] : Array Int");
    assert_eq!(result("#[1;]\n"), "#[1;] : Array Int");
    assert_eq!(result("(#[;] : Array Int)\n"), "#[;] : Array Int");
    rejects("#[1, 2,]\n", &["parse error: a sequence's elements are separated by single commas"]);
}

const VECTOR: &str = "use Std.Collections.Vector (Vector, toList)\nuse Std.Collections.Vector as V\n\n";

#[test]
fn a_vector_is_built_through_its_sequence_instance() {
    let list = |e: &str| result(&format!("{VECTOR}{e}\n"));
    assert_eq!(list("toList (#[] : Vector Int)"), "Nil : List Int");
    assert_eq!(list("toList (#[7] : Vector Int)"), "7 :: Nil : List Int");
    assert_eq!(list("toList (#[1, 2, 3] : Vector Int)"), "1 :: 2 :: 3 :: Nil : List Int");
    // past a chunk of 32, so into the tree
    let forty = (1..=40).map(|n| n.to_string()).collect::<Vec<_>>().join(", ");
    assert_eq!(list(&format!("(V.len (#[{forty}] : Vector Int), V.get (#[{forty}] : Vector Int) 39)")), "(40, Just 40) : (Int, Maybe Int)");
    // the elements are read at the element type
    assert_eq!(list("toList (#[1, 200] : Vector UInt8)"), "1 :: 200 :: Nil : List UInt8");
}

#[test]
fn vector_literals_nest_with_each_other_and_with_lists() {
    let list = |e: &str| result(&format!("{VECTOR}{e}\n"));
    assert_eq!(
        list("toList (V.map toList (#[#[1], #[], #[2, 3]] : Vector (Vector Int)))"),
        "(1 :: Nil) :: Nil :: (2 :: 3 :: Nil) :: Nil : List (List Int)"
    );
    assert_eq!(list("V.len (#[#[1, 2], #[3]] : Vector (List Int))"), "2 : Int");
    assert_eq!(list("Std.Collections.List.map V.len (#[#[1, 2], #[3]] : List (Vector Int))"), "2 :: 1 :: Nil : List Int");
}

#[test]
fn a_vector_literal_takes_its_element_type_from_what_it_is_given_to() {
    // `Vector ?a`: the instance is found by `Vector` alone, and says that
    // the elements are `?a`, which they then say is `Int`
    let list = |e: &str| result(&format!("{VECTOR}{e}\n"));
    assert_eq!(list("V.len #[1, 2]"), "2 : Int");
    assert_eq!(list("toList (V.append #[1] #[2, 3])"), "1 :: 2 :: 3 :: Nil : List Int");
    assert_eq!(list("toList (V.map (\\x -> x + 1) #[1, 2])"), "2 :: 3 :: Nil : List Int");
    assert_eq!(list("V.len #[\\(x : Int) -> x, \\x -> x + 1]"), "2 : Int");
    let src = format!("{VECTOR}pair : (n : Int) -> Vector Int\npair n = #[n, n * 10]\n\ntoList (pair 4)\n");
    assert_eq!(result(&src), "4 :: 40 :: Nil : List Int");
}

#[test]
fn a_type_of_ones_own_can_be_built_through_an_instance() {
    let src = "data Bag = Bag Int (List Int)\n\nuse Bag.*\n\n\
               instance Sequence Bag where\n  Element = Int\n  fromList xs = Bag (Std.Collections.List.length xs) xs\n\n\
               count : Bag -> Int\ncount (Bag n xs) = n\n\n\
               count #[5, 6, 7]\n";
    assert_eq!(result(src), "3 : Int");
}

#[test]
fn a_vector_literal_is_no_pattern() {
    let not = "a sequence literal needs a sequence type: the type wanted here is Vector Int, which #[..] cannot build";
    rejects(&format!("{VECTOR}f : Vector Int -> Int\nf #[] = 0\nf _ = 1\n\nf #[1]\n"), &[not]);
    // and a type with neither `@seq` nor an instance is built by neither
    rejects("data Bag = Bag (List Int)\n\n(#[1] : Bag)\n", &["a sequence literal needs a sequence type: the type wanted here is Bag, which #[..] cannot build"]);
}

#[test]
fn a_literal_of_functions_takes_ones_with_tighter_grades_and_fewer_effects() {
    // each function's grades are worked out from its uses, and each has the
    // effects it has: a literal of them, through a function of a list, fits
    // a table of functions that may use their arguments any number of times
    // and have the larger row
    let src = "effect Big = {Log, Time}\n\n\
               data Table a = Table (List a)\n\n\
               use Table.*\n\n\
               fromList : {a : Type} -> List a -> Table a\nfromList xs = Table xs\n\n\
               one : Int -> String -> Int ! Big\none n s = 1\n\n\
               quiet : Int -> String -> Int ! Log\nquiet n s = n\n\n\
               table : Table (String, Int -> String -> Int ! Big)\n\
               table = fromList #[(\"one\", one), (\"quiet\", quiet)]\n\n\
               case table of\n  Table xs -> case xs of\n    Nil -> 0\n    (name, f) :: rest -> 1\n";
    assert_eq!(result(src), "1 : Int");
}
