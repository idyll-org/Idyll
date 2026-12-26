//! The standard library held to plain models of it, in Idyll itself: the
//! `@test`s of `StdProperties/`; and what of Std is
//! known to be wrong and is not fixed yet.

use idyll_props::check;
use idyllic::pipeline::{self, Deps, Options, TestSelection};
use idyllic::runtime::{self, Running, Runtime};
use idyllic_diagnostics::OutputStyle;
use std::path::PathBuf;
use std::time::Duration;

const OPTS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// Std's types nest, and so do the programs made of them: a stack as big as
/// `idyll`'s own.
fn on_big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new().stack_size(256 << 20).spawn(f).unwrap().join().unwrap_or_else(|why| std::panic::resume_unwind(why))
}

/// The tests of `StdProperties/`, or of its module `of`, as one program of
/// Cut, and how many there are.
fn properties(of: Option<&str>) -> (String, usize) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("StdProperties");
    let package = pipeline::load_package(&dir).unwrap();
    let modules = package.modules.iter().filter(|m| of.is_none_or(|of| m.path == [of]));
    let written = modules.flat_map(|m| m.text.lines()).filter(|l| *l == "@test").count();
    let tests = TestSelection { filter: of.map(|of| format!("{of}.")), exact: false };
    let out = pipeline::compile_package_with(&package, Deps { tests: Some(&tests), ..Deps::default() }, &OPTS);
    assert!(out.diagnostics.is_empty(), "{}", idyllic_diagnostics::render_map(&out.diagnostics, &out.sources, OPTS.style));
    (out.cut.expect("the properties are lowered"), written)
}

/// The program run on `runtime`: `Err` is each test that failed, and what it
/// said, or how the run ended if not by itself.
fn ran(cut: &str, written: usize, runtime: Runtime) -> Result<(), String> {
    let timeout = Some(Duration::from_secs(120 * check::times()));
    let ran = runtime::run(cut, &Running { runtime, timeout, ..Running::default() });
    let printed = ran.printed.replace("\r\n", "\n");
    if printed.contains(&format!("test result: ok. {written} passed; 0 failed")) {
        return Ok(());
    }
    let on = if runtime == Runtime::Silo { " --silo" } else { "" };
    // a test's line, and under one that failed what it said
    let mut failed = Vec::new();
    let mut lines = printed.lines().peekable();
    while let Some(line) = lines.next() {
        if !line.ends_with("... FAILED") {
            continue;
        }
        let mut said = vec![line.to_string()];
        while let Some(more) = lines.next_if(|l| !l.starts_with("test ")) {
            said.push(more.to_string());
        }
        let name = line.trim_start_matches("test ").trim_end_matches(" ... FAILED");
        let (seed, times) = (check::seed(), check::times());
        said.push(format!("run it again:\n  PROPTEST_RNG_SEED={seed} IDYLL_PROPS_TIMES={times} idyll test{on} --path idyll-props/StdProperties {name}"));
        failed.push(said.join("\n"));
    }
    if failed.is_empty() {
        let last = printed.lines().last().unwrap_or("nothing");
        return Err(format!("not every test of {written} ran: {:?}\n{}\nthe last it printed: {last}", ran.outcome, ran.errors));
    }
    Err(failed.join("\n\n"))
}

#[test]
fn std_is_its_models() {
    on_big_stack(|| {
        let (cut, written) = properties(None);
        assert!(written >= 45, "only {written} properties");
        ran(&cut, written, Runtime::Glade).unwrap_or_else(|why| panic!("{why}"));
    });
}

/// The same as native code. Silo takes minutes to build all of them, so a
/// pull request has those about what Silo does its own way, numbers and
/// text, and the nightly run (`IDYLL_PROPS_TIMES`) has them all.
#[test]
fn std_is_its_models_as_native_code() {
    let modules: &[Option<&str>] = if check::times() > 1 { &[None] } else { &[Some("Numbers"), Some("Strings")] };
    for of in modules.iter().copied() {
        on_big_stack(move || {
            let (cut, written) = properties(of);
            assert!(written >= 7, "only {written} properties");
            ran(&cut, written, Runtime::Silo).unwrap_or_else(|why| panic!("{why}"));
        });
    }
}
