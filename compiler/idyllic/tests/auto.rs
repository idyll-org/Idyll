//! Auto arguments (phase 4 of the roadmap): an implicit argument found by
//! search, `{auto d : t}` or `t => ..`, among the auto binders in scope and
//! the definitions marked `@hint`, as Idris finds them. The machinery traits
//! are made of.

use idyllic::pipeline::{self, Evaluation, Options};
use idyllic_diagnostics::OutputStyle;

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// A record to search for, two hints for it, and a function wanting one.
const DESCRIBE: &str = "record Describe (a : Type) = { describe : a -> String }\n\n\
                        @hint\ndescribeInt : Describe Int\ndescribeInt = Describe { describe = \\(n : Int) -> showInt n }\n\n\
                        @hint\ndescribeBool : Describe Bool\ndescribeBool = Describe { describe = \\(b : Bool) -> if b then \"yes\" else \"no\" }\n\n\
                        say : {a : Type} -> {auto d : Describe a} -> a -> String\nsay x = d.describe x\n\n";

fn run(src: &str) -> pipeline::Output {
    pipeline::run(src, &OPTIONS)
}

fn value(src: &str) -> String {
    let out = run(src);
    let said: Vec<String> = out.diagnostics.iter().map(|d| d.message.clone()).collect();
    assert!(said.is_empty(), "{src}\n{said:#?}");
    match out.evaluation {
        Some(Evaluation::Value(v)) => v,
        other => panic!("{src}\n{other:?}"),
    }
}

/// The headlines of a program that does not check.
fn rejected(src: &str) -> Vec<String> {
    let out = run(src);
    assert!(out.has_errors(), "{src} checked");
    out.diagnostics.iter().map(|d| d.message.clone()).collect()
}

#[test]
fn a_hint_gives_an_auto_argument() {
    assert_eq!(value(&format!("{DESCRIBE}(say 3, say True)\n")), "(\"3\", \"yes\")");
}

#[test]
fn an_auto_binder_in_scope_is_found_first() {
    // `C a =>` binds one with no name; what is inside finds it, recursion
    // and all
    let all = "sayAll : {a : Type} -> Describe a => List a -> String\nsayAll Nil = \"\"\nsayAll (x :: xs) = say x ++ \";\" ++ sayAll xs\n\n";
    assert_eq!(value(&format!("{DESCRIBE}{all}sayAll (1 :: 2 :: Nil)\n")), "\"1;2;\"");
    // and it is taken over a hint of the same type: the innermost wins
    let shadow = "twice : {auto d : Describe Int} -> Int -> String\ntwice n = say n ++ say n\n\n";
    assert_eq!(value(&format!("{DESCRIBE}{shadow}twice 4\n")), "\"44\"");
}

#[test]
fn a_hint_may_want_auto_arguments_of_its_own() {
    let list = "@hint\ndescribeList : {a : Type} -> Describe a => Describe (List a)\n\
                describeList = Describe { describe = \\(xs : List a) -> \"[\" ++ items xs ++ \"]\" }\n\n\
                items : {a : Type} -> Describe a => List a -> String\nitems Nil = \"\"\nitems (x :: xs) = say x ++ \";\" ++ items xs\n\n";
    assert_eq!(value(&format!("{DESCRIBE}{list}(say (1 :: 2 :: Nil), say ((True :: Nil) :: Nil))\n")), "(\"[1;2;]\", \"[[yes;];]\")");
}

#[test]
fn a_search_waits_for_its_type_to_be_known() {
    // `xs` is a list of something until `4 ::` says what
    let list = "@hint\ndescribeList : {a : Type} -> Describe a => Describe (List a)\n\
                describeList = Describe { describe = \\(xs : List a) -> \"many\" }\n\n";
    assert_eq!(value(&format!("{DESCRIBE}{list}let xs = Nil in say (4 :: xs)\n")), "\"many\"");
}

#[test]
fn hints_are_checked_before_what_wants_them() {
    // declared after their use, the record too
    let src = "say : {a : Type} -> {auto d : Describe a} -> a -> String\nsay x = d.describe x\n\n\
               @hint\ndescribeInt : Describe Int\ndescribeInt = Describe { describe = \\(n : Int) -> showInt n }\n\n\
               record Describe (a : Type) = { describe : a -> String }\n\nsay 7\n";
    assert_eq!(value(src), "\"7\"");
}

#[test]
fn nothing_giving_one_is_an_error() {
    assert_eq!(rejected(&format!("{DESCRIBE}say \"s\"\n")), ["nothing in scope gives a Describe String"]);
}

#[test]
fn two_hints_giving_one_is_an_error() {
    let again = "@hint\ndescribeInt2 : Describe Int\ndescribeInt2 = Describe { describe = \\(n : Int) -> \"\" }\n\n";
    assert_eq!(rejected(&format!("{DESCRIBE}{again}say 1\n")), ["more than one hint gives a Describe Int"]);
}

#[test]
fn what_nothing_says_cannot_be_looked_for() {
    // which `Describe` is never known: the list's element type is not
    let list = "@hint\ndescribeList : {a : Type} -> Describe a => Describe (List a)\n\
                describeList = Describe { describe = \\(xs : List a) -> \"many\" }\n\n";
    let said = rejected(&format!("{DESCRIBE}{list}say Nil\n"));
    assert!(said.iter().any(|s| s == "cannot tell what to look for"), "{said:?}");
}

#[test]
fn a_constraint_is_printed_as_written() {
    let out = run(&format!("{DESCRIBE}shout : {{a : Type}} -> Describe a => a -> String\nshout x = say x ++ \"!\"\n\nshout\n"));
    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    assert_eq!(out.body_type.as_deref(), Some("{a : Type} -> Describe a => a -> String"));
}

#[test]
fn an_auto_pattern_names_an_auto_argument() {
    // `@{e}` binds the argument `say` calls `d`, under a name of its own
    let shout = "shout : {a : Type} -> {auto d : Describe a} -> a -> String\nshout @{e} x = e.describe x ++ \"!\"\n\n";
    assert_eq!(value(&format!("{DESCRIBE}{shout}shout 3\n")), "\"3!\"");
}

#[test]
fn a_type_may_keep_the_instance_it_was_made_with() {
    // a list whose order is in its type, so two made with different orders
    // are told apart; an instance with no name is shown by its type
    let ord = "use Std.Cmp (Ord)\n\ndata Sorted (a : Type) (o : Ord a) = Sorted (List a)\n\n\
               SortedBy : (a : Type) -> {auto o : Ord a} -> Type\nSortedBy a @{o} = Sorted a o\n\n\
               s : SortedBy Int\ns = Sorted.Sorted Nil\n\ns\n";
    let out = run(ord);
    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    assert_eq!(out.body_type.as_deref(), Some("Sorted Int (instance Ord Int)"));
}

#[test]
fn a_proof_is_found_as_any_auto_argument_is() {
    // search works for any type: `LTE n m`, by its hints, erased
    let lte = "data Nat = Z | S Nat\n\nuse Nat.*\n\n\
               data LTE : Nat -> Nat -> Type where\n  LTEZero : LTE Z n\n  LTESucc : LTE n m -> LTE (S n) (S m)\n\nuse LTE.*\n\n\
               @hint\nlteZero : {n : Nat} -> LTE Z n\nlteZero = LTEZero\n\n\
               @hint\nlteSucc : {n m : Nat} -> {auto p : LTE n m} -> LTE (S n) (S m)\nlteSucc = LTESucc p\n\n\
               smaller : (n : Nat) -> (m : Nat) -> {auto p : [0] LTE n m} -> Int\nsmaller n m = 1\n\n";
    // the proof comes after the arguments it is about, and is found then
    assert_eq!(value(&format!("{lte}smaller (S Z) (S (S Z))\n")), "1");
    assert_eq!(rejected(&format!("{lte}smaller (S Z) Z\n")), ["nothing in scope gives a LTE (S Z) Z"]);
}

#[test]
fn hint_goes_on_a_signature() {
    let said = rejected("@hint\ndata T = T\n\n1\n");
    assert!(!said.is_empty());
}

/// An auto binder found by a search is used where the search's answer is,
/// as often as the parameter it is given for says: its grade is held to
/// that as to any use of it.
#[test]
fn an_auto_binder_found_is_charged() {
    // erased, and given where it is used at run time
    let erased = format!("{DESCRIBE}erasedSay : {{a : Type}} -> {{auto d : [0] Describe a}} -> a -> String\nerasedSay x = say x\n\nerasedSay 42\n");
    let out = run(&erased);
    assert!(format!("{:?}", out.diagnostics).contains("d has grade 0, but is used an unrestricted number of times"), "{:#?}", out.diagnostics);
    // once, and given twice to what uses it once (or once: which was
    // taken for never)
    let once = "sayOnce : {auto d : [1] Describe Int} -> Int -> String\nsayOnce x = case d of\n  Describe.Describe f -> f x\n\n";
    let twice = format!("{DESCRIBE}{once}twiceSay : {{auto d : [1] Describe Int}} -> Int -> String\ntwiceSay x = sayOnce x ++ sayOnce x\n\ntwiceSay 42\n");
    assert!(format!("{:?}", run(&twice).diagnostics).contains("d has grade 1, but is used 2 times"), "{:#?}", run(&twice).diagnostics);
    let fine = format!("{DESCRIBE}{once}onceSay : {{auto d : [1] Describe Int}} -> Int -> String\nonceSay x = sayOnce x\n\nonceSay 42\n");
    assert_eq!(value(&fine), "\"42\"");
    let erased_once = format!("{DESCRIBE}{once}erasedSay : {{auto d : [0] Describe Int}} -> Int -> String\nerasedSay x = sayOnce x\n\nerasedSay 42\n");
    assert!(format!("{:?}", run(&erased_once).diagnostics).contains("d has grade 0, but is used once"), "{:#?}", run(&erased_once).diagnostics);
    // erased, and given where it is erased too
    let erased_too = "data Nat = Z | S Nat\n\nuse Nat.*\n\n\
                      data LTE : Nat -> Nat -> Type where\n  LTEZero : LTE Z n\n  LTESucc : LTE n m -> LTE (S n) (S m)\n\nuse LTE.*\n\n\
                      smaller : (n : Nat) -> (m : Nat) -> {auto p : [0] LTE n m} -> Int\nsmaller n m = 1\n\n\
                      smallerToo : (n : Nat) -> (m : Nat) -> {auto p : [0] LTE n m} -> Int\nsmallerToo n m = smaller n m\n\n\
                      @hint\nlteZero : {n : Nat} -> LTE Z n\nlteZero = LTEZero\n\n\
                      smallerToo Z Z\n";
    assert_eq!(value(erased_too), "1");
}

/// A search that waits for what it is for to be known finds the binder
/// after the binder's uses were counted: it is then to allow any number.
#[test]
fn an_auto_binder_found_later_is_held_to_its_grade() {
    let src = format!(
        "{DESCRIBE}sayLater : {{a : Type}} -> {{auto d : [0] Describe a}} -> a -> String\n\
         sayLater x = let f = \\y -> say y in f x\n\nsayLater 42\n"
    );
    let out = run(&src);
    assert!(format!("{:?}", out.diagnostics).contains("d has grade 0, but is used an unrestricted number of times"), "{:#?}", out.diagnostics);
}
