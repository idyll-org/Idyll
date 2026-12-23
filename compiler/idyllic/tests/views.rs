//! Views and `with`, and definitions `@match_pattern` lets a pattern name
//! (docs/VIEWS.md): matching on what a function of the arguments says of
//! them, which teaches the checker what they are, and naming a pattern by a
//! definition, which matching unfolds.

use idyllic::pipeline::{self, CompiledPackage, Deps, Evaluation, ModuleFile, Options, PackageSource};
use idyllic_diagnostics::OutputStyle;

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

fn run(src: &str) -> pipeline::Output {
    pipeline::run(src, &OPTIONS)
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

const NAT: &str = "data Nat = Z | S Nat\n\nuse Nat.*\n\n";

const IS_ZERO: &str = "isZero : Nat -> Bool\nisZero Z = True\nisZero (S _) = False\n\n";

/// A view of a number: twice something, or one more than that. `parity`
/// builds it with a `with` of its own, recurring on what is two smaller.
const PARITY: &str = "double : Nat -> Nat\n\
                      double Z = Z\n\
                      double (S k) = S (S (double k))\n\n\
                      data Parity : Nat -> Type where\n  \
                        Even : (k : Nat) -> Parity (double k)\n  \
                        Odd : (k : Nat) -> Parity (S (double k))\n\n\
                      use Parity.*\n\n\
                      parity : (n : Nat) -> Parity n\n\
                      parity Z = Even Z\n\
                      parity (S Z) = Odd Z\n\
                      parity (S (S n)) with parity n\n  \
                        ... | Even k = Even (S k)\n  \
                        ... | Odd k = Odd (S k)\n\n";

// ---------------------------------------------------------------------------
// Views and `with`
// ---------------------------------------------------------------------------

#[test]
fn a_view_tells_the_checker_what_the_number_is() {
    let src = format!(
        "{NAT}{PARITY}\
         half : Nat -> Nat\n\
         half n with parity n\n  \
           ... | Even k = k\n  \
           ... | Odd k = k\n\n\
         (half (S (S (S (S (S Z))))), half (S (S (S (S Z)))))\n"
    );
    assert_eq!(result(&src), "(S (S Z), S (S Z)) : (Nat, Nat)");
}

#[test]
fn an_equation_under_a_with_may_spell_out_its_patterns() {
    // `n` is `double k` once `Even k` is matched, which a dot pattern says
    let src = format!(
        "{NAT}{PARITY}\
         half : Nat -> Nat\n\
         half n with parity n\n  \
           half .(double k) | Even k = k\n  \
           half .(S (double k)) | Odd k = k\n\n\
         half (S (S (S Z)))\n"
    );
    assert_eq!(result(&src), "S Z : Nat");
}

#[test]
fn what_is_matched_is_abstracted_from_the_goal() {
    // the goal mentions `isZero n`: in each equation it is what was matched
    let src = format!(
        "{NAT}{IS_ZERO}\
         data So : Bool -> Type where\n  Oh : So True\n\nuse So.*\n\n\
         data Dec : Bool -> Type where\n  Yes : So b -> Dec b\n  No : Dec b\n\nuse Dec.*\n\n\
         decide : (n : Nat) -> Dec (isZero n)\n\
         decide n with isZero n\n  \
           ... | True = Yes Oh\n  \
           ... | False = No\n\n\
         case decide Z of\n  Yes _ -> 1\n  No -> 0\n"
    );
    assert_eq!(result(&src), "1 : Int");
}

#[test]
fn a_variable_is_matched_where_it_is() {
    // `with b` refines `b` itself, so `p` says what cannot be
    let src = format!(
        "data Eq : Bool -> Bool -> Type where\n  Refl : Eq x x\n\nuse Eq.*\n\n\
         data So : Bool -> Type where\n  Oh : So True\n\nuse So.*\n\n\
         check : (b : Bool) -> Eq b True -> So b\n\
         check b p with b\n  \
           ... | True = Oh\n  \
           ... | False impossible\n\n\
         case check True Refl of\n  Oh -> 1\n"
    );
    assert_eq!(result(&src), "1 : Int");
}

#[test]
fn equations_under_a_with_have_guards_wheres_and_withs_of_their_own() {
    let src = format!(
        "{NAT}{IS_ZERO}\
         classify : Nat -> Int\n\
         classify n with isZero n\n  \
           ... | True = 0\n  \
           ... | False\n    \
             | m > 3 = 1\n    \
             | otherwise = 2\n    \
             where m = 5\n\n\
         both : Nat -> Nat -> Int\n\
         both a b with isZero a\n  \
           ... | True with isZero b\n    \
             both a b | True | True = 1\n    \
             ... | False = 2\n  \
           ... | False = 3\n\n\
         (classify Z, classify (S Z), both Z Z, both Z (S Z), both (S Z) Z)\n"
    );
    assert_eq!(result(&src), "(0, 1, 1, 2, 3) : (Int, Int, Int, Int, Int)");
}

#[test]
fn a_local_definition_may_use_with() {
    let src = format!(
        "{NAT}{IS_ZERO}\
         f : Nat -> Int\n\
         f n = go n\n  \
           where\n    \
             go : Nat -> Int\n    \
             go x with isZero x\n      \
               ... | True = 10\n      \
               ... | False = 20\n\n\
         f (S Z)\n"
    );
    assert_eq!(result(&src), "20 : Int");
}

#[test]
fn the_equations_under_a_with_cover_its_cases_among_themselves() {
    // none falls through to the equation after the one with the `with`
    let src = format!(
        "{NAT}{IS_ZERO}\
         f : Nat -> Int\n\
         f n with isZero n\n  \
           ... | True = 0\n\
         f _ = 1\n"
    );
    rejects(&src, &["the patterns do not cover every case: missing: _ False", "unreachable: the cases before this one cover everything it matches"]);
}

#[test]
fn an_equation_under_a_with_no_case_reaches_is_unreachable() {
    let src = format!(
        "{NAT}{IS_ZERO}\
         f : Nat -> Nat -> Int\n\
         f n m with isZero n\n  \
           f n m | True = 0\n  \
           f n m | False = 1\n  \
           f n m | True = 2\n"
    );
    rejects(&src, &["unreachable: the cases before this one cover everything it matches"]);
}

#[test]
fn an_equation_under_a_with_defines_what_the_one_above_does() {
    let src = format!("{NAT}{IS_ZERO}f : Nat -> Int\nf n with isZero n\n  g n | True = 0\n  ... | False = 1\n");
    rejects(&src, &["parse error: an equation under a `with` defines what the one above it does, `f`, or says `...`"]);
}

#[test]
fn an_equation_under_a_with_matches_what_the_one_above_did() {
    let src = format!("{NAT}{IS_ZERO}f : Nat -> Nat -> Int\nf n m with isZero n\n  f n | True = 0\n  ... | False = 1\n");
    rejects(&src, &["equations with different numbers of arguments: this one has 2, but the first has 3"]);
}

#[test]
fn a_handlers_with_is_still_a_handlers() {
    let src = "effect Ask where\n  ask : () -> Int\n\n\
               x : Int\n\
               x = handle ask () + 1 with\n  \
                 return v -> v\n  \
                 ask u k -> k 41\n\n\
               x\n";
    assert_eq!(result(src), "42 : Int");
}

// ---------------------------------------------------------------------------
// `@match_pattern`
// ---------------------------------------------------------------------------

const PATTERNS: &str = "@match_pattern\ntwo : Nat\ntwo = S (S Z)\n\n\
                        @match_pattern\nsucc2 : Nat -> Nat\nsucc2 n = S (S n)\n\n\
                        @match_pattern\nsingle : a -> List a\nsingle x = x :: Nil\n\n\
                        @match_pattern\nten : Int\nten = 10\n\n";

#[test]
fn a_pattern_may_name_a_definition_marked_match_pattern() {
    let src = format!(
        "{NAT}{PATTERNS}\
         name : Nat -> String\n\
         name Z = \"zero\"\n\
         name (S Z) = \"one\"\n\
         name two = \"two\"\n\
         name (succ2 n) = \"many\"\n\n\
         only : List Int -> Int\n\
         only (single x) = x\n\
         only _ = 0\n\n\
         isTen : Int -> Bool\n\
         isTen ten = True\n\
         isTen _ = False\n\n\
         (name two, name (succ2 (succ2 Z)), only #[7], isTen 10)\n"
    );
    assert_eq!(result(&src), "(\"two\", \"many\", 7, True) : (String, String, Int, Bool)");
}

#[test]
fn a_definition_marked_match_pattern_is_still_a_definition() {
    let src = format!("{NAT}{PATTERNS}pick : Nat -> Nat\npick n = case n of\n  succ2 two -> two\n  _ -> succ2 Z\n\n(pick (S (S (S (S Z)))), pick Z)\n");
    assert_eq!(result(&src), "(S (S Z), S (S Z)) : (Nat, Nat)");
}

#[test]
fn what_a_definition_unfolds_to_is_held_to_cover_the_cases() {
    let src = format!("{NAT}{PATTERNS}name : Nat -> String\nname Z = \"zero\"\nname two = \"two\"\n");
    rejects(&src, &["the patterns do not cover every case: missing: S _"]);
}

#[test]
fn a_local_variable_hides_a_definition_marked_match_pattern() {
    // `two` is the lambda's own variable here, which matches anything
    let src = format!("{NAT}{PATTERNS}f : Nat -> Nat\nf = \\two -> case Z of\n  two -> S two\n\nf Z\n");
    assert_eq!(result(&src), "S Z : Nat");
}

#[test]
fn a_definition_that_unfolds_to_no_pattern_cannot_be_matched_on() {
    let src = format!(
        "{NAT}{PATTERNS}\
         @match_pattern\nbump : Int -> Int\nbump n = n + 1\n\n\
         @match_pattern\nfirst : a -> a -> a\nfirst x y = x\n\n\
         b : Int -> Int\nb (bump n) = n\nb _ = 0\n\n\
         c : Int -> Int\nc (first x y) = x\nc _ = 0\n\n\
         d : Nat -> Int\nd (two Z) = 1\nd _ = 0\n"
    );
    rejects(
        &src,
        &[
            "bump cannot be matched on: it does not unfold to constructors, literals and its arguments",
            "first cannot be matched on: an argument it does not unfold to can only be matched by `_`",
            "two cannot be matched on: it takes 0 argument(s), and the pattern gives 1",
        ],
    );
}

#[test]
fn match_pattern_goes_on_a_signature() {
    let src = format!("{NAT}@match_pattern\ndata T = T\n");
    rejects(&src, &["parse error: @match_pattern goes on a definition's signature, f : a"]);
}

// ---------------------------------------------------------------------------
// Across packages
// ---------------------------------------------------------------------------

/// Where each package's uniques start: far enough apart for these tests.
const CHUNK: usize = 1 << 16;

fn slot_start(slot: usize) -> usize {
    idyllic::stdlib::compiled().uniques.end.div_ceil(CHUNK) * CHUNK + slot * CHUNK
}

fn package(name: &str, root: &str) -> PackageSource {
    let file = format!("{name}/src/Lib.idl");
    PackageSource { name: name.into(), version: None, linear: false, modules: vec![ModuleFile { path: Vec::new(), file, text: root.into() }], cfg: Default::default(), root: None }
}

#[test]
fn a_package_may_match_on_another_packages_match_patterns() {
    let util = "@pub\ndata Nat = Z | S Nat\n\nuse Nat.*\n\n\
                @pub\n@match_pattern\ntwo : Nat\ntwo = S (S Z)\n\n\
                @pub\n@match_pattern\nsucc2 : Nat -> Nat\nsucc2 n = S (S n)\n";
    let out = pipeline::compile_package_with(
        &package("Util", util),
        Deps { all: &[], direct: &[], first_unique: slot_start(1), parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false },
        &OPTIONS,
    );
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    let util: CompiledPackage = out.checked.and_then(|c| c.compiled).expect("Util compiles");
    let app = "use Util (Nat, two, succ2)\nuse Util.Nat.*\n\n\
               name : Nat -> String\nname Z = \"zero\"\nname (S Z) = \"one\"\nname two = \"two\"\nname (succ2 n) = \"many\"\n\n\
               (name two, name (S (S (S Z))))\n";
    let deps = Deps { all: &[&util], direct: &[("Util", &util)], first_unique: slot_start(9), parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false };
    let out = pipeline::run_package_with(&package("App", app), deps, &OPTIONS, Vec::new());
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    match (&out.evaluation, &out.body_type) {
        (Some(Evaluation::Value(v)), Some(ty)) => assert_eq!(format!("{v} : {ty}"), "(\"two\", \"many\") : (String, String)"),
        other => panic!("expected a value, got {other:?}"),
    }
}

/// A package of parts gives its dependents the match patterns of each:
/// `two` is in its first part, `four` and `succ2` in a later one, `three` in
/// the root's, which is always last (`typecheck::packages::merge`).
#[test]
fn a_package_of_parts_gives_the_match_patterns_of_each() {
    let module = |path: &str, text: &str| ModuleFile {
        path: if path.is_empty() { Vec::new() } else { vec![path.to_string()] },
        file: format!("Util/src/{}.idl", if path.is_empty() { "Lib" } else { path }),
        text: text.into(),
    };
    let util = PackageSource {
        name: "Util".into(),
        version: None,
        linear: false,
        modules: vec![
            module("", "use Util.Nats (Nat)\nuse Util.Nats.Nat.*\nuse Util.Extra (four)\n\n@pub\n@match_pattern\nthree : Nat\nthree = S (S (S Z))\n"),
            module("Nats", "@pub\ndata Nat = Z | S Nat\n\nuse Nat.*\n\n@pub\n@match_pattern\ntwo : Nat\ntwo = S (S Z)\n"),
            module(
                "Extra",
                "use Util.Nats (Nat)\nuse Util.Nats.Nat.*\n\n\
                 @pub\n@match_pattern\nfour : Nat\nfour = S (S (S (S Z)))\n\n\
                 @pub\n@match_pattern\nsucc2 : Nat -> Nat\nsucc2 n = S (S n)\n",
            ),
        ],
        cfg: Default::default(),
        root: None,
    };
    let out = pipeline::compile_package_with(
        &util,
        Deps { all: &[], direct: &[], first_unique: slot_start(1), parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false },
        &OPTIONS,
    );
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    let util: CompiledPackage = out.checked.and_then(|c| c.compiled).expect("Util compiles");
    let app = "use Util (three)\nuse Util.Nats (Nat, two)\nuse Util.Nats.Nat.*\nuse Util.Extra (four, succ2)\n\n\
               name : Nat -> String\nname Z = \"zero\"\nname two = \"two\"\nname three = \"three\"\nname four = \"four\"\n\
               name (succ2 n) = \"many\"\nname (S n) = \"one\"\n\n\
               (name Z, name (S Z), name two, name three, name four, name (S four))\n";
    let deps = Deps { all: &[&util], direct: &[("Util", &util)], first_unique: slot_start(9), parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false };
    let out = pipeline::run_package_with(&package("App", app), deps, &OPTIONS, Vec::new());
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    match (&out.evaluation, &out.body_type) {
        (Some(Evaluation::Value(v)), Some(_)) => assert_eq!(format!("{v}"), "(\"zero\", \"one\", \"two\", \"three\", \"four\", \"many\")"),
        other => panic!("expected a value, got {other:?}"),
    }
}
