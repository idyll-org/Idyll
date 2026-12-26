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
        &["D is not strictly positive: it appears to the left of an arrow in this field of MkD"],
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
    says(&format!("{NAT}{index}"), &["D is not strictly positive: it appears in an index of what IsD makes"]);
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

const PAIRS: &str = "data Eq2 : Nat2 -> Nat2 -> Type where\n  Refl2 : {x : Nat2} -> Eq2 x x\n\nuse Eq2.*\n\n\
    data Sg : Nat2 -> Type where\n  Sg : {t : Nat2} -> (r : Nat2) -> Eq2 r t -> Sg t\n\nuse Sg.*\n\n\
    snd2 : {t : [] Nat2} -> (s : Sg t) -> Eq2 (case s of { Sg r p -> r }) t\nsnd2 (Sg r p) = p\n\n\
    trans2 : {x y z : [] Nat2} -> Eq2 x y -> Eq2 x z -> Eq2 y z\ntrans2 Refl2 Refl2 = Refl2\n\n";

/// A recursive definition inside another is another for each thing the outer
/// one is given: `k Z` and `k (S Z)` do not have one `g`.
#[test]
fn a_recursion_inside_another_is_known_by_what_is_around_it() {
    let clash = "\nclash : Eq2 Z (S Z)\nclash = trans2 (snd2 (k Z Z)) (snd2 (k (S Z) Z))\n";
    for k in [
        "k : (t : [] Nat2) -> Nat2 -> Sg t\nk t n = g n\n  where\n    g : Nat2 -> Sg t\n    g Z = Sg t Refl2\n    g (S m) = g m\n",
        "k : (t : [] Nat2) -> Nat2 -> Sg t\nk = \\t -> let { g : Nat2 -> Sg t; g Z = Sg t Refl2; g (S m) = g m } in g\n",
    ] {
        let got = errors(&format!("{NAT}{PAIRS}{k}{clash}"));
        assert!(got.len() == 1 && got[0].starts_with("type mismatch: "), "{got:#?}");
        // and for the same thing, it is the same
        let first = "case k t n of { Sg r p -> r }";
        says(&format!("{NAT}{PAIRS}{k}\nsame : (t : Nat2) -> (n : Nat2) -> Eq2 ({first}) ({first})\nsame t n = Refl2\n"), &[]);
    }
}

const SAME: &str = "data Same : {a : Type} -> a -> a -> Type where\n  Refl : {a : Type} -> {x : a} -> Same x x\n\n";

/// The same, however the function comes by what is around it: two of it are
/// one only for what is the same.
#[test]
fn a_local_recursion_is_not_one_at_two_captures() {
    let p = format!(
        "{NAT}{SAME}data T = A | B | C\n\nuse T.*\n\n\
         trait Num2 (a : Type) where\n  num : Nat2\n\ninstance ia : Num2 Int where\n  num = Z\n\ninstance ib : Num2 Int where\n  num = S Z\n\n"
    );
    let go = |zero: &str| format!("g : Nat2 -> Nat2; g Z = {zero}; g (S k) = g k");
    let shapes = [
        (format!("f : Nat2 -> Nat2 -> Nat2\nf n m = let {{ {} }} in g m\n", go("n")), "f Z m", "f (S Z) m"),
        (format!("f : Nat2 -> Nat2 -> Nat2\nf n m = let {{ q = S n; {} }} in g m\n", go("q")), "f Z m", "f (S Z) m"),
        (format!("f : Nat2 -> Nat2 -> Nat2\nf (S n) m = let {{ {} }} in g m\nf Z m = Z\n", go("n")), "f (S Z) m", "f (S (S Z)) m"),
        (format!("f : Nat2 -> Nat2 -> Nat2\nf (S n) m = Z\nf n m = let {{ {} }} in g m\n", go("case m of { Z -> n; S _ -> m }")), "f Z m", "f Z (S m)"),
        (format!("f : T -> Nat2 -> Nat2\nf t m = case t of\n  A -> Z\n  u -> (let {{ {} }} in g m)\n", go("(case u of { B -> S Z; w -> Z })")), "f B m", "f C m"),
        (format!("f : Num2 Int => Nat2 -> Nat2\nf m = let {{ {} }} in g m\n", go("num {Int}")), "f @{ia} m", "f @{ib} m"),
        // one of a group, and one inside another
        ("f : Nat2 -> Nat2 -> Nat2\nf n m = let { g : Nat2 -> Nat2; g Z = Z; g (S k) = h k; h : Nat2 -> Nat2; h Z = n; h (S k) = g k } in g m\n".into(), "f Z m", "f (S Z) m"),
        ("f : Nat2 -> Nat2 -> Nat2\nf n m = let { g : Nat2 -> Nat2; g Z = Z; g (S k) = (let { h : Nat2 -> Nat2; h Z = n; h (S j) = h j } in h k) } in g m\n".into(), "f Z m", "f (S Z) m"),
        // by another beside it
        ("f : Nat2 -> Nat2 -> Nat2\nf n m = let { h : Nat2 -> Nat2; h Z = n; h (S j) = h j; g : Nat2 -> Nat2; g Z = h Z; g (S k) = g k } in g m\n".into(), "f Z m", "f (S Z) m"),
        // in a trait's default, by the instance
        ("trait Tr (a : Type) where\n  base : a -> Nat2\n  f : a -> Nat2 -> Nat2\n  f x m = let { g : Nat2 -> Nat2; g Z = base x; g (S k) = g k } in g m\n\ninstance Tr T where\n  base _ = Z\n\ninstance Tr Nat2 where\n  base _ = S Z\n".into(), "f A m", "f Z m"),
    ];
    for (f, one, other) in shapes {
        let same = |a: &str, b: &str| errors(&format!("{p}{f}\ne : (m : Nat2) -> Same ({a}) ({b})\ne m = Same.Refl\n"));
        assert_eq!(same(one, one), Vec::<String>::new(), "{f}");
        let got = same(one, other);
        assert!(got.len() == 1 && got[0].starts_with("type mismatch: "), "{f}\n{got:#?}");
    }
}

/// What it does not go by makes it no other.
#[test]
fn a_local_recursion_is_one_whatever_else_is_around_it() {
    for f in [
        "f : Nat2 -> Nat2 -> Nat2\nf n m = let { g : Nat2 -> Nat2; g Z = Z; g (S k) = g k } in g m\n",
        "f : Nat2 -> Nat2 -> Nat2\nf n m = g m\n  where\n    q = S n\n    g : Nat2 -> Nat2\n    g Z = id Z\n    g (S k) = g k\n    id : {a : Type} -> a -> a\n    id x = x\n",
    ] {
        says(&format!("{NAT}{SAME}{f}\ne : (m : Nat2) -> Same (f Z m) (f (S Z) m)\ne m = Same.Refl\n"), &[]);
    }
}

/// A recursion is seen through what a local one is given of what is around
/// it, and is judged as it was.
#[test]
fn what_is_around_a_local_recursion_is_no_argument_of_it() {
    // (its own call in a type, and in what is left out)
    let call = "f : (n : Nat2) -> (m : Nat2) -> Same n n\nf n m = g m\n  where\n    g : Nat2 -> Same n n\n    g Z = Same.Refl\n    g (S k) = keep (g k)\n    keep : {p : Same n n} -> (q : Same n n) -> Same n n\n    keep q = q\n";
    let unsolved = errors(&format!("{NAT}{SAME}{call}"));
    assert!(unsolved.len() == 1 && !unsolved[0].contains("terminate"), "{unsolved:#?}");
    let told = call.replace("keep : {p : Same n n} -> (q : Same n n) -> Same n n\n    keep q = q", "keep : (q : [] Same n n) -> Same n n\n    keep q = at (Same.Refl {Same n n} {q}) q\n    at : {q : Same n n} -> Same q q -> Same n n -> Same n n\n    at _ q = q");
    says(&format!("{NAT}{SAME}{told}"), &[]);
}

/// In what is said of types, a local recursion is as it is written, without
/// what is around it; but where two differ in nothing else.
#[test]
fn a_local_recursion_is_shown_as_it_is_written() {
    let go = "let { g : Nat2 -> Nat2; g Z = n; g (S k) = g k } in g m";
    says(
        &format!("{NAT}{SAME}f : (n m : Nat2) -> Same ({go}) m\nf n m = Same.Refl\n"),
        &["type mismatch: expected Same Nat2 (g m) m, but this has type Same Nat2 (g m) (g m)"],
    );
    says(
        &format!("{NAT}{SAME}f : Nat2 -> Nat2 -> Nat2\nf n m = {go}\n\ne : (m : Nat2) -> Same (f Z m) (f (S Z) m)\ne m = Same.Refl\n"),
        &["type mismatch: expected Same Nat2 (g Z m) (g (S Z) m), but this has type Same Nat2 (g Z m) (g Z m)"],
    );
}

/// What is defined in an equation that is for two shapes of argument is
/// another definition in each; and what runs is what it was.
#[test]
fn an_equation_checked_twice_defines_two_things() {
    let p = format!("{NAT}int : Nat2 -> Int\nint Z = 0\nint (S n) = 1 + int n\n\n");
    let f = |call: &str| format!("{p}f : Nat2 -> Nat2 -> Int\nf (S a) Z = 1\nf a b = h b\n  where\n    h : Nat2 -> Int\n    h Z = int a\n    h (S k) = f a {call} + h k\n");
    let out = run(&format!("{}\n(f Z (S Z), f (S Z) (S (S Z)), f (S Z) Z)\n", f("k")));
    assert!(out.diagnostics.is_empty() && format!("{:?}", out.evaluation).contains("(0, 4, 1)"), "{:#?} {:?}", errors(&f("k")), out.evaluation);
    let got = errors(&f("(S k)"));
    assert!(got.len() == 2 && got[0].starts_with("h may not terminate") && got[1].starts_with("f may not terminate"), "{got:#?}");
}

/// A definition a function gives to a recursion inside it is around that
/// one, so that it calls it back is seen.
#[test]
fn a_definition_given_to_a_local_recursion_is_judged() {
    let ap = "ap : (Nat2 -> Void) -> Nat2 -> Void\nap k n = go n\n  where\n    go : Nat2 -> Void\n    go Z = k n\n    go (S m) = go m\n\n";
    for f in ["f : Nat2 -> Void\nf n = ap f n\n", "f : Nat2 -> Void\nf n = ap (\\m -> f m) n\n"] {
        let got = errors(&format!("{NAT}{ap}{f}"));
        assert!(got.len() == 1 && got[0].starts_with("f may not terminate"), "{got:#?}");
    }
}

/// One defined after a computation, whose value it goes by, is another each
/// time a handler runs what is after that again.
#[test]
fn a_recursion_after_a_computation_is_of_its_value() {
    let sigma = "data Sg : Nat2 -> Type where\n  Sg : {t : Nat2} -> (r : Nat2) -> Same r t -> Sg t\n\n\
                 effect Choose where\n  @many flip : () -> Nat2\n\n";
    let answers = "  return x -> (x, 0)\n  flip _ k -> case k Z of { (a, u) -> case k (S Z) of { (b, w) -> (a, 1) } }";
    let refused = "a type cannot depend on this: the type of this depends on n, whose definition has effects";
    for g in ["g : Nat2 -> Nat2; g Z = n; g (S m) = g m", "g : Nat2 -> Nat2; g Z = n; g (S m) = call m g m"] {
        let call = "call : {a b : Type} -> Nat2 -> (a -> b) -> a -> b\ncall Z f x = f x\ncall (S n) f x = call n f x\n\n";
        let runs = format!("handle (let n = flip () in let {{ {g} }} in Sg.Sg (g Z) Same.Refl) with\n{answers}\n");
        // where nothing is around that: in the program, and a definition
        for src in [format!("case ({runs}) of {{ (a, b) -> b }}\n"), format!("r = {runs}\ncase r of {{ (a, b) -> b }}\n"), format!("f : () -> Int\nf u = case ({runs}) of {{ (a, b) -> b }}\n")] {
            let got = errors(&format!("{NAT}{SAME}{sigma}{call}{src}"));
            assert_eq!(got.first().map(String::as_str), Some(refused), "{src}");
        }
    }
}
