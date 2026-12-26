//! What the Rust compiler does to every program of the corpus, by itself: the
//! formatter sets each out as the same program, and a node's error is placed
//! at the bytes it was written in. (These were in `tests/front.rs` beside the
//! comparisons with front/, the old compiler, and stayed when front/ was
//! removed.)

#[path = "support/tutorial_examples.rs"]
#[allow(dead_code)]
mod tutorial_examples;

#[path = "support/differential.rs"]
#[allow(dead_code)]
mod harness;
use harness::*;

/// A parse dump with what is named after where it is in the text -- an
/// instance with no name of its own, `#instance@<offset>` -- named alike.
fn unplaced(dump: &str) -> String {
    let mut out = String::with_capacity(dump.len());
    let mut rest = dump;
    // a name made up from where something is written: an instance with no
    // name of its own, `_ = e`'s, a section's parameter
    let marks = ["#instance@", "#_@", "#section@"];
    while let Some((at, mark)) = marks.iter().filter_map(|m| rest.find(m).map(|at| (at, m))).min() {
        let (head, tail) = rest.split_at(at + mark.len());
        out.push_str(head);
        rest = tail.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    out.push_str(rest);
    out
}

/// `idyllic_format::format`, on a stack that holds a program's nesting.
fn on_a_stack(src: &str) -> Result<String, usize> {
    keeping_on_a_stack(src).map(|(text, _)| text)
}

/// `idyllic_format::format_keeping`, on a stack that holds a program's
/// nesting: the program set out, and where each item it kept as it was
/// written starts.
fn keeping_on_a_stack(src: &str) -> Result<(String, Vec<usize>), usize> {
    let src = src.to_string();
    let run = std::thread::Builder::new().stack_size(64 << 20).spawn(move || idyllic_format::format_keeping(&src).map_err(|e| e.len()));
    run.expect("a thread").join().expect("the formatter does not panic")
}

/// Programs the formatter once set out as other programs, or as none: a
/// block laid out by its lines with something after it on its last line,
/// which only a break there ends; and fields that are functions.
const FORMAT_CORNERS: &[&str] = &[
    "f : Bool -> Maybe Int -> Int\nf c x = if c then case x of\n    Just y -> y\n  else 1\n",
    "f : Bool -> Maybe Int -> Int\nf c x =\n  if c\n    then case x of\n      Just y -> y\n    else 1\n",
    "f : Maybe Bool -> Int\nf x = if case x of\n    Just y -> y\n  then 1 else 2\n",
    "f : Maybe Int -> Int -> Int\nf x z =\n  let y = case x of\n        Just y -> y\n  in y + z\n",
    "f : Bool -> Bool -> Maybe Int -> Int\nf b c x = if b then if c then case x of\n      Just y -> y\n    else 2\n  else 3\n",
    "f : Bool -> Maybe Int -> Int\nf c x = (if c then case x of\n    Just y -> y\n  else 1) + 2\n",
    "f : Maybe Bool -> Int\nf x = case case x of\n    Just y -> y\n  of\n    True -> 1\n    False -> 0\n",
    "f : Bool -> Maybe Int -> Int\nf c x\n  | case x of\n      Just y -> c\n    = 1\n  | otherwise = 2\n",
    "effect Ask where\n  ask : Int\n\nf : Bool -> (() -> Int ! {Ask}) -> Int\nf c body = if c then handle body () with\n    return x -> x\n  else 0\n",
    "record R = { a : Int, b : Int }\n\nf : Maybe Int -> R\nf x = R { b = 1, a = case x of\n    Just y -> y\n  }\n",
    "f : Maybe Int -> List Int\nf x = #[case x of\n    Just y -> y, 2]\n",
    "data H = MkH (Int -> Int) (String -> Bool) (Int -> Int -> Int) (List (Int -> String)) Int Int Int Int Int Int Int Int Int\n",
    "data H = MkH (Int -> Int) (String -> Bool) | Other (Int -> Int -> Int) (List (Int -> String)) Int Int Int Int Int Int Int Int Int\n",
    "data T -- the type\n  = A (Int -> Int)\n  -- the other\n  | B Int\n",
    "record H = { onKey : Int -> Int, onMouse : String -> Bool, onSomethingElseVeryLong : (Int -> Int -> Int) -> List (Int -> String) }\n",
    "record H = { onKey : Int -> Int, onMouse : String -> Bool, name : String }\n\nh : H\nh = H { onKey = \\k -> k + 1, onMouse = \\s -> s == \"left button pressed\", name = \"a handler with a long name here\" }\n",
    "record H = { onKey : Int -> Int, name : String }\n\nh : H\nh = H { onKey = \\k -> case k of\n    1 -> 2\n    _ -> k, name = \"a\" }\n",
    "data H = MkH (Int -> Int) (String -> Bool)\n\nh : H\nh = MkH (\\k -> k + 100000000000000000) (\\s -> s == \"left button pressed and the mouse moved quite a long way\")\n",
    // a string with holes is never broken, nor is anything in a hole
    "f : Bool -> Int -> String\nf c n = \"the number of the thing that was asked for, which is ${if c then \"yes\" else \"no\"}, and its count is ${showInt (n + 1)}\"\n",
    "g : String -> String\ng s = h \"${s} and some more text after it, long enough that the line is over a hundred columns ${s}\" s\n",
];

/// Programs that call macros, which only the compiler, with the macros
/// expanded, can read as a whole: the formatter keeps each call, and each
/// pattern macro's declaration, as it was written, and sets out the rest
/// as the same tokens. (Lingua's `cli!`, `pass!` and `same!` are of these
/// shapes.)
const MACRO_CORNERS: &[&str] = &[
    "cli! {\n  pub Tool \"tool\" \"A compiler's command line\"\n  version \"1.2.0\"\n  | build \"Build a package\" { path : Maybe String \"the package\" } with Build\n  | repl \"Read entries and evaluate them\" {}\n}\n\nmain : () -> ()\nmain u = u\n",
    "test : () -> ()\ntest u = same!(render (parse \"x\"),   \"x\")\n",
    "macro one where\n  ($x:pat) => Just ($x)\n\nfirstOr : Int -> Maybe Int -> Int\nfirstOr d m =\n  case m of\n    one!{x} -> x\n    _ -> d\n",
    "pass! {\n  resolve : Surface -> Resolved with env : Env\n    | NameRef { ident } ->\n        (case lookupName ident env of\n           Just id -> NameRef { id }\n           Nothing -> NameRef { id = unbound })\n}\n",
    "module M where\n    lang! {\n      tokens { a }\n    }\n    x = q![ 1 +   2 ]\n",
    "f : Int -> Int\nf x =\n      g (h! { a\n        case b of\n          C -> d\n        }) x\n",
    "s : String\ns = \"${quote!(a + b)} and ${x} and some more text, long enough that the line is over a hundred columns wide\"\n",
];

/// The corpus, the formatter's corners, and IdyllBoot/'s modules, which the
/// formatter is run over though the corpus has no place for them.
fn to_set_out() -> Vec<(String, String)> {
    let mut programs = corpus();
    programs.extend(FORMAT_CORNERS.iter().enumerate().map(|(i, src)| (format!("format-corner-{i}"), src.to_string())));
    let repo = repo();
    let mut files = Vec::new();
    idl_files(&repo.join("IdyllBoot"), &mut files);
    files.sort();
    for f in files {
        let name = f.strip_prefix(&repo).unwrap_or(&f).to_string_lossy().replace(['/', '\\'], "-");
        programs.push((name, std::fs::read_to_string(&f).expect("a source file").replace("\r\n", "\n")));
    }
    programs
}

/// This compiler's formatter sets every program out as the same program, and
/// formatting it again changes nothing. A program that calls macros, which
/// the parser alone cannot read, is the same program if it is the same
/// tokens, the layout's among them. And no item is kept as it was written
/// because setting it out changed it (`idyllic_format::format_keeping`).
#[test]
fn every_program_is_set_out_as_the_same_program() {
    for corner in FORMAT_CORNERS {
        assert_ne!(parsed(corner), "(error)", "a corner of the formatter's that does not parse:\n{corner}");
    }
    let mut differ = Vec::new();
    let mut programs: Vec<(String, String)> = to_set_out().into_iter().filter(|(_, src)| parsed(src) != "(error)").collect();
    programs.extend(MACRO_CORNERS.iter().enumerate().map(|(i, src)| (format!("macro-corner-{i}"), src.to_string())));
    for (name, src) in &programs {
        match keeping_on_a_stack(src) {
            Err(_) => differ.push(format!("{name}: not set out")),
            Ok((_, kept)) if !kept.is_empty() => differ.push(format!("{name}: items kept as they were written, at bytes {kept:?}")),
            Ok((once, _)) => {
                let (before, after) = if parsed(src) == "(error)" {
                    (tokens(src), tokens(&once))
                } else {
                    (unplaced(&parsed(src)), unplaced(&parsed(&once)))
                };
                if before != after {
                    differ.push(format!("{name}: read as another program, {}", first_difference(&before, &after)));
                } else if on_a_stack(&once).as_ref() != Ok(&once) {
                    differ.push(format!("{name}: set out again, it changes"));
                }
            }
        }
    }
    assert!(
        differ.is_empty(),
        "{} of {} programs are not set out as the same program:\n{}",
        differ.len(),
        programs.len(),
        differ.iter().take(20).cloned().collect::<Vec<_>>().join("\n")
    );
}

/// An application takes in a closing parenthesis, and an instance, a trait and
/// a definition that ends in a block end with the last thing in it, not at
/// what comes after the blank lines after it.
#[test]
fn a_node_ends_where_it_is_written() {
    let source = idyllic::pipeline::PRELUDE;
    let prelude = program(source).expect("the prelude parses");
    let positive = "data Bad a = Bad (Bad (Bad a))\n";
    assert!(messages(&prelude, positive).starts_with("18-29 "), "{}", messages(&prelude, positive));
    for f in ["f n = h n where\n  h : Int -> Int\n  h x = f x", "f n = case n of\n  0 -> 1\n  _ -> f n"] {
        let sig = "f : Int -> Int\n";
        let said = messages(&prelude, &format!("{sig}{f}\n\n-- a comment\ng : Int\ng = 1\n"));
        assert!(said.lines().any(|l| l.starts_with(&format!("{}-{} f may not terminate", sig.len(), sig.len() + f.len()))), "{said}");
    }
    let trait_ = "trait T (a : Type) where\n  t : a\n";
    let first = "instance T Int where\n  t = 1\n";
    let second = "instance T Int where\n  t = 2\n\n\n";
    let start = trait_.len() + first.len();
    let end = start + second.trim_end().len();
    let overlapping = format!("{trait_}{first}{second}1\n");
    let said = messages(&prelude, &overlapping);
    assert!(said.lines().any(|l| l.starts_with(&format!("{start}-{end} "))), "{said}");
    // (a method's type and the type of reading it off the record)
    let of = "data P : {a : Type} -> a -> Type where\n  MkP : P x\n\n";
    let hidden = "trait U (a : Type) where\n  u : P x -> a";
    let said = messages(&prelude, &format!("{of}{hidden}\n\n\n1\n"));
    let (start, end) = (of.len(), of.len() + hidden.len());
    assert!(said.lines().any(|l| l.starts_with(&format!("{start}-{end} "))), "{said}");
}

/// The bytes a diagnostic is about, as they start its line: where its first
/// label points.
fn place_of(d: &idyllic_diagnostics::Diagnostic) -> String {
    let span = d.labels.first().map_or(idyllic_span::Span::at(0), |l| l.span);
    format!("{}-{} ", span.start, span.end)
}

/// A program's errors, said in words: each diagnostic's place, headline and
/// label (and an overloaded name's candidates), a line each; `(error)` if it
/// does not parse or rename.
fn messages(prelude: &idyllic_ast::Program, src: &str) -> String {
    let Some(p) = program(src) else { return "(error)".to_string() };
    let std = idyllic::stdlib::compiled();
    let uses_std = src.contains("Std");
    let result = if uses_std {
        let modules = [idyllic_rename::ModuleSource { path: Vec::new(), program: &p, dir: None }];
        let first = std.uniques.end.max(idyllic_builtins::FIRST_USER_UNIQUE);
        idyllic_rename::rename_package("Main", &modules, prelude, &[("Std", &std.names)], first, false)
    } else {
        idyllic_rename::rename_module(&p, prelude)
    };
    // what renaming found, each said as it says it
    if !result.errors.is_empty() {
        let said = |d: idyllic_diagnostics::Diagnostic| format!("{}rename: {}", place_of(&d), d.message);
        return result.errors.iter().map(|e| said(e.to_diagnostic())).collect::<Vec<_>>().join("\n");
    }
    let spans = result.spans.clone();
    let module = idyllic_scc::scc_module(result.module);
    let deps: Vec<&idyllic_typecheck::packages::CompiledPackage> = if uses_std { vec![&*std] } else { Vec::new() };
    let checked = idyllic_typecheck::check_module(&module, spans.len(), false, &deps);
    idyllic_typecheck::diagnostics(&checked.errors, &spans)
        .into_iter()
        .map(|d| {
            let place = place_of(&d);
            let line = match d.labels.first() {
                Some(l) => format!("{place}{}: {}", d.message, l.message),
                None => format!("{place}{}", d.message),
            };
            // (a name's candidates are what its message is for)
            if d.message.starts_with("no `") || d.message.starts_with("ambiguous `") {
                format!("{line} | {}", d.help.join("\n").replace('\n', " | "))
            } else if d.message == "the signature leaves something out" {
                // (and what a signature leaves out, how to say it)
                format!("{line} | {}", d.help.join(" | "))
            } else {
                // (and where a type that is any type came from is what that
                // is for)
                let said: Vec<&str> = d.help.iter().map(String::as_str).filter(|h| h.starts_with("nothing in the signature says")).collect();
                if said.is_empty() { line } else { format!("{line} | {}", said.join(" | ")) }
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
