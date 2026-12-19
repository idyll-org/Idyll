//! The compiler written in Idyll, `boot/`, checked against this one, pass by
//! pass, as `front/` is (`tests/front.rs`): each pass of `boot/` writes what
//! it made as text, a dump after a line `== <file>`, and the same pass here
//! is written the same way, over every program of the corpora and
//! `boot/`'s own sources.
//!
//! `boot/` is built once a run, as native code, by this compiler
//! (`idyllic boot -o ..`), which needs the `meadow` on the path for Silo;
//! with none, the tests say so and pass. `IDYLL_BOOT_SKIP` says not to try.

use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

#[path = "support/tutorial_examples.rs"]
#[allow(dead_code)]
mod tutorial_examples;

#[path = "support/front.rs"]
#[allow(dead_code)]
mod harness;
use harness::*;

/// `boot/`, built natively by this compiler, once: its executable, or why
/// there is none.
fn boot() -> Result<PathBuf, String> {
    static BUILT: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    BUILT
        .get_or_init(|| {
            if std::env::var_os("IDYLL_BOOT_SKIP").is_some() {
                return Err("no meadow wanted here (IDYLL_BOOT_SKIP): boot/ was not built".to_string());
            }
            Command::new(meadow())
                .arg("--version")
                .output()
                .map_err(|e| format!("no meadow to build boot/ with ({e})"))?;
            let dir = repo().join("boot");
            let target = dir.join("target");
            std::fs::create_dir_all(&target).map_err(|e| format!("no {} for boot/ ({e})", target.display()))?;
            let exe = target.join(format!("IdyllBoot{}", std::env::consts::EXE_SUFFIX));
            let out = Command::new(env!("CARGO_BIN_EXE_idyllic"))
                .arg(&dir)
                .arg("-o")
                .arg(&exe)
                .output()
                .map_err(|e| format!("idyllic did not start ({e})"))?;
            if !out.status.success() {
                return Err(format!(
                    "boot/ did not build:\n{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                ));
            }
            Ok(exe)
        })
        .clone()
}

/// Every program of the corpora, and `boot/`'s own sources.
fn programs() -> Vec<(String, String)> {
    let mut out = corpus();
    let repo = repo();
    let mut files = Vec::new();
    idl_files(&repo.join("boot"), &mut files);
    files.sort();
    for f in files {
        let name = f.strip_prefix(&repo).unwrap_or(&f).to_string_lossy().replace(['/', '\\'], "-");
        let text = std::fs::read_to_string(&f).expect("a source file").replace("\r\n", "\n");
        out.push((name.trim_end_matches(".idl").to_string(), text));
    }
    out
}

#[test]
fn boot_lexes_and_lays_out_as_this_compiler_does() {
    agree_on(boot(), &["tokens"], &[], &programs(), tokens, |d| d.to_string());
}

/// What the corpus has few of or none: the corners of the lexical grammar,
/// where logos's longest match and priorities decide, and the strings with
/// holes the Rust lexer reads by hand.
const LEXICAL_CORNERS: &[&str] = &[
    // keywords, and names that start with them
    "let letter in inside of off where whereas _ _x x_ inf infinity Type Types",
    // qualified names, and what stops one
    "Nat.Z Std.List.map A.B.c A.b.C A. A.1 Type.x M._ p.x",
    // operators, punctuation and comments
    "-> ->> :: : . .. <- <-- => =>> | || @ @@ ! !! \\ \\\\ ~ ^ ?x ?X ?? ?",
    "a --> b\nc -- d\n|-- e\n--\n---- f\ng :-- h",
    // numbers
    "0 00 007 0b101 0b2 0o17 0o8 0x1F 0xg 1.5 1. .5 0..1 1.5.3 12abc",
    // strings and characters, closed and not
    "\"a\" \"a\\\"b\" \"a\\\\\" \"open\n'c' '\\n' 'ab' '' ' '\\\n'é' \"é\" 'é",
    "\"a\\\nb\"",
    // strings with holes
    "\"a ${x} b ${f \"y\" 'c'} c\" \"${}\" \"${ }\" \"${x\" \"a ${ {x} } b\" \"${xs'}\"",
    "\"never ${closed\nx = 1",
    "\"\\${not a hole}\" \"$ {x}\" \"${\"${x}\"}\"",
    // backticks, closed and not
    "a `div` b `M.f` `M.` `x y` ` `1",
    // characters no token starts with, and spaces of every kind
    "x ¬ y ∞ → z\x0cw\x05v\x0bu\r\nt\rs",
    // layout around all of it
    "f = let x = 1\n        y = 2\n  in x\ng = case x of\n  A -> (case y of\n    B -> 1)\n  C -> #[1;\n 2]\nh = { a = 1 }\n",
    "data V where\nx = 1\nf = let { a = 1 }\n in a\ng = do\n  }\n",
    "f x = let\n",
    "where",
    "",
];

/// What the corpus has few of: the ways a program is refused (attributes
/// where they do not go, or twice; separators; numbers out of range;
/// desugarings that do not fit), and forms it reads once or twice.
const PARSE_CORNERS: &[&str] = &[
    "@native\ndata T = A",
    "@seq(nil = N, cons = C)\nf : Int",
    "@pub(pkg)\nuse M",
    "@pub\nuse M (a, (+), (::), T)",
    "@pub\n@pub\nf : Int",
    "@terminating\nf x = x",
    "@terminating\n1 + 1",
    "@linear\nf : Int\n@linear\ng : Int",
    "@test\nf : () -> ()\n@hint\ng : Int\n@export(c_f)\nh : Int -> Int\n@extract\nk : Int -> Int",
    "@export\n@extract\nk : Int -> Int",
    "1 + 1\nf x = x",
    "module M where\n  f = 1\n  2",
    "@pub\nmodule M where\n  f = 1",
    "module M where { f = 1; g = 2 }\nx = M.f",
    "use M.* as N",
    "use M.* (a)",
    "use A.B.C as D (e, F)",
    "x = (1, 2 +)",
    "x = #[1, 2; 3]",
    "x = #[1;; 2]",
    "x = #[;]\ny = #[1;]\nz = #[,]\nw = #[]",
    "f #[a; b] = a",
    "x = 9223372036854775807\ny = 9223372036854775808",
    "x = 0x7FFFFFFFFFFFFFFF\ny = 0xFFFFFFFFFFFFFFFF",
    "infixl 10 <+>",
    "infixl 6 <+>, (<->), `plus`\nx = a <+> b <-> c `plus` d",
    "infixl 6 +",
    "infixr 6 <+>\ninfixl 6 <->\nx = a <+> b <-> c",
    "x = a == b == c",
    "x = a :: b ++ c :: d",
    "x = { p | y }\nz = { p | y, w = 2 }",
    "trait C a where\n  m : a -> Int\n  n x = 1",
    "trait C (f : Type -> Type) => D a where\n  Elem : Type\n  get : a -> Elem\n  def : Int\n  def = 1",
    "trait 3 where\n  m : Int",
    "instance C Int where\n  m : Int",
    "instance C Int where\n  m x = 1\n  m x y = 2",
    "instance loud : C Int where\n  m = 1",
    "instance C a => C (List a) where\n  m (x :: xs) = 1\n  m Nil = 0\n  n | True = 1",
    "instance 3 where\n  m = 1",
    "@derive(Display, Debug, PartialEq, PartialOrd)\ndata T a (b : Nat) = A | B a Int | C (T a b)",
    "@derive(Show)\ndata T = A",
    "@derive(Display)\ndata T where\n  A : T",
    "@derive(Display)\nf : Int",
    "effect St s (t : Type) = {State s, Div | e}\neffect E where\n  @many op : Int -> Int\n  other : () -> ()",
    "f x = let [y] = x in y\ng = let { [y] = x } in y",
    "f = \\{a} @{b} x [y] () (z w : [1] Int) (v : (s, r) a) _ -> x",
    "f : {a : Type} -> {auto d : Show a} -> (x y : [] a) -> (z : (f y) a) -> Int ! {Log, Div | e}",
    "f x@(Just y) {z} @{w} .(g h) .k [u] #[a, b] (p, q) P { x, y = Nil } = 1",
    "f Nil impossible\ng x : Int impossible\nh = case x of\n  Nil impossible\n  x impossible",
    "x = handle e with\n  return y -> y\n  op a k -> k a",
    "x = \"a ${y :?} b ${z} c ${w:?}\"",
    "x = p.a.b (f x).c {Int} @{d}",
    "Matrix : Nat -> Type\nMatrix n = Vec n Int\n_ = putStrLn \"a\"",
    "Z + m = m\nS n + m = S (n + m)\na `plus` b = 1\na `M.plus` b = 1",
    "f x | x > 0 = 1\n    | otherwise = 0\n  where y = 1\n        z = 2",
    "x = [] \ny = [1..2]\nz = (+)\nw = (:: xs)\nv = (`div` 2)\nu = (a `div`)",
    "x : Int = 1",
    "f x",
    "data T = A | B Int String | (:+:) T T\ndata V : Type -> Type where\n  N : V a\n  (:>) : a -> V a -> V a",
    "record P a = { x : a, y : Type, z : x }\nrecord Q = { }",
    "@seq(nil = Nil, cons = (::))\ndata L a = Nil | (::) a (L a)",
];

#[test]
fn boot_lexes_the_corners_as_this_compiler_does() {
    let programs: Vec<(String, String)> =
        LEXICAL_CORNERS.iter().enumerate().map(|(i, src)| (format!("corner-{i:02}"), src.to_string())).collect();
    agree_on(boot(), &["tokens"], &[], &programs, tokens, |d| d.to_string());
}

#[test]
fn boot_parses_the_corners_as_this_compiler_does() {
    let programs: Vec<(String, String)> = LEXICAL_CORNERS
        .iter()
        .chain(PARSE_CORNERS)
        .enumerate()
        .map(|(i, src)| (format!("corner-{i:02}"), src.to_string()))
        .collect();
    agree_on(boot(), &["parse"], &[], &programs, parsed, |d| d.to_string());
}

#[test]
fn boot_parses_as_this_compiler_does() {
    agree_on(boot(), &["parse"], &[], &programs(), parsed, |d| d.to_string());
}
