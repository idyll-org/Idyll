//! Sized integers and floats: `Int8` to `UInt64` (and `Nat8` to `Nat64`),
//! `Float` and `Float32`. A number literal is read at the type wanted, with
//! an `Int` or a `Float` the default; each type's arithmetic, comparisons
//! and text are the prelude's instances, made of natives; mixing two types
//! is an error a conversion fixes.

use idyllic::pipeline::{self, Evaluation, Options};
use idyllic_diagnostics::OutputStyle;

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// What a program's body comes to, and its type.
fn value(src: &str) -> (String, String) {
    let out = pipeline::run(src, &OPTIONS);
    let said: Vec<String> = out.diagnostics.iter().map(|d| format!("{}: {:?}", d.message, d.labels.first().map(|l| &l.message))).collect();
    assert!(said.is_empty(), "{src}\n{said:#?}");
    match out.evaluation {
        Some(Evaluation::Value(v)) => (v, out.body_type.unwrap_or_default()),
        other => panic!("{src}\n{other:?}"),
    }
}

/// The headlines and first labels of a program that does not check.
fn rejected(src: &str) -> Vec<String> {
    let out = pipeline::run(src, &OPTIONS);
    assert!(out.has_errors(), "{src} checked");
    out.diagnostics
        .iter()
        .map(|d| match d.labels.first() {
            Some(l) => format!("{}: {}", d.message, l.message),
            None => d.message.clone(),
        })
        .collect()
}

#[test]
fn a_literal_is_read_at_the_type_wanted() {
    assert_eq!(value("((127 : Int8), (255 : UInt8), (1.5 : Float32), (70000 : Int32))\n").0, "(127, 255, 1.5, 70000)");
    // with nothing to say, an integer is an Int and a number with a point a Float
    assert_eq!(value("1.5 * 2.0\n"), ("3.0".into(), "Float".into()));
    assert_eq!(value("let n = 3 in n\n").1, "Int");
}

#[test]
fn a_literal_waits_for_what_comes_after_it() {
    // `1` is checked before `x` says what `+` is at
    let src = "x : Int8\nx = 100\n\n(1 + x, x + 1, 0 - x)\n";
    assert_eq!(value(src).0, "(101, 101, -100)");
    assert_eq!(value("let f : Float32 -> Float32 = \\y -> 2.0 * y in f 1.25\n").0, "2.5");
    // and under a binder, where what it waits for is a meta applied to it
    assert_eq!(value("g : Int8 -> Int8\ng y = 2 * y + 1\n\ng 3\n").0, "7");
}

#[test]
fn sized_integers_wrap_at_their_width() {
    assert_eq!(value("((127 : Int8) + 1, (0 : UInt8) - 1, (200 : UInt8) * 2, (0 - 7 : Int16) / 2, (0 - 7 : Int16) % 2)\n").0, "(-128, 255, 144, -3, -1)");
    // a UInt64 past an Int's largest, and its unsigned division
    assert_eq!(value("(toUInt64 (0 - 1), toUInt64 (0 - 1) / 2, toUInt64 (0 - 1) > 0)\n").0, "(18446744073709551615, 9223372036854775807, True)");
}

#[test]
fn conversions_say_which_type_is_meant() {
    let src = "(toInt8 300, toUInt8 (0 - 1), toInt (toInt8 200), toFloat 3, floor (0.0 - 2.5), toFloat32 (toFloat 7), toFloat64 (1.5 : Float32), toInt64 (5 : Int16))\n";
    assert_eq!(value(src).0, "(44, 255, -56, 3.0, -3, 7.0, 1.5, 5)");
    // `Int64` is `Int`, as `Float64` is `Float`
    assert_eq!(value("(5 : Int64) + toInt (3 : UInt8)\n"), ("8".into(), "Int".into()));
}

/// `Nat8` to `Nat64` are `UInt8` to `UInt64`, and `Byte` is `Nat8`: each is
/// taken where the other is wanted, and wraps as it does.
#[test]
fn the_nat_types_are_the_unsigned_ones() {
    assert_eq!(value("(200 : Byte) + 100 == (44 : Nat8)\n").0, "True");
    let src = "wants : UInt32 -> UInt32\nwants n = n * 2\n\n\
               gives : Nat16 -> UInt16\ngives n = n\n\n\
               (wants (7 : Nat32), gives 9, toNat8 300, toNat16 (0 - 1), toNat32 (0 - 1), toNat64 (0 - 1), toInt (toNat8 (0 - 1) : Byte), (1 : Nat64) == toUInt64 1)\n";
    assert_eq!(value(src).0, "(14, 9, 44, 65535, 4294967295, 18446744073709551615, 255, True)");
    // the Peano `Nat` is another type, with no width
    assert!(rejected("x : Nat\nx = (3 : Nat8)\n").iter().any(|r| r.contains("Nat")), "a Nat8 taken as a Nat");
}

#[test]
fn numbers_compare_and_show_themselves() {
    let src = "((1 : Int8) < 2, (3 : UInt32) == 3, 1.5 <= 2.5, (2.0 : Float32) != 2.0, display (2.0 : Float), \"${(5 : UInt16)} ${0.25:?}\", display (0 - 3 : Int32))\n";
    assert_eq!(value(src).0, "(True, True, True, False, \"2.0\", \"5 0.25\", \"-3\")");
}

#[test]
fn a_literal_pattern_is_read_at_the_type_matched() {
    let src = "f : UInt8 -> String\nf 0 = \"zero\"\nf 255 = \"max\"\nf n = \"other\"\n\n\
               g : Float -> Int\ng 0.5 = 1\ng x = 0\n\n\
               (f 0, f 255, f 7, g 0.5, g 1.0)\n";
    assert_eq!(value(src).0, "(\"zero\", \"max\", \"other\", 1, 0)");
}

#[test]
fn a_literal_too_big_for_its_type_is_an_error() {
    assert_eq!(rejected("(300 : Int8)\n"), ["300 does not fit in an Int8: an Int8 is from -128 to 127"]);
    assert_eq!(rejected("(256 : UInt8)\n"), ["256 does not fit in a UInt8: a UInt8 is from 0 to 255"]);
}

#[test]
fn a_literal_pattern_too_big_for_its_type_is_an_error() {
    // said as an expression's is, once, and nothing more: no missing case
    // for the equation set aside. (Matched as the number it wraps to, 44,
    // which no equation wanted as written, it was split on for ever.)
    let too_big = ["300 does not fit in an Int8: an Int8 is from -128 to 127"];
    assert_eq!(rejected("g : Int8 -> Int\ng 300 = 1\ng _ = 0\n\ng 44\n"), too_big);
    assert_eq!(rejected("g : Int8 -> Int\ng 300 = 1\n\ng 44\n"), too_big);
    // beside the number it wraps to, before or after it
    let wraps = ["257 does not fit in an Int8: an Int8 is from -128 to 127"];
    assert_eq!(rejected("g : Int8 -> Int\ng 1 = 2\ng 257 = 1\ng _ = 0\n\ng 1\n"), wraps);
    assert_eq!(rejected("g : Int8 -> Int\ng 257 = 1\ng 1 = 2\ng _ = 0\n\ng 1\n"), wraps);
    // unsigned, either side of its range
    assert_eq!(rejected("g : UInt8 -> Int\ng -1 = 1\ng _ = 0\n\ng 0\n"), ["-1 does not fit in a UInt8: a UInt8 is from 0 to 255"]);
    assert_eq!(rejected("g : UInt8 -> Int\ng 256 = 1\ng _ = 0\n\ng 0\n"), ["256 does not fit in a UInt8: a UInt8 is from 0 to 255"]);
    // in a constructor's field, in a `case`, and in a later argument
    assert_eq!(rejected("g : Maybe Int8 -> Int\ng (Just 300) = 1\ng _ = 0\n\ng Nothing\n"), too_big);
    assert_eq!(rejected("g : Int8 -> Int\ng x = case x of\n  300 -> 1\n  _ -> 0\n\ng 1\n"), too_big);
    assert_eq!(rejected("g : Int8 -> Int8 -> Int\ng 1 300 = 1\ng _ _ = 0\n\ng 1 1\n"), too_big);
    // the ends of a range are patterns as any number in it is
    let src = "f : Int8 -> Int\nf 127 = 1\nf -128 = 2\nf _ = 0\n\n\
               u : UInt8 -> Int\nu 255 = 1\nu 0 = 2\nu _ = 0\n\n\
               (f 127, f -128, f 0, u 255, u 0, u 1)\n";
    assert_eq!(value(src).0, "(1, 2, 0, 1, 2, 0)");
    // a Float32 pattern is the Float32 nearest what is written, as an
    // expression is: two that round to the same one are the same pattern
    let src = "h : Float32 -> Int\nh 0.1 = 1\nh 0.5 = 2\nh _ = 0\n\n(h 0.1, h 0.5, h 0.25)\n";
    assert_eq!(value(src).0, "(1, 2, 0)");
    let out = pipeline::run("h : Float32 -> Int\nh 0.1 = 1\nh 0.100000001 = 2\nh _ = 0\n\nh 0.1\n", &OPTIONS);
    let said: Vec<&str> = out.diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(said, ["unreachable"]);
}

#[test]
fn two_number_types_do_not_mix() {
    assert_eq!(rejected("(1 : Int8) + (2 : Int16)\n"), ["type mismatch: expected Int8, but this has type Int16"]);
    assert_eq!(rejected("(1.5 : Int)\n"), ["type mismatch: expected Int, but this has type Float"]);
    let said = rejected("let n : Int = 2 in n * 1.5\n");
    assert_eq!(said[0], "type mismatch: expected Int, but this has type Float");
}

#[test]
fn dividing_a_sized_integer_by_zero_stops_the_program() {
    let out = pipeline::run("(1 : Int8) / 0\n", &OPTIONS);
    assert!(!out.has_errors(), "{:#?}", out.diagnostics);
    match out.evaluation {
        Some(Evaluation::Stopped(why)) => assert!(why.contains("division by zero"), "{why}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_literal_at_a_type_variable_is_read_through_its_instance() {
    // `fromInt` and `fromFloat`, `Integer`'s and `Floating`'s, at whichever
    // type the code is used at: generic arithmetic says `0` and `1`
    let fact = "@terminating\nfactorial : {n : Type} -> Integer n => PartialEq n => Sub n => Mul n => (k : [] n) -> n\nfactorial k = if k == 0 then 1 else k * factorial (k - 1)\n\n\
                half : {f : Type} -> Floating f => Divide f => (x : [] f) -> f\nhalf x = x / 2.0\n\n";
    assert_eq!(value(&format!("{fact}(factorial 20, factorial (toUInt8 5), half 3.0, half (toFloat32 1.0))\n")).0, "(2432902008176640000, 120, 1.5, 0.5)");
    // with no instance to read it through, it says so
    assert!(rejected("zero : {n : Type} -> (k : [] n) -> n\nzero k = 0\n\n1\n").iter().any(|e| e.contains("Integer n")));
    // and at a type with no instance it is a mismatch, as it was
    assert!(rejected("(5 : List Int)\n").iter().any(|e| e.starts_with("type mismatch")));
}

#[test]
fn a_literal_at_a_type_with_an_instance_is_read_through_it() {
    // Std's `Nat` has `Integer`: `2` is `S (S Z)`, and in a type a literal
    // computes as the instance's `fromInt` does
    let nat = "use Std.Num.Nat (Nat, toInt)\nuse Std.Collections.Vec (Vec)\n\n\
               next : Nat -> Nat\nnext n = n + 1\n\n\
               pair : {a : Type} -> a -> a -> Vec (0 + 2) a\npair x y = Vec.Cons x (Vec.Cons y Vec.Nil)\n\n\
               grow : {a : Type} -> {n : Nat} -> a -> Vec n a -> Vec (1 + n) a\ngrow x xs = Vec.Cons x xs\n\n";
    assert_eq!(value(&format!("{nat}(toInt (next 2), toInt (0 : Nat), toInt 40)\n")).0, "(3, 0, 40)");
    // and a type that is no number, with no instance, still wants one of its own
    assert!(rejected(&format!("{nat}wrong : Vec 2 Int\nwrong = Vec.Cons 1 Vec.Nil\n\n1\n")).iter().any(|e| e.starts_with("type mismatch")));
}

#[test]
fn an_integer_is_a_num_and_ordered_and_a_float_type_is_a_num() {
    // `Integer n` alone gives `+`, `-` and `*`, which `Num`'s superclasses
    // are, and `==` and `<`, which `PartialOrd` gives
    let fact = "@terminating\nfactorial : {n : Type} -> Integer n => n -> n\nfactorial k\n  | k == 0 = 1\n  | otherwise = k * factorial (k - 1)\n\n\
                between : {n : Type} -> Integer n => n -> n -> n -> Bool\nbetween lo hi k = if lo <= k then k < hi else False\n\n\
                halve : {f : Type} -> Floating f => f -> f\nhalve x = x * 0.5 - 1.0 + 1.0\n\n";
    assert_eq!(
        value(&format!("{fact}(factorial 20, factorial (toUInt8 5), between 1 5 (toInt16 4), halve 3.0, halve (toFloat32 1.0))\n")).0,
        "(2432902008176640000, 120, True, 1.5, 0.5)"
    );
    // `Num` alone: arithmetic, with no literal and no comparison
    let square = "sumOfSquares : {n : Type} -> Num n => n -> n -> n\nsumOfSquares x y = x * x + y * y\n\n";
    assert_eq!(value(&format!("{square}(sumOfSquares 3 4, sumOfSquares 0.5 1.0)\n")).0, "(25, 1.25)");
    assert!(rejected("one : {n : Type} -> Num n => n -> n\none x = x + 1\n\n1\n").iter().any(|e| e.contains("Integer n")));
    assert!(rejected("same : {n : Type} -> Num n => n -> Bool\nsame x = x == x\n\n1\n").iter().any(|e| e.contains("PartialEq n")));
    // the chain that says each trait still means what it did
    let long = "f : {n : Type} -> Integer n => PartialEq n => Sub n => Mul n => n -> n\nf k = if k == 0 then 1 else k * (k - 1)\n\n";
    assert_eq!(value(&format!("{long}(f 5, f (toUInt8 0))\n")).0, "(20, 1)");
}

#[test]
fn a_type_of_ones_own_is_a_num_by_an_instance() {
    // what its three operators are, and an instance that says it is a
    // number: no equality is asked of it, so a function may be one
    let v2 = "data V2 = V2 Int Int\n\nuse V2.*\n\n\
              instance Add V2 where\n  (V2 a b) + (V2 c d) = V2 (a + c) (b + d)\n\n\
              instance Sub V2 where\n  (V2 a b) - (V2 c d) = V2 (a - c) (b - d)\n\n\
              instance Mul V2 where\n  (V2 a b) * (V2 c d) = V2 (a * c) (b * d)\n\n";
    let twice = "square : {n : Type} -> Num n => n -> n\nsquare x = x * x\n\n";
    assert_eq!(value(&format!("{v2}instance Num V2 where\n\n{twice}square (V2 3 4)\n")).0, "V2 9 16");
    // the operators alone do not make it one, and it says which is missing
    assert_eq!(rejected(&format!("{v2}{twice}square (V2 3 4)\n")), ["nothing in scope gives a Num V2: an auto argument is wanted here"]);
    // an `Integer` has to be a `Num`
    let count = "data Count = Count Int\n\ninstance Integer Count where\n  toInt c = 0\n  toFloat c = 0.0\n  fromInt n = Count n\n\n1\n";
    let said = rejected(count);
    assert!(said.iter().any(|e| e.starts_with("nothing in scope gives a Num Count")), "{said:#?}");
}

#[test]
fn a_nat_is_a_num_whose_minus_stops_at_zero() {
    let nat = "use Std.Num.Nat (Nat, toInt, minus, minusIs, times, timesIs)\nuse Std.Eq (Eq)\nuse Std.Eq.Eq.*\n\n";
    assert_eq!(value(&format!("{nat}(toInt (3 * 4 : Nat), toInt (0 * 4 : Nat), toInt (5 - 2 : Nat), toInt (2 - 5 : Nat))\n")).0, "(12, 0, 3, 0)");
    // generic code runs on one
    let fact = "@terminating\nfactorial : {n : Type} -> Integer n => n -> n\nfactorial k = if k == 0 then 1 else k * factorial (k - 1)\n\n";
    assert_eq!(value(&format!("{nat}{fact}toInt (factorial (5 : Nat))\n")).0, "120");
    // both compute in a type, and `*` is `times`, which proofs are about
    let types = "six : Eq (2 * 3 : Nat) 6\nsix = Refl\n\n\
                 less : (n : Nat) -> Eq ((n + 2) - 1) (n + 1)\nless n = Refl\n\n\
                 none : (m : Nat) -> Eq (0 * m) 0\nnone m = Refl\n\n\
                 both : (n : Nat) -> (m : Nat) -> Eq ((n + 1) - (m + 1)) (n - m)\nboth n m = Refl\n\n\
                 once : (n : Nat) -> Eq (n * 2) (times n 2)\nonce n = Refl\n\n\
                 product : (n : Nat) -> (m : Nat) -> Eq (n * m) (times n m)\nproduct = timesIs\n\n\
                 difference : (n : Nat) -> (m : Nat) -> Eq (n - m) (minus n m)\ndifference = minusIs\n\n";
    assert_eq!(value(&format!("{nat}{types}1\n")).0, "1");
}

#[test]
fn a_nat_is_shown_as_the_number_it_counts() {
    // the notebook's `fib 10`, which was a tower of fifty-five `S`s
    let fib = "use Std.Num.Nat (Nat)\n\n\
               fib : Nat -> Nat\nfib = loop 0 1\n  where\n    loop : Nat -> Nat -> Nat -> Nat\n    loop a b i\n      | i == 0 = a\n      | otherwise = loop b (a + b) (i - 1)\n\n";
    assert_eq!(value(&format!("{fib}fib 10\n")), ("55".into(), "Nat".into()));
    assert_eq!(value(&format!("{fib}fib 0\n")).0, "0");
    // inside other values, where a number needs no parentheses
    assert_eq!(value(&format!("{fib}(fib 3, Just (fib 4), fib 5 :: fib 6 :: Nil, #[fib 7; fib 1])\n")).0, "(2, Just 3, #[5, 8], #[13; 1])");
    // a type of naturals of a program's own is one too, whatever its
    // constructors are called
    let own = "data N = Zz | Ss N\n\nuse N.*\n\n";
    assert_eq!(value(&format!("{own}(Zz, Ss (Ss Zz), Just (Ss Zz))\n")).0, "(0, 2, Just 1)");
    // and one that only looks like it is not
    let other = "data T = Zt | St Int\n\nuse T.*\n\n";
    assert_eq!(value(&format!("{other}(Zt, St 2)\n")).0, "(Zt, St 2)");
    // a large one is counted along, not down a stack
    assert_eq!(value(&format!("{fib}fib 25\n")).0, "75025");
}

// ---------------------------------------------------------------------------
// Negative literals
// ---------------------------------------------------------------------------

#[test]
fn a_minus_right_before_a_number_is_its_sign() {
    assert_eq!(value("(-1, -1.5, -0x10, -0b11, -0.0)\n"), ("(-1, -1.5, -16, -3, -0.0)".into(), "(Int, Float, Int, Int, Float)".into()));
    // the smallest Int, which has no positive of its own
    assert_eq!(value("-9223372036854775808\n").0, "-9223372036854775808");
    // and past it, as past the largest
    let out = pipeline::run("-9223372036854775809\n", &OPTIONS);
    assert_eq!(out.diagnostics[0].labels[0].message, "-9223372036854775809 does not fit in an Int, which is 64 bits");
    // an argument, an element, an operand
    let f = "f : Int -> Int\nf n = n * 2\n\n";
    assert_eq!(value(&format!("{f}(f -3, #[1, -2], 5 - -1, (-4))\n")).0, "(-6, #[1, -2], 6, -4)");
}

#[test]
fn a_minus_after_an_operand_or_before_a_space_is_subtraction() {
    // `x-1` and `x - 1` subtract, `(- 1)` is a section, as ever; `f x-1` is
    // `f x - 1`
    let f = "f : Int -> Int\nf n = n * 2\n\n";
    assert_eq!(value(&format!("{f}let x = 5 in (x-1, x - 1, (- 1) x, f x-1, (x)-1, 3-1)\n")).0, "(4, 4, 4, 9, 4, 2)");
}

#[test]
fn a_negative_literal_is_a_pattern() {
    let src = "sign : Int -> String\nsign -1 = \"minus one\"\nsign n = case n of\n  -2 -> \"minus two\"\n  0 -> \"zero\"\n  _ -> \"other\"\n\n\
               (sign -1, sign (0 - 2), sign 0, sign 7)\n";
    assert_eq!(value(src).0, "(\"minus one\", \"minus two\", \"zero\", \"other\")");
    assert_eq!(value("case 0.0 - 1.5 of\n  -1.5 -> True\n  _ -> False\n").0, "True");
}

#[test]
fn a_negative_literal_is_read_at_the_type_wanted() {
    assert_eq!(value("((-128 : Int8), (-1.5 : Float32), (-40000 : Int32))\n").0, "(-128, -1.5, -40000)");
    assert_eq!(rejected("(-129 : Int8)\n"), ["-129 does not fit in an Int8: an Int8 is from -128 to 127"]);
    assert_eq!(rejected("(-1 : UInt8)\n"), ["-1 does not fit in a UInt8: a UInt8 is from 0 to 255"]);
    // through a type variable's instance
    let g = "g : {n : Type} -> Integer n => n -> n\ng x = x\n\n";
    assert_eq!(value(&format!("{g}g (-4 : Int16)\n")), ("-4".into(), "Int16".into()));
    // a grade, and Std's `Nat`, are counts
    assert_eq!(rejected("\\(x : [-1] Int) -> 5\n"), ["-1 is negative, and a grade cannot be: a grade is a count, from 0 up"]);
    let nat = "use Std.Num.Nat (Nat, toInt)\n\nf : Nat -> Int\nf n = toInt n\n\n";
    assert_eq!(rejected(&format!("{nat}f -2\n")), ["-2 is negative, and a Nat cannot be: a Nat is a count, from 0 up"]);
    assert_eq!(value(&format!("{nat}f 2\n")).0, "2");
}

/// Every ordered comparison with NaN is false, as IEEE has it, and only `!=`
/// is true: `<=` is `<` or `==`, not `not (>)`. The same on Glade, which
/// the REPL runs, and on Silo, as native code; and through `PartialOrd`'s
/// defaults, which a derived instance (`Maybe`'s) and a generic function use.
#[test]
fn a_comparison_with_nan_is_false_and_only_not_equal_is_true() {
    let src = "nan : Float\nnan = 0.0 / 0.0\n\n\
               nan32 : Float32\nnan32 = toFloat32 nan\n\n\
               atMost : {a : Type} -> PartialOrd a => (x : [] a) -> (y : [] a) -> Bool\natMost x y = x <= y\n\n\
               ((nan < 1.0, nan <= 1.0, nan > 1.0, nan >= 1.0, 1.0 <= nan, 1.0 >= nan, nan == nan, nan != nan), \
               (nan32 <= 1.0, nan32 >= 1.0, 1.0 <= nan32, nan32 != nan32), \
               (Just nan <= Just 1.0, Just 1.0 >= Just nan, atMost nan 1.0, atMost 1.0 nan), \
               (1.0 <= 1.0, 1.0 >= 1.0, 1.0 <= 2.0, 2.0 >= 1.0, 2.0 <= 1.0, (1.5 : Float32) <= 1.5, Just 1.0 <= Just 1.0, atMost 1 2))\n";
    // (a tuple is pairs nested to the right, so the last group is shown flat)
    let want = "((False, False, False, False, False, False, False, True), \
                (False, False, False, True), \
                (False, False, False, False), \
                True, True, True, True, False, True, True, True)";
    assert_eq!(value(src).0, want);
    let package = pipeline::PackageSource::single("Main", "src/Main.idl", src);
    for runtime in [idyllic::runtime::Runtime::Glade, idyllic::runtime::Runtime::Silo] {
        let out = pipeline::run_package_on(&package, &OPTIONS, Vec::new(), runtime);
        assert!(matches!(&out.evaluation, Some(Evaluation::Value(v)) if v == want), "on {runtime:?}: {:?}", out.evaluation);
    }
}
