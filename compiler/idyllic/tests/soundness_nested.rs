//! What a recursive definition inside another definition, or inside a type,
//! could prove `Void` with: each program refused here was accepted once.

use idyllic::pipeline::{self, Options};
use idyllic_diagnostics::{OutputStyle, Severity};

fn run(src: &str) -> pipeline::Output {
    pipeline::run(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false })
}

fn errors(src: &str) -> Vec<String> {
    let label = |d: &idyllic_diagnostics::Diagnostic| d.labels.first().map_or(String::new(), |l| l.message.clone());
    run(src).diagnostics.iter().filter(|d| d.severity == Severity::Error).map(|d| format!("{}: {}", d.message, label(d))).collect()
}

fn says(src: &str, expected: &[&str]) {
    assert_eq!(errors(src), expected, "{src}");
}

const NAT: &str = "data Void\n\ndata Nat2 = Z | S Nat2\n\nuse Nat2.*\n\n";

fn hidden(name: &str, whose: &str) -> String {
    format!("{name} is not strictly positive: it appears under a type it is not known to be positive in, in {whose}")
}

/// `D`, whose one constructor has the type `ty`.
fn data(ty: &str) -> String {
    format!("{NAT}data D : Type where\n  MkD : {ty}\n")
}

/// A recursion defined in a constructor's type has what it is made of looked
/// at for the type being declared.
#[test]
fn a_recursion_in_a_type_hides_nothing_from_positivity() {
    let field = hidden("D", "this field of MkD");
    for ty in [
        "let { f : Nat2 -> Type; f Z = D -> Void; f (S m) = f m } in (n : Nat2) -> f n -> D",
        // one of a group
        "let { f : Nat2 -> Type; f Z = D -> Void; f (S m) = g m; g : Nat2 -> Type; g Z = Nat2; g (S m) = f m } in (n : Nat2) -> g n -> D",
        // one inside another
        "let { f : Nat2 -> Type; f Z = Nat2; f (S m) = (let { g : Nat2 -> Type; g Z = D -> Void; g (S k) = g k } in g m) } in (n : Nat2) -> f n -> D",
        // by a definition around it
        "let b = D -> Void in let { f : Nat2 -> Type; f Z = b; f (S m) = f m } in (n : Nat2) -> f n -> D",
        // under a field before it
        "(x : Nat2) -> let { f : Nat2 -> Type; f Z = D -> Void; f (S m) = f m } in f x -> D",
        // to the right of every arrow, but it is not looked into for that
        "let { f : Nat2 -> Type; f Z = D; f (S m) = f m } in (n : Nat2) -> f n -> D",
    ] {
        says(&data(ty), &[&field]);
    }
    says(
        &data("let { f : Nat2 -> Type; f Z = D; f (S m) = f m } in (n : Nat2) -> (f n -> Void) -> D"),
        &["D is not strictly positive: it appears to the left of an arrow, in this field of MkD"],
    );
}

/// One in a plain function's body, given the type.
#[test]
fn a_recursion_in_an_alias_hides_nothing_from_positivity() {
    let alias = "F : Type -> Nat2 -> Type\nF t n = g n\n  where\n    g : Nat2 -> Type\n    g Z = t -> Void\n    g (S m) = g m\n\n";
    says(&format!("{NAT}{alias}data D : Type where\n  MkD : (n : Nat2) -> F D n -> D\n"), &[&hidden("D", "this field of MkD")]);
    says(&format!("{NAT}{alias}data D : Type where\n  MkD : (n : Nat2) -> F Nat2 n -> D -> D\n"), &[]);
    // (and one inside the type, at what is not the parameter)
    let inside = "let h = (\\t -> let { f : Nat2 -> Type; f Z = t -> Void; f (S m) = f m } in f Z) in h D -> D";
    assert_eq!(errors(&data(inside)).len(), 1, "{:#?}", errors(&data(inside)));
}

/// In the other things a type is made of.
#[test]
fn a_recursion_in_an_operation_a_parameter_or_an_index_hides_nothing() {
    let operation = "effect E where\n  get : let { f : Nat2 -> Type; f Z = (() -> Void ! E) -> Void; f (S m) = f m } in (n : Nat2) -> f n -> Void\n";
    says(&format!("{NAT}{operation}"), &[&hidden("E", "what get takes")]);
    let b = |z: &str| {
        format!("{NAT}data B (a : Type) : Type where\n  MkB : let {{ f : Nat2 -> Type; f Z = {z}; f (S m) = f m }} in (n : Nat2) -> f n -> B a\n\ndata D = MkD (B D)\n")
    };
    says(&b("a -> Void"), &["D is not strictly positive: it appears inside B, whose parameter is not strictly positive, in this field of MkD"]);
    // (a parameter that is around it, and not in it)
    says(&b("Nat2"), &[]);
    let index = "data Is : Type -> Type where\n  IsD : (n : Nat2) -> Is (let { f : Nat2 -> Type; f Z = D; f (S m) = f m } in f n)\n\ndata D = MkD ((a : Nat2) -> Is Nat2)\n";
    says(&format!("{NAT}{index}"), &["D is not strictly positive: it appears in an index of what IsD makes, in what IsD makes"]);
}

/// One that says nothing of the type is as it was.
#[test]
fn a_harmless_recursion_in_a_type_is_accepted() {
    says(&data("let { f : Nat2 -> Type; f Z = Nat2; f (S m) = f m } in (n : Nat2) -> f n -> D"), &[]);
    says(&data("let { f : Nat2 -> Type; f Z = Nat2; f (S m) = f m } in (n : Nat2) -> (f n -> Void) -> D -> D"), &[]);
    // (nor is a parameter another's for being at its place)
    let other = "F : Type -> Nat2 -> Type\nF t n = g n\n  where\n    g : Nat2 -> Type\n    g Z = t -> Void\n    g (S m) = g m\n\ndata B (a : Type) = MkB (F Nat2 Z) a ((n : Nat2) -> F Nat2 n)\n\ndata D = MkD (B D)\n";
    says(&format!("{NAT}{other}"), &[]);
}
