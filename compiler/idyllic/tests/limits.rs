//! How deep a program may nest: one deeper than the limit
//! (`idyllic_parser::depth::LIMIT`) is refused with a diagnostic, before a
//! pass that recurses on it can overflow its stack; and one within it,
//! however it nests, compiles.

use idyllic::pipeline::{self, Evaluation, Options};
use idyllic_diagnostics::OutputStyle;
use std::process::Command;
use std::time::{Duration, Instant};

fn run(src: &str) -> pipeline::Output {
    pipeline::run(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false })
}

/// `value : type`, as the REPL prints it.
fn result(src: &str) -> String {
    let out = run(src);
    let diags: Vec<&str> = out.diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert!(out.diagnostics.is_empty(), "unexpected diagnostics: {diags:#?}");
    match (&out.evaluation, &out.body_type) {
        (Some(Evaluation::Value(v)), Some(ty)) => format!("{v} : {ty}"),
        other => panic!("expected a value, got {other:?}"),
    }
}

/// A program nesting `n` deep, or `n` long, in the way `kind` names.
fn nested(kind: &str, n: usize) -> String {
    let many = |s: &str, sep: &str| vec![s; n].join(sep);
    match kind {
        "list" => format!("#[{}]", many("1", ", ")),
        "array" => format!("#[{};]", many("1", "; ")),
        "plus" => many("1", "+"),
        "cons" => format!("{}::Nil", many("1", "::")),
        "ifs" => format!("{}1{}", "if True then ".repeat(n), " else 2".repeat(n)),
        "app" => format!("f : Int -> Int\nf x = x\n\n{}1{}", "f (".repeat(n), ")".repeat(n)),
        "apps" => format!("f x = x\n\nf{}", " 1".repeat(n)),
        "listnest" => format!("{}1{}", "#[".repeat(n), "]".repeat(n)),
        "interp_flat" => format!("\"{}\"", "${1}".repeat(n)),
        "interp" => format!("{}1{}", "\"${".repeat(n), "}\"".repeat(n)),
        "paren" => format!("{}1{}", "(".repeat(n), ")".repeat(n)),
        "lam" => format!("{}x", "\\x -> ".repeat(n)),
        "let_in" => format!("{}x", "let x = 1 in ".repeat(n)),
        "strcat" => many("\"a\"", " ++ "),
        "pattern" => format!("f : List Int -> Int\nf ({}xs) = 1\nf _ = 0\n\nf []", "x :: ".repeat(n)),
        other => panic!("no such kind of nesting: {other}"),
    }
}

/// Every kind of deep or long input is refused, and said so: by a process
/// of its own, as an overflow aborts the process it is in.
#[test]
fn a_program_nested_too_deeply_is_refused_with_a_diagnostic() {
    let dir = std::env::temp_dir().join(format!("idyllic-limits-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cases = [
        ("list", 100_000),
        ("array", 100_000),
        ("plus", 100_000),
        ("cons", 100_000),
        ("ifs", 100_000),
        ("app", 30_000),
        ("apps", 1_000_000),
        ("listnest", 30_000),
        ("interp_flat", 30_000),
        ("interp", 30_000),
        ("paren", 100_000),
        ("lam", 100_000),
        ("let_in", 100_000),
        ("strcat", 100_000),
        ("pattern", 100_000),
    ];
    for (kind, n) in cases {
        let file = dir.join(format!("{}.idl", idyllic::naming::pascal_case(kind).expect("a name")));
        std::fs::write(&file, nested(kind, n)).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_idyllic")).arg("--no-color").arg(&file).output().unwrap();
        let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.code().is_some(), "{kind} {n}: the compiler was killed ({:?}):\n{said}", out.status);
        assert!(said.contains("Error: this nests more than 24000 deep"), "{kind} {n}:\n{}", &said[..said.len().min(2000)]);
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// The type of `src`, checked (not run): no diagnostics wanted.
fn checked(src: &str) -> String {
    let out = pipeline::check(src, &Options { debug: false, style: OutputStyle::PLAIN, live: false });
    let diags: Vec<&str> = out.diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert!(out.diagnostics.is_empty(), "unexpected diagnostics: {diags:#?}");
    out.body_type.expect("a type")
}

/// Nesting within the limit, however deep, is compiled: the passes after
/// the parser have stack for it.
#[test]
fn a_program_nested_within_the_limit_compiles() {
    assert_eq!(checked(&nested("paren", 23_900)), "Int");
    assert_eq!(checked(&nested("app", 23_900)), "Int");
    assert_eq!(checked(&nested("ifs", 23_900)), "Int");
    assert_eq!(checked(&nested("let_in", 15_900)), "Int");
    assert_eq!(checked(&format!("x : Int\nx = 1\n\nStd.Collections.List.length #[{}]", vec!["x"; 23_900].join(", "))), "Int");
    assert_eq!(checked(&format!("x : Int\nx = 1\n\n{}", vec!["x"; 11_900].join(" + "))), "Int");
    assert_eq!(checked(&format!("x : Int\nx = 1\n\n\"{}\"", "${x}".repeat(11_900))), "String");
    // and run, as deep as the runtime takes
    assert_eq!(result(&nested("interp", 100)), "\"1\" : String");
    assert_eq!(result(&format!("Std.Collections.List.length {}", nested("listnest", 1_000))), "1 : Int");
    assert_eq!(result(&format!("Std.Collections.List.length {}", nested("list", 1_000))), "1000 : Int");
    assert_eq!(result(&format!("Std.Collections.List.length ({})", nested("cons", 1_000))), "1000 : Int");
}

/// An expression nested `n` deep is parsed in time linear in `n`: what an
/// operator chain groups is moved into its tree, not copied at every level
/// (3,900 deep took 3 s to parse, 10,000 deep 47 s).
#[test]
fn a_nested_expression_is_parsed_in_linear_time() {
    let src = nested("app", 3_900);
    let lexed = idyllic_lexer::tokenize(&src);
    let laid = idyllic_layout::layout(&idyllic_span::LineIndex::new(&src), &lexed.tokens);
    let started = Instant::now();
    let parsed = idyllic_parser::parse(src.len(), &laid.tokens);
    let took = started.elapsed();
    assert!(parsed.is_ok(), "{:?}", parsed.err());
    assert!(took < Duration::from_secs(1), "took {took:?}");
}
