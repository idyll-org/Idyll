//! `@export`: functions C may call, which a program of them is built into a
//! library of. A library built here is opened, and its functions called, by
//! an Idyll program through `Std.Ffi`, as C would call them, on Glade and on
//! Silo: what C calls is checked with no C compiler.

use idyllic::pipeline::{self, Evaluation, Options, PackageSource};
use idyllic_diagnostics::OutputStyle;

const OPTS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// The library `src` is built into, by Silo, in a directory of its own.
fn library(src: &str, name: &str) -> std::path::PathBuf {
    let package = PackageSource::single("Lib", "Lib.idl", src);
    let out = pipeline::compile_package(&package, &OPTS);
    assert!(!out.has_errors(), "{src}\n{:#?}", out.diagnostics);
    let cut = out.cut.expect("lowered");
    assert!(idyllic::runtime::is_library(&cut), "{cut}");
    let dir = std::env::temp_dir().join(format!("idyll-exports-{}-{name}", std::process::id()));
    idyllic::runtime::build(&cut, idyllic::runtime::Runtime::Silo, &dir, name).unwrap_or_else(|why| panic!("{why}"))
}

/// A program's value on Glade and on Silo, which must be the one value.
fn value_on_both(src: &str) -> String {
    let package = PackageSource::single("Main", "Main.idl", src);
    let mut seen = Vec::new();
    for runtime in [idyllic::runtime::Runtime::Glade, idyllic::runtime::Runtime::Silo] {
        let out = pipeline::run_package_on(&package, &OPTS, Vec::new(), runtime);
        assert!(out.diagnostics.is_empty(), "{src}\n{:#?}", out.diagnostics);
        match out.evaluation {
            Some(Evaluation::Value(v)) => seen.push(v),
            other => panic!("{src}\nran on {runtime:?} to {other:?}"),
        }
    }
    assert_eq!(seen[0], seen[1], "{src}");
    seen.remove(0)
}

/// The messages of a program that does not check.
fn rejected(src: &str) -> Vec<String> {
    let out = pipeline::run(src, &OPTS);
    assert!(out.has_errors(), "{src} checked");
    out.diagnostics.iter().map(|d| format!("{}: {:?}", d.message, d.labels.iter().map(|l| l.message.clone()).collect::<Vec<_>>())).collect()
}

const CALLER: &str = "use Std.Ffi (Arg, Library, Function, open, function, callInt, callFloat, callUnit)\n\n\
                      bind : Result String a -> (a -> Result String b ! e) -> Result String b ! e\nbind (Ok x) f = f x\nbind (Err e) f = Err e\n\n\
                      call : String -> String -> (Function -> Result String b ! Process) -> Result String b ! Process\n\
                      call lib name f = bind (open lib) (\\l -> bind (function l name) f)\n\n";

/// What C calls is the function: by its own name, or by the one
/// `@export(name)` gives; numbers of each size, and nothing, in and out.
#[test]
fn c_calls_an_exported_function() {
    let lib = library(
        "@export\ntwice : (n : Int32) -> Int32\ntwice n = n * 2\n\n\
         @export(idyll_hypot)\nhyp : (x : Float) -> (y : Float) -> Float\nhyp x y = x * x + y * y\n\n\
         @export\nnothing : (u : ()) -> ()\nnothing u = ()\n\n\
         @export\nsum3 : (a : Int) -> (b : Int) -> (c : Int) -> Int\nsum3 a b c = a + b + c\n",
        "exported",
    );
    let lib = lib.display();
    assert_eq!(
        value_on_both(&format!(
            "{CALLER}(call \"{lib}\" \"twice\" (\\f -> callInt f (Arg.Int 21 :: Nil)), call \"{lib}\" \"idyll_hypot\" (\\f -> callFloat f (Arg.Float 3.0 :: Arg.Float 4.0 :: Nil)), call \"{lib}\" \"sum3\" (\\f -> callInt f (Arg.Int 1 :: Arg.Int 20 :: Arg.Int 300 :: Nil)), call \"{lib}\" \"nothing\" (\\f -> callUnit f (Arg.Int 0 :: Nil)))"
        )),
        "(Ok 42, Ok 25.0, Ok 321, Ok ())"
    );
    // the definition's own name is not the library's, where another is given
    assert_eq!(value_on_both(&format!("{CALLER}case call \"{lib}\" \"hyp\" (\\f -> Ok 0) of {{ Ok n -> False; Err e -> True }}")), "True");
}

/// An export is a function C can call, or it is refused with why.
#[test]
fn what_c_cannot_call_is_not_exported() {
    let refused = |src: &str, why: &str| {
        let said = rejected(src);
        assert!(said.iter().any(|d| d.starts_with("C cannot call this") && d.contains(why)), "{src}\n{said:#?}");
    };
    refused("@export\nname : (n : Int) -> String\nname n = \"x\"\n", "what it answers is not of a type C can take");
    refused("@export\nlen : (s : String) -> Int\nlen s = 1\n", "its argument 1 is not of a type C can pass");
    refused("@export\npick : {a : Type} -> (x : Int) -> Int\npick x = x\n", "it takes something implicit");
    refused("@export\nseven : Int\nseven = 7\n", "it is no function");
    refused(
        "effect Ask where\n  ask : () -> Int\n\n@export\nasked : (u : ()) -> Int ! Ask\nasked u = ask ()\n",
        "it has effects the runtime does not do itself",
    );
    // (`@export` is on a signature)
    assert!(rejected("@export\ndata T = A | B\n1").iter().any(|d| d.contains("@export goes on a function's signature")));
}
