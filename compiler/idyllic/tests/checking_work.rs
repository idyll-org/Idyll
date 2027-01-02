//! How much the type checker works out while it checks a program: a value
//! too big to build is left for run time, and a type that takes too long to
//! work out is an error at the definition that has it, where the checker ran
//! until memory ended. `idyllic`, `idyll names` and the language server run
//! the checker on files nobody has read (the Dec 29 audit's TC2-03).

use idyllic::pipeline::{self, CompiledPackage, Deps, Evaluation, ModuleFile, Options, PackageSource};
use idyllic_diagnostics::OutputStyle;
use idyllic_typecheck::work;
use std::time::{Duration, Instant};

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// More than any of these takes, built for debugging and on a busy machine;
/// what ran before they were fixed would take hours.
const SOON: Duration = Duration::from_secs(300);

/// How much work a declaration may take in these, but for one that has what
/// any does: enough for Std, and for what they say is within the limit.
const STEPS: u64 = 2_000_000;

/// `go` on a stack as big as the commands run on (`STACK` in `main.rs`),
/// done soon.
fn soon<T: Send>(go: impl FnOnce() -> T + Send) -> T {
    soon_given(STEPS, go)
}

/// [`soon`], with `steps` to spend.
fn soon_given<T: Send>(steps: u64, go: impl FnOnce() -> T + Send) -> T {
    let started = Instant::now();
    let out = std::thread::scope(|s| std::thread::Builder::new().stack_size(256 << 20).spawn_scoped(s, || work::given(steps, go)).unwrap().join().unwrap());
    let took = started.elapsed();
    assert!(took < SOON, "took {took:?}");
    out
}

/// What compiling `src` says: each message, and the line it is said of,
/// from there.
fn said(src: &str) -> Vec<(String, String)> {
    said_given(STEPS, src)
}

/// [`said`], with `steps` to spend.
fn said_given(steps: u64, src: &str) -> Vec<(String, String)> {
    soon_given(steps, || {
        let out = pipeline::compile(src, &OPTIONS);
        let line = |at: usize| {
            let (file, at) = out.sources.locate(at)?;
            Some(out.sources.file(file).text[at..].lines().next()?.to_string())
        };
        out.diagnostics.iter().map(|d| (d.message.clone(), d.labels.first().and_then(|l| line(l.span.start)).unwrap_or_default())).collect()
    })
}

/// The value `src` comes to, its definitions checking.
fn value(src: &str) -> String {
    soon(|| {
        let out = pipeline::run(src, &OPTIONS);
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>());
        match out.evaluation {
            Some(Evaluation::Value(v)) => v,
            other => panic!("expected a value, got {other:?}"),
        }
    })
}

/// That all that is wrong with `src` is that checking each of `names` takes
/// too much work.
fn too_much(src: &str, names: &[&str]) {
    let said = said(src);
    let found: Vec<&str> = said.iter().map(|(m, _)| m.as_str()).collect();
    let wanted: Vec<String> = names.iter().map(|n| format!("checking {n} takes too much work")).collect();
    assert_eq!(found, wanted, "{src}");
}

/// Equality of two numbers and of two strings, the `n`th Fibonacci number with as many
/// calls, and a count as deep as it is high.
const EQ: &str = "\
data IEq : Int -> Int -> Type where
  Refl : IEq a a

data SEq : String -> String -> Type where
  Same : SEq a a

use IEq.*
use SEq.*

fib : Int -> Int
fib n = if n < 2 then n else fib (n - 1) + fib (n - 2)

count : Int -> Int
count n = if n < 1 then 0 else 1 + count (n - 1)

";

/// Forty strings, each the one before it twice: the last is 2^41 bytes.
fn strings() -> String {
    let more: String = (1..=40).map(|i| format!("@pub\nd{i} : String\nd{i} = stringAppend d{} d{}\n\n", i - 1, i - 1)).collect();
    format!("@pub\nd0 : String\nd0 = \"ab\"\n\n{more}")
}

/// No type asks for any of them, so none is built (the checker asked the
/// machine for the last, and the process was aborted).
#[test]
fn a_string_no_type_asks_for_is_not_built_while_checking() {
    assert_eq!(said(&format!("{}0\n", strings())), []);
}

/// One that a type asks for is built up to a length, and longer, it is left
/// as it is written: `d22`, of 8 MiB, is `d22`, and is not known to be
/// another string.
#[test]
fn a_type_may_name_a_string_too_long_to_build() {
    let about = |wanted: &str| said_given(work::STEPS, &format!("{EQ}{}p : SEq d22 {wanted}\np = Same\n\n0\n", strings()));
    assert_eq!(about("d22"), []);
    let other = about("\"ab\"");
    assert_eq!(other.len(), 1, "{other:?}");
}

/// What is written of `d40` is 2^21 strings of 1 MiB: copying them is work
/// too, and is stopped before memory is out.
#[test]
fn a_type_that_writes_out_too_much_string_is_an_error() {
    too_much(&format!("{EQ}{}p : SEq d40 d40\np = Same\n\n0\n", strings()), &["p"]);
}

/// One short enough is the string it comes to.
#[test]
fn a_type_may_compute_a_string() {
    assert_eq!(value(&format!("{EQ}{}p : SEq d2 \"abababab\"\np = Same\n\n0\n", strings())), "0");
}

/// What a program `app` says that uses a package `Lib` of the module `lib`:
/// each message.
fn said_using(lib: &str, app: &str) -> Vec<String> {
    let package = |name: &str, root: &str| PackageSource {
        name: name.into(),
        version: None,
        linear: false,
        modules: vec![ModuleFile { path: Vec::new(), file: format!("{name}/src/Lib.idl"), text: root.into() }],
        cfg: Default::default(),
        root: None,
    };
    soon(|| {
        let from = idyllic::stdlib::compiled().uniques.end.next_multiple_of(1 << 16);
        let deps = |all: &'static [&'static CompiledPackage], direct: &'static [(&'static str, &'static CompiledPackage)], first_unique| Deps {
            all,
            direct,
            first_unique,
            parts: None,
            tests: None,
            extracting: false,
            debug_info: None,
            parallel_parts: false,
        };
        let out = pipeline::compile_package_with(&package("Lib", lib), deps(&[], &[], from), &OPTIONS);
        assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>());
        let lib: &'static CompiledPackage = Box::leak(Box::new(out.checked.and_then(|c| c.compiled).expect("it compiles")));
        let (all, direct): (&'static [_], &'static [_]) = (Box::leak(Box::new([lib])), Box::leak(Box::new([("Lib", lib)])));
        let out = pipeline::run_package_with(&package("App", app), deps(all, direct, from + (1 << 16)), &OPTIONS, Vec::new());
        out.diagnostics.iter().map(|d| d.message.clone()).collect()
    })
}

/// A package that has them is used, and its strings are not built for that
/// either.
#[test]
fn a_dependencys_strings_are_not_built_to_check_against_it() {
    assert_eq!(said_using(&strings(), "use Lib (d1, d40)\n\nlong = d40\n\nd1\n"), [] as [&str; 0]);
}

/// A value is worked out once and kept, but not what is made do with once
/// the work is spent: an instance's signature, which is checked ahead of
/// everything, asks for `big` first, and what asks for it next is as wrong.
#[test]
fn a_value_that_takes_too_long_is_not_known_the_next_time() {
    let big = format!("{}@pub\nbig : Int\nbig = fib 90\n", EQ.replace("data ", "@pub\ndata ").replace("fib :", "@pub\nfib :"));
    let app = "use Lib (IEq, big)\nuse IEq.*\n\ntrait T (a : Type) where\n  t : a -> Int\n\ninstance T (IEq big 0) where\n  t x = 1\n\np : IEq big 0\np = Refl\n\n0\n";
    assert_eq!(said_using(&big, app), ["checking this instance takes too much work", "checking p takes too much work"]);
}

/// `fib 90` is 2^62 calls: the checker stops, and says which definition
/// asked for it, there (it ran until memory ended).
#[test]
fn a_type_that_takes_too_long_to_work_out_is_an_error() {
    let src = format!("{EQ}p : IEq (fib 90) 0\np = Refl\n\n0\n");
    too_much(&src, &["p"]);
    assert!(said(&src)[0].1.starts_with("p = Refl"), "{:?}", said(&src));
}

/// So it does with as much to spend as any program has, not only with what
/// these tests give it.
#[test]
fn the_limit_any_program_has_is_met() {
    let src = format!("{EQ}p : IEq (fib 90) 0\np = Refl\n\n0\n");
    let said = said_given(work::STEPS, &src);
    assert_eq!(said.iter().map(|(m, _)| m.as_str()).collect::<Vec<_>>(), ["checking p takes too much work"]);
}

/// Each definition has as much to spend as any other, and what is wrong
/// with one after it is still said.
#[test]
fn each_definition_has_its_own_work_to_spend() {
    let src = format!("{EQ}p : IEq (fib 90) 0\np = Refl\n\nq : IEq (fib 91) 0\nq = Refl\n\nr : IEq (fib 10) 55\nr = Refl\n\ns : Int\ns = \"s\"\n\n0\n");
    let said = said(&src);
    let messages: Vec<&str> = said.iter().map(|(m, _)| m.as_str()).collect();
    assert_eq!(messages, ["checking p takes too much work", "checking q takes too much work", "type mismatch"]);
}

/// Within the limit, a type is worked out: `fib 15` is 1,973 calls.
#[test]
fn a_type_that_computes_within_the_limit_checks() {
    assert_eq!(value(&format!("{EQ}p : IEq (fib 15) 610\np = Refl\n\nfib 15\n")), "610");
}

/// And a call no type asks for is not made while checking, whatever it
/// takes.
#[test]
fn a_call_no_type_asks_for_is_not_made_while_checking() {
    assert_eq!(said(&format!("{EQ}n = fib 90\n\nm : Int\nm = let k = fib 90 in k + n\n\n0\n")), []);
}

/// What is not recursive can take as long: each of these calls the one
/// before it twice.
#[test]
fn definitions_that_double_the_work_are_stopped() {
    let more: String = (1..=60).map(|i| format!("h{i} x = h{} (h{} x + 1)\n\n", i - 1, i - 1)).collect();
    too_much(&format!("{EQ}h0 : Int -> Int\nh0 x = x + 1\n\n{more}p : IEq (h60 1) 0\np = Refl\n\n0\n"), &["p"]);
}

/// A count ten million deep would take more stack than there is.
#[test]
fn a_type_that_recurses_too_deep_is_an_error() {
    let said = said_given(work::STEPS, &format!("{EQ}p : IEq (count 10000000) 0\np = Refl\n\n0\n"));
    assert_eq!(said.iter().map(|(m, _)| m.as_str()).collect::<Vec<_>>(), ["checking p takes too much work"]);
}

/// Wherever in a definition the type is, and where what is tried is taken
/// back if it fails.
#[test]
fn work_is_counted_wherever_it_is_done() {
    for (src, name) in [
        ("f : Int -> Int\nf x = let p : IEq (fib 90) 0\n          p = Refl in x\n\n0\n", "f"),
        ("f : Int -> Int\nf x = g x where\n  g : Int -> Int\n  g y = case (the (IEq (fib 90) 0) Refl) of Refl -> y\n\nthe : (a : Type) -> a -> a\nthe a x = x\n\n0\n", "f"),
        ("trait T (a : Type) where\n  t : a -> Int\n\ninstance T (IEq (fib 90) 0) where\n  t x = 1\n\n0\n", "this instance"),
        ("data D : Type where\n  D : IEq (fib 90) 0 -> D\n\n0\n", "D"),
        ("(\\(x : IEq (fib 90) 0) -> 0) Refl\n", "the program's expression"),
    ] {
        let said = said(&format!("{EQ}{src}"));
        assert!(said.iter().any(|(m, _)| m.starts_with("checking ") && m.ends_with(" takes too much work") && m.contains(name)), "{src}\n{said:#?}");
    }
}
