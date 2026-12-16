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

#[test]
fn boot_lexes_the_corners_as_this_compiler_does() {
    let programs: Vec<(String, String)> =
        LEXICAL_CORNERS.iter().enumerate().map(|(i, src)| (format!("corner-{i:02}"), src.to_string())).collect();
    agree_on(boot(), &["tokens"], &[], &programs, tokens, |d| d.to_string());
}
