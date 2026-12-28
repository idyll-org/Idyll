//! Data types, `case`, `if`, lists with `::`, and the comparison and
//! subtraction primitives that make recursion able to stop.

use idyllic_diagnostics::OutputStyle;
use idyllic::pipeline::{self, Evaluation, Options};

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

// ---------------------------------------------------------------------------
// Arithmetic and comparison
// ---------------------------------------------------------------------------

#[test]
fn subtraction_and_comparison() {
    assert_eq!(result("10 - 3 - 2"), "5 : Int");
    assert_eq!(result("2 + 3 * 4 - 1"), "13 : Int");
    assert_eq!(result("1 < 2"), "True : Bool");
    assert_eq!(result("2 + 2 == 4"), "True : Bool");
    assert_eq!(result("3 < 1 + 1"), "False : Bool");
}

#[test]
fn comparison_computes_in_types() {
    assert_eq!(
        run("\\(f : [0] Bool -> Type) (p : f True) -> (p : f (1 < 2))").body_type.as_deref(),
        Some("(f : [0] Bool -> Type) -> (p : f True) -> f True")
    );
}

// ---------------------------------------------------------------------------
// if and case
// ---------------------------------------------------------------------------

#[test]
fn if_is_a_case_on_bool() {
    assert_eq!(result("if 1 < 2 then 10 else 20"), "10 : Int");
    assert_eq!(result("case 2 < 1 of { True -> 10; False -> 20 }"), "20 : Int");
    rejects("if 1 then 2 else 3", &["type mismatch: expected Bool, but this has type Int"]);
}

#[test]
fn only_one_alternative_runs_so_usages_join() {
    // x is used once whichever way it goes
    assert_eq!(result("(\\(b : Bool) (x : Int) -> if b then x else x + 1) False 1"), "2 : Int");
    // used in one alternative only: 0..1, which a linear variable does not allow
    rejects(
        "@linear\n\n\\(b : Bool) (x : Int) -> if b then x else 0",
        &["usage mismatch: x has grade 1, but is used 0..1 times"],
    );
    assert_eq!(
        run("\\(b : Bool) (x : [0..1] Int) -> if b then x else 0").body_type.as_deref(),
        Some("(b : Bool) -> (x : [0..1] Int) -> Int")
    );
    // twice in one and once in the other: 1..2
    rejects(
        "@linear\n\n\\(b : Bool) (x : Int) -> if b then x + x else x",
        &["usage mismatch: x has grade 1, but is used 1..2 times"],
    );
}

// ---------------------------------------------------------------------------
// Data types
// ---------------------------------------------------------------------------

const MAYBE: &str = "data Maybe a = Nothing | Just a\n\nuse Maybe.*\n\n";

#[test]
fn a_declaration_introduces_a_type_and_its_constructors() {
    let out = run("data Maybe a = Nothing | Just a\n");
    assert!(out.diagnostics.is_empty(), "{:?}", diags(&out));
    let decls: Vec<String> = out.decls.iter().map(|(x, ty)| format!("{x} : {ty}")).collect();
    assert_eq!(
        decls,
        [
            "Maybe : (a : Type) -> Type",
            "Maybe.Nothing : {a : Type} -> Maybe a",
            "Maybe.Just : {a : Type} -> (_ : [1] a) -> Maybe a",
        ]
    );
}

#[test]
fn constructors_build_and_case_takes_apart() {
    assert_eq!(result(&format!("{MAYBE}Just 3")), "Just 3 : Maybe Int");
    assert_eq!(result(&format!("{MAYBE}Just (Just True)")), "Just (Just True) : Maybe (Maybe Bool)");
    assert_eq!(result(&format!("{MAYBE}case Just 3 of\n  Nothing -> 0\n  Just x -> x + 1\n")), "4 : Int");
}

#[test]
fn a_tuple_type_is_a_field_with_no_more_parentheses() {
    // `(Int, Bool)` is one atom, as `()` is, as in a type's argument
    let w = "@derive(Debug, PartialEq)\ndata W = W (Int, Bool) | V () Int | U (Int, (Bool, String))\n\nuse W.*\n\n";
    let out = run(w);
    assert!(out.diagnostics.is_empty(), "{:?}", diags(&out));
    let decls: Vec<String> = out.decls.iter().map(|(x, ty)| format!("{x} : {ty}")).collect();
    assert!(decls.contains(&"W.W : (_ : [1] (Int, Bool)) -> W".to_string()), "{decls:?}");
    assert!(decls.contains(&"W.V : (_ : [1] ()) -> (_ : [1] Int) -> W".to_string()), "{decls:?}");
    // built, taken apart, shown and compared
    assert_eq!(result(&format!("{w}W (1, True)")), "W (1, True) : W");
    let f = "f : W -> Int\nf (W (n, b)) = if b then n else 0\nf (V () m) = m\nf (U (n, (b, s))) = n\n\n";
    assert_eq!(result(&format!("{w}{f}f (W (2, True)) + f (V () 3) + f (U (4, (False, \"x\")))")), "9 : Int");
    assert_eq!(result(&format!("{w}debug (W (1, True))")), "\"W((1, True))\" : String");
    assert_eq!(result(&format!("{w}(W (1, True) == W (1, True), W (1, True) == W (1, False))")), "(True, False) : (Bool, Bool)");
    // the same, generic in what the tuple holds
    assert_eq!(result("data P a = P (a, List a)\n\nuse P.*\n\ncase P (1, 2 :: Nil) of\n  P (x, ys) -> x :: ys\n"), "1 :: 2 :: Nil : List Int");
    // and in a record's field, and a constructor's signature, which took
    // them already
    assert_eq!(result("record R = { p : (Int, Bool) }\n\nR.p (R { p = (1, True) })"), "(1, True) : (Int, Bool)");
    assert_eq!(result("data G where\n  G : (Int, Bool) -> G\n\ncase G.G (1, True) of\n  G.G (n, b) -> n\n"), "1 : Int");
}

#[test]
fn a_qualified_type_is_a_field_too() {
    // `M.Loc` is one atom, alone and inside a tuple's type
    let src = "module M where\n  data Loc = Loc Int\n\ndata T = C M.Loc | D (String, M.Loc) Int\n\nuse T.*\n\nf : T -> Int\nf (C (M.Loc.Loc n)) = n\nf (D (s, M.Loc.Loc n) m) = n + m\n\n";
    let out = run(src);
    assert!(out.diagnostics.is_empty(), "{:?}", diags(&out));
    assert_eq!(result(&format!("{src}f (C (M.Loc.Loc 2)) + f (D (\"x\", M.Loc.Loc 3) 4)")), "9 : Int");
}

#[test]
fn a_constructor_is_a_function_too() {
    assert_eq!(result(&format!("{MAYBE}(\\(f : Int -> Maybe Int) -> f 2) Just")), "Just 2 : Maybe Int");
}

#[test]
fn the_papers_from_maybe() {
    // the default may go unused, so it is affine
    let src = format!(
        "{MAYBE}fromMaybe : {{a : Type}} -> a [0..1] -> Maybe a -> a\nfromMaybe [d] m = case m of\n  Nothing -> d\n  Just x -> x\n\n"
    );
    assert_eq!(result(&format!("{src}fromMaybe [1] (Just 100)")), "100 : Int");
    assert_eq!(result(&format!("{src}fromMaybe [1] Nothing")), "1 : Int");
}

#[test]
fn fields_are_linear() {
    rejects(
        &format!("@linear\n\n{MAYBE}\\(m : Maybe Int) -> case m of {{ Nothing -> 0; Just x -> x + x }}"),
        &["usage mismatch: x has grade 1, but is used 2 times"],
    );
    // a field to be used otherwise is a box
    assert_eq!(
        result(&format!("{MAYBE}(\\(m : Maybe (Int [2])) -> case m of {{ Nothing -> 0; Just b -> let [x] = b in x + x }}) (Just [21])")),
        "42 : Int"
    );
}

#[test]
fn a_case_must_cover_the_type_and_nothing_else() {
    rejects(
        &format!("{MAYBE}\\(m : Maybe Int) -> case m of {{ Just x -> x }}"),
        &["the patterns do not cover every case: missing: Nothing"],
    );
    rejects(
        &format!("{MAYBE}\\(m : Maybe Int) -> case m of {{ Nothing -> 0; Just x -> x; Nothing -> 1 }}"),
        &["unreachable: the cases before this one cover everything it matches"],
    );
    rejects(
        &format!("{MAYBE}\\(m : Maybe Int) -> case m of {{ Nothing -> 0; Just -> 1 }}"),
        &["Just has 1 fields, not 0: one pattern for each field"],
    );
    rejects(
        &format!("{MAYBE}\\(m : Maybe Int) -> case m of {{ Nothing -> 0; Just x -> x; Nil -> 2 }}"),
        &["Nil is not a constructor of this type: what is being matched has type Maybe Int"],
    );
}

#[test]
fn types_can_take_several_parameters_and_be_recursive() {
    let src = "data Two a b = Two a b\nuse Two.*\ndata Tree a = Leaf | Node (Tree a) a (Tree a)\n\nuse Tree.*\n\n\
               size : {a : Type} -> Tree (a [0]) -> Int\n\
               size t = case t of\n  Leaf -> 0\n  Node l x r -> let [y] = x in size l + 1 + size r\n\n";
    assert_eq!(result(&format!("{src}Two 1 True")), "Two 1 True : Two Int Bool");
    assert_eq!(result(&format!("{src}size (Node (Node Leaf [1] Leaf) [2] Leaf)")), "2 : Int");
}

// ---------------------------------------------------------------------------
// Lists
// ---------------------------------------------------------------------------

#[test]
fn cons_is_an_infix_constructor_and_associates_to_the_right() {
    assert_eq!(result("1 :: 2 :: 3 :: Nil"), "1 :: 2 :: 3 :: Nil : List Int");
    assert_eq!(result("(1 :: Nil) :: Nil"), "(1 :: Nil) :: Nil : List (List Int)");
    // looser than arithmetic, tighter than comparison
    assert_eq!(result("1 + 1 :: Nil"), "2 :: Nil : List Int");
}

#[test]
fn recursion_over_lists_terminates() {
    let src = "sum : List Int -> Int\nsum xs = case xs of\n  Nil -> 0\n  y :: ys -> y + sum ys\n\n\
               upto : (n : [] Int) -> List Int ! Div\nupto n = if n == 0 then Nil else n :: upto (n - 1)\n\n";
    assert_eq!(result(&format!("{src}upto 4")), "4 :: 3 :: 2 :: 1 :: Nil : List Int");
    assert_eq!(result(&format!("{src}sum (upto 100)")), "5050 : Int");
}

#[test]
fn a_long_list_needs_no_stack() {
    // 20 000 nested calls, each waiting on the next: continuations are heap
    // blocks, so there is no stack to overflow
    let src = "upto : (n : [] Int) -> List Int ! Div\nupto n = if n == 0 then Nil else n :: upto (n - 1)\n\n\
               sum : List Int -> Int\nsum xs = case xs of\n  Nil -> 0\n  y :: ys -> y + sum ys\n\n\
               sum (upto 20000)\n";
    assert_eq!(result(src), "200010000 : Int");
}

#[test]
fn a_list_is_built_and_consumed_twice() {
    // a linear traversal, twice (what it does with memory is the runtime's)
    let src = "build : (n : [] Int) -> List Int -> List Int ! Div\nbuild n acc = if n == 0 then acc else build (n - 1) (n :: acc)\n\n\
               sum : List Int -> Int -> Int\nsum xs acc = case xs of\n  Nil -> acc\n  y :: ys -> sum ys (acc + y)\n\n\
               sum (build 1000 Nil) 0 + sum (build 1000 Nil) 0\n";
    let out = run(src);
    assert_eq!(out.evaluation, Some(Evaluation::Value("1001000".into())));
}

/// A constructor's field is linear in every module: what goes into a value
/// is used once by it. So a value given a precise grade can be put into
/// one, and what comes out of a value has the value's own grade.
#[test]
fn a_field_is_linear_in_any_module() {
    let nat = "data Nat = Z | S Nat\n\nuse Nat.*\n\n";
    // built from something used at most once: the field charges it once
    rejects(&format!("{nat}size : (xs : [0..1] Nat) -> Nat\nsize Z = Z\nsize (S n) = S (size n)\n"), &[]);
    // what comes out of a value used freely is used freely
    rejects("data Box = Box Int\n\nuse Box.*\n\ntwice : (b : Box) -> Int\ntwice (Box n) = n + n\n", &[]);
    // and what comes out of a linear value, once
    rejects(
        "data Box = Box Int\n\nuse Box.*\n\ntwice : (b : [1] Box) -> Int\ntwice (Box n) = n + n\n",
        &["usage mismatch: n has grade 1, but is used 2 times"],
    );
}

#[test]
fn a_data_type_may_mention_a_definition() {
    // a type alias, or a function that makes a type, in a field: the data
    // type is declared after what it mentions, and what uses it after that
    assert_eq!(
        result("Span : Type\nSpan = (Int, Int)\n\ndata T = T Span\n\nuse T.*\n\ncase T (1, 2) of\n  T p -> p\n"),
        "(1, 2) : (Int, Int)"
    );
    assert_eq!(
        result("F : Type -> Type\nF a = a\n\ndata T = T (F Int)\n\nuse T.*\n\nfirst : T -> Int\nfirst (T n) = n\n\nfirst (T 3) + 1\n"),
        "4 : Int"
    );
}

#[test]
fn a_constructor_named_as_a_type_hides_it() {
    // types and constructors share one namespace: `use J.*` brings `J.Int`
    // in as `Int`, the type no longer, even in J's own fields; bringing in
    // only the constructors that do not clash is what is wanted
    let src = "data J = N | Int Int\n\nuse J.*\n\n1\n";
    let out = run(src);
    assert_eq!(diags(&out), ["not in scope: Int: unbound here"]);
    assert!(out.diagnostics[0].help.iter().any(|h| h.contains("use T (A, B)")), "{:?}", out.diagnostics[0].help);
    assert_eq!(result("data J = N | Int Int\n\nuse J (N)\n\nf : J -> Int\nf N = 0\nf (J.Int n) = n\n\nf (J.Int 4)\n"), "4 : Int");
}

/// A field whose type is what a field before it says, as a dependent pair's
/// second: the value is made, matched and shown on Idyll's runtimes as the
/// reference interpreter shows it, whether the second field is a word or a
/// value whose type's index is the first field.
#[test]
fn a_field_whose_type_depends_on_another_is_made_matched_and_shown() {
    let decls = "data Nat = Z | S Nat\n\nuse Nat.*\n\n\
                 data Vec : Nat -> Type -> Type where\n  Nil : Vec Z a\n  Cons : a -> Vec n a -> Vec (S n) a\n\nuse Vec.*\n\n\
                 data Sigma : (a : Type) -> (a -> Type) -> Type where\n  Sigma : {a : Type} -> {b : a -> Type} -> (x : a) -> b x -> Sigma a b\n\nuse Sigma.*\n\n";
    assert_eq!(result(&format!("{decls}(Sigma Z 5 : Sigma Nat (\\k -> Int))\n")), "Sigma Z 5 : Sigma Nat (\\k -> Int)");
    assert_eq!(
        result(&format!("{decls}(Sigma (S Z) (Cons 5 Nil) : Sigma Nat (\\k -> Vec k Int))\n")),
        "Sigma (S Z) (Cons 5 Nil) : Sigma Nat (\\k -> Vec k Int)"
    );
    // and an array of such values, whose element's type the field says
    assert_eq!(
        result(&format!("{decls}(Sigma (S Z) #[Cons 5 Nil; Cons 6 Nil; ] : Sigma Nat (\\k -> Array (Vec k Int)))\n")),
        "Sigma (S Z) #[Cons 5 Nil; Cons 6 Nil] : Sigma Nat (\\k -> Array (Vec k Int))"
    );
    let second = "second : Sigma Nat (\\k -> Int) -> Int\nsecond (Sigma k n) = n + 1\n\n";
    assert_eq!(result(&format!("{decls}{second}second (Sigma (S Z) 41)\n")), "42 : Int");
}

/// A closure generic in a type holds a value as its caller does, a word or
/// not: what it captures, one in another, and one that resumes a handler.
#[test]
fn a_closure_generic_in_a_type_takes_what_the_type_is_of() {
    assert_eq!(result("((\\a x -> x) : (a : [0] Type) -> a -> a) Int 3\n"), "3 : Int");
    let both = "both : {b : Type} -> (y : [] b) -> (a : Type) -> a -> (a, b)\nboth y = \\a x -> (x, y)\n\n";
    assert_eq!(result(&format!("{both}both 2.5 Int 7\n")), "(7, 2.5) : (Int, Float)");
    let nested = "outer : (k : [] Int) -> (a : Type) -> a -> (b : Type) -> b -> (a, (b, Int))\nouter k = \\a x -> \\b y -> (x, (y, k))\n\n";
    assert_eq!(result(&format!("{nested}outer 9 Float 1.5 Bool False\n")), "(1.5, False, 9) : (Float, Bool, Int)");
    let run = "effect Ask where\n  ask : () -> Int\n\nrun : (u : ()) -> (a : Type) -> a -> (a, Int)\nrun u b y = ((handle ask () with\n  return n -> \\(a : Type) (x : a) -> (x, n)\n  ask _ k -> \\(a : Type) (x : a) -> k 5 a x) : (a : Type) -> a -> (a, Int)) b y\n\n";
    assert_eq!(result(&format!("{run}run () Float 0.5\n")), "(0.5, 5) : (Float, Int)");
    // (and one calling a recursive definition that uses what it is inside of)
    let times = "times : (k : [] Int) -> (a : Type) -> (x : [] a) -> List a\ntimes k =\n  let go : {b : Type} -> (n : Int) -> (x : [] b) -> List b\n      go n x = if n <= 0 then Nil else if k == 0 then Nil else x :: go (n - 1) x\n   in \\a x -> go 2 x\n\n";
    assert_eq!(result(&format!("{times}times 1 Float 0.5\n")), "0.5 :: 0.5 :: Nil : List Float");
}

/// A function generic in a type family, `b : a -> Type`, takes and gives
/// its values as whoever says what `b` is has them, words and pointers,
/// and so does one it is given.
#[test]
fn a_function_of_a_type_family_takes_and_gives_what_the_family_says() {
    let decls = "data Nat = Z | S Nat\n\nuse Nat.*\n\n\
                 data Sigma : (a : Type) -> (a -> Type) -> Type where\n  Sigma : {a : Type} -> {b : a -> Type} -> (x : a) -> b x -> Sigma a b\n\nuse Sigma.*\n\n\
                 first : {a : Type} -> {b : a -> Type} -> Sigma a b -> a\nfirst (Sigma x y) = x\n\n\
                 second : {a : Type} -> {b : a -> Type} -> (s : Sigma a b) -> b (first s)\nsecond (Sigma x y) = y\n\n\
                 onSecond : {a : Type} -> {b : a -> Type} -> {c : Type} -> (f : [0..1] ((x : a) -> b x -> c)) -> Sigma a b -> c\nonSecond f (Sigma x y) = f x y\n\n";
    assert_eq!(result(&format!("{decls}second (Sigma Z 5 : Sigma Nat (\\k -> Int)) + 1\n")), "6 : Int");
    assert_eq!(result(&format!("{decls}second (Sigma Z (1 :: Nil) : Sigma Nat (\\k -> List Int))\n")), "1 :: Nil : List Int");
    assert_eq!(result(&format!("{decls}onSecond (\\x n -> n + 1) (Sigma Z 5 : Sigma Nat (\\k -> Int))\n")), "6 : Int");
    // (a type that computes is known in each case, and its values are left)
    let pick = "Of : (b : Bool) -> Type\nOf True = Int\nOf False = String\n\npick : (b : Bool) -> Of b\npick True = 3\npick False = \"no\"\n\n";
    assert_eq!(result(&format!("{pick}(pick True + 1, pick False)\n")), "(4, \"no\") : (Int, String)");
    // Std's own, whose pairs of a length and a vector come as they did
    assert_eq!(
        result("use Std.Collections.Vec (Vec, fromListSome, toList)\nuse Std.Sigma (second)\n\ntoList (second (fromListSome #[1, 2, 3]))\n"),
        "1 :: 2 :: 3 :: Nil : List Int"
    );
}
