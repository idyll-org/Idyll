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

/// What a function is given is worked out whatever becomes of it, so a
/// definition that gives another a call of itself, on what it was given
/// itself, does not end. That is seen where the other is `g x = 3`, and not
/// where matching comes first: in an equation, a field, an observation.
#[test]
#[ignore = "known bug: a definition that calls itself without end is accepted, by a call given to a function that matches and drops it"]
fn known_bug_a_call_thrown_away_by_a_match_is_a_call() {
    let f = |g: &str, call: &str| format!("{g}\n\nf : Int -> Int\nf n = {call} (f n)\n\nf 1\n");
    let seen = [f("g : Int -> Int\ng = \\x -> 3", "g"), f("g : Bool -> Int -> Int\ng b = case b of { True -> \\x -> 3; False -> \\x -> 4 }", "g True")];
    let not_seen = [
        f("g : Bool -> Int -> Int\ng True x = 3\ng False x = x", "g True"),
        f("g : {a : Type} -> a -> Int\ng {a} x = 3", "g"),
        "use Std.Maybe as M\n\nf : Int -> Int\nf n = M.withDefault (f n) (Just 3)\n\nf 1\n".to_string(),
        f("g : Bool -> Int -> Int\ng True = \\x -> 3\ng False = \\x -> 4", "g True"),
        f("data Box = Box (Int -> Int)\n\ng : Box -> Int -> Int\ng (Box.Box k) = k", "g (Box.Box (\\x -> 3))"),
        f("record R = { d : Int -> Int }\n\nr : R\nr = R { d = \\x -> 3 }", "r.d"),
        f("codata C where\n  Op : C -> Int -> Int\n\nc : C\nc.Op = \\x -> 3", "c.Op"),
    ];
    let accepted = |p: &String| verdict::of(&Housed::One(p.clone()), false).kinds.is_empty();
    assert!(!seen.iter().any(accepted), "one that was refused is accepted");
    let wrong: Vec<&str> = not_seen.iter().filter(|p| accepted(p)).map(String::as_str).collect();
    assert!(wrong.is_empty(), "{} of {} are accepted:\n\n{}", wrong.len(), not_seen.len(), wrong.join("\n\n"));
}

/// What is declared may be in any order: a constructor's type too may match
/// on what is declared after it.
#[test]
#[ignore = "known bug: a constructor's type that matches on a type declared after it: \"Z is not a constructor\""]
fn known_bug_a_constructors_type_matches_on_a_later_type() {
    let (n, d) = ("data N = Z | S N\n\nuse N.*\n\n", "data D : Type where\n  MkD : (n : N) -> (case n of { Z -> N; S m -> N }) -> D\n\n");
    accepted(&[&format!("{n}{d}1\n"), &format!("{d}{n}1\n")]);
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
