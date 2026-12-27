//! Bugs made-up programs found that are not fixed yet: what each program
//! should do, which it does not (docs/TESTING.md). `idyll_props::generate`
//! goes round each, and can stop doing so once it is fixed: where it does is
//! where it names the test.

use super::*;

/// Each program comes to this answer.
fn come_to(programs: &[(&str, &str)]) {
    let mut wrong = Vec::new();
    for (text, wanted) in programs {
        let got = std::panic::catch_unwind(|| compiled(text).and_then(|out| reference(&out)));
        match got {
            Ok(Ok(Some(got))) if got == *wanted => {}
            Ok(got) => wrong.push(format!("{text}\ncomes to {got:?}")),
            Err(_) => wrong.push(format!("{text}\nstops the compiler: see above")),
        }
    }
    assert!(wrong.is_empty(), "{} of {} are wrong:\n\n{}", wrong.len(), programs.len(), wrong.join("\n\n"));
}

const ASK: &str = "effect Ask where\n  ask : () -> Int\n\n";

/// A clause can go on in one alternative and not in another, by what a
/// variable is.
#[test]
#[ignore = "known bug: a handler that goes on only in a case of something is refused, or stops the compiler"]
fn known_bug_a_handler_goes_on_in_a_case() {
    let on_a_bool = format!("{ASK}f : Bool -> Int\nf b = handle ask () with\n  ask _ k -> if b then k 1 else 0\n\nf True\n");
    let on_a_maybe = format!("{ASK}f : Maybe Int -> Int\nf m = handle ask () with\n  ask _ k -> case m of\n    Nothing -> 0\n    Just n -> k n\n\nf (Just 2)\n");
    come_to(&[(&on_a_bool, "1"), (&on_a_maybe, "2")]);
}

/// What a type variable stands for can be told by an alternative of a `case`
/// (as with the clause above, where what is matched is not a variable, it is).
#[test]
#[ignore = "known bug: the type of an argument is not found in the alternatives of a case"]
fn known_bug_a_type_is_found_in_an_alternative() {
    let f = "f : {a : Type} -> Maybe a -> Int\nf _ = 0\n\n";
    come_to(&[(&format!("{f}g : Bool -> Int\ng b = f (if b then Just 1 else Nothing)\n\ng True\n"), "0")]);
}

/// The effects a term is found to have, where something in it can have any,
/// are told outside the patterns they were found under.
#[test]
#[ignore = "known bug: a subtraction overflows as the checker writes out the effects it found (in a release build it wraps)"]
fn known_bug_effects_found_under_a_pattern_are_told() {
    let state = "effect St (s : Type) where\n  get : () -> s\n\n";
    come_to(&[
        ("data T = L | N T\n\nf : T -> Int\nf x = let { h y = case x of { T.L -> 1; T.N a -> a |> f } } in h 3\n\nf (T.N T.L)\n", "1"),
        (&format!("{state}handle (let {{ a = get (); b = get () }} in get ()) with\n  return x -> x\n  get _ k -> k 3\n"), "3"),
    ]);
}

/// What a program may do besides is `@many` only if an operation is said to
/// be: not for being given to a function that allows it.
#[test]
#[ignore = "known bug: with no `@many` in a program, \"these effects may be resumed more than once\", of effects not known yet"]
fn known_bug_effects_not_known_yet_are_not_many() {
    let declared = "effect Ef where\n  one : () -> Float\n  two : () -> Maybe Int\n\nf : {e : Effect} -> a -> a ! e\nf x = x\n\ng : {e : Effect []} -> a -> b -> a ! e\ng x _ = x\n\ns : () -> String\ns _ = \"s\"\n\n";
    let handled = |two: &str| format!("{declared}handle s () with\n  return x -> x\n  one _ k -> k (g 0.0 (f 0))\n  two _ k -> {two}\n");
    let called = handled("let { h : (Maybe Int -> String) -> String; h j = \"\" } in h k");
    come_to(&[(&handled("k Nothing"), "\"s\""), (&called, "\"s\"")]);
}

/// What an operation gives is of the type the row says, also where it is
/// matched on: `get () == 7` is well typed there.
#[test]
#[ignore = "known bug: `case get () of { 7 -> .. }` takes what it matches for an Int, whatever the row says: \"this has the effects St Int, but its type allows St UInt16\""]
fn known_bug_a_number_matched_is_of_the_type_its_row_says() {
    let program = |gives: &str| format!("effect St (s : Type) where\n  get : () -> s\n\nf : () -> Bool ! St UInt16\nf _ = {gives}\n\nhandle f () with\n  return x -> x\n  get _ k -> k 7\n");
    come_to(&[(&program("get () == 7"), "True"), (&program("case get () of { 7 -> True; _ -> False }"), "True")]);
}

/// A local function's guard can ask about a number that a pattern binds.
#[test]
#[ignore = "known bug: a number a pattern binds is lowered as nothing for a local function's guard, in a `let` given to `|>`: \"this is the compiler's mistake\""]
fn known_bug_a_number_of_a_pair_is_kept_for_a_guard() {
    let guard = "let { (p, q) = (0, x); g : Int -> Int; g _ | p == 8 = 5 | True = q } in";
    come_to(&[
        (&format!("f : Int -> Int\nf x = {guard} g 0\n\nf 1\n"), "1"),
        (&format!("f : Int -> Int\nf x = (if True then 0 else 1 : Int) |> ({guard} \\_ -> g 0)\n\nf 1\n"), "1"),
    ]);
}

/// An effect can be of a type with a function in it, as a state that holds
/// one is.
#[test]
#[ignore = "known bug: a row whose effect is of a function type is not the same row written again"]
fn known_bug_an_effect_is_of_a_function() {
    let state = "effect St (s : Type) where\n  get : () -> s\n\n";
    let calls = "f : () -> Int ! St (Int -> Int)\nf _ = 1\n\ng : () -> Int ! St (Int -> Int)\ng _ = f ()\n\n";
    come_to(&[(&format!("{state}{calls}1\n"), "1")]);
}

/// A type found to be what a function gives, given something, is that type.
#[test]
#[ignore = "known bug: `Array ((\\_ -> Float) 0)` is not taken for `Array Float`"]
fn known_bug_a_type_worked_out_is_the_type() {
    come_to(&[
        ("f : Array Float -> Int\nf _ = 0\n\nf ((\\(_ : Int) -> #[0.0; 0.0]) 0)\n", "0"),
        ("f : List Int -> Int\nf xs = let (x, y) = (0, 1) in case xs of { Nil -> case x of { 0 -> 1; _ -> 2 }; _ -> y }\n\nf Nil\n", "1"),
    ]);
}

/// A constructor takes a field that says nothing once, in any module (the
/// tutorial's "Fields keep their grade").
#[test]
#[ignore = "known bug: the field after a constructor's own type variable is taken any number of times"]
fn known_bug_a_field_after_a_type_is_taken_once() {
    let some = "data Some : Type 1 where\n  Some : {a : Type} -> a -> Some\n\nkeep : (x : [1] Int) -> Some\nkeep x = Some.Some x\n\n";
    come_to(&[(&format!("{some}1\n"), "1")]);
}

/// What a call gives that is given on as `any` goes by `#any` (see
/// `Lower::kept`), as all the corpora's does, since a copy the back end makes
/// could have a word there.
#[test]
#[ignore = "known bug: what a generic function gives is given to another as `any` as it is"]
fn known_bug_what_a_call_gives_is_kept_where_it_is_any() {
    let text = "data Tag = A | B\nuse Tag.*\n\nOf : Tag -> Type\nOf A = List Int\nOf B = String\n\n\
                data Ex : Type -> Type 1 where\n  Lit : {a : Type} -> a -> Ex a\n  Same : Ex String -> Ex String\nuse Ex.*\n\n\
                ev : {a : Type} -> Ex a -> a\nev (Lit x) = x\nev (Same x) = ev x\n\n\
                f : {a : Type} -> a -> a\nf x = ev (Lit x)\n\n\
                g : (t : Tag) -> Of t -> Of t\ng t x = f (f x)\n\ng B \"\"\n";
    let out = compiled(text).unwrap();
    let program = idyllic_cut::parse::program(out.cut.as_deref().expect("its Cut")).unwrap();
    assert_eq!(idyllic_cut::check::check(&program), Vec::<String>::new());
}

/// `0.0` and `-0.0` are two numbers: one over each is an infinity of its own
/// sign.
#[test]
#[ignore = "known bug: Glade takes `-0.0` for `0.0` in a program that has both"]
fn known_bug_glade_tells_the_two_zeros_apart() {
    let out = compiled("(0.0, -0.0, 1.0 / 0.0, 1.0 / (-0.0))\n").unwrap();
    let cut = out.cut.as_deref().expect("its Cut");
    let wanted = reference(&out).unwrap().expect("an answer");
    assert_eq!(wanted, "(0.0, -0.0, inf, -inf)");
    assert_eq!(ran(Runtime::Silo, &["-O0"], cut).as_ref(), Ok(&wanted));
    assert_eq!(ran(Runtime::Glade, &[], cut), Ok(wanted));
}

/// `M.insert` compares keys as the program runs, and the order it is given
/// here is erased by then: the program is refused, or it is kept.
#[test]
#[ignore = "known bug: an erased instance given to what uses it as the program runs is accepted: \"no arm of the case matches\""]
fn known_bug_an_erased_instance_is_not_used() {
    let text = "use Std.Cmp (Ord)\nuse Std.Collections.Map (MapBy)\nuse Std.Collections.Map as M\n\nbuild : {k : Type} -> {o : Ord k} -> k -> k -> MapBy k o Int\nbuild x y = M.insert x 1 (M.insert y 2 M.empty)\n\nM.size (build 1 2)\n";
    if let Ok(out) = compiled(text) {
        assert_eq!(reference(&out), Ok(Some("2".to_string())), "{text}");
    }
}
