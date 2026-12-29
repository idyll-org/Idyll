//! Verdicts that do depend on how a program is written, and are not fixed
//! yet: ways to write one program, of which one is refused and another is not
//! (docs/TESTING.md). [`crate::edit`] goes round each, and says so where it
//! does: once one is fixed, let it be made.

use crate::verdict::{self, Housed};

/// Each program is accepted.
fn accepted(programs: &[&str]) {
    let said = |p: &&str| {
        let is = verdict::of(&Housed::One(p.to_string()), true);
        (!is.kinds.is_empty()).then(|| format!("{p}\nis refused\n{}", is.said))
    };
    let wrong: Vec<String> = programs.iter().filter_map(said).collect();
    assert!(wrong.is_empty(), "{} of {} are refused:\n\n{}", wrong.len(), programs.len(), wrong.join("\n\n"));
}

/// What is declared may be in any order: a constructor's type too may match
/// on what is declared after it.
#[test]
#[ignore = "known bug: a constructor's type that matches on a type declared after it: \"Z is not a constructor\""]
fn known_bug_a_constructors_type_matches_on_a_later_type() {
    let (n, d) = ("data N = Z | S N\n\nuse N.*\n\n", "data D : Type where\n  MkD : (n : N) -> (case n of { Z -> N; S m -> N }) -> D\n\n");
    accepted(&[&format!("{n}{d}1\n"), &format!("{d}{n}1\n")]);
    // (and be of a type by one of its constructors)
    let (of, some) = ("data Of : N -> Type where\n  At : Of N.Z\n\n", "data Some : Type where\n  Some : Of N.Z -> Some\n\n");
    let n = "data N = Z | S N\n\n";
    accepted(&[&format!("{of}{some}{n}1\n"), &format!("{some}{of}{n}1\n")]);
}

/// A constructor's type is what it is in any module: with a recursion in it,
/// it is not worked out in another than its own.
#[test]
#[ignore = "known bug: a local recursion in a constructor's type is not unfolded in another module: \"expected f Z, but this has type N\""]
fn known_bug_a_recursion_in_a_type_is_worked_out_in_another_module() {
    let data = "@pub\ndata N = Z | S N\n\nuse N.*\n\n@pub\ndata D : Type where\n  MkD : let { f : N -> Type; f Z = N; f (S m) = f m } in (n : N) -> f n -> D\n\n";
    let made = "d : D\nd = D.MkD Z (S Z)\n\n1\n";
    accepted(&[&format!("{data}{made}")]);
    let apart = Housed::Modules { root: format!("use Other.*\nuse Other.N.*\n\n{made}"), other: data.to_string() };
    let is = verdict::of(&apart, false);
    assert!(is.kinds.is_empty(), "{}\nis refused\n{}", apart.shown(), is.said);
}

/// Nor does an effect have to be declared after what it is of.
#[test]
#[ignore = "known bug: an effect of a type with a field worked out by a function: \"not in scope: N\""]
fn known_bug_an_effect_is_of_data_that_goes_by_a_function() {
    let same = "Same : Type -> Type\nSame a = a\n\n";
    let ask = "effect Ask where\n  ask : () -> N\n\n1\n";
    accepted(&[&format!("data N = Z | S N\n\n{ask}"), &format!("{same}data N = Z | S (Same N)\n\n{ask}")]);
}

/// A parameter is itself where it is bound, whatever else has its name.
#[test]
#[ignore = "known bug: a record's or a trait's parameter `a` is taken for a definition called `a`"]
fn known_bug_a_parameter_hides_a_definition() {
    let a = "a : Int\na = 1\n\na\n";
    accepted(&[&format!("data T (a : Type) = T a\n\n{a}"), &format!("record R (a : Type) = {{ it : a }}\n\n{a}"), &format!("trait T (a : Type) where\n  op : a -> Int\n\n{a}")]);
}

/// The checker shows a type as one can be written: `(_ : [1] Int) -> Int`.
#[test]
#[ignore = "known bug: `(_ : [1] Int) -> Int`, as the checker shows it, is read as a binder's type `[1] Int`"]
fn known_bug_a_type_is_shown_as_it_is_written() {
    accepted(&["f : (n : [1] Int) -> Int\nf n = n\n\nf 1\n", "f : (_ : [1] Int) -> Int\nf n = n\n\nf 1\n"]);
}

/// `n |> from` uses `n` once, as `from n` and `from <| n` do, and as the
/// checker finds where no grade is written.
#[test]
#[ignore = "known bug: `n |> f` in an observation is said to use `n` up to twice, where `f n` uses it once"]
fn known_bug_an_observation_gives_what_it_was_given_with_a_pipe() {
    let program = |call: &str| format!("codata S where\n  Hd : S -> Int\n  Tl : S -> S\n\nfrom : (n : [1] Int) -> S\n(from n).Hd = n\n(from n).Tl = {call}\n\n(from 3).Tl.Hd\n");
    let programs: Vec<String> = ["from n", "from <| n", "n |> from"].map(program).into();
    accepted(&programs.iter().map(String::as_str).collect::<Vec<_>>());
}

/// A type that goes by a call of a recursive function is not worked out by
/// running it on what the program is given: not where the function is an
/// `if`, and so not where the same is in a `case`.
#[test]
#[ignore = "known bug: a type by `slow n` is worked out by running `slow` on 10^15, once its body is a `case`: the compiler does not end"]
fn known_bug_a_type_by_a_long_loop_is_not_worked_out() {
    let program = |body: &str| {
        let types = "Of : Bool -> Type\nOf True = Int\nOf False = String\n\npick : (b : Bool) -> Of b\npick True = 1\npick False = \"no\"\n\nget : (b : Bool) -> Of b -> Int\nget True n = n + 1\nget False s = 0\n";
        format!("{types}\nslow : Int -> Bool\nslow n = {body}\n\nf : (n : [] Int) -> Int\nf n = if n > 99 then 0 else get (slow n) (pick (slow n))\n\n(f 3, f 1000000000000000)\n")
    };
    for body in ["if n <= 0 then True else slow (n - 1)", "case (if n <= 0 then True else slow (n - 1)) of x -> x"] {
        let one = Housed::One(program(body));
        let (done, ended) = std::sync::mpsc::channel();
        // (left behind if it does not end, until the tests do)
        std::thread::spawn(move || done.send(verdict::of(&one, true).answer));
        let answer = ended.recv_timeout(std::time::Duration::from_secs(60));
        assert_eq!(answer, Ok(Some("(2, 0)\n".to_string())), "with `slow n = {body}`");
    }
}

/// A definition is worked out in a type whatever it is written in.
#[test]
#[ignore = "known bug: a local recursion in a `case` that is in a `case` is not worked out: \"expected Same Nat (grow (S Z)) (S Z)\""]
fn known_bug_a_recursion_in_a_case_is_worked_out() {
    let program = |x: &str| {
        format!("data Nat = Z | S Nat\nuse Nat.*\n\ndata Same : {{a : Type}} -> a -> a -> Type where\n  Refl : {{a : Type}} -> {{x : a}} -> Same x x\n\nx : Nat\nx = {x}\n\nisOne : Same x (S Z)\nisOne = Same.Refl\n\n1\n")
    };
    let grow = "case Z of { S n -> Z; t -> let { grow : Nat -> Nat; grow Z = case t of { Z -> S Z; _ -> Z }; grow (S k) = grow k } in grow (S Z) }";
    accepted(&[&program(grow), &program(&format!("(case 0 of {{ _ -> {grow} }})"))]);
}
