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

/// The definitions an error says may not end, and nothing else wrong.
fn unending(src: &str) -> Vec<String> {
    let name = |e: String| e.split(" may not terminate").next().filter(|n| n.len() < e.len()).unwrap_or(&e).to_string();
    let mut names: Vec<String> = errors(src).into_iter().map(name).collect();
    names.sort();
    names
}

/// Whether a recursion ends is judged on what a program computes, which is
/// more than what it comes to: what is thrown away is computed first.
#[test]
fn a_call_thrown_away_is_a_call() {
    let p = format!(
        "{NAT}data P a b = P a b\n\ndata B = B (Nat -> Nat)\n\nrecord R = {{ a : Int, b : Int }}\n\n\
         second : Int -> Int -> Int\nsecond a b = b\n\n\
         each : (Nat -> Int) -> Nat -> Int\neach h Z = 3\neach h (S m) = let u = h m in each h m\n\n\
         plus : Nat -> Nat -> Nat\nplus Z b = b\nplus (S a) b = plus a b\n\n\
         none : (Nat -> Nat) -> Nat -> Nat\nnone k Z = Z\nnone k (S m) = none k m\n\n"
    );
    let f = |ty: &str, body: &str| unending(&format!("{p}f : {ty}\nf {body}\n"));
    for (ty, body) in [
        ("Nat -> Int", "n = let u = f n in 3"),
        ("Nat -> Int", "n = (\\u -> 3) (f n)"),
        ("Nat -> Int", "n = case P (f n) 5 of { P a b -> b }"),
        ("Nat -> Int", "n = second (f n) 3"),
        ("Nat -> Int", "n = (R { a = f n, b = 4 }).b"),
        ("Nat -> Int", "n = case n of { Z -> 0; S m -> (let u = f n in 3) }"),
        ("Nat -> Int", "n = let { g = \\(m : Nat) -> (let u = f m in 3) } in g n"),
        // before the test that would stop it
        ("Int -> Int", "n = let u = f (n - 1) in if n <= 0 then 0 else u"),
        // a function made, and what it does when it is applied
        ("Nat -> Nat -> Int", "n = let u = f n in \\m -> 3"),
        ("Nat -> Nat -> Int", "n m = (let u = f n m in \\(x : Int) -> 3) 4"),
        ("Nat -> B", "n = case n of { Z -> B.B (\\x -> x); S k -> B.B (\\x -> let u = (case f n of { B.B c -> c x }) in Z) }"),
        // what something else is given
        ("Nat -> Int", "n = each (\\m -> f n) (S Z)"),
        ("Nat -> Int", "n = each f (S n)"),
        ("Nat -> Nat", "n = none (plus (f n)) n"),
    ] {
        assert_eq!(f(ty, body), ["f"], "{body}");
    }
    for (ty, body) in [
        ("Nat -> Int", "n = let { g = \\(m : Nat) -> f m } in 3"),
        ("Nat -> Int", "n = case n of { Z -> 0; S m -> (let u = f m in 3) }"),
        ("Int -> Int", "n = if n <= 0 then 0 else (let u = f (n - 1) in 3)"),
        ("Nat -> Int", "n = case n of { Z -> 0; S m -> each (\\k -> 1 + f m) (S Z) + each f m }"),
        ("Nat -> Nat", "n = case n of { Z -> Z; S m -> none (plus (f m)) m }"),
    ] {
        assert_eq!(f(ty, body), Vec::<String>::new(), "{body}");
    }
    // a local definition given back, with what it is given then
    let local = |call: &str| format!("f : Nat -> Nat -> Int\nf n = g\n  where\n    g : Nat -> Int\n    g Z = 0\n    g (S m) = {call}\n");
    assert_eq!(unending(&format!("{p}{}", local("f n m"))), Vec::<String>::new());
    assert_eq!(unending(&format!("{p}{}", local("f n (S m)"))), ["f", "g"]);
}

/// A definition that passes itself to another is judged by what that does
/// with it.
#[test]
fn what_is_given_the_definition_is_looked_at() {
    let p = "data Rose = Rose Int (List Rose)\n\nmap : {a b : Type} -> (a -> b) -> List a -> List b\nmap f Nil = Nil\nmap f (x :: xs) = f x :: map f xs\n\n\
             sum : List Int -> Int\nsum Nil = 0\nsum (x :: xs) = x + sum xs\n\n";
    let size = |of: &str| format!("{p}size : Rose -> Int\nsize (Rose.Rose n kids) = 1 + sum (map {of})\n");
    assert_eq!(unending(&size("size kids")), Vec::<String>::new());
    assert_eq!(unending(&size("(\\k -> 2 * size k) kids")), Vec::<String>::new());
    assert_eq!(unending(&size("size (Rose.Rose n kids :: Nil)")), ["size"]);
    assert_eq!(unending(&size("(\\k -> size (Rose.Rose n kids)) kids")), ["size"]);
}

/// What has a recursion inside is looked into: what it is given is there.
#[test]
fn what_is_given_the_definition_may_pass_it_inside() {
    let p = format!(
        "{NAT}data Rose = Rose Int (List Rose)\n\nsum : List Int -> Int\nsum Nil = 0\nsum (x :: xs) = x + sum xs\n\n\
         map : {{a b : Type}} -> (a -> b) -> List a -> List b\nmap f xs =\n  let g = \\x -> f x\n      go : List a -> List b\n      go Nil = Nil\n      go (x :: xs) = g x :: go xs\n  in go xs\n\n\
         call : {{a : Type}} -> (Nat -> a) -> Nat -> a\ncall k n = go n\n  where\n    go : Nat -> a\n    go Z = k n\n    go (S m) = go m\n\n"
    );
    let of = |src: &str| unending(&format!("{p}{src}"));
    assert_eq!(of("f : Nat -> Void\nf n = call f n\n\nbad : Void\nbad = f Z\n"), ["f"]);
    assert_eq!(of("f : Nat -> Nat\nf Z = Z\nf (S n) = call f n\n"), Vec::<String>::new());
    assert_eq!(of("trait M (a : Type) where\n  m : Nat -> a\n\ninstance M Void where\n  m n = call m n\n"), ["instance M Void"]);
    assert_eq!(of("size : Rose -> Int\nsize (Rose.Rose n kids) = 1 + sum (map size kids)\n"), Vec::<String>::new());
    assert_eq!(of("size : Rose -> Int\nsize (Rose.Rose n kids) = 1 + sum (map size (Rose.Rose n kids :: Nil))\n"), ["size"]);
}

/// An instance is a recursive definition as any is: what it says of `Void`, it
/// has to come to.
#[test]
fn an_instance_is_judged_as_any_recursion() {
    let magic = "data Void\n\ntrait Magic (a : Type) where\n  magic : Int -> a\n\n";
    let void = format!("{magic}instance Magic Void where\n  magic n = magic n\n");
    assert_eq!(
        errors(&format!("{void}\nbad : Void\nbad = magic 0\n")),
        ["instance Magic Void may not terminate: a method of it calls itself, and no argument gets smaller on every round"]
    );
    says(&format!("{magic}@terminating\ninstance Magic Void where\n  magic n = magic n\n"), &[]);
    assert_eq!(unending(&format!("{magic}f : Int -> Void\nf n = magic @{{mv}} n\n\ninstance mv : Magic Void where\n  magic n = f n\n")), ["f", "mv"]);
    // what there is nothing wrong with
    let show = "trait Show a where\n  show : a -> String\n\ninstance Show Int where\n  show n = \"i\"\n\n\
                instance Show a => Show (List a) where\n  show Nil = \"\"\n  show (x :: xs) = show x ++ show xs\n\n";
    let tree = "data Tree a = Leaf | Node (Tree a) a (Tree a)\n\ninstance Show a => Show (Tree a) where\n  show Tree.Leaf = \"\"\n  show (Tree.Node l x r) = show l ++ show x ++ show r\n\n";
    let rose = |kids: &str| format!("data Rose a = Rose a (List (Rose a))\n\ninstance Show a => Show (Rose a) where\n  show (Rose.Rose x kids) = show x ++ show {kids}\n\n");
    says(&format!("{show}{tree}{}show (Rose.Rose 1 (Rose.Rose 2 Nil :: Nil))\n", rose("kids")), &[]);
    assert_eq!(unending(&format!("{show}{}", rose("(Rose.Rose x kids :: Nil)"))), ["instance Show (Rose a)"]);
    let two = "trait Two a where\n  one : a -> Int\n  two : a -> Int\n  one x = two x\n  two x = one x\n\n";
    says(&format!("{two}instance Two Int where\n  one x = 1\n\ninstance Two Bool where\n  two x = 2\n"), &[]);
    assert_eq!(unending(&format!("{two}instance Two Int where\n")), ["instance Two Int"]);
    // and what says so, in the trait
    let run = "trait Run a where\n  run : a -> Int ! Div\n\n";
    says(&format!("{run}instance Run Int where\n  run n = run n\n"), &[]);
    says(&format!("{NAT}{run}loop : Nat -> Int ! Div\nloop n = run {{Nat}} @{{rn}} n\n\ninstance rn : Run Nat where\n  run n = loop n\n"), &[]);
    // a method of its own inside it
    let inside = |call: &str| format!("{NAT}trait M a where\n  m : a -> Nat -> Int\n\ninstance M Int where\n  m x n = go n\n    where\n      go : Nat -> Int\n      go Z = x\n      go (S k) = 1 + m x {call}\n");
    says(&inside("k"), &[]);
    assert_eq!(unending(&inside("n")), ["go", "instance M Int"]);
}

/// What an instance is made of is made before it is, so none of that uses it:
/// on master each of these was accepted, and crashed.
#[test]
fn an_instance_is_not_used_in_making_it() {
    let p = "trait K a where\n  lo : Int\n  up : Int -> Int\n\n";
    let said = "instance K Int may not terminate: a method of it that is no function uses the instance, which is not made before that is";
    let with = |lo: &str, up: &str| format!("{p}instance K Int where\n  lo = {lo}\n  up {up}\n");
    says(&with("up {Int} 3", "x = x + 1"), &[said]);
    says("trait K a where\n  f : Int -> Int\n  g : Int -> Int\n\ninstance K Int where\n  f = g {Int}\n  g x = x\n", &[said]);
    says(&with("3", "x = x + lo {Int}"), &[]);
    let pair = "trait M a where\n  m0 : a\n  m1 : a\n\ninstance M Int where\n  m0 = 1\n  m1 = 2\n\n";
    says(&format!("{pair}instance M a => M b => M (a, b) where\n  m0 = (m0, m0)\n  m1 = (m1, m1)\n"), &[]);
    assert_eq!(unending(&format!("{pair}instance M a => M b => M (a, b) where\n  m0 = (m0, m0)\n  m1 = m0\n")), ["instance M (a, b)"]);
}

/// Two effects at a type that waits on a variable are the same only where the
/// type is, whatever the variable; and finding that out takes no time.
#[test]
fn an_effect_at_a_type_that_waits_is_no_other() {
    let ask = |ty: &str| format!("() -> Int ! Ask ({ty})");
    let f = |from: &str, to: &str| format!("data Void\n\neffect Ask (a : Type) where\n  ask : () -> a\n\nf : (b : Bool) -> (c d : Type) -> ({}) -> ({})\nf b c d g = g\n", ask(from), ask(to));
    let one = "case b of { True -> Void; False -> Int }";
    let same = |from: &str, to: &str| errors(&f(from, to)).is_empty();
    assert!(same(one, one));
    assert!(same("if b then c else Int", "if b then c else Int"));
    assert!(!same(one, "case b of { True -> Int; False -> Void }"));
    assert!(!same("if b then c else Int", "if b then d else Int"));
    // (what it took all the time there is to write down)
    says(
        "t : Int -> Int ! Console\nt n = n\n\nap : (a -> b ! e) -> a -> b ! e\nap f x = f x\n\ng : Int -> Int\ng x = x\n\n\
         f : Bool -> Int ! Console\nf b = g (case (case b of { True -> 1; False -> 1 }) of p -> ap t p)\n",
        &[],
    );
}

/// What is defined in an equation that is for two shapes of argument is
/// another definition in each: with one name for both, the second's arguments
/// were the first's, and the program was not run, or stopped the compiler.
#[test]
fn an_equation_checked_twice_defines_two_things() {
    let p = format!("{NAT}int : Nat -> Int\nint Z = 0\nint (S n) = 1 + int n\n\n");
    let f = |call: &str| format!("{p}f : Nat -> Nat -> Int\nf (S a) Z = 1\nf a b = h b\n  where\n    h : Nat -> Int\n    h Z = int a\n    h (S k) = f a {call} + h k\n");
    let out = pipeline::run(&format!("{}\n(f Z (S Z), f (S Z) (S (S Z)), f (S Z) Z)\n", f("k")), &Options { debug: false, style: OutputStyle::PLAIN, live: false });
    assert!(out.diagnostics.is_empty() && format!("{:?}", out.evaluation).contains("(0, 4, 1)"), "{:?}", out.evaluation);
    assert_eq!(unending(&f("(S k)")), ["f", "h"]);
}

/// The same, however the function comes by what is around it: two of it are
/// one only for what is the same.
#[test]
fn a_local_recursion_is_not_one_at_two_captures() {
    let p = format!(
        "{NAT}data T = A | B | C\n\nuse T.*\n\ndata Same : {{a : Type}} -> a -> a -> Type where\n  Refl : {{a : Type}} -> {{x : a}} -> Same x x\n\n\
         trait Num (a : Type) where\n  num : Nat\n\ninstance ia : Num Int where\n  num = Z\n\ninstance ib : Num Int where\n  num = S Z\n\n"
    );
    let go = |zero: &str| format!("g : Nat -> Nat; g Z = {zero}; g (S k) = g k");
    let shapes = [
        (format!("f : Nat -> Nat -> Nat\nf n m = let {{ {} }} in g m\n", go("n")), "f Z m", "f (S Z) m"),
        (format!("f : Nat -> Nat -> Nat\nf n m = let {{ q = S n; {} }} in g m\n", go("q")), "f Z m", "f (S Z) m"),
        (format!("f : Nat -> Nat -> Nat\nf (S n) m = let {{ {} }} in g m\nf Z m = Z\n", go("n")), "f (S Z) m", "f (S (S Z)) m"),
        (format!("f : T -> Nat -> Nat\nf t m = case t of\n  A -> Z\n  u -> (let {{ {} }} in g m)\n", go("(case u of { B -> S Z; w -> Z })")), "f B m", "f C m"),
        (format!("f : Num Int => Nat -> Nat\nf m = let {{ {} }} in g m\n", go("num {Int}")), "f @{ia} m", "f @{ib} m"),
        ("f : Nat -> Nat -> Nat\nf n m = let { g : Nat -> Nat; g Z = Z; g (S k) = h k; h : Nat -> Nat; h Z = n; h (S k) = g k } in g m\n".into(), "f Z m", "f (S Z) m"),
        ("f : Nat -> Nat -> Nat\nf n m = let { g : Nat -> Nat; g Z = Z; g (S k) = (let { h : Nat -> Nat; h Z = n; h (S j) = h j } in h k) } in g m\n".into(), "f Z m", "f (S Z) m"),
    ];
    for (f, one, other) in shapes {
        let same = |a: &str, b: &str| errors(&format!("{p}{f}\ne : (m : Nat) -> Same ({a}) ({b})\ne m = Same.Refl\n"));
        assert_eq!(same(one, one), Vec::<String>::new(), "{f}");
        let got = same(one, other);
        assert!(got.len() == 1 && got[0].starts_with("type mismatch: "), "{f}\n{got:#?}");
    }
}
