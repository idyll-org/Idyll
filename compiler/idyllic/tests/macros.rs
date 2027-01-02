//! Macros written in Idyll (docs/MACROS.md): `name!(..)` runs `name`, a
//! function of a package the program depends on, on the tokens between the
//! brackets while the program is compiled, and what it answers takes the
//! call's place.
//!
//! What the programs compute is found with the reference interpreter, which
//! needs no runtime.

use idyllic::pipeline::{self, CompiledPackage, Deps, ModuleFile, Options, PackageSource};
use idyllic_diagnostics::OutputStyle;

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

const CHUNK: usize = 1 << 16;

fn slot_start(slot: usize) -> usize {
    idyllic::stdlib::compiled().uniques.end.div_ceil(CHUNK) * CHUNK + slot * CHUNK
}

fn package(name: &str, root: &str) -> PackageSource {
    let file = format!("{name}/src/Lib.idl");
    PackageSource { name: name.into(), version: None, linear: false, modules: vec![ModuleFile { path: Vec::new(), file, text: root.into() }], cfg: Default::default(), root: None }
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

/// The package of macros these programs use.
fn macros() -> CompiledPackage {
    let deps = Deps { all: &[], direct: &[], first_unique: slot_start(0), parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false };
    let out = pipeline::compile_package_with(&package("Macros", MACROS), deps, &OPTIONS);
    assert!(out.diagnostics.is_empty(), "{:#?}", diags(&out));
    out.checked.and_then(|c| c.compiled).expect("a package that checks is compiled")
}

/// `root`, compiled against the macros: what was said, and the package if it
/// checked.
fn compile(root: &str) -> (pipeline::Output, Option<CompiledPackage>, CompiledPackage) {
    let lib = macros();
    let deps = Deps { all: &[&lib], direct: &[("Macros", &lib)], first_unique: slot_start(1), parts: None, tests: None, extracting: false, debug_info: None, parallel_parts: false };
    let mut out = pipeline::check_package_with(&package("App", root), deps, &OPTIONS, true);
    let compiled = out.checked.take().and_then(|c| c.compiled);
    (out, compiled, lib)
}

/// What `root`'s expression computes, as the REPL shows it.
fn value(root: &str) -> String {
    let (out, app, lib) = compile(root);
    assert!(!out.diagnostics.iter().any(|d| d.is_error()), "{:#?}", diags(&out));
    let app = app.expect("compiled");
    let linked = pipeline::link_compiled(&[&lib, &app], &OPTIONS);
    let checked = linked.checked.expect("linked");
    let outcome = idyll_eval::evaluate(&checked, 100_000_000).expect("an expression").expect("it runs");
    outcome.answer.expect("plain data")
}

fn errors(root: &str) -> Vec<String> {
    let (out, _, _) = compile(root);
    out.diagnostics.iter().filter(|d| d.is_error()).map(|d| d.labels.first().map_or(d.message.clone(), |l| format!("{}: {}", d.message, l.message))).collect()
}

const MACROS: &str = r#"
use Std.Macro (TokenTree, Expand, Loc, quote)
use Std.Macro.TokenTree.*
use Std.Macro.Datum (Sym, Rec, Tag)
use Std.Macro.Loc.*
use Std.Macro as M
use Std.Collections.List as L
use Std.String as S

-- `endless!(..)`: never
@pub
endless : List TokenTree -> List TokenTree ! Expand
endless ts = if spin 0 == 0 then ts else ts

@terminating
spin : Int -> Int
spin n = spin (n + 1)

-- `vec![a, b, c]`: the list of them
@pub
vec : List TokenTree -> List TokenTree ! Expand
vec ts = consed (M.splitOn "," ts)

consed : List (List TokenTree) -> List TokenTree
consed Nil = M.name "Nil" :: Nil
consed (Nil :: Nil) = M.name "Nil" :: Nil
consed (x :: rest) = M.parens x :: M.punct "::" :: consed rest

-- `twice!(e)`: `vec![e, e]`, which is expanded in turn
@pub
twice : List TokenTree -> List TokenTree ! Expand
twice ts = M.name "vec" :: M.punct "!" :: Group M.Delim.Bracket (L.append ts (M.punct "," :: ts)) Nowhere :: Nil

-- `consts! { a = 1; b = 2 }`: `a : Int` and `a = 1`, and so on, each
-- declared where the call is
@pub
consts : List TokenTree -> List TokenTree ! Expand
consts ts = declaredAll (M.splitOn ";" ts)

declaredAll : List (List TokenTree) -> List TokenTree ! Expand
declaredAll Nil = Nil
declaredAll (d :: rest) = L.append (declared d) (declaredAll rest)

declared : List TokenTree -> List TokenTree ! Expand
declared (Word n at :: Punct "=" eq :: value) = M.punct "@pub" :: M.punct ";" :: Word n at :: M.punct ":" :: M.name "Int" :: M.punct ";" :: Word n at :: Punct "=" eq :: L.append value (M.punct ";" :: Nil)
declared Nil = Nil
declared (t :: rest) = M.failAt (M.spanOf t) "expected name = value"

-- `remember! { x = 5 }` leaves `x` defined; `recall!(x)` is what it was
-- defined as, wherever in the package the two are
@pub
remember : List TokenTree -> List TokenTree ! Expand
remember (Word n at :: Punct "=" eq :: Num v nat :: Nil) = let u = M.defineAs n v in Nil
remember ts = M.fail "expected name = number"

@pub
recall : List TokenTree -> List TokenTree ! Expand
recall (Word n at :: Nil) = case M.lookupAs n of
  Ok v -> Num v at :: Nil
  Err why -> M.failAt at why
recall ts = M.fail "expected a name"

-- `named!(go)`: a name no other expansion has, as a string
@pub
named : List TokenTree -> List TokenTree ! Expand
named (Word n at :: Nil) = Str (M.fresh n) Nowhere :: Nil
named ts = M.fail "expected a name"

-- `noisy!(e)`: `e`, with a warning
@pub
noisy : List TokenTree -> List TokenTree ! Expand
noisy ts = let u = M.warn "noisy" in ts

-- what a block laid out by indentation comes to: how many items it has
@pub
items : List TokenTree -> List TokenTree ! Expand
items (Laid xs at :: Nil) = Num (L.length xs) at :: Nil
items (t :: rest) = items rest
items Nil = M.fail "expected a laid-out block"

-- `square!(e)`: `e * e`, written with `quote!`
@pub
square : List TokenTree -> List TokenTree ! Expand
square ts = quote! { ($ts) * ($ts) }

-- `getter! { name = 3 }`: `get_name : Int` returning it, from a quote with a
-- name made up and one passed through
@pub
getter : List TokenTree -> List TokenTree ! Expand
getter (Word n at :: Punct "=" eq :: value) = let g = Word ("get_" ++ n) at in quote! { @pub; $g : Int; $g = $(value) }
getter ts = M.fail "expected name = value"

-- `pair!(a, b)`: the pattern or expression `(a, b)`
@pub
pair : List TokenTree -> List TokenTree ! Expand
pair ts = case M.splitOn "," ts of
  (a :: b :: Nil) -> quote! { ($a, $b) }
  _ -> M.fail "expected two"

-- `labels!(a, b)`: a string of fresh names, one for each, through `L.map`,
-- whose effects are a variable
@pub
labels : List TokenTree -> List TokenTree ! Expand
labels ts = Str (S.join " " (L.map (\(t : TokenTree) -> M.fresh (M.text t)) (L.filter (\(t : TokenTree) -> M.isPunct "," t == False) ts))) Nowhere :: Nil

-- `doubler! {}`: declares the pattern macro `twice`
@pub
doubler : List TokenTree -> List TokenTree ! Expand
doubler ts = Code "-- written by doubler!\n\nmacro twice where\n  ($x:tt) => $x + $x\n" :: Nil

-- `typed! { k = 7 }`: `k : Int` and `k = 7`, made up and passed through
@pub
typed : List TokenTree -> List TokenTree ! Expand
typed (Word n at :: Punct "=" eq :: value) = Code "@pub" :: M.punct ";" :: Word n at :: Code ": Int" :: M.punct ";" :: Word n at :: Code "=" :: value
typed ts = M.fail "expected name = value"

-- `dollar!()`: a string with a `$` in it, which is not a hole
@pub
dollar : List TokenTree -> List TokenTree ! Expand
dollar ts = Str "a \${b}" Nowhere :: Nil

@pub
notAMacro : Int
notAMacro = 3
"#;

#[test]
fn a_macro_writes_an_expression() {
    assert_eq!(value("use Macros (vec)\n\nvec![1, 2 + 3, 4]\n"), "#[1, 5, 4]");
    assert_eq!(value("use Macros (vec)\n\n(vec![] : List Int)\n"), "#[]");
}

#[test]
fn what_a_macro_writes_is_expanded_in_turn() {
    assert_eq!(value("use Macros (twice, vec)\n\ntwice!(7)\n"), "#[7, 7]");
}

#[test]
fn a_macro_writes_declarations() {
    let root = "use Macros (consts)\n\nconsts! { a = 1; b = a + 1 }\n\na + b\n";
    assert_eq!(value(root), "3");
}

#[test]
fn a_binding_is_found_wherever_it_is_defined() {
    // `recall!` comes first, so it waits until `remember!` has run
    let root = "use Macros (remember, recall)\n\nrecall!(x) + 1\n\nremember! { x = 41 }\n";
    assert_eq!(value(root), "42");
}

#[test]
fn a_binding_never_defined_is_an_error() {
    let errs = errors("use Macros (recall)\n\nrecall!(y)\n");
    assert!(errs.iter().any(|e| e.contains("recall!: nothing is defined as y")), "{errs:#?}");
}

#[test]
fn fresh_names_differ() {
    assert_eq!(value("use Macros (named)\n\n(named!(go), named!(go))\n"), "(\"go'0\", \"go'1\")");
}

#[test]
fn a_laid_out_block_is_one_token() {
    let root = "use Macros (items)\n\nitems!(\n  case 1 of\n    1 -> 2\n    _ -> 3\n  )\n";
    assert_eq!(value(root), "2");
}

#[test]
fn warnings_and_failures_are_at_the_call() {
    let (out, _, _) = compile("use Macros (noisy)\n\nnoisy!(1)\n");
    assert!(out.diagnostics.iter().any(|d| !d.is_error() && d.message.contains("noisy!: noisy")), "{:#?}", diags(&out));
    let errs = errors("use Macros (consts)\n\nconsts! { a = 1; 2 }\n\na\n");
    assert!(errs.iter().any(|e| e.contains("consts!: expected name = value")), "{errs:#?}");
}

#[test]
fn a_macro_must_be_in_scope_and_be_one() {
    let errs = errors("main = vec![1]\n");
    assert!(errs.iter().any(|e| e.contains("no macro vec in scope")), "{errs:#?}");
    let errs = errors("use Macros (notAMacro)\n\nnotAMacro!(1)\n");
    assert!(errs.iter().any(|e| e.contains("notAMacro! could not be run")), "{errs:#?}");
}

#[test]
fn what_a_macro_writes_must_be_idyll() {
    let errs = errors("use Macros (vec)\n\nvec![)]\n");
    assert!(!errs.is_empty());
}

#[test]
fn a_name_touching_bang_without_a_bracket_is_not_a_call() {
    // an effect row written tight against its type is not a macro call
    assert_eq!(value("f : Int -> Int\nf x = x + 1\n\nf 1\n"), "2");
}

#[test]
fn quote_writes_tokens_with_pieces_put_in() {
    assert_eq!(value("use Macros (square)\n\nsquare!(2 + 1)\n"), "9");
    assert_eq!(value("use Macros (getter)\n\ngetter! { answer = 6 * 7 }\n\nget_answer\n"), "42");
}

#[test]
fn a_macro_writes_a_pattern() {
    let root = "use Macros (pair)\n\nf : (Int, Int) -> Int\nf p = case p of\n  pair!(a, b) -> a - b\n\nf (10, 3)\n";
    assert_eq!(value(root), "7");
    let root = "use Macros (pair)\n\ng : Maybe (Int, Int) -> Int\ng m = case m of\n  Just pair!(a, b) -> a + b\n  Nothing -> 0\n\ng (Just (1, 2))\n";
    assert_eq!(value(root), "3");
}

#[test]
fn a_pattern_macro_is_its_rules() {
    let root = "macro list where\n  () => Nil\n  ($x:term) => $x :: Nil\n  ($x:term, $($rest:term),*) => $x :: list!($($rest),*)\n\n(list![1, 2 + 3, 4] : List Int)\n";
    assert_eq!(value(root), "#[1, 5, 4]");
}

#[test]
fn a_pattern_macro_writes_declarations_and_repeats() {
    let root = "macro numbers where\n  ($($n:ident = $v:lit);*) => $(@pub; $n : Int; $n = $v);*\n\nnumbers! { one = 1; two = 2 }\n\none + two\n";
    assert_eq!(value(root), "3");
}

#[test]
fn a_macro_writes_cfg_and_takes_none() {
    // what a macro writes is read with its `@cfg`s (`fast` is not on)
    let root = "macro numbers where\n  ($($n:ident = $v:lit);*) => $(@cfg(not(fast)); $n : Int; $n = $v);*\n\n\
                numbers! { one = 1; two = 2 }\n\n@cfg(fast)\none : Int\none = 10\n\none + two\n";
    assert_eq!(value(root), "3");
    // a macro is expanded before any condition is read, so none goes on one
    let errs = errors("@cfg(fast)\nmacro two where\n  ($a:tt $b:tt) => $a + $b\n\nx : Int\nx = 1\n\nx\n");
    assert!(errs.iter().any(|e| e.contains("@cfg goes on a declaration, not a macro")), "{errs:#?}");
    assert_eq!(errs.len(), 1, "and it is not left on what comes next: {errs:#?}");
}

#[test]
fn a_pattern_macro_says_when_no_rule_matches() {
    let errs = errors("macro two where\n  ($a:tt $b:tt) => $a + $b\n\ntwo!(1)\n");
    assert!(errs.iter().any(|e| e.contains("no rule of two matches 1")), "{errs:#?}");
}

#[test]
fn a_macro_may_call_functions_whose_effects_are_a_variable() {
    assert_eq!(value("use Macros (labels)\n\nlabels!(a, b)\n"), "\"a'0 b'1\"");
}

#[test]
fn a_macro_may_declare_a_pattern_macro() {
    let root = "use Macros (doubler)\n\nsix : Int\nsix = twice!(3)\n\ndoubler! {}\n\nsix\n";
    assert_eq!(value(root), "6");
}

#[test]
fn made_up_code_and_passed_tokens_make_one_declaration() {
    assert_eq!(value("use Macros (typed)\n\ntyped! { k = 7 }\n\nk\n"), "7");
}

#[test]
fn a_string_a_macro_writes_keeps_its_dollar_signs() {
    assert_eq!(value("use Macros (dollar)\n\nStd.String.byteLength dollar!()\n"), "6");
}

/// What `idyllic` says of a program of its own, run by a process of its
/// own, with the environment given: a call budget, say.
fn said(who: &str, src: &str, env: &[(&str, &str)]) -> String {
    let dir = std::env::temp_dir().join(format!("idyllic-macros-{who}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Main.idl");
    std::fs::write(&file, src).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_idyllic")).arg("--no-color").arg(&file).envs(env.iter().copied()).output().unwrap();
    std::fs::remove_dir_all(&dir).ok();
    assert!(out.status.code().is_some(), "killed: {:?}", out.status);
    format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))
}

/// A macro whose answer calls it twice nests no deeper than the limit, and
/// yet runs 2^64 calls: the package's macros may make so many calls, and
/// past that are stopped, said at the call written in the program.
#[test]
fn a_package_may_make_so_many_macro_calls() {
    let src = "macro dup where\n  ($x:tt) => (dup!($x) + dup!($x))\n\n(dup!(1) : Int)\n";
    let out = said("calls", src, &[("IDYLL_MACRO_CALLS", "20")]);
    assert!(out.contains("Error: expanding dup! made more than 20 macro calls"), "{out}");
    assert!(out.contains("Main.idl:4:2"), "{out}");
}

/// A macro whose answer doubles what it is given: the package's macros
/// may be given and write so many tokens, and past that are stopped.
#[test]
fn a_package_may_take_and_write_so_many_tokens() {
    let src = "macro grow where\n  ($($x:tt)*) => grow!($($x)* $($x)*)\n\ngrow!(1)\n";
    let out = said("tokens", src, &[("IDYLL_MACRO_TOKENS", "200")]);
    assert!(out.contains("Error: expanding grow! was given and wrote more than 200 tokens"), "{out}");
}

/// And with nothing said of a budget, it is stopped before the call that
/// would be given too much is compiled: not by the steps a call may take,
/// nor by how deep the program that gives it its tokens nests, both of
/// which are reached only after minutes.
#[test]
fn a_macro_that_doubles_what_it_is_given_is_stopped_by_what_one_call_may_be_given() {
    let src = "macro grow where\n  ($($x:tt)*) => grow!($($x)* $($x)*)\n\ngrow!(1)\n";
    let out = said("doubling", src, &[]);
    assert!(out.contains("Error: expanding grow! gave one call more than 8000 tokens"), "{out}");
    assert!(out.contains("Main.idl:4:1"), "{out}");
    assert!(!out.contains("steps") && !out.contains("nests more than"), "{out}");
}

/// A macro that never ends is stopped by the steps a call may take, and no
/// call of the package is run after it, each to take as many in turn.
#[test]
fn no_macro_is_run_after_one_that_did_not_finish() {
    let (out, ..) = compile("use Macros (endless)\n\na : Int\na = endless!(1)\n\nb : Int\nb = endless!(2)\n\na + b\n");
    let unfinished: Vec<String> = diags(&out).into_iter().filter(|d| d.contains("did not finish")).collect();
    assert_eq!(unfinished, ["endless! did not finish: it took more than 200000000 steps: this call"]);
}
