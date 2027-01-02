//! The exact programs of bugs that were fixed with no test of their own, each
//! with the commit that fixed it; and, at the end, bugs found on the way that
//! are not fixed.

use idyll_props::read::{first_difference, syntax};
use idyllic::pipeline::{self, CompiledPackage, Deps, Evaluation, Options, Output, PackageSource};
use idyllic::runtime::Runtime;
use idyllic_ast::Decl;
use idyllic_diagnostics::OutputStyle;

const OPTS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

fn said(out: &Output) -> Vec<String> {
    out.diagnostics.iter().map(|d| d.labels.first().map_or(d.message.clone(), |l| format!("{}: {}", d.message, l.message))).collect()
}

/// `src` prints `printed`, and comes to `value`, on Glade and as native code.
#[track_caller]
fn runs(src: &str, printed: &str, value: &str) {
    let package = PackageSource::single("Main", "Main.idl", src);
    for runtime in [Runtime::Glade, Runtime::Silo] {
        let out = pipeline::run_package_on(&package, &OPTS, Vec::new(), runtime);
        assert_eq!(said(&out), [""; 0], "{src}");
        assert_eq!(out.printed.replace("\r\n", "\n"), printed, "on {runtime:?}:\n{src}");
        assert_eq!(out.evaluation, Some(Evaluation::Value(value.to_string())), "on {runtime:?}:\n{src}");
    }
}

// --- the parser -----------------------------------------------------------

/// 3d20ae25: `(a -> b) -> c` began after its first parenthesis.
#[test]
fn an_arrow_starts_at_its_first_parenthesis() {
    for ty in ["(Int -> Int) -> Int", "((Int)) -> Int", "(Maybe Int) -> (Int -> Int)", "(Eq a) => a -> a"] {
        let src = format!("f : {ty}\n");
        let lexed = idyllic_lexer::tokenize(&src);
        let laid = idyllic_layout::layout(&idyllic_span::LineIndex::new(&src), &lexed.tokens);
        let program = idyllic_parser::parse(src.len(), &laid.tokens).unwrap_or_else(|why| panic!("{ty}: {why:?}"));
        let written = program.decls.iter().find_map(|d| match &d.node {
            Decl::Sig(_, t) => Some(&src[t.span.range()]),
            _ => None,
        });
        assert_eq!(written, Some(ty));
    }
}

/// 8c14340c: what a `where` binds was worked out again for each guard tried,
/// where the last of them always holds.
#[test]
fn a_where_is_worked_out_once_for_guards_that_end() {
    let src = r#"told : Int -> Int ! Console
told n = let _ = writeLine "worked out" in n * 2

f : Int -> Int ! Console
f n
  | v == 2 = 10
  | v == 4 = 20
  | otherwise = 30 + v
  where
    v = told n

f 3
"#;
    runs(src, "worked out\n", "36");
}

// --- the formatter -----------------------------------------------------------

/// 5f0fb6f5: a type too long for its line was broken at the column of what it
/// is the type of, whose block it then ended. A constructor's has a test
/// beside the formatter; an operation's and a data type's kind had none.
#[test]
fn a_long_type_in_a_block_is_set_a_level_in() {
    let long = "{a : Type} -> {b : a -> Type} -> {c : (x : a) -> b x -> Type} -> (x : a) -> (y : b x) -> c x y ->";
    for src in [
        format!("effect E where\n  ask : {long} Int\n  tell : Int -> ()\n"),
        format!("data T : {long} Type where\n  A : T\n  B : T\n"),
        format!("data T : Type where\n  A : {long} T\n  B : T\n"),
    ] {
        let once = idyllic_format::format(&src).unwrap();
        assert!(once.lines().all(|l| l.chars().count() <= 100), "not broken:\n{once}");
        let (before, after) = (syntax(&src).expect("it parses"), syntax(&once).unwrap_or_else(|| panic!("set out, it does not parse:\n{once}")));
        assert!(before == after, "set out, it is another program:\n{once}\n{}", first_difference(&before, &after));
        assert_eq!(idyllic_format::format(&once).unwrap(), once, "set out again, it changes");
    }
}

// --- names, macros and derives ----------------------------------------------------

/// 7a79d6ba: an instance of a trait named by its path, `Std.Hash.Hash`,
/// applied the trait's type and not its constructor.
#[test]
fn an_instance_may_name_its_trait_by_a_path() {
    let src = "data Colour = Red | Green\n\nuse Colour.*\n\n\
               instance PartialEq Colour where\n  Red == Red = True\n  Green == Green = True\n  a == b = False\n\n\
               instance Std.Hash.Hash Colour where\n  hash Red = 7\n  hash Green = 8\n\n\
               (Std.Hash.hash Green, Std.Hash.hash (Red :: Nil) == Std.Hash.hash (Green :: Nil))\n";
    runs(src, "", "(8, False)");
}

const DERIVES: &str = r#"use Std.Elab (Data, Decl, Elab, Ctor, Term, Lit)
use Std.Elab as E

-- `labelT`, what the `@label` of `T`'s first constructor says: once as a term
-- and once as text to be read
@pub
@derive_macro(Label)
deriveLabel : Data -> List Decl ! Elab
deriveLabel d =
  case E.dataCtors d of
    Nil -> E.fail "no constructors"
    c :: rest ->
      let name = E.dataName d
          text = labelOf c
      in Decl.Def ("label" ++ name) (E.Clause.Clause Nil (E.str text) :: Nil)
        :: Decl.Source ("source" ++ name ++ " = " ++ E.renderLit (Lit.Str text)) :: Nil

labelOf : Ctor -> String ! Elab
labelOf c =
  case E.attrsNamed "label" (E.ctorAttrs c) of
    (Lit.Str s :: Nil) :: more -> s
    other -> E.fail "no label"
"#;

/// 5ca37ccf: `$` in a string a derive is given, or writes, began a hole. The
/// compiler, `Std.Elab` and `Std.Macro` each have an escaper; only
/// `Std.Macro`'s had a test.
#[test]
fn a_dollar_in_a_derives_string_is_no_hole() {
    // each package names its things in a window of its own
    let first = |slot: usize| (idyllic::stdlib::compiled().uniques.end.div_ceil(1 << 16) + slot) << 16;
    let compiled = |package: &PackageSource, deps: Deps<'_>, entry: bool| -> CompiledPackage {
        let mut out = pipeline::check_package_with(package, deps, &OPTS, entry);
        assert_eq!(said(&out), [""; 0]);
        out.checked.take().and_then(|c| c.compiled).expect("a package that checks is compiled")
    };
    let derives = compiled(&PackageSource::single("Derives", "Derives.idl", DERIVES), Deps { first_unique: first(0), ..Deps::default() }, false);
    let src = "use Derives (Label)\n\nx : Int\nx = 1\n\n\
               @derive(Label)\ndata T = @label(\"cost \\$x, \\${x} and \\\"\\\\\\n\") A\n\n\
               (labelT, sourceT)\n";
    let deps = Deps { all: &[&derives], direct: &[("Derives", &derives)], first_unique: first(1), ..Deps::default() };
    let out = pipeline::run_package_with(&PackageSource::single("App", "App.idl", src), deps, &OPTS, Vec::new());
    assert_eq!(said(&out), [""; 0]);
    let Some(Evaluation::Value(value)) = out.evaluation else { panic!("{:?}", out.evaluation) };
    let (label, source) = value.trim_matches(['(', ')']).split_once(", \"").expect("two strings");
    assert_eq!(label.trim_matches('"'), source.trim_matches('"'), "as a term, and as text");
    assert_eq!(label.replace("\\$", "$"), r#""cost $x, ${x} and \"\\\n""#);
}

// --- the checker -------------------------------------------------------------------

/// fcb30da2: a hint's signature is checked ahead, and given up if it does not
/// check; the goals in it stayed, and were said twice.
#[test]
fn a_hint_that_does_not_check_says_its_goals_once() {
    let out = pipeline::check("@hint\nh : Maybe ?what -> Int -> Nope\nh x n = 3\n", &OPTS);
    let said = said(&out);
    assert_eq!(said.iter().filter(|s| s.contains("?what")).count(), 1, "{said:#?}");
    assert_eq!(said.iter().filter(|s| s.contains("Nope") || s.contains("not in scope")).count(), 1, "{said:#?}");
}

/// a05e8323: a type indexed by a number was never told apart from one indexed
/// by another, so what shows a value of it was taken never to stop.
#[test]
fn a_value_indexed_by_a_number_is_shown() {
    let src = "data N = Z | S N\n\n\
               data P : N -> Type -> Type where\n  Zero : {a : Type} -> a -> P N.Z a\n  Succ : {n : N} -> {a : Type} -> P n (a, a) -> P (N.S n) a\n\n\
               use P.*\n\n\
               Succ (Succ (Succ (Zero (((1, 2), (3, 4)), ((5, 6), (7, 8))))))\n";
    runs(src, "", "Succ (Succ (Succ (Zero (((1, 2), 3, 4), (5, 6), 7, 8))))");
}

/// 739d53ed: equations with no signature were refused for effects nothing
/// had said they had, `f () = 3` among them.
#[test]
fn equations_with_no_signature_have_the_effects_they_have() {
    runs("f () = 3\n\ng x () = x + f ()\n\ng 4 ()\n", "", "7");
    let out = pipeline::check("f () = 3\n\ng () = writeLine \"\"\n\nh : () -> Int\nh u = f ()\n\nk : () -> ()\nk u = g ()\n", &OPTS);
    let said = said(&out);
    assert!(said.len() == 1 && said[0].contains("Console"), "only `g` has an effect: {said:#?}");
}

/// e91c1916: a `case` whose alternatives have types of their own was lowered
/// at the type of its first: `zero EStr` as an `Int`.
#[test]
fn each_alternative_has_its_own_type() {
    let src = "data E : Type -> Type where\n  EInt : E Int\n  EStr : E String\n  EFloat : E Float\n\nuse E.*\n\n\
               zero : {a : Type} -> E a -> a\nzero e =\n  case e of\n    EInt -> 0\n    EStr -> \"none\"\n    EFloat -> 0.5\n\n\
               (zero EInt + 1, zero EStr ++ \"!\", zero EFloat + 1.0)\n";
    runs(src, "", "(1, \"none!\", 1.5)");
}

// --- the runtimes --------------------------------------------------------------------

/// The one quotient no `Int` holds: it wraps round, as every other sum does,
/// where a machine's own division stops the program. (Of an `Int32` there is a
/// test in `compiler/idyllic/tests/low_arith.rs`; of an `Int` there was none.)
#[test]
fn the_least_int_by_minus_one_wraps() {
    // given as arguments, so that nothing is worked out ahead
    let src = "over : Int -> Int -> (Int, Int)\nover a b = (a / b, a % b)\n\n\
               least : Int -> Int\nleast n = 0 - 9223372036854775807 - n\n\n\
               (over (least 1) (0 - 1), over (least 0) (0 - 1))\n";
    runs(src, "", "((-9223372036854775808, 0), 9223372036854775807, 0)");
}

/// Codata, of which no program is in a corpus that native code is made of.
#[test]
fn codata_runs_as_native_code() {
    let src = "codata Stream (a : Type) where\n  Head : Stream a -> a\n  Tail : Stream a -> Stream a\n\n\
               from : Int -> Stream Int\n(from n).Head = n\n(from n).Tail = from (n + 1)\n\n\
               third : Stream Int -> Int\nthird s = s.Tail.Tail.Head\n\nthird (from 5)\n";
    runs(src, "", "7");
}

/// What a `case` gives is of a type that an alternative may only say by what
/// is matched there: `\_ -> x` is an `Int -> Of t` where `t` is `T0`, so an
/// `Int -> Int`. A call at `T1` was taken to give the function it was given,
/// and what came back, a number, was read as one.
#[test]
fn what_one_alternative_gives_is_said_where_it_is_so() {
    let of = "data Tag = T0 | T1\nuse Tag.*\n\nOf : Tag -> Type\nOf T0 = Int\nOf T1 = Int -> Int\n\n";
    for f in [
        "f t x = ((case t of { T0 -> \\_ -> x; T1 -> x }) : Int -> Int) 0",
        "f t x = ((case t of { T1 -> x; T0 -> \\_ -> x }) : Int -> Int) 0",
        "f t x = let (a, _) = ((case t of { T0 -> (x, 1); T1 -> (x 0, 1) }) : (Int, Int)) in a",
        "f t x = let { g : Int -> Int; g = case t of { T0 -> \\_ -> x; T1 -> x } } in g 0",
    ] {
        runs(&format!("{of}f : (t : Tag) -> Of t -> Int\n{f}\n\n(f T1 (\\n -> n + 6), f T0 5)\n"), "", "(6, 5)");
    }
}

/// A function defined in what a value is piped to finds what it is defined
/// under where it is, though the value is computed first and is there too:
/// `m` was the piped value, of whatever type it had.
#[test]
fn what_is_piped_to_a_local_function_is_not_what_it_is_defined_under() {
    let piped = "(if n == 5 then 3 else 1) |> ";
    for (f, calls, answer) in [
        // (two equations, so that it is a recursive definition's)
        ("f : Int -> Int\nf n = PIPED(let { m = n; g : Int -> Int -> Int; g x 7 = x; g x y = m } in g 0)", "(f 5, f 2)", "(5, 2)"),
        // compared, which stopped the compiler: "this is the compiler's mistake"
        ("f : Int -> Int\nf n = PIPED(let { (p, q) = (0, n); g : Int -> Int; g _ | p == 8 = 9 | True = q } in \\_ -> g 0)", "f 2", "2"),
        ("f : Bool -> Int -> Int\nf b n = PIPED(let { c = b; g : Int -> Int -> Int; g x 7 = x; g x y = if c then x else y } in g 0)", "(f True 5, f False 5)", "(0, 3)"),
        // one pipe in another, and in a function of it
        (
            "f : Int -> Int\nf n = PIPED(let { m = n; g : Int -> Int -> Int; g a 0 = m; g a k = a * 10 + m } in (if m == 5 then 2 else 1) |> (let { q = m + 1; h : Int -> Int -> Int -> Int; h a 0 z = q + z; h a k z = q * 100 + g a z } in h 6))",
            "(f 5, f 1)",
            "(665, 261)",
        ),
        (
            "f : Int -> Int\nf n = PIPED(let { m = n * 100; g : Int -> Int -> Int; g a 0 = a; g a k = (if k > 2 then 1 else 0) |> (let { p = m + a; go : Int -> Int -> Int; go b 9 = b; go b j = b + p + m + j } in go k) } in g 7)",
            "(f 5, f 1)",
            "(1011, 208)",
        ),
        // whose type names what it is defined under
        (
            "f : Int -> String\nf n = PIPED(let { m = n; h : {b : Type} -> b -> b -> Int -> b; h x z k = let { go : b -> Int -> b; go y 9 = y; go y j = if j == m then x else z } in go z k } in h \"a\" \"b\")",
            "f 1 ++ f 5",
            "\"ab\"",
        ),
    ] {
        runs(&format!("{}\n\n{calls}\n", f.replace("PIPED", piped)), "", answer);
    }
}

// --- known bugs -------------------------------------------------------------------------

/// The runner tells a program's answer from what it printed by a U+001E in
/// front of it, and shows nothing past the first: a program that prints one
/// (it is what separates JSON texts, RFC 7464) loses the rest of its output.
#[test]
#[ignore = "known bug: what a program prints after a U+001E is lost"]
fn known_bug_what_follows_a_record_separator_is_printed() {
    let src = "main : () -> () ! Eff\nmain u =\n  let _ = writeLine \"one\\x1Etwo\"\n  in writeLine \"three\"\n";
    let out = pipeline::run(src, &OPTS);
    assert_eq!(said(&out), [""; 0]);
    assert_eq!(out.printed.replace("\r\n", "\n"), "one\u{1e}two\nthree\n");
}

/// A destructor whose type is refused (here it does not say what it is given)
/// is not one of the type's, and a copattern that names it looks it up and
/// panics.
#[test]
#[ignore = "known bug: a copattern of a refused destructor stops the compiler"]
fn known_bug_a_refused_destructor_is_only_said() {
    let src = "codata Stream where\n  Head : Int\n\nones : Stream\nones.Head = 1\n";
    let said = said(&pipeline::check(src, &OPTS));
    assert!(!said.is_empty(), "`Head : Int` is no destructor's type");
}
