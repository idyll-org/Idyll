//! Dependent pattern matching (phase 1 of the roadmap): definitions by
//! equations, nested and literal patterns, guards, indexed families,
//! refinement, coverage, and recursion that terminates and so computes in
//! types.

use idyllic::pipeline::{self, Evaluation, Options};
use idyllic_diagnostics::OutputStyle;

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

fn accepts(src: &str) {
    let out = run(src);
    assert!(out.diagnostics.is_empty(), "{src}\nunexpected diagnostics: {:#?}", diags(&out));
}

fn rejects(src: &str, expected: &[&str]) {
    assert_eq!(diags(&run(src)), expected, "{src}");
}

const NAT: &str = "data Nat = Z | S Nat\n\nuse Nat.*\n\n";

const PLUS: &str = "(+) : Nat -> Nat -> Nat\nZ + m = m\nS n + m = S (n + m)\n\n";

const VEC: &str = "data Vec : Nat -> Type -> Type where\n  Nil : Vec Z a\n  Cons : a -> Vec n a -> Vec (S n) a\n\nuse Vec.*\n\n";

// ---------------------------------------------------------------------------
// What phase 1 was for
// ---------------------------------------------------------------------------

#[test]
fn append_adds_the_lengths_with_a_plus_of_its_own() {
    let src = format!(
        "{NAT}{PLUS}{VEC}\
         append : Vec n a -> Vec m a -> Vec (n + m) a\n\
         append Nil ys = ys\n\
         append (Cons x xs) ys = Cons x (append xs ys)\n\n\
         append (Cons 1 Nil) (Cons 2 (Cons 3 Nil))\n"
    );
    let out = run(&src);
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    assert_eq!(out.body_type.as_deref(), Some("Vec (S (S (S Z))) Int"));
}

#[test]
fn head_needs_no_case_for_the_empty_vector() {
    let src = format!(
        "{NAT}{VEC}\
         head : (v : [0..1] Vec (S n) a) -> a\n\
         head (Cons x xs) = x\n\n\
         head (Cons 7 Nil)\n"
    );
    assert_eq!(result(&src), "7 : Int");
}

#[test]
fn eulers_fifth_problem_runs() {
    // the module of the Euler example's package, as a lone program: its
    // `answer` the program's value
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/Euler/src/P5.idl")).unwrap();
    assert_eq!(result(&format!("{src}\nanswer\n")), "232792560 : Int");
}

// ---------------------------------------------------------------------------
// Everyday matching
// ---------------------------------------------------------------------------

#[test]
fn several_equations_with_literal_patterns() {
    let src = "fact : (n : [] Int) -> Int ! Div\nfact 0 = 1\nfact n = n * fact (n - 1)\n\nfact 5\n";
    assert_eq!(result(src), "120 : Int");
}

#[test]
fn guards_fall_through_to_the_next_one() {
    let src = "classify : (n : [] Int) -> Int\n\
               classify n\n  | n < 0 = 0\n  | n == 0 = 1\n  | otherwise = 2\n\n\
               classify 0 + classify 5 * 10 + classify (0 - 3) * 100\n";
    assert_eq!(result(src), "21 : Int");
}

#[test]
fn a_guard_that_fails_falls_through_to_the_next_equation() {
    let src = "f : (n : [] Int) -> Int\nf n | n < 10 = 1\nf n = 2\n\nf 3 + f 30 * 10\n";
    assert_eq!(result(src), "21 : Int");
}

#[test]
fn nested_wildcard_and_cons_patterns() {
    let src = "second : (xs : [] List Int) -> Int\n\
               second (_ :: y :: _) = y\n\
               second _ = 0\n\n\
               second (1 :: 2 :: 3 :: Nil) + second (1 :: Nil)\n";
    assert_eq!(result(src), "2 : Int");
}

#[test]
fn as_patterns_name_the_whole() {
    let src = format!(
        "{NAT}{VEC}\
         dup : (xs : [] Vec (S n) a) -> Vec (S (S n)) a\n\
         dup all@(Cons x rest) = Cons x all\n\n\
         dup (Cons 1 Nil)\n"
    );
    let out = run(&src);
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    assert_eq!(out.body_type.as_deref(), Some("Vec (S (S Z)) Int"));
}

#[test]
fn a_case_takes_patterns_too() {
    let src = "f : (xs : [] List Int) -> Int\n\
               f xs = case xs of\n  Nil -> 0\n  x :: Nil | x < 0 -> 1\n  x :: _ -> 2\n\n\
               f Nil + f (0 - 1 :: Nil) * 10 + f (5 :: 6 :: Nil) * 100\n";
    assert_eq!(result(src), "210 : Int");
}

#[test]
fn a_lambda_can_ignore_its_argument() {
    assert_eq!(result("(\\(_ : [0] Int) -> 1) 2"), "1 : Int");
}

#[test]
fn division_and_remainder() {
    assert_eq!(result("17 / 5 * 10 + 17 % 5"), "32 : Int");
    let out = run("1 / 0");
    assert!(out.diagnostics.is_empty());
    assert_eq!(out.evaluation, Some(Evaluation::Stopped("division by zero".into())));
}

#[test]
fn an_operator_can_be_defined_by_equations() {
    let src = format!("{NAT}{PLUS}S Z + S (S Z)\n");
    assert_eq!(result(&src), "S (S (S Z)) : Nat");
}

#[test]
fn a_program_may_shadow_the_prelude() {
    let src = format!("{NAT}{VEC}Nil\n");
    let out = run(&src);
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    assert_eq!(out.body_type.as_deref(), Some("{a : Type} -> Vec Z a"));
}

// ---------------------------------------------------------------------------
// Coverage
// ---------------------------------------------------------------------------

#[test]
fn a_missing_case_is_reported_as_a_pattern() {
    rejects(
        &format!("{NAT}pred : Nat -> Nat\npred (S n) = n\n"),
        &["the patterns do not cover every case: missing: Z"],
    );
    rejects(
        "data C = R | G | B\n\nuse C.*\n\nboth : C -> C -> Int\nboth R R = 1\nboth R _ = 2\nboth G B = 3\n",
        &["the patterns do not cover every case: missing: G R, G G, B _"],
    );
    // a guard can fail, so it does not cover its case
    rejects(
        "f : (n : [] Int) -> Int\nf n | n < 0 = 1\n",
        &["the patterns do not cover every case: missing: _"],
    );
}

#[test]
fn an_equation_nothing_reaches_is_reported() {
    rejects(
        &format!("{NAT}f : (n : [0..1] Nat) -> Int\nf _ = 1\nf Z = 2\n"),
        &["unreachable: the cases before this one cover everything it matches"],
    );
}

#[test]
fn equations_agree_on_how_many_arguments() {
    rejects(
        &format!("{NAT}f : (n : [0..1] Nat) -> Int\nf Z = 1\nf n m = 2\n"),
        &["equations with different numbers of arguments: this one has 2, but the first has 1"],
    );
    rejects("f : Int -> Int\nf 1 2 = 3\n", &["too many patterns: what is left to match has type Int, which is not a function"]);
}

/// Every literal is a pattern: a string, a character, a float, a sized
/// integer, `()`, in an equation or a `case`.
#[test]
fn every_literal_is_a_pattern() {
    let src = "op : String -> Int\nop \"+\" = 1\nop \"-\" = 2\nop \"\" = 3\nop _ = 0\n\n\
               letter : Char -> Int\nletter 'a' = 1\nletter 'é' = 2\nletter _ = 0\n\n\
               half : Float -> Int\nhalf 0.5 = 1\nhalf _ = 0\n\n\
               half32 : Float32 -> Int\nhalf32 0.5 = 1\nhalf32 _ = 0\n\n\
               small : Int8 -> Int\nsmall 5 = 1\nsmall _ = 0\n\n\
               unit : () -> Int\nunit () = 1\n\n\
               word : (s : String) -> Int\nword s = case s of\n  \"rock\" -> 1\n  \"paper\" -> 2\n  _ -> 0\n\n\
               op \"-\" + op \"+\" * 10 + op \"\" * 100 + op \"x\" * 1000 + letter 'é' * 10000 + letter 'a' * 100000 \
               + letter 'z' + half 0.5 * 1000000 + half 1.0 + half32 0.5 * 10000000 + small 5 * 100000000 + small 6 \
               + unit () * 1000000000 + word \"paper\" * 10000000000 + word \"scissors\"\n";
    assert_eq!(result(src), "21111120312 : Int");
}

/// A string is one of infinitely many: the strings matched never cover
/// every case, and an equation after a string it matches is unreachable.
#[test]
fn strings_matched_need_a_case_for_the_rest() {
    rejects("f : String -> Int\nf \"a\" = 1\nf \"b\" = 2\n", &["the patterns do not cover every case: missing: _"]);
    rejects(
        "f : String -> Int\nf \"a\" = 1\nf \"a\" = 2\nf _ = 3\n",
        &["unreachable: the cases before this one cover everything it matches"],
    );
}

// ---------------------------------------------------------------------------
// Dependent matching
// ---------------------------------------------------------------------------

const EQ: &str = "data Eq : Nat -> Nat -> Type where\n  Refl : Eq x x\n\nuse Eq.*\n\n";

#[test]
fn matching_refl_teaches_the_types_an_equation() {
    accepts(&format!(
        "{NAT}{PLUS}{EQ}\
         sym : Eq x y -> Eq y x\nsym Refl = Refl\n\n\
         cong : Eq x y -> Eq (S x) (S y)\ncong Refl = Refl\n\n\
         plusZero : (n : Nat) -> Eq (n + Z) n\n\
         plusZero Z = Refl\n\
         plusZero (S k) = cong (plusZero k)\n"
    ));
}

#[test]
fn impossible_cases_can_be_left_out_or_said_so() {
    let fin = "data Fin : Nat -> Type where\n  FZ : Fin (S n)\n  FS : Fin n -> Fin (S n)\n\nuse Fin.*\n\n";
    accepts(&format!("{NAT}{fin}noFin : Fin Z -> Int\nnoFin x impossible\n"));
    accepts("data Void\n\nuse Void.*\n\nabsurd : Void -> Int\nabsurd v impossible\n");
    rejects(
        &format!("{NAT}f : Nat -> Int\nf n impossible\n"),
        &["not impossible: some values match these patterns"],
    );
}

/// A case no equation covers is not missing if one of its arguments has a
/// type none of whose constructors it can be: `LTE (S m) Z` has none, so
/// `minus` needs no equation for `Z (S m) _`, as Agda finds too.
#[test]
fn a_case_whose_later_argument_has_no_constructor_is_not_missing() {
    let lte = "data LTE : Nat -> Nat -> Type where\n  LTEZero : LTE Z n\n  LTESucc : LTE n m -> LTE (S n) (S m)\n\nuse LTE.*\n\n";
    let minus = "minus : (n m : Nat) -> LTE m n -> Nat\nminus n Z LTEZero = n\nminus (S n) (S m) (LTESucc q) = minus n m q\n\n";
    assert_eq!(result(&format!("{NAT}{lte}{minus}minus (S (S Z)) (S Z) (LTESucc LTEZero)\n")), "S Z : Nat");
    // (one a constructor of the later argument could still be is missing)
    rejects(
        &format!("{NAT}{lte}f : (n m : Nat) -> LTE m n -> Nat\nf n Z LTEZero = n\n"),
        &["the patterns do not cover every case: missing: _ (S _) _"],
    );
}

/// A case the checker finds cannot happen uses nothing: an argument the
/// others use once is not one it has to use.
#[test]
fn a_case_that_cannot_happen_is_not_held_to_a_grade() {
    let lte = "data LTE : Nat -> Nat -> Type where\n  LTEZero : LTE Z n\n  LTESucc : LTE n m -> LTE (S n) (S m)\n\nuse LTE.*\n\n";
    let keep = "keep : (n m : Nat) -> (x : [1] Int) -> (p : [1] LTE m n) -> (Int, LTE m n)\nkeep n Z x LTEZero = (x, LTEZero)\nkeep (S n) (S m) x (LTESucc q) = (x, LTESucc q)\n";
    accepts(&format!("{NAT}{lte}{keep}"));
}

/// An equation no value matches, with none before it to cover it, is said
/// to be impossible, not unreachable; one before it that covers it still
/// makes it unreachable.
#[test]
fn an_equation_no_value_matches_is_impossible() {
    let eq = "data Eq : {a : Type} -> a -> a -> Type where\n  Refl : {a : Type} -> {x : a} -> Eq x x\n\nuse Eq.*\n\ndata Void\n\n";
    rejects(
        &format!("{NAT}{eq}zeroNotSucc : Eq Z (S n) -> Void\nzeroNotSucc Refl = zeroNotSucc Refl\n"),
        &["impossible case: no value matches these patterns, so this case cannot happen"],
    );
    accepts(&format!("{NAT}{eq}zeroNotSucc : Eq Z (S n) -> Void\nzeroNotSucc Refl impossible\n"));
    // one after others, none of which takes anything it would: what it is
    // given `n` as, `S n`, leaves its second argument nothing to be
    let lte = "data LTE : Nat -> Nat -> Type where\n  LTEZero : LTE Z n\n  LTESucc : LTE n m -> LTE (S n) (S m)\n\nuse LTE.*\n\n";
    rejects(
        &format!("{NAT}{lte}f : (n : Nat) -> LTE n Z -> Int\nf Z _ = 1\nf (S n) (LTESucc q) = 2\n"),
        &["impossible case: no value matches these patterns, so this case cannot happen"],
    );
    rejects(
        &format!("{NAT}f : (n : [0..1] Nat) -> Int\nf _ = 1\nf Z = 2\n"),
        &["unreachable: the cases before this one cover everything it matches"],
    );
}

#[test]
fn a_dot_pattern_is_what_matching_worked_out() {
    let same = "same : (n : [] Nat) -> (m : [0] Nat) -> (p : [0..1] Eq n m) -> Nat\n";
    accepts(&format!("{NAT}{EQ}{same}same n .n Refl = n\n"));
    rejects(
        &format!("{NAT}{EQ}{same}same n .Z Refl = n\n"),
        &["dot pattern does not match: matching has worked out that this is n, not Z"],
    );
}

#[test]
fn a_case_on_a_variable_refines_the_goal() {
    accepts(&format!(
        "{NAT}{VEC}tail : (xs : [0..1] Vec (S n) a) -> Vec n a\ntail xs = case xs of\n  Cons y ys -> ys\n"
    ));
}

#[test]
fn matching_cannot_decide_what_does_not_compute() {
    let src = format!(
        "{NAT}{VEC}\
         f : Nat -> Nat\nf n = f n\n\n\
         g : Vec (f Z) Int -> Int\ng Nil = 0\ng (Cons x xs) = 1\n"
    );
    let out = run(&src);
    assert!(diags(&out).iter().any(|d| d.starts_with("cannot tell whether this pattern applies")), "{:#?}", diags(&out));
}

#[test]
fn fields_have_the_grade_of_what_they_came_out_of() {
    rejects(
        &format!("@linear\n\n{NAT}isZero : Nat -> Bool\nisZero Z = True\nisZero (S n) = False\n"),
        &["usage mismatch: n has grade 1, but is used never"],
    );
    accepts(&format!("{NAT}isZero : (m : [0..1] Nat) -> Bool\nisZero Z = True\nisZero (S n) = False\n"));
    // and an erased value cannot be looked at
    rejects(
        &format!("{NAT}f : (m : [0] Nat) -> Int\nf Z = 0\nf (S n) = 1\n"),
        &["usage mismatch: m has grade 0, but is used once"],
    );
}

// ---------------------------------------------------------------------------
// Indexed families
// ---------------------------------------------------------------------------

#[test]
fn a_constructor_builds_its_own_type() {
    rejects(
        &format!("{NAT}data T : Nat -> Type where\n  C : Nat -> Nat\n"),
        &["C does not build a T: a constructor's type ends in T, applied to its parameters and then its indices"],
    );
    rejects(
        &format!("{NAT}data T (a : Type) : Nat -> Type where\n  C : T Int Z\n"),
        &["C does not build a T: a constructor's type ends in T, applied to its parameters and then its indices"],
    );
}

#[test]
fn a_kind_ends_in_type() {
    rejects(
        &format!("{NAT}data T : Nat -> Nat where\n"),
        &["a data type's kind ends in Type: this is Nat"],
    );
}

#[test]
fn indices_need_constructor_types() {
    rejects(
        &format!("{NAT}data T : Nat -> Type = C\n"),
        &["T has indices, so its constructors need types: declare them with where, as in  C : .. -> T i"],
    );
}

#[test]
fn only_a_forced_argument_may_be_large() {
    // `a` is one of `Vec`'s indices, so the type says what it is
    accepts(&format!("{NAT}{VEC}"));
    // but a type hidden inside a value is a set of all sets
    rejects(
        "data Box : Type where\n  Box : {a : Type} -> a -> Box\n",
        &["field too large for its data type: this field's type lives in Type 1, but Box lives in Type"],
    );
}

// ---------------------------------------------------------------------------
// Termination
// ---------------------------------------------------------------------------

#[test]
fn recursion_that_terminates_computes_in_types() {
    let even = "even : (n : [0..1] Nat) -> Bool\neven Z = True\neven (S n) = odd n\n\n\
                odd : (n : [0..1] Nat) -> Bool\nodd Z = False\nodd (S n) = even n\n\n";
    let beq = "data BEq : Bool -> Bool -> Type where\n  BRefl : BEq x x\n\nuse BEq.*\n\n";
    accepts(&format!("{NAT}{even}{beq}t : BEq (even (S (S Z))) True\nt = BRefl\n"));
    // Ackermann's function is not structural in any one argument
    let ack = "ack : (m : [] Nat) -> (n : [] Nat) -> Nat\n\
               ack Z n = S n\n\
               ack (S m) Z = ack m (S Z)\n\
               ack (S m) (S n) = ack m (ack (S m) n)\n\n";
    accepts(&format!("{NAT}{EQ}{ack}t : Eq (ack (S Z) (S Z)) (S (S (S Z)))\nt = Refl\n"));
}

#[test]
fn recursion_that_may_not_terminate_has_to_say_so_and_stays_out_of_types() {
    rejects(
        &format!("{NAT}loop : Nat -> Nat\nloop n = loop n\n"),
        &["loop may not terminate: no argument gets smaller on every round of its recursion, so it has the effect Div"],
    );
    let src = format!("{NAT}{EQ}loop : Nat -> Nat ! Div\nloop n = loop n\n\nt : Eq (loop Z) Z\nt = Refl\n");
    rejects(&src, &["a type must be pure: computing this type has the effects Div"]);
}

// An `Int` has no constructor to take apart, so a recursion on one ends
// where a test bounds what it counts: down, while above a number; up, while
// below a number or another parameter passed on as it is.
#[test]
fn a_recursion_on_an_int_ends_where_a_test_bounds_it() {
    let src = "down : (n : Int) -> Int\ndown n = if n <= 0 then 0 else down (n - 1)\n\n\
               sumTo : (n : Int) -> (acc : Int) -> Int\nsumTo n acc\n  | n < 1 = acc\n  | otherwise = sumTo (n - 1) (acc + n)\n\n\
               up : (i : Int) -> (n : Int) -> Int\nup i n = if i < n then up (i + 1) n else i\n\n\
               upTo : (i : Int) -> Int\nupTo i = if i >= 10 then i else upTo (i + 2)\n\n\
               (down 3, sumTo 4 0, up 0 5, upTo 3)\n";
    assert_eq!(result(src), "(0, 10, 5, 11) : (Int, Int, Int, Int)");
    // and so it computes in types
    let ieq = "data IEq : Int -> Int -> Type where\n  IRefl : IEq x x\n\nuse IEq.*\n\n";
    accepts(&format!("{ieq}down : (n : Int) -> Int\ndown n = if n <= 0 then 7 else down (n - 1)\n\nt : IEq (down 3) 7\nt = IRefl\n"));
}

#[test]
fn counting_an_int_down_to_zero_by_equality_may_not_end() {
    // `count (0 - 1)` goes on for ever, and the error says how to stop it
    let out = run("count : (n : Int) -> Int\ncount 0 = 0\ncount n = count (n - 1)\n\ncount 3\n");
    assert_eq!(diags(&out), ["count may not terminate: no argument gets smaller on every round of its recursion, so it has the effect Div"]);
    let help = out.diagnostics[0].help.join(" ");
    assert!(help.contains("if n <= 0 then .. else count (n - 1)"), "{help}");
}

// A `Nat` taken one less, `i - 1`, is smaller than `i` where a test around
// the call says `i` is not zero: the test, and the `-`, are computed, with `i`
// a small number, and `i` the successor of a new variable.
#[test]
fn a_nat_counted_down_past_a_test_that_it_is_not_zero_ends() {
    let src = "use Std.Num.Nat (Nat, toInt, pred)\n\n\
               fib : Nat -> Nat\nfib = loop 0 1\n  where\n    loop : Nat -> Nat -> Nat -> Nat\n    loop a b i\n      | i == 0 = a\n      | otherwise = loop b (a + b) (i - 1)\n\n\
               down : Nat -> Int\ndown i\n  | i > 0 = 1 + down (i - 1)\n  | otherwise = 0\n\n\
               nonzero : Nat -> Int\nnonzero i\n  | i != 0 = 1 + nonzero (pred i)\n  | otherwise = 0\n\n\
               halve : Nat -> Int\nhalve i\n  | i < 2 = 0\n  | otherwise = 1 + halve (i - 2)\n\n\
               (toInt (fib 10), down 7, nonzero 3, halve 9)\n";
    assert_eq!(result(src), "(55, 7, 3, 4) : (Int, Int, Int, Int)");
    // a type of natural numbers of a program's own, with its own test and
    // its own subtraction
    let own = "data N = Zero | Succ N\n\nuse N.*\n\n\
               less : N -> N -> N\nless n Zero = n\nless Zero (Succ m) = Zero\nless (Succ n) (Succ m) = less n m\n\n\
               isZero : N -> Bool\nisZero Zero = True\nisZero (Succ n) = False\n\n\
               count : N -> Int\ncount n\n  | isZero n = 0\n  | otherwise = 1 + count (less n (Succ Zero))\n\n\
               count (Succ (Succ (Succ Zero)))\n";
    assert_eq!(result(own), "3 : Int");
}

#[test]
fn a_nat_counted_down_with_no_test_that_it_is_not_zero_may_not_end() {
    let message = |f: &str| format!("{f} may not terminate: no argument gets smaller on every round of its recursion, so it has the effect Div");
    for (f, def, nat_help) in [
        // `0 - 1` is `0` again
        ("bare", "bare : Nat -> Int\nbare i = bare (i - 1)\n", true),
        // `i` may be `0` where it is not `5`
        ("five", "five : Nat -> Int\nfive i\n  | i == 5 = 0\n  | otherwise = five (i - 1)\n", true),
        // `2 - 3` is `0`, seen as no smaller: the test says too little
        ("over", "over : Nat -> Int\nover i\n  | i < 2 = 0\n  | otherwise = over (i - 3)\n", false),
        // up is no way down
        ("up", "up : Nat -> Int\nup i\n  | i == 0 = 0\n  | otherwise = up (i + 1)\n", false),
    ] {
        let out = run(&format!("use Std.Num.Nat (Nat)\n\n{def}"));
        assert_eq!(diags(&out), [message(f)], "{def}");
        let help = out.diagnostics[0].help.join(" ");
        assert_eq!(help.contains(&format!("{f} (Nat.S k) = {f} k")), nat_help, "{help}");
    }
}

#[test]
fn counting_up_and_then_down_again_may_not_end() {
    rejects(
        "zigzag : (i : Int) -> Int\nzigzag i = if i < 10 then zigzag (i + 1) else if i > 0 then zigzag (i - 1) else 0\n\nzigzag 0\n",
        &["zigzag may not terminate: no argument gets smaller on every round of its recursion, so it has the effect Div"],
    );
}

// An `Int` wraps, so a step ends a recursion only where it can't take what
// it counts past the end before the test stops it.
#[test]
fn a_step_that_may_go_past_the_end_of_int_may_not_end() {
    let message = |f: &str| format!("{f} may not terminate: no argument gets smaller on every round of its recursion, so it has the effect Div");
    for (f, def) in [
        // by more than one, to a parameter that may be the largest
        ("up", "up : (i : Int) -> (n : Int) -> Int\nup i n = if i < n then up (i + 4611686018427387904) n else i\n"),
        ("up", "up : (i : Int) -> (n : Int) -> Int\nup i n = if i < n then up (i + 2) n else i\n"),
        // by one, where the test lets it reach the parameter
        ("up", "up : (i : Int) -> (n : Int) -> Int\nup i n = if n < i then i else up (i + 1) n\n"),
        // by more than there is between the number and the end
        ("down", "down : (n : Int) -> Int\ndown n = if n <= (0 - 9223372036854775807 - 1) then 0 else down (n - 4611686018427387904)\n"),
        ("down", "down : (n : Int) -> Int\ndown n = if n < (0 - 9223372036854775807 - 1) then 0 else down (n - 1)\n"),
        ("upTo", "upTo : (i : Int) -> Int\nupTo i = if i > 9223372036854775806 then i else upTo (i + 2)\n"),
    ] {
        let out = run(&format!("{def}\n1\n"));
        assert_eq!(diags(&out), [message(f)], "{def}");
        let help = out.diagnostics[0].help.join(" ");
        assert!(help.contains("an Int wraps"), "{def}\n{help}");
    }
    // the same, with a number far enough from the end, ends
    let src = "up : (i : Int) -> (n : Int) -> Int\nup i n = if i < n then up (i + 1) n else i\n\n\
               down : (n : Int) -> Int\ndown n = if n <= (0 - 9223372036854775807) then 0 else down (n - 1)\n\n\
               upTo : (i : Int) -> Int\nupTo i = if i > 9223372036854775805 then i else upTo (i + 2)\n\n\
               (up 0 5, down (0 - 9223372036854775805), upTo 9223372036854775804)\n";
    assert_eq!(result(src), "(5, 0, 9223372036854775806) : (Int, Int, Int)");
    // and in a type, the checker is not sent round for ever
    let ieq = "data IEq : Int -> Int -> Type where\n  IRefl : IEq x x\n\nuse IEq.*\n\n";
    let up = "up : (i : Int) -> (n : Int) -> Int\nup i n = if i < n then up (i + 4611686018427387904) n else i\n\n";
    let out = run(&format!("{ieq}{up}t : IEq (up 0 9223372036854775807) 0\nt = IRefl\n"));
    assert!(!diags(&out).is_empty());
}

// To see a recursive group's calls, its bodies are normalised, every
// definition they call inlined. `f1 i = let a = f0 i in let b = f0 (a + i) in
// a + b` uses its argument many times over, `f2` uses `f1`'s result as many,
// and so on: spelt out as a tree, `f6 x` has `x` in it 3^64 times. The check
// shares what is shared, and so takes no longer than checking the chain.

/// `f0` to `f{depth}`, each using its argument twice and the one before's
/// result twice, and with effects (incidental), as `Std` has them.
fn chain(depth: usize) -> String {
    let mut src = String::from("f0 : Int -> Int ! {Console, Fs}\nf0 i = let u = putStrLn \"x\" in if exists \"a\" then i + 1 else i\n\n");
    for k in 1..=depth {
        src += &format!("f{k} : Int -> Int ! {{Console, Fs}}\nf{k} i =\n  let a = f{} i in\n  let b = f{} (a + i) in\n  a + b\n\n", k - 1, k - 1);
    }
    src
}

/// The diagnostics of checking `src`, if it is done within a time and a
/// memory that a tree of 3^64 nodes is far beyond. A check that is not
/// stops the tests here, rather than go on taking memory.
fn checked_within_bounds(src: String) -> Vec<String> {
    checked_within(src, std::time::Duration::from_secs(20))
}

/// The same, within `most_time` and a gigabyte more memory than the
/// standard library takes.
fn checked_within(src: String, most_time: std::time::Duration) -> Vec<String> {
    within(src, "checking", most_time, |src| diags(&pipeline::check(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false })))
}

/// What `work` makes of `src`, if it is done within 20 seconds and 1 GB more
/// memory than there was; the tests stop here if it is not.
fn within_bounds<T: Send + 'static>(src: String, doing: &str, work: fn(&str) -> T) -> T {
    within(src, doing, std::time::Duration::from_secs(20), work)
}

/// The same, within `most_time`.
fn within<T: Send + 'static>(src: String, doing: &str, most_time: std::time::Duration, work: fn(&str) -> T) -> T {
    use std::time::{Duration, Instant};
    // (the standard library compiled first, so as not to count it)
    work("x = 1\n");
    let rss = || std::fs::read_to_string("/proc/self/statm").ok().and_then(|s| s.split_whitespace().nth(1)?.parse::<u64>().ok()).map(|pages| pages * 4096);
    let most_memory = rss().unwrap_or(0) + (1 << 30);
    let (done, finished) = std::sync::mpsc::channel();
    let shown = src.clone();
    std::thread::Builder::new().stack_size(64 << 20).spawn(move || done.send(work(&src))).expect("a thread");
    let start = Instant::now();
    loop {
        match finished.recv_timeout(Duration::from_millis(50)) {
            Ok(made) => return made,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => panic!("{shown}\n{doing} panicked"),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
        if start.elapsed() > most_time || rss().is_some_and(|now| now > most_memory) {
            eprintln!("{shown}\n{doing} this took more than {most_time:?}, or 1 GB more memory: stopping");
            std::process::exit(1);
        }
    }
}

#[test]
fn a_recursion_through_a_chain_of_definitions_is_checked_without_spelling_it_out() {
    let ended = "main : () -> () ! Eff\nmain () = printInt (loop 2 1)\n";
    // a call of the chain's in a recursive call's argument...
    let src = format!("{}loop : Int -> Int -> Int ! {{Console, Fs}}\nloop n acc = if n <= 0 then acc else loop (n - 1) (f6 acc)\n\n{ended}", chain(6));
    assert_eq!(checked_within_bounds(src), Vec::<String>::new());
    // ...a recursive call in the chain's argument...
    let src = format!("{}loop : Int -> Int -> Int ! {{Console, Fs}}\nloop n acc = if n <= 0 then acc else f6 (loop (n - 1) acc)\n\n{ended}", chain(6));
    assert_eq!(checked_within_bounds(src), Vec::<String>::new());
    // ...one that does not end, said so...
    let src = format!("{}loop : Int -> Int -> Int ! {{Console, Fs}}\nloop n acc = if n <= 0 then acc else loop n (f6 acc)\n\n{ended}", chain(6));
    assert_eq!(
        checked_within_bounds(src),
        ["loop may not terminate: no argument gets smaller on every round of its recursion, so it has the effect Div"]
    );
    // ...and a recursion local to another definition (judged as nested)
    let local = "main : () -> () ! Eff\nmain () =\n  let go : Int -> Int -> Int ! {Console, Fs} = \\n acc -> if n <= 0 then acc else go (n - 1) (f6 acc) in\n  printInt (go 2 1)\n";
    assert_eq!(checked_within_bounds(format!("{}{local}", chain(6))), Vec::<String>::new());
}

/// `h0` to `h{depth}`, each calling the one before at two different
/// arguments, `hk x = h(k-1) x + h(k-1) (x + 1)`: a normal form of `2^depth`
/// parts, of which `depth^2` are different.
fn calls_twice(depth: usize) -> String {
    let mut src = String::from("h0 : Int -> Int\nh0 x = x + 1\n\n");
    for k in 1..=depth {
        src += &format!("h{k} : Int -> Int\nh{k} x = h{} x + h{} (x + 1)\n\n", k - 1, k - 1);
    }
    src
}

/// A recursion through `step` that calls [`calls_twice`]'s chain.
fn looping(depth: usize) -> String {
    format!("{}loop : Int -> Int -> Int ! Div\nloop n acc = if n <= 0 then acc else step n (h{depth} acc)\n\n", calls_twice(depth))
}

// A definition left in twice, an older version above the newer, each with
// its signature, in a recursion that says it may diverge: the two were one
// definition, of the first's equations and the second's, checked against
// the second's signature; with one parameter fewer than the arrows before
// its `! Div` the group was not seen to say so, and was normalised, the
// chain's 2^20 parts and all: 2 GB, and a `step may not terminate`.
#[test]
fn a_definition_left_in_twice_is_said_so_without_checking_more() {
    let old = "step : Int -> Int -> Int ! Div\nstep n = loop (n - 1)\n\n";
    let new = "step : Int -> Int -> Int ! Div\nstep n acc = loop (n - 1) acc\n\n";
    let diagnostics = checked_within_bounds(format!("{}{old}{new}1\n", looping(20)));
    assert_eq!(diagnostics, ["duplicate binding of step: bound again here"]);
}

// The older one alone: it says `! Div` with a parameter left to its body.
#[test]
fn a_recursion_that_says_div_with_a_parameter_left_to_its_body_is_not_normalised() {
    let src = format!("{}step : Int -> Int -> Int ! Div\nstep n = loop (n - 1)\n\n1\n", looping(20));
    assert_eq!(checked_within_bounds(src), Vec::<String>::new());
}

// A recursion that ends, and calls the chain: its body is normalised, each
// call of the chain's evaluated once for each argument made the same way
// (`Checker::consing`), not once for each of the 2^20 ways down it.
#[test]
fn a_recursion_through_a_chain_that_never_calls_back_is_checked_without_spelling_it_out() {
    let src = format!(
        "{}loop : Int -> Int -> Int\nloop n acc = if n <= 0 then acc else loop (n - 1) (h20 acc)\n\n1\n",
        calls_twice(20)
    );
    assert_eq!(checked_within_bounds(src), Vec::<String>::new());
    // and one that does not end is still said to
    let src = format!("{}loop : Int -> Int -> Int\nloop n acc = if n <= 0 then acc else loop n (h20 acc)\n\n1\n", calls_twice(20));
    assert_eq!(
        checked_within_bounds(src),
        ["loop may not terminate: no argument gets smaller on every round of its recursion, so it has the effect Div"]
    );
}

/// `h (h (.. (h t)))`, `h` `depth` times.
fn nested(h: &str, depth: usize, t: &str) -> String {
    (0..depth).fold(t.to_string(), |inner, _| format!("{h} ({inner})"))
}

// The same with one definition, `h x = x * x + x`, inside itself: read back
// as a tree, `h (h (h t))` spells `t` out three times for each `h`, 3^11 times
// here, in each of eight; it took three seconds, and more memory than a
// machine has in Mira's games, which had the sine of a sine.
#[test]
fn a_recursion_through_a_definition_that_uses_its_argument_often_is_judged_at_once() {
    let f = |k: usize| {
        format!("f{k} : (n : Int) -> Float\nf{k} n = if n <= 0 then 0.0 else {} + f{k} (n - 1)\n\n", nested("h", 11, "toFloat n"))
    };
    let src = format!("h : Float -> Float\nh x = x * x + x\n\n{}floor (f0 0)\n", (0..8).map(f).collect::<String>());
    assert_eq!(checked_within(src, std::time::Duration::from_secs(2)), Vec::<String>::new());
}

// And so is matching on a value made of one: a solution found for the
// pattern's variables was read back and evaluated again, as a tree, and so
// was every definition after it with it (Mira's Nine Greens, its tuples of
// sums of sines).
#[test]
fn matching_on_a_definition_that_uses_its_argument_often_is_done_at_once() {
    let g = |k: usize| {
        format!(
            "g{k} : (p : Bool) -> (t : Float) -> Float\ng{k} p t =\n  let a = {} in\n  let goal = if p then (a, t) else (t, a) in\n  \
             case goal of\n    (x, y) -> x + y\n\n",
            nested("h", 11, "t")
        )
    };
    let src = format!("h : Float -> Float\nh x = x * x + x\n\n{}floor (g0 False 0.0)\n", (0..8).map(g).collect::<String>());
    assert_eq!(checked_within(src, std::time::Duration::from_secs(2)), Vec::<String>::new());
}

// A match on a variable sets what it is in everything defined after it, and
// a definition there was read back and evaluated again: as a tree, which a
// `let` that uses the one before it twice doubles. A definition is now
// evaluated again from its term, sharing the values before it. In a
// function with effects, each `look` is opaque, so each `case` refines the
// rest: ten of them took about forty minutes, eight a minute and a half
// (Lingua's resolver, a path worked out of a url and then looked at).
#[test]
fn matching_after_definitions_that_use_the_one_before_twice_is_done_at_once() {
    let depth = 10;
    let mut src = String::from(
        "use Std.Path as Path\n\nlook : String -> Result String () ! Fs\nlook s = if exists s then Ok () else Err s\n\n\
         chain : String -> Bool -> Result String () ! Fs\nchain d0 offline =\n  let\n",
    );
    for k in 1..=depth {
        src += &format!("    d{k} = if offline then Path.join d{p} d{p} else d{p}\n    r{k} = look d{k}\n", p = k - 1);
    }
    src += "  in";
    for k in 1..=depth {
        let indent = " ".repeat(2 + 4 * (k - 1));
        src += &format!("\n{indent}case r{k} of\n{indent}  Err e -> Err e\n{indent}  Ok _ ->");
    }
    src += " Ok ()\n";
    assert_eq!(checked_within(src, std::time::Duration::from_secs(10)), Vec::<String>::new());
}

// A recursion that ends is not unfolded on data made of literals alone, to
// judge another: what it computes from them calls nothing of the other's,
// and it may be a picture a pixel at a time (Mira's RetroDunk), or a count
// to a billion, as here.
#[test]
fn data_made_of_literals_is_not_computed_to_judge_a_recursion() {
    let src = "counting : (i : Int) -> (n : Int) -> List Int\n\
               counting i n = if i < n then i :: counting (i + 1) n else Nil\n\n\
               spin : (n : Int) -> Int\nspin n = if n <= 0 then 0 else spin (n - 1)\n\n\
               len : List Int -> Int\nlen Nil = 0\nlen (_ :: rest) = 1 + len rest\n\n\
               f : (n : Int) -> Int\nf n = if n <= 0 then 0 else spin 1000000000 + len (counting 0 13440) + f (n - 1)\n\n\
               f 0\n";
    assert_eq!(checked_within(src.to_string(), std::time::Duration::from_secs(2)), Vec::<String>::new());
    // where a number it computes says how far a recursion goes, or which
    // way a test goes, it is worked out after all
    let table = "len : List Int -> Int\nlen Nil = 0\nlen (_ :: rest) = 1 + len rest\n\n\
                 table : List Int\ntable = #[3, 1, 4, 1, 5]\n\n";
    let up = "up : (i : Int) -> Int\nup i = if i < len table then up (i + 1) else i\n\n";
    let down = "down : (n : Int) -> Int\ndown n = if n <= len table then n else down (n - len table)\n\n";
    let never = "never : (n : Int) -> Int\nnever n = if len table == 0 then never (n + 1) else n\n\n";
    // (seen to end, they compute in types)
    let ieq = "data IEq : Int -> Int -> Type where\n  IRefl : IEq x x\n\nuse IEq.*\n\n";
    let t = "a : IEq (up 0) 5\na = IRefl\n\nb : IEq (down 12) 2\nb = IRefl\n\nc : IEq (never 7) 7\nc = IRefl\n";
    assert_eq!(checked_within_bounds(format!("{table}{up}{down}{never}{ieq}{t}")), Vec::<String>::new());
}

// A recursion's calls are looked for once in each part of its body that a
// value shares, for each thing known where it is held (see the tests above).
// A part held by both branches of an `if` and by its test, an `if` inside
// another, is not looked at again in each where the branches know nothing
// new of it: 3^14 times here, or 2^21 where each test is of a parameter and
// says what the one around it said.
#[test]
fn a_call_held_by_each_branch_of_a_test_after_another_is_looked_at_once() {
    let h = "h : Int -> Int\nh x = if x > 0 then x * 2 else x + 3\n\n";
    let src = format!("{h}f : (n : Int) -> Int\nf n = if n <= 0 then 0 else {}\n", nested("h", 14, "f (n - 1)"));
    assert_eq!(checked_within(src, std::time::Duration::from_secs(5)), Vec::<String>::new());
    // nor in each branch of a split of a parameter: what they bind is not in
    // the part they share, so which constructor it is says nothing of it
    let p = "data P = A Int Int | B Int Int\n\nh : P -> Int -> Int\nh s x =\n  case s of\n    P.A a b -> if x > a then x * 2 else x + b\n    P.B a b -> if x < b then x - a else x\n\n";
    let src = format!("{p}f : P -> (n : Int) -> Int\nf s n = if n <= 0 then 0 else {}\n", nested("h s", 8, "f s (n - 1)"));
    assert_eq!(checked_within(src, std::time::Duration::from_secs(5)), Vec::<String>::new());
    // nor where a test of a parameter says again what one around it said
    let h = "h : Int -> Int -> Int\nh n x = if n > 0 then x * 2 else x + n\n\n";
    let src = format!("{h}f : (n : Int) -> Int\nf n = if n <= 0 then 0 else {}\n", nested("h n", 21, "f (n - 1)"));
    assert_eq!(checked_within(src, std::time::Duration::from_secs(5)), Vec::<String>::new());
}

// A group like Lingua's formatter's, a tuple carried through it, whose bodies
// hold such a part: nothing in it gets smaller -- what it goes into comes out
// of a `Vector`, by an index counted up with no test of it -- so it is not
// seen to end, and that is said at once, where the walk looking for its calls
// used to run out of memory.
#[test]
fn a_group_not_seen_to_end_whose_calls_are_held_in_many_places_is_judged_at_once() {
    let held = (0..14).fold("leafIn (enclosed all V.empty (leafIn acc) level inner (level + 2))".to_string(), |t, _| format!("step acc ({t})"));
    let src = format!(
        "use Std.Collections.Vector as V\nuse Std.Collections.Vector (Vector)\n\n\
         data Elem = Tok Int | Indent (Vector Elem) | Group (Vector Elem) | Mark Int | NoGroup\n\n\
         leafIn : (Vector Int, Int, Int) -> Int\nleafIn t =\n  case t of\n    (out, at, done) -> at\n\n\
         step : (Vector Int, Int, Int) -> Int -> Int\nstep acc x =\n  case acc of\n    (out, at, done) -> if x > at then x * 2 else x + done\n\n\
         enclosed : Vector Int -> Vector Int -> Int -> Int -> Vector Elem -> Int -> (Vector Int, Int, Int)\n\
         enclosed all out at done inner columns =\n  case itemsOf all inner columns at done of\n    \
         (items, at2, done2) -> if V.isEmpty items then (out, at2, done2) else (V.append out items, at2, done2)\n\n\
         itemStep : Vector Int -> Int -> (Vector Int, Int, Int) -> Elem -> (Vector Int, Int, Int)\nitemStep all level acc e =\n  case e of\n    \
         Elem.Mark n -> (V.empty, n, level)\n    Elem.NoGroup -> acc\n    Elem.Indent inner -> (V.empty, {held}, level)\n    \
         Elem.Group inner -> enclosed all V.empty level level inner (level + 1)\n    _ -> acc\n\n\
         itemsOf : Vector Int -> Vector Elem -> Int -> Int -> Int -> (Vector Int, Int, Int)\n\
         itemsOf all es level leaf taken = itemsFrom all es level 0 (V.empty, leaf, taken)\n\n\
         itemsFrom : Vector Int -> Vector Elem -> Int -> Int -> (Vector Int, Int, Int) -> (Vector Int, Int, Int)\n\
         itemsFrom all es level i acc =\n  case V.get es i of\n    Nothing -> acc\n    Just e -> itemsFrom all es level (i + 1) (itemStep all level acc e)\n"
    );
    let got = checked_within(src, std::time::Duration::from_secs(5));
    let kinds: Vec<&str> = got.iter().map(|e| e.split(':').next().unwrap()).collect();
    assert_eq!(kinds, ["enclosed may not terminate", "itemStep may not terminate", "itemsOf may not terminate", "itemsFrom may not terminate"], "{got:#?}");
}

#[test]
fn a_chain_of_definitions_each_calling_the_one_before_twice_is_lowered_without_unfolding_it() {
    // lowering asks for the type of each `let` (several times over), and
    // used to evaluate its value too: `f(K-1)`'s body, so `f(K-2)`'s twice,
    // and so on, 2^K times, into a sum of 2^K stuck `+`s that every `+`
    // built on it walked again. At these depths that was minutes.
    let lowered = |src: &str| {
        let out = pipeline::compile(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false });
        (diags(&out), out.cut.is_some())
    };
    let pure = |depth: usize| {
        let mut src = String::from("f0 : Int -> Int\nf0 i = i + 1\n\n");
        for k in 1..=depth {
            src += &format!("f{k} : Int -> Int\nf{k} i =\n  let a = f{} i in\n  let b = f{} (a + i) in\n  a + b\n\n", k - 1, k - 1);
        }
        src + &format!("main : () -> () ! Eff\nmain () = printInt (f{depth} 1)\n")
    };
    assert_eq!(within_bounds(pure(11), "lowering", lowered), (Vec::<String>::new(), true));
    // (with effects, as the check's chain above)
    let eff = format!("{}main : () -> () ! Eff\nmain () = printInt (f12 1)\n", chain(12));
    assert_eq!(within_bounds(eff, "lowering", lowered), (Vec::<String>::new(), true));
}

#[test]
fn a_case_on_a_stuck_comparison_is_stuck_not_anything() {
    // it used to evaluate to the error value, which unifies with anything
    let src = "data IEq : Int -> Int -> Type where\n  IRefl : IEq x x\n\nuse IEq.*\n\n\
               \\(n : [0] Int) -> (IRefl : IEq (if n < 2 then 0 else 1) 5)\n";
    assert!(diags(&run(src)).iter().any(|d| d.starts_with("type mismatch")), "{:?}", diags(&run(src)));
}

/// `Vec` with constructors named apart from the prelude's lists.
const VECTOR: &str = "data Vec : Nat -> Type -> Type where\n  VNil : Vec Z a\n  VCons : a -> Vec n a -> Vec (S n) a\n\nuse Vec.*\n\n";

#[test]
fn an_implicit_pattern_names_an_implicit_argument() {
    // `{n}` binds it; given a grade, it is there to be returned
    let len = "len : {n : [] Nat} -> {a : Type} -> Vec n a -> Nat\nlen {n} _ = n\n\n";
    assert_eq!(result(&format!("{NAT}{VECTOR}{len}len (VCons 1 (VCons 2 VNil))\n")), "S (S Z) : Nat");
    // and a lambda's `\{m}` as an equation's
    let lam = "lenL : {n : [] Nat} -> Vec n Int -> Nat\nlenL = \\{m} v -> m\n\n";
    assert_eq!(result(&format!("{NAT}{VECTOR}{lam}lenL (VCons 3 VNil)\n")), "S Z : Nat");
}

#[test]
fn an_implicit_argument_is_matched_as_any_is() {
    let src = "isZero : {n : [] Nat} -> Bool\nisZero {Z} = True\nisZero {S _} = False\n\n\
               firstOr : {n : [] Nat} -> {a : Type} -> a -> Vec n a -> a\n\
               firstOr {Z} d _ = d\nfirstOr {S _} _ (VCons x _) = x\n\n";
    let shown = result(&format!("{NAT}{VECTOR}{src}(isZero {{Z}}, isZero {{S Z}}, firstOr 0 (VCons 5 VNil), firstOr 0 VNil)\n"));
    assert_eq!(shown, "(True, False, 5, 0) : (Bool, Bool, Int, Int)");
}

#[test]
fn an_erased_implicit_is_not_returned_or_matched() {
    // (implicit binders are erased, grade 0, unless they say otherwise)
    rejects(
        &format!("{NAT}{VECTOR}len : {{n : Nat}} -> Vec n Int -> Nat\nlen {{n}} _ = n\n"),
        &["usage mismatch: n has grade 0, but is used once"],
    );
    rejects(
        &format!("{NAT}isZero : {{n : Nat}} -> Bool\nisZero {{Z}} = True\nisZero {{S _}} = False\n"),
        &["usage mismatch: n has grade 0, but is used once"],
    );
}

#[test]
fn the_implicit_arguments_no_pattern_takes_keep_the_signatures_names() {
    // `a` comes after the matched `{n}`, and is still the signature's `a`
    let to_list = "toList : {n : [] Nat} -> {a : Type} -> Vec n a -> List a\n\
                   toList {Z} _ = (Nil : List a)\ntoList {S _} (VCons x xs) = x :: toList xs\n\n";
    assert_eq!(result(&format!("{NAT}{VECTOR}{to_list}toList (VCons 1 (VCons 2 VNil))\n")), "1 :: 2 :: Nil : List Int");
}

#[test]
fn an_implicit_pattern_where_none_is_to_match_is_an_error() {
    let misplaced = "no implicit argument is here to match: `{p}` matches an implicit argument, and `@{p}` an auto one, where the type has one next";
    rejects("f : Int -> Int\nf {x} = x\n", &[misplaced]);
    rejects("f : Int -> Int -> Int\nf x {y} = x\n", &[misplaced]);
}

// `of` is a keyword only where it ends a `case`'s scrutinee, and a name
// everywhere else. In a scrutinee, an `of` straight after the `case` or
// after a `.` is a name, and one anywhere else goes in parentheses.
#[test]
fn of_is_a_name_where_it_ends_no_scrutinee() {
    let of_fn = "of : Int -> Int\nof n = n * 2\n\n";
    assert_eq!(result(&format!("{of_fn}of 4")), "8 : Int");
    assert_eq!(result(&format!("{of_fn}case of 2 of\n  4 -> of 10\n  _ -> 0\n")), "20 : Int");
    assert_eq!(result(&format!("{of_fn}case 1 + (of 2) of\n  5 -> 1\n  _ -> 0\n")), "1 : Int");
    // a parameter named `of` opens no block
    assert_eq!(result("g : Int -> Int\ng of = of + 1\n\nh : Int\nh = 2\n\ng h"), "3 : Int");
    // a field, read in a scrutinee
    assert_eq!(
        result("record Span = { of : Int, to : Int }\n\ns : Span\ns = Span { of = 1, to = 3 }\n\ncase s.of of\n  1 -> s.to\n  _ -> 0\n"),
        "3 : Int"
    );
    // nested cases, each with its own `of`
    assert_eq!(
        result(&format!("{of_fn}case (case of 1 of\n  2 -> 3\n  _ -> 4) of\n  3 -> case 5 of\n    of -> of\n  _ -> 0\n")),
        "5 : Int"
    );
}

// ---------------------------------------------------------------------------
// A lambda's argument, matched before anything says its type
// ---------------------------------------------------------------------------

/// `map`'s `a` is worked out from the list after the lambda, so where the
/// lambda is checked its argument's type is not known yet: a `case` on it is
/// of the data type its first constructor pattern is of, and so is a part
/// of what is matched that nothing has said, each clause saying what it can.
#[test]
fn a_lambda_matches_its_argument_before_its_type_is_known() {
    let lists = "use Std.Collections.List as L\n\n\
                 data Shape = Circle Int | Square Int\n\nuse Shape.*\n\n\
                 xs : List (Int, Int)\nxs = #[(1, 2), (3, 4)]\n\n\
                 ms : List (Maybe Int)\nms = #[Just 1, Nothing, Just 3]\n\n\
                 shs : List Shape\nshs = #[Circle 1, Square 2]\n\n";
    let cases = [
        ("L.map (\\p -> case p of (a, b) -> a + b) xs", "3 :: 7 :: Nil : List Int"),
        ("L.filter (\\m -> case m of Just _ -> True; Nothing -> False) ms", "(Just 1) :: (Just 3) :: Nil : List (Maybe Int)"),
        ("L.map (\\m -> case m of Nothing -> 0; v@(Just x) -> x) ms", "1 :: 0 :: 3 :: Nil : List Int"),
        ("L.map (\\s -> case s of Circle r -> r; Square w -> w * w) shs", "1 :: 4 :: Nil : List Int"),
        ("L.foldl (\\acc p -> case p of (a, b) -> acc + a * b) 0 xs", "14 : Int"),
        // a tuple of the lambda's arguments: each part of it is worked out
        ("L.zipWith (\\a b -> case (a, b) of (Just x, Just y) -> x + y; _ -> 0) ms ms", "2 :: 0 :: 6 :: Nil : List Int"),
        ("L.zipWith (\\a b -> case (a, b) of (_, Nothing) -> 0; (Just x, Just y) -> x * y; (Nothing, Just y) -> y) ms ms", "1 :: 0 :: 9 :: Nil : List Int"),
        ("L.map (\\s -> case (s, 1) of (Circle r, k) -> r + k; (Square w, k) -> w) shs", "2 :: 2 :: Nil : List Int"),
    ];
    for (body, want) in cases {
        assert_eq!(result(&format!("{lists}{body}\n")), want, "{body}");
    }
    // a constructor of another type is still said to be wrong
    rejects(
        &format!("{lists}L.map (\\m -> case m of Just x -> x; Ok y -> y) ms\n"),
        &["Ok is not a constructor of this type: what is being matched has type Maybe ?0"],
    );
}

/// A constructor of another type, against an argument whose type depends
/// on the one before it, is said with that type as it is where the
/// argument is bound (it was read back in the context outside the
/// arguments, where the one before it is not bound).
#[test]
fn a_constructor_of_another_type_against_a_dependent_argument_is_said() {
    let src = "data U = UI | UP | UA\nuse U.*\nEl : U -> Type\nEl (UA v) = u\n\
               show : (u : U) -> El u -> String\nshow u s = s\nshow (UP v) (x, y) = \"(\"\n";
    rejects(
        src,
        &[
            "name not in scope: u: used here",
            "UA has 0 fields, not 1: one pattern for each field",
            "type mismatch: expected String, but this has type El u",
            "Pair is not a constructor of this type: what is being matched has type El u",
        ],
    );
}

// A `let`'s value is worked out only when a type asks for it. Bound to a
// call of [`calls_twice`]'s chain, a sum of 2^20 stuck `+`s, it was
// evaluated where it was bound (7 s and 700 MB at this depth, 25 s and
// 2.6 GB at 22), and again for every `case` on a variable bound before it
// (substituted into: over 30 s); and a `case` or an `if` on the call, which
// lowering binds by a `let` of its own, had the Typer work that one out to
// see whether it was a variable (13 s).
#[test]
fn a_let_of_a_chain_is_not_worked_out_unless_a_type_asks() {
    let lowered = |src: &str| {
        let out = pipeline::compile(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false });
        (diags(&out), out.cut.is_some())
    };
    for body in [
        "g : Int -> Int\ng x = let y = h20 x in y\n",
        "g : Int -> Int\ng x = let y : Int = h20 x in let z = y + 1 in z\n",
        "g : Int -> Int\ng x = y\n  where y = h20 x\n",
        "g : Bool -> Int -> Int\ng b x = let y = h20 x in case b of\n  True -> y\n  False -> 0\n",
        "g : Int -> Int\ng x = case h20 x of\n  0 -> 1\n  n -> n\n",
        "g : Int -> Int\ng x = if h20 x == 0 then 1 else 2\n",
    ] {
        let src = format!("{}{body}\n1\n", calls_twice(20));
        assert_eq!(within(src, "lowering", std::time::Duration::from_secs(5), lowered), (Vec::<String>::new(), true));
    }
}

// ...and what a type asks of it, it has: in the type of what follows, and
// as refined by a `case` on a variable bound before it.
#[test]
fn a_let_is_what_it_is_bound_to_in_the_types_after_it() {
    let nat = "data Nat2 = Z2 | S2 Nat2\n\nuse Nat2.*\n\ndata Vec2 : Nat2 -> Type -> Type where\n  VNil : Vec2 Z2 a\n  VCons : a -> Vec2 n a -> Vec2 (S2 n) a\n\nuse Vec2.*\n\n";
    let of = "Of : Bool -> Type\nOf True = Int\nOf False = String\n\ndata Box : Bool -> Type where\n  MkT : Box True\n  MkF : Box False\n\nuse Box.*\n\n";
    let good = "two : Vec2 (S2 (S2 Z2)) Int\ntwo = let n = S2 Z2 in let v : Vec2 n Int = VCons 1 VNil in VCons 2 v\n\n\
                ty : Int -> Int\nty x = let T = Int in let y : T = x + 1 in y + (1 : T)\n\n\
                boxed : (b : Bool) -> Box b -> Of b\nboxed b bx = let z = b in case bx of\n  MkT -> (3 : Of z)\n  MkF -> (\"s\" : Of z)\n\n";
    let checked = |src: String| diags(&pipeline::check(&src, &Options { debug: false, style: OutputStyle::PLAIN, live: false }));
    assert_eq!(checked(format!("{nat}{of}{good}1\n")), Vec::<String>::new());
    let bad = "bad : Vec2 (S2 Z2) Int\nbad = let n = S2 (S2 Z2) in let v : Vec2 n Int = VCons 1 (VCons 2 VNil) in v\n\n";
    assert!(checked(format!("{nat}{bad}1\n")).iter().any(|d| d.starts_with("type mismatch")), "{:?}", checked(format!("{nat}{bad}1\n")));
}

/// Each diagnostic's severity, headline and first label.
fn said(out: &pipeline::Output) -> Vec<String> {
    out.diagnostics
        .iter()
        .map(|d| {
            let label = d.labels.first().map_or(String::new(), |l| format!(": {}", l.message));
            format!("{:?} {}{label}", d.severity, d.message)
        })
        .collect()
}

const HIDES: &str = "Warning `otherwise` here hides the prelude's: a guard `| otherwise` in its scope tests this one";

/// What a program says, which is only `HIDES`, and the value it comes to.
#[track_caller]
fn hides_and_is(src: &str, value: &str) {
    let out = run(src);
    assert_eq!(said(&out), vec![HIDES.to_string()], "{src}");
    assert!(matches!(&out.evaluation, Some(Evaluation::Value(v)) if v.to_string() == value), "{src}\n{:?}", out.evaluation);
}

#[test]
fn a_parameter_called_otherwise_is_warned_of_where_it_is_bound() {
    // what the Mira games met: a guard `| otherwise` after it tests it
    hides_and_is("pick : Bool -> Int -> Int\npick otherwise n\n  | n < 0 = 0\n  | otherwise = n\npick _ n = 7\n\npick True 3 + pick False 3 * 10\n", "73");
}

#[test]
fn a_guard_on_a_parameter_called_otherwise_with_a_where_still_tests_it() {
    // with a `where`, the last guard was once taken to hold by its name
    // alone, so `pick False 3` was 3, not the next equation's 7
    hides_and_is(
        "pick : Bool -> Int -> Int\npick otherwise n\n  | n < 0 = m\n  | otherwise = n\n  where m = 0\npick _ n = 7\n\npick True 3 + pick False 3 * 10\n",
        "73",
    );
}

#[test]
fn a_where_that_binds_otherwise_is_what_its_guard_tests() {
    hides_and_is("pick : Int -> Int\npick n\n  | n < 0 = 0\n  | otherwise = n\n  where otherwise = n > 5\npick n = 7\n\npick 9 + pick 3 * 10\n", "79");
}

#[test]
fn any_local_called_otherwise_is_warned_of() {
    hides_and_is("(\\otherwise -> otherwise) True\n", "True");
    hides_and_is("let otherwise = False in otherwise\n", "False");
    hides_and_is("f : Bool\nf =\n  let otherwise = False\n      y = 1\n  in otherwise\n\nf\n", "False");
    hides_and_is("case Just False of\n  Just otherwise -> otherwise\n  Nothing -> True\n", "False");
}

#[test]
fn a_top_level_otherwise_is_warned_of_and_its_guards_test_it() {
    hides_and_is("otherwise : Bool\notherwise = False\n\nf : Int -> Int\nf n\n  | n < 0 = 0\n  | otherwise = n\nf n = 7\n\nf 3\n", "7");
}

#[test]
fn the_prelude_s_otherwise_is_not_warned_of() {
    accepts("f : (n : [] Int) -> Int\nf n\n  | n < 0 = m\n  | otherwise = n\n  where m = 0\n\nf 3\n");
}
