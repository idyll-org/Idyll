//! A program built to be debugged (`idyllic --debug-info`,
//! `pipeline::compile_debuggable`): its Cut says where each step of it was
//! written, `@S:a-b s`, in the files `source S = "path"` declares, and what
//! the source calls its binders and definitions (`docs/DEBUGGER.md`, and
//! Glade's `docs/CUT.md`, "Positions and names"). Without the positions and
//! names it is the program built otherwise, to the byte; and it runs as that
//! does.

use idyllic::pipeline::{self, Evaluation, Options, PackageSource};
use idyllic_diagnostics::OutputStyle;
use std::path::{Path, PathBuf};

const OPTS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// A program of a few definitions, with a step of each kind: a function's
/// body, a call, the branches of an `if`, the arms of a `match`, a handler's
/// clauses, a `let` that computes, and a top-level value's body.
const PROGRAM: &str = "\
double : Int -> Int
double x = x + x

pick : Int -> String
pick n = if n > 3 then \"big\" else \"small\"

data Shape = Circle Int | Square Int

use Shape.*

area : Shape -> Int
area s = case s of
  Circle r -> 3 * r * r
  Square w -> w * w

effect Ask where
  ask : () -> Int

asked : () -> Int ! Ask
asked u = ask () + 1

answer : Int
answer = handle asked () with
  return x -> x * 2
  ask v k -> k 20

total : Int
total = area (Square 3) + answer

main : () -> () ! Console
main u =
  let y = double total
      z = y + 1
  in writeLine (pick z)
";

/// A package called `App` of `src` alone, in a directory of its own.
fn package(name: &str, src: &str) -> (PackageSource, PathBuf) {
    let dir = std::env::temp_dir().join(format!("idyll-debug-info-{name}-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("src")).expect("makes the package");
    std::fs::write(dir.join("Idyll.toml"), "[package]\nname = \"App\"\n").expect("writes the manifest");
    std::fs::write(dir.join("src/Main.idl"), src).expect("writes the module");
    let package = pipeline::load_package(&dir).expect("reads the package");
    (package, dir)
}

/// The program as Cut, built to be debugged, and as it is otherwise.
fn both(package: &PackageSource, dir: &Path) -> (idyllic_cut::Program, idyllic_cut::Program) {
    let lowered = |out: pipeline::Output| {
        assert!(!out.has_errors(), "{:#?}", out.diagnostics);
        let mut checked = out.checked.expect("checked");
        idyllic_cut::lower::lower(&mut checked, "Main").unwrap_or_else(|why| panic!("{why:?}"))
    };
    (lowered(pipeline::compile_debuggable(package, dir, &OPTS)), lowered(pipeline::compile_package(package, &OPTS)))
}

/// `@S:a-b `, the position of the first `text` after `after` in `src`.
fn at(src: &str, after: &str, text: &str) -> String {
    let from = src.find(after).unwrap_or_else(|| panic!("{after:?} is in the program"));
    let start = from + src[from..].find(text).unwrap_or_else(|| panic!("{text:?} is after {after:?}"));
    format!("@idyll:App/\"src/Main.idl\":{start}-{} ", start + text.len())
}

fn has(text: &str, part: &str) {
    assert!(text.contains(part), "expected\n{part}\nin\n{text}");
}

#[test]
fn a_program_to_debug_says_where_each_step_was_written() {
    let (package, dir) = package("steps", PROGRAM);
    let (debug, _) = both(&package, &dir);
    let text = debug.to_string();
    let src = PROGRAM;
    // the file, by a symbol of the package's, at its path
    let path = dir.join("src/Main.idl").canonicalize().expect("the file is there");
    has(&text, &format!("source idyll:App/\"src/Main.idl\" = \"{}\"", path.display()));
    // a function's body
    has(&text, &format!("{}prim add(", at(src, "double x =", "x + x")));
    // an `if`: the whole body, the call that tests, each branch
    has(&text, &at(src, "pick n =", "if n > 3 then \"big\" else \"small\""));
    has(&text, &format!("{}idyll:Prelude/intGt(", at(src, "pick n =", "n > 3")));
    has(&text, &format!("{}<\"big\" |", at(src, "pick n =", "\"big\"")));
    has(&text, &format!("{}<\"small\" |", at(src, "pick n =", "\"small\"")));
    // a `match`'s arms
    has(&text, &at(src, "Circle r ->", "3 * r * r"));
    has(&text, &at(src, "Square w ->", "w * w"));
    // a handler's clauses, its `return` too, and the call it handles
    has(&text, &at(src, "return x ->", "x * 2"));
    has(&text, &at(src, "ask v k ->", "k 20"));
    has(&text, &format!("{}idyll:App/asked(", at(src, "answer = handle", "asked ()")));
    // a top-level value's body, which computes
    has(&text, &at(src, "total =", "area (Square 3) + answer"));
    // (the call, what it is given computed first)
    has(&numbers_left_out(&text), &format!("{}<idyll:App/Shape.Square(3) | μ̃ v_N: ptr.\n    idyll:App/area(", at(src, "total =", "area (Square 3)")));
    // a `let` whose right side computes, by the whole of it; and one that is
    // a call, by the call
    has(&text, &at(src, "z = ", "z = y + 1"));
    has(&text, &format!("{}idyll:App/double(", at(src, "let y =", "double total")));
    // a call of the prelude's, given the value of another
    has(&text, &at(src, "in writeLine", "writeLine (pick z)"));
    has(&text, &format!("{}idyll:App/pick(", at(src, "in writeLine", "pick z")));
    // no constructor applied is a step, nor a primitive (`3 * r * r` is a
    // step as an arm, and not as each multiplication)
    assert!(!text.contains(&at(src, "total =", "Square 3")), "{text}");
    assert!(!text.contains(&at(src, "Circle r ->", "3 * r")), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_program_to_debug_says_what_its_names_are() {
    let (package, dir) = package("names", PROGRAM);
    let (debug, _) = both(&package, &dir);
    let text = debug.to_string();
    let numbered = |t: &str| numbers_left_out(t);
    let text = numbered(&text);
    // a definition by its name, and its parameters by theirs, with their types
    has(&text, "def idyll:App/double @\"double\" (x_N: i64 @\"x\" \"Int\"; k_N: ptr) ! {} =");
    has(&text, "def idyll:App/area @\"area\" (s_N: ptr @\"s\" \"Shape\"; k_N: ptr)");
    // a constructor's fields, as an arm binds them
    has(&text, "idyll:App/Shape.Circle(r_N: i64 @\"r\" \"Int\") =>");
    // a `let`'s
    has(&text, "μ̃ y_N: i64 @\"y\" \"Int\".");
    has(&text, "μ̃ z_N: i64 @\"z\" \"Int\".");
    // a handler's `return`'s
    has(&text, "return(x_N: i64 @\"x\" \"Int\"; k_N: ptr) =>");
    // a top-level value
    has(&text, "val idyll:App/total @\"total\" : i64 =");
    // the prelude's, by their names there
    has(&text, "def idyll:Prelude/writeLine @\"writeLine\" (s_N: str @\"s\" \"String\"; k_N: ptr)");
    // what the compiler made is shown by nothing
    has(&text, "def idyll:Main/\"#entry\" (; k_N: ptr) =");
    // and a temporary has no name to show
    assert!(!text.contains("v_N: bool @"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_local_function_is_shown_by_its_name_and_a_types_by_how_idyll_writes_it() {
    let src = "use Std.Collections.List (map)\n\n\
               shout : List String -> List String\n\
               shout words =\n  let loud = \\(w : String) -> w ++ \"!\"\n  in map loud words\n\n\
               shout (\"a\" :: Nil)\n";
    let (package, dir) = package("local", src);
    let (debug, _) = both(&package, &dir);
    let text = numbers_left_out(&debug.to_string());
    has(&text, "def idyll:App/shout @\"shout\" (words_N: ptr @\"words\" \"List String\"; k_N: ptr)");
    has(&text, "apply @\"loud\"(w_N: str @\"w\" \"String\"; k_N: ptr)");
    // Std's, by its package's name and its own
    has(&text, "@\"Std.Collections.List.map\"");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pipe_to_debug_is_the_call_it_makes() {
    // the call a pipe makes is a step where the pipe was written, and no
    // object is made of the stage written after it
    let src = "scale : Int -> List Int -> List Int\nscale k Nil = Nil\nscale k (x :: xs) = x * k :: scale k xs\n\n\
               total : List Int -> Int\ntotal Nil = 0\ntotal (x :: xs) = x + total xs\n\n\
               main : () -> () ! Console\nmain u = println (1 :: 2 :: Nil |> scale 2 |> scale 3 |> total)\n";
    let (package, dir) = package("pipes", src);
    let (debug, plain) = both(&package, &dir);
    let text = debug.to_string();
    assert!(!text.contains("\"|>\"") && !text.contains("cocase"), "{text}");
    assert_eq!(debug.stripped().to_string(), plain.to_string());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_program_to_debug_is_the_program_without_its_positions() {
    let (package, dir) = package("same", PROGRAM);
    let (debug, plain) = both(&package, &dir);
    assert!(!debug.sources.is_empty() && !debug.names.is_empty());
    assert!(plain.sources.is_empty() && plain.names.is_empty());
    assert_eq!(debug.stripped().to_string(), plain.to_string());
    // and it reads back as it was written, positions and names and all
    let read = idyllic_cut::parse::program(&debug.to_string()).expect("reads back");
    assert_eq!(read.to_string(), debug.to_string());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_program_to_debug_runs_on_glade_as_it_does_otherwise() {
    // (which reads its positions and names, and runs it as it would the
    // program without them)
    let (package, dir) = package("runs", PROGRAM);
    let debug = pipeline::run_debuggable(&package, &dir, &OPTS, Vec::new(), idyllic::runtime::Runtime::Glade);
    let plain = pipeline::run_package(&package, &OPTS, Vec::new());
    assert!(!debug.has_errors(), "{:#?}", debug.diagnostics);
    assert!(debug.cut.as_deref().is_some_and(|c| c.contains("@idyll:App/\"src/Main.idl\":")), "{:?}", debug.cut);
    assert!(!matches!(debug.evaluation, Some(Evaluation::Failed(_))), "{:?}", debug.evaluation);
    assert_eq!(debug.evaluation, plain.evaluation);
    assert_eq!(debug.printed, plain.printed);
    assert_eq!(plain.printed, "big\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every program of a corpus, built to be debugged, is the program built
/// otherwise once its positions and names are taken off: no pass decides
/// otherwise for a term that has a position on it. (Built otherwise, the
/// compiler puts none in, so its Cut is what it was before there were
/// any.) Those with calls of their own, or definitions, have positions.
fn the_same_built_to_be_debugged(corpus: &str, at_least: usize, placed_at_least: usize) {
    let dir = std::env::temp_dir();
    let (mut compared, mut placed, mut differ) = (0, 0, Vec::new());
    for src in corpus.replace("\r\n", "\n").split("\n%%%\n") {
        let package = PackageSource::single("Main", "Main.idl", src);
        let plain = pipeline::compile_package(&package, &OPTS);
        if plain.has_errors() || plain.checked.as_ref().and_then(|c| c.program.as_ref()).is_none() {
            continue;
        }
        let debug = pipeline::compile_debuggable(&package, &dir, &OPTS);
        assert!(!debug.has_errors(), "a program that checks checks built to be debugged:\n{src}\n{:#?}", debug.diagnostics);
        let lower = |out: pipeline::Output| {
            let mut checked = out.checked.expect("checked");
            idyllic_cut::lower::lower(&mut checked, "Main")
        };
        let first = src.lines().next().unwrap_or("").to_string();
        match (lower(debug), lower(plain)) {
            (Ok(debug), Ok(plain)) => {
                compared += 1;
                placed += usize::from(!debug.sources.is_empty());
                if debug.stripped().to_string() != plain.to_string() {
                    differ.push(first);
                }
            }
            (Err(a), Err(b)) if a == b => {}
            (a, b) => differ.push(format!("{first}: {:?} / {:?}", a.err(), b.err())),
        }
    }
    assert!(differ.is_empty(), "{} of {compared} differ:\n{}", differ.len(), differ.join("\n"));
    assert!(compared >= at_least && placed >= placed_at_least, "{compared} compared, {placed} with positions");
}

#[test]
fn every_handwritten_program_is_the_same_built_to_be_debugged() {
    the_same_built_to_be_debugged(include_str!("corpus/handwritten.txt"), 150, 120);
}

#[test]
fn every_program_of_the_tutorial_is_the_same_built_to_be_debugged() {
    the_same_built_to_be_debugged(include_str!("corpus/tutorial.txt"), 40, 12);
}

#[test]
fn every_program_of_type_families_is_the_same_built_to_be_debugged() {
    the_same_built_to_be_debugged(include_str!("corpus/families.txt"), 330, 300);
}

#[test]
fn every_idiom_is_the_same_built_to_be_debugged() {
    the_same_built_to_be_debugged(include_str!("corpus/idioms.txt"), 95, 95);
}

/// `n_12` as `n_N`: fresh names, with their numbers left out.
fn numbers_left_out(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '_' && chars.peek().is_some_and(|d| d.is_ascii_digit()) {
            while chars.peek().is_some_and(|d| d.is_ascii_digit()) {
                chars.next();
            }
            out.push('N');
        }
    }
    out
}

