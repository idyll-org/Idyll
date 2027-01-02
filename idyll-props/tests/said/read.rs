//! What the passes before the type checker say is wrong, drawn as a person
//! sees it: a smallest program for each error of the lexer's, the layout's,
//! the parser's and the renamer's. A new one has no program here, and fails
//! [`every_message_of_the_parser_is_said`] or one like it.

use crate::messages::all_said;
use crate::{drawn, in_parallel, quoted, snapshot, OPTIONS};
use idyll_props::read::front;
use idyllic::pipeline::{self, check_package_with, Deps, PackageSource};
use idyllic_diagnostics::Diagnostic;
use std::sync::OnceLock;

const LEXER: &[&str] = &[
    "x = £",
    "-- one\u{202e}\nx = 1",
    r#"x = "${}""#,
    r#"x = "a ${1"#,
    r#"x = "a ${1} b"#,
    r#"x = "a ${1} b\"#,
    r#"x = "a"#,
    "x = 'a",
    "x = ''",
    r"x = '\u{}'",
    r#"x = "\u{41""#,
    r#"x = "\u{0000041}""#,
    r#"x = "\x4""#,
    r#"x = "\u41""#,
    r#"x = "\U0001F60""#,
    r#"x = "\q""#,
    r#"x = "\u{D800}""#,
];

const LAYOUT: &[&str] = &["let\nx = 1", "x = 1 }", "x = let { y = 1"];

const PARSER: &[&str] = &[
    "x =",
    "f x = (x",
    "x = 1 +",
    "1\nx = 2",
    "module M where\n  1",
    "@pub\nmodule M where\n  x = 1",
    "infixl 12 <+>",
    "infixr 6 +",
    "infixl 6 <+>\ninfixl 7 <+>",
    "x = 1 == 2 == 3",
    "infixl 5 <+>\ninfixr 5 <->\nx = 1 <+> 2 <-> 3",
    "x = 9223372036854775808",
    "codata S = Hd S",
    "trait T a where\n  x : a\n  y = 1",
    "instance PartialEq Int where\n  x : Int",
    "instance PartialEq Int where\n  eq x y = True\n  eq x = True",
    "instance (x : Int) -> Int where\n  x = 1",
    "use M.* (x)",
    "x = #[1, 2; 3]",
    "x = #[1;; 2]",
    "x = #[1,, 2]",
    "f #[a; b] = a",
    "f n with n\n  f n | 1",
    "f n with n\n  f n | 1 = 2\n  g n | 2 = 3",
    "x = (1, 2 +)",
    "f x = case x of\n  1",
    "f x = case x of\n  A y",
    "@pub 1",
    "@pub\n@pub\nx = 1",
    "@pub(pkg)\nuse M",
    "@native\nx = 1",
    "@terminating\nx = 1",
    "@hint\nx = 1",
    "@match_pattern\nx = 1",
    "@test\nx = 1",
    "@export\nx = 1",
    "@seq(nil = A, cons = B)\nx = 1",
    "@allow(1)\nx = 1",
    "@nope\nx = 1",
    "@nope\ndata T = A",
    "@derive(Debug)\nx = 1",
    "@derive(Debug)\ndata T : Type where\n  A : T",
    "@derive_macro(D)\ndata T = A",
    "@derive_macro(Debug)\nf : Data -> List Decl",
    "@cfg(unix)\ninfixl 6 <+>",
    "f n = g n\n  where\n    @pub\n    g k = k",
    "f n = let @cfg(unix) (a, b) = (n, n) in a",
    "@cfg(unix, windows)\nx = 1",
    "@cfg(os)\nx = 1",
    "@cfg(os = \"beos\")\nx = 1",
    "@cfg(not(unix, test))\nx = 1",
    "@cfg(either(unix))\nx = 1",
];

const RENAMER: &[&str] = &[
    "x = y",
    "x = 1\ny = 2\nx = 3",
    "f x x = 1",
    "f : Int -> Int",
    "f [x] 0 = 1",
    "data T = A\nx = A",
    "data T = A\nx = T.B",
    "data T = A\nuse T (B)",
    "use Nowhere",
    "use Std.Collections",
    "effect E where\n  op : () -> Int\nuse E.*",
    "data T = A\nuse T as U",
    "module M where\n  @pub\n  @derive_macro(D)\n  f : Int -> Int\n  f x = x\nuse M.D as E",
    "@derive_macro(D)\nf : Int -> Int\nf x = x\n@derive_macro(D)\ng : Int -> Int\ng x = x",
    "module M where\n  @pub(super)\n  x = 1\n  y = 2\nz = M.y",
    "module A where\n  x = 1\nmodule B where\n  @pub use A (x)\nuse B (x)",
    "module M where\n  x = 1\ny = M.z",
    "module M where\n  x = 1\nuse M (z)",
    "x = Std.Collections.List",
    "module M where\n  x = 1\nmodule M where\n  y = 2",
    "data T = A Int\nx = T { n = 1 }",
    "record P = { a : Int }\nx = P { a = 1, b = 2 }",
    "record P = { a : Int }\nx = P { a = 1, a = 2 }",
    "record P = { a : Int, b : Int }\nx = P { a = 1 }",
    "f p = p.a",
    "f p = { p | a = 1, b = 2 }",
    "f s = s.Hd",
    "s.Hd = 1",
    "x = includeStr 1",
    "x = includeStr \"no-such-file.txt\"",
    "x = includeStr \"../said\"",
    "x = includeStr \"latin-1.txt\"",
    "x = includeStr \"/dev/null\"",
    "pick : Bool -> Int -> Int\npick otherwise n\n  | n < 0 = 0\n  | otherwise = n\npick _ n = 7",
];

/// The passes, each with its programs, in the snapshot `read-<pass>`.
const PASSES: [(&str, &[&str]); 4] = [("lexer", LEXER), ("layout", LAYOUT), ("parser", PARSER), ("renamer", RENAMER)];

pub fn names() -> impl Iterator<Item = String> {
    PASSES.iter().map(|(p, _)| format!("read-{p}"))
}

/// The directory each program is read as a file of, which `includeStr`
/// reads beside.
const BESIDE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/said");

/// What each pass's programs are said to have wrong, checked once for all
/// the tests.
fn said(pass: &str) -> &'static [String] {
    static SAID: OnceLock<Vec<Vec<String>>> = OnceLock::new();
    let said = SAID.get_or_init(|| {
        let checked = |program: &&str| {
            let mut package = PackageSource::single("Main", "Main.idl", program);
            package.root = Some(BESIDE.into());
            drawn(&check_package_with(&package, Deps::default(), &OPTIONS, true))
        };
        PASSES.iter().map(|(_, programs)| in_parallel(programs, checked)).collect()
    });
    &said[PASSES.iter().position(|(p, _)| *p == pass).expect("a pass")]
}

fn hold(pass: &str) {
    let (_, programs) = PASSES.iter().find(|(p, _)| *p == pass).expect("a pass");
    let entry = |(program, drawn): (&&str, &String)| {
        assert!(!drawn.is_empty(), "nothing is wrong with\n{}", quoted(program));
        format!("{}\n{drawn}", quoted(program))
    };
    snapshot(&format!("read-{pass}"), &programs.iter().zip(said(pass)).map(entry).collect::<Vec<_>>().join("\n"));
}

/// Hold a pass to saying everything its source can, `at_least` so many
/// messages, but for `not_said`, each with why.
fn says_all(pass: &str, sources: &[&str], not_said: &[(&str, &str)], at_least: usize) {
    let drawn: Vec<&str> = said(pass).iter().map(String::as_str).collect();
    let looked = all_said(sources, None, &drawn, not_said);
    assert!(looked >= at_least, "only {looked} messages in {sources:?}");
}

#[test]
fn errors_of_the_lexer() {
    hold("lexer");
}

#[test]
fn errors_of_the_layout() {
    hold("layout");
}

#[test]
fn errors_of_the_parser() {
    hold("parser");
}

#[test]
fn errors_of_the_renamer() {
    hold("renamer");
}

#[test]
fn every_message_of_the_lexer_is_said() {
    let why = "known_bug_a_character_of_two_is_said_not_to_end";
    let not_said = [
        ("a character literal must contain exactly one codepoint", "the token of an empty one is another"),
        ("character literal contains more than one codepoint", why),
        ("expected exactly one codepoint between the quotes", why),
        ("for multi-character text", why),
    ];
    says_all("lexer", &["compiler/idyllic-lexer/src/lib.rs"], &not_said, 40);
}

#[test]
fn every_message_of_the_layout_is_said() {
    says_all("layout", &["compiler/idyllic-layout/src/lib.rs"], &[], 5);
}

#[test]
fn every_message_of_the_parser_is_said() {
    let sources = ["compiler/idyllic-parser/src/lib.rs", "compiler/idyllic-parser/src/fixity.rs", "compiler/idyllic-parser/src/cfg.rs"];
    let deep = "compiler/idyllic/tests/limits.rs holds it: the program is too long to show";
    let lost = "known_bug_what_the_parser_would_say_is_lost";
    let not_said = [
        ("this nests more than {} deep", deep),
        ("nested too deeply here", deep),
        ("every pass of the compiler walks a program's structure", deep),
        ("@derive writes Display, Debug, PartialEq and PartialOrd, not", "any other is a derive, which the pipeline looks for"),
        ("{c} {{ ", "no message: how `@derive(Debug)` begins a record's text, `P { x = 1 }`"),
        ("a trait's methods are written as signatures, with no @native", lost),
        ("a trait's parameter is a name", lost),
        ("a trait is declared as `trait Name params where`", lost),
        ("expected '=' or a guard", lost),
        ("a record update says what a field becomes", lost),
    ];
    says_all("parser", &sources, &not_said, 60);
}

#[test]
fn every_message_of_the_renamer_is_said() {
    let not_said = [
        ("it is not a file", "nor is one, a device or a pipe, that git keeps"),
        ("it is larger than the {} MiB includeStr embeds", "a file that large is not kept for this"),
    ];
    says_all("renamer", &["compiler/idyllic-rename/src/lib.rs"], &not_said, 55);
}

/// What the parser says of `program`, all of it.
fn labels(program: &str) -> String {
    let labels = |d: Diagnostic| d.labels.into_iter().map(|l| l.message).collect::<Vec<_>>();
    front(program).diagnostics.into_iter().flat_map(labels).collect::<Vec<_>>().join("\n")
}

/// The lexer has words for `'ab'`, but no token for it to say them of.
#[test]
#[ignore = "known bug: `'ab'` is told \"missing the closing single quote\", which is there"]
fn known_bug_a_character_of_two_is_said_not_to_end() {
    let said = drawn(&pipeline::check("x = 'ab'", &OPTIONS));
    assert!(said.contains("use a string literal"), "x = 'ab'\nis told\n{said}");
}

/// Each of these mistakes has words of its own in the parser, which gave up
/// further on in another reading of the line, and says that instead.
#[test]
#[ignore = "known bug: `trait T (Maybe a) where` is told \"found 'where' expected pattern, operator, something else, ..\""]
fn known_bug_what_the_parser_would_say_is_lost() {
    for (program, says) in [
        ("trait T (Maybe a) where\n  x : Int", "a trait's parameter is a name"),
        ("trait t where\n  x : Int", "a trait is declared as `trait Name params where`"),
        ("trait T a where\n  @native\n  x : a", "a trait's methods are written as signatures, with no @native"),
        ("f = g\n  where\n    g x", "expected '=' or a guard"),
        ("x = { r | y }", "a record update says what a field becomes"),
    ] {
        assert!(labels(program).contains(says), "{program}\nis told\n{}\nand not\n{says}", labels(program));
    }
}

/// A trait's parameter is a lower-case name, whether or not its kind is
/// written.
#[test]
#[ignore = "known bug: `trait T (Int : Type)` is taken, and then \"expected T Int, but this has type T Int\""]
fn known_bug_a_traits_parameter_may_be_upper_case() {
    let program = "trait T (Int : Type) where\n  x : Int";
    assert!(labels(program).contains("a trait's parameter is a name"), "{program}\nis told {:?}", labels(program));
}

/// A type as the checker writes it is one a program can have.
#[test]
#[ignore = "known bug: `(_ : [1] Int) -> Int` is read as a box, `[1] Int`"]
fn known_bug_a_type_is_not_read_back_as_it_is_written() {
    let written = |program: &str| {
        let out = pipeline::check(program, &OPTIONS);
        assert!(!out.has_errors(), "{}\n{}", quoted(program), drawn(&out));
        out.decls[0].1.clone()
    };
    let ty = written("@linear\nf : Int -> Int\nf n = n");
    assert_eq!(written(&format!("f : {ty}\nf n = n")), ty);
}

/// And as a person writes it, an operator between what it is given.
#[test]
#[ignore = "known bug: `Of (A :: ts)` is shown as `Of (:: T A ts)`"]
fn known_bug_an_operator_is_shown_between_what_it_is_given() {
    let program = "data T = A\n\ndata Of : List T -> Type where\n  MkOf : Of Nil\n\nf : {ts : List T} -> Of (T.A :: ts) -> Int\nf _ = 1";
    let out = pipeline::check(program, &OPTIONS);
    assert!(!out.has_errors(), "{}", drawn(&out));
    let ty = &out.decls.iter().find(|(name, _)| name == "f").expect("it has a type").1;
    assert!(ty.contains("A :: ts"), "`f` is shown as\n  {ty}");
}
