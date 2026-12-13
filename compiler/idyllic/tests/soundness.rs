//! What could prove `Void`, or have the checker not answer: each program here
//! was accepted once, or ran the checker for ever.

use idyllic::pipeline::{self, Options};
use idyllic_diagnostics::{OutputStyle, Severity};

fn errors(src: &str) -> Vec<String> {
    let out = pipeline::run(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false });
    out.diagnostics.iter().filter(|d| d.severity == Severity::Error).map(|d| format!("{}: {}", d.message, d.labels.first().map_or("", |l| l.message.as_str()))).collect()
}

fn says(src: &str, expected: &[&str]) {
    assert_eq!(errors(src), expected, "{src}");
}

const NAT: &str = "data Void\n\ndata Nat = Z | S Nat\n\nuse Nat.*\n\n";

/// A recursion defined in a constructor's type has what it is made of looked
/// at for the type being declared, however it is got to.
#[test]
fn a_recursion_in_a_type_hides_nothing_from_positivity() {
    let of = |name: &str, whose: &str| format!("{name} is not strictly positive: it appears under a type it is not known to be positive in, in {whose}");
    let data = |ty: &str| format!("{NAT}data D : Type where\n  MkD : {ty}\n");
    let field = of("D", "this field of MkD");
    for hidden in [
        "let { f : Nat -> Type; f Z = D -> Void; f (S m) = f m } in (n : Nat) -> f n -> D",
        "let { f : Nat -> Type; f Z = D -> Void; f (S m) = g m; g : Nat -> Type; g Z = Nat; g (S m) = f m } in (n : Nat) -> g n -> D",
        "let { f : Nat -> Type; f Z = Nat; f (S m) = (let { g : Nat -> Type; g Z = D -> Void; g (S k) = g k } in g m) } in (n : Nat) -> f n -> D",
        // (to the right of every arrow: but what it is is not looked into)
        "let { f : Nat -> Type; f Z = D; f (S m) = f m } in (n : Nat) -> f n -> D",
    ] {
        says(&data(hidden), &[&field]);
    }
    says(&data("let { f : Nat -> Type; f Z = Nat; f (S m) = f m } in (n : Nat) -> (f n -> Void) -> D -> D"), &[]);
    let operation = "effect E where\n  get : let { f : Nat -> Type; f Z = (() -> Void ! E) -> Void; f (S m) = f m } in (n : Nat) -> f n -> Void\n";
    says(&format!("{NAT}{operation}"), &[&of("E", "what get takes")]);
    let parameter = "data B (a : Type) : Type where\n  MkB : let { f : Nat -> Type; f Z = a -> Void; f (S m) = f m } in (n : Nat) -> f n -> B a\n\ndata D = MkD (B D)\n";
    says(&format!("{NAT}{parameter}"), &["D is not strictly positive: it appears inside B, whose parameter is not strictly positive, in this field of MkD"]);
    let index = "data Is : Type -> Type where\n  IsD : (n : Nat) -> Is (let { f : Nat -> Type; f Z = D; f (S m) = f m } in f n)\n\ndata D = MkD ((a : Nat) -> Is Nat)\n";
    says(&format!("{NAT}{index}"), &["D is not strictly positive: it appears in an index of what IsD makes"]);
    // one in what the type is given to
    let alias = "F : Type -> Nat -> Type\nF t n = g n\n  where\n    g : Nat -> Type\n    g Z = t -> Void\n    g (S m) = g m\n\ndata D : Type where\n  MkD : (n : Nat) -> F D n -> D\n";
    says(&format!("{NAT}{alias}"), &[&field]);
}

/// A recursive definition inside another is another for each thing the outer
/// one is given: `k Z` and `k (S Z)` do not have one `g`.
#[test]
fn a_recursion_inside_another_is_known_by_what_is_around_it() {
    let p = format!(
        "{NAT}data Eq : Nat -> Nat -> Type where\n  Refl : {{x : Nat}} -> Eq x x\n\nuse Eq.*\n\n\
         data Sg : Nat -> Type where\n  Sg : {{t : Nat}} -> (r : Nat) -> Eq r t -> Sg t\n\nuse Sg.*\n\n\
         snd : {{t : [] Nat}} -> (s : Sg t) -> Eq (case s of {{ Sg r p -> r }}) t\nsnd (Sg r p) = p\n\n\
         trans : {{x y z : [] Nat}} -> Eq x y -> Eq x z -> Eq y z\ntrans Refl Refl = Refl\n\n"
    );
    let clash = "\nclash : Eq Z (S Z)\nclash = trans (snd (k Z Z)) (snd (k (S Z) Z))\n";
    for k in [
        "k : (t : [] Nat) -> Nat -> Sg t\nk t n = g n\n  where\n    g : Nat -> Sg t\n    g Z = Sg t Refl\n    g (S m) = g m\n",
        "k : (t : [] Nat) -> Nat -> Sg t\nk = \\t -> let { g : Nat -> Sg t; g Z = Sg t Refl; g (S m) = g m } in g\n",
    ] {
        let got = errors(&format!("{p}{k}{clash}"));
        assert!(got.len() == 1 && got[0].starts_with("type mismatch: "), "{got:#?}");
        // and for the same thing, it is the same
        says(&format!("{p}{k}\nsame : (t : Nat) -> (n : Nat) -> Eq (case k t n of {{ Sg r p -> r }}) (case k t n of {{ Sg r p -> r }})\nsame t n = Refl\n"), &[]);
    }
}

/// An `Int` counted past the largest there is comes back round from the
/// smallest, so it is only seen to end where it is not.
#[test]
fn an_int_counted_past_the_largest_does_not_end() {
    let refused = ["f may not terminate: no argument gets smaller on every round of its recursion, so it has the effect Div"];
    let one = |test: &str, then: &str| format!("f : Int -> Int\nf i = if {test} then {then} else 0\n");
    let two = |test: &str, then: &str| format!("f : Int -> Int -> Int\nf i n = if {test} then {then} else 0\n");
    for src in [
        one("i < 9223372036854775807", "f (i + 4611686018427387904)"),
        one("i < 9223372036854775807", "f (i + 2)"),
        one("i <= 9223372036854775807", "f (i + 1)"),
        two("i < n", "f (i + 2) n"),
        two("i <= n", "f (i + 1) n"),
    ] {
        says(&src, &refused);
    }
    for src in [
        one("i < 9223372036854775807", "f (i + 1)"),
        one("i < 9223372036854775806", "f (i + 2)"),
        one("i <= 100", "f (i + 1)"),
        one("i > 0", "f (i - 9223372036854775807)"),
        two("i < n", "f (i + 1) n"),
        two("i < n", "f (n - 1) n").replace("n - 1", "1 + i"),
    ] {
        says(&src, &[]);
    }
}
