//! How `idyll run` shows a program's answer, the value its trailing
//! expression comes to: one program a type, each answer's line exactly as it
//! is printed, `value : Type`.
//!
//! An answer whose type has a `Debug` instance is written by it (raw, not
//! quoted), as `"${x:?}"` writes it; a primitive and a natural number by the
//! runtime's printer, as their literals are written; anything else by its
//! constructors, a list as its literal, `#[1, 2]`. So what is checked here
//! is both Std's `Debug` instances and the printer, through the command a
//! person types. These run the real runtime, Glade, which has to be on the
//! `PATH` (as CI's setup puts it).

mod common;

use common::write;
use std::path::PathBuf;

/// The line `idyll run` prints for a file of its own, `Answer.idl`, whose
/// text is `source`: what it writes to its standard output, less the line
/// end. Panics, with everything it said, if it fails.
fn answer(case: &str, source: &str) -> String {
    let dir = std::env::temp_dir().join(format!("idyll-answers-{}-{case}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file: PathBuf = dir.join("Answer.idl");
    write(&file, source);
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_idyll"))
        .current_dir(&dir)
        .env("NO_COLOR", "1")
        .args(["run", "Answer.idl"])
        .output()
        .expect("the idyll binary runs");
    let _ = std::fs::remove_dir_all(&dir);
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{case}: `idyll run` failed:\n{stdout}{stderr}");
    stdout.trim_end_matches(['\n', '\r']).to_string()
}

/// Each case's program, and the line its answer is shown as. Run a few at
/// a time, and every difference said at once.
fn check(cases: &[(&str, &str, &str)]) {
    let wrong: Vec<String> = std::thread::scope(|s| {
        cases
            .chunks(4)
            .flat_map(|chunk| {
                let running: Vec<_> = chunk.iter().map(|(case, source, _)| s.spawn(move || answer(case, source))).collect();
                running.into_iter().map(|h| h.join().expect("a case ran")).collect::<Vec<_>>()
            })
            .zip(cases)
            .filter(|(got, (_, _, want))| got != want)
            .map(|(got, (case, _, want))| format!("{case}:\n  want {want}\n  got  {got}"))
            .collect()
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The primitive types, as their literals are written.
#[test]
fn primitives_are_shown_as_their_literals() {
    check(&[
        ("int", "42\n", "42 : Int"),
        ("negative-int", "0 - 7\n", "-7 : Int"),
        ("float", "3.25\n", "3.25 : Float"),
        ("whole-float", "2.0\n", "2.0 : Float"),
        ("float32", "(0.1 : Float32)\n", "0.1 : Float32"),
        ("uint8", "(200 : UInt8)\n", "200 : UInt8"),
        ("int8", "(0 - 5 : Int8)\n", "-5 : Int8"),
        ("char", "'a'\n", "'a' : Char"),
        ("char-quote", "'\\''\n", "'\\'' : Char"),
        ("char-double-quote", "'\"'\n", "'\"' : Char"),
        ("string", "\"a \\\"b\\\"\\n\\tc\\\\d\"\n", "\"a \\\"b\\\"\\n\\tc\\\\d\" : String"),
        ("bool", "True\n", "True : Bool"),
        ("unit", "()\n", "() : ()"),
    ]);
}

/// Tuples, arrays and lists, as they are written: a tuple nested to the
/// right is the longer tuple, and a list is `#[..]`, never `1 :: Nil`.
#[test]
fn tuples_arrays_and_lists_are_shown_as_their_literals() {
    check(&[
        ("tuple", "(1, \"two\", True)\n", "(1, \"two\", True) : (Int, String, Bool)"),
        ("nested-tuple", "((1, 2), (3, (4, 5)))\n", "((1, 2), 3, 4, 5) : ((Int, Int), Int, Int, Int)"),
        ("empty-array", "(#[;] : Array Int)\n", "#[;] : Array Int"),
        ("one-array", "#[1;]\n", "#[1;] : Array Int"),
        ("two-array", "#[1; 2]\n", "#[1; 2] : Array Int"),
        ("empty-list", "(Nil : List Int)\n", "#[] : List Int"),
        ("list", "1 :: 2 :: Nil\n", "#[1, 2] : List Int"),
        ("nested-list", "#[#[1, 2], #[], #[3]]\n", "#[#[1, 2], #[], #[3]] : List (List Int)"),
        ("strings", "#[\"a\", \"b\\n\"]\n", "#[\"a\", \"b\\n\"] : List String"),
    ]);
}

/// Std's data types, by the `Debug` they derive: as a constructor is
/// applied, a field in parentheses only where it is itself an application.
#[test]
fn std_data_is_shown_as_it_is_built() {
    check(&[
        ("maybe", "Just (Just 5)\n", "Just (Just 5) : Maybe (Maybe Int)"),
        ("nothing", "(Nothing : Maybe Int)\n", "Nothing : Maybe Int"),
        ("maybe-string", "Just \"a b\"\n", "Just \"a b\" : Maybe String"),
        ("maybe-list", "Just #[Just 1, Nothing]\n", "Just #[Just 1, Nothing] : Maybe (List (Maybe Int))"),
        ("result", "(Ok #[1] : Result String (List Int))\n", "Ok #[1] : Result String (List Int)"),
        ("err", "(Err \"no\" : Result String Int)\n", "Err \"no\" : Result String Int"),
        (
            "either",
            "use Std.Either (Either)\nuse Std.Either.Either.*\n\n(Left \"x\" : Either String Int)\n",
            "Left \"x\" : Either String Int",
        ),
        ("ordering", "use Std.Cmp (compare)\n\ncompare 1 2\n", "Less : Ordering"),
    ]);
}

/// Numbers that are not primitives: a natural number as the number it
/// counts, and a `BigInt` in decimal, never its limbs.
#[test]
fn nats_and_big_integers_are_shown_as_numbers() {
    check(&[
        ("nat", "(5 : Nat)\n", "5 : Nat"),
        ("nat-inside", "(Just (3 : Nat), #[(0 : Nat)])\n", "(Just 3, #[0]) : (Maybe Nat, List Nat)"),
        (
            "bigint-fib",
            "use Std.Num.BigInt (BigInt)\n\n\
             fib : Int -> BigInt\nfib n = go n 0 1\n  where\n    go : Int -> BigInt -> BigInt -> BigInt\n    go k a b\n      \
             | k <= 0 = a\n      | otherwise = go (k - 1) b (a + b)\n\nfib 100\n",
            "354224848179261915075 : BigInt",
        ),
        (
            "bigint-negative",
            "use Std.Num.BigInt as Big\nuse Std.Num.BigInt (BigInt)\n\n\
             (0 - Big.fromInt 1000000007 * Big.fromInt 1000000007 * Big.fromInt 1000000007 : BigInt)\n",
            "-1000000021000000147000000343 : BigInt",
        ),
    ]);
}

/// Std's collections, as they could be built again.
#[test]
fn collections_are_shown_as_they_could_be_built() {
    check(&[
        (
            "map",
            "use Std.Collections.Map as Map\n\nMap.fromList #[(2, \"two\"), (1, \"one\")]\n",
            "Map.fromList #[(1, \"one\"), (2, \"two\")] : MapBy Int (instance Ord Int) String",
        ),
        (
            "set",
            "use Std.Collections.Set as Set\n\nSet.fromList #[3, 1, 2, 1]\n",
            "Set.fromList #[1, 2, 3] : SetBy Int (instance Ord Int)",
        ),
        (
            "hash-map",
            "use Std.Collections.HashMap as HashMap\n\nHashMap.fromList #[(\"one\", 1)]\n",
            "HashMap.fromList #[(\"one\", 1)] : HashMapBy String (Hash String (instance PartialEq String) stringHash) Int",
        ),
        ("vector", "use Std.Collections.Vector as V\n\nV.fromList #[1, 2, 3]\n", "#[1, 2, 3] : Vector Int"),
    ]);
}

/// A program's own types: written by the `Debug` it derives, as Idyll
/// writes the value; and with no `Debug`, by their constructors.
#[test]
fn a_programs_own_types_are_shown_as_they_are_written() {
    check(&[
        (
            "derived-record",
            "@derive(Debug)\nrecord Point = { x : Int, y : Int }\n\nPoint { x = 1, y = -2 }\n",
            "Point { x = 1, y = -2 } : Point",
        ),
        (
            "derived-data",
            "@derive(Debug)\ndata Shape = Circle Float | Rect Float Float | Dot\n\nuse Shape.*\n\n#[Circle 1.0, Rect 2.0 3.5, Dot]\n",
            "#[Circle 1.0, Rect 2.0 3.5, Dot] : List Shape",
        ),
        (
            "derived-nested",
            "@derive(Debug)\ndata Tree = Leaf | Node Tree Int Tree\n\nuse Tree.*\n\nNode (Node Leaf 1 Leaf) 2 Leaf\n",
            "Node (Node Leaf 1 Leaf) 2 Leaf : Tree",
        ),
        ("no-debug", "data Bag = Bag (List Int) String\n\nBag #[1, 2] \"b\"\n", "Bag #[1, 2] \"b\" : Bag"),
        ("no-debug-nested", "data Bag = Bag (List Int) (Maybe Int)\n\nBag #[] (Just 3)\n", "Bag #[] (Just 3) : Bag"),
    ]);
}

/// Std's own records, which derive `Debug`.
#[test]
fn std_records_are_shown_as_they_are_written() {
    check(&[
        (
            "url",
            "use Std.Http (parseUrl)\n\nparseUrl \"https://example.com:8080/a?b\"\n",
            "Ok (Url { scheme = \"https\", host = \"example.com\", port = 8080, target = \"/a?b\" }) : Result String Url",
        ),
        (
            "property-config",
            "use Std.Test.Property (standard)\n\nstandard\n",
            "Config { runs = 100, seed = 20261013, shrinks = 2000 } : Config",
        ),
    ]);
}
