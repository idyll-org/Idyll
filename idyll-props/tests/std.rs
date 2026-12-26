//! The standard library held to plain models of it, in Idyll itself: the
//! `@test`s of `StdProperties/`; and what of Std is
//! known to be wrong and is not fixed yet.

use idyll_props::check;
use idyllic::pipeline::{self, Deps, Evaluation, Options, TestSelection};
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
    let timeout = Some(Duration::from_secs(600 + 120 * check::times()));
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
/// pull request has those about what Silo does its own way, numbers, text and
/// writing in place, and the nightly run (`IDYLL_PROPS_TIMES`) has them all.
#[test]
fn std_is_its_models_as_native_code() {
    let modules: &[Option<&str>] = if check::times() > 1 { &[None] } else { &[Some("InPlace"), Some("Numbers"), Some("Strings")] };
    let run = |of: Option<&'static str>| {
        on_big_stack(move || {
            let (cut, written) = properties(of);
            assert!(written >= 2, "only {written} properties");
            ran(&cut, written, Runtime::Silo)
        })
    };
    let wrong: Vec<String> = std::thread::scope(|s| {
        let runs: Vec<_> = modules.iter().map(|&of| s.spawn(move || run(of))).collect();
        runs.into_iter().filter_map(|run| run.join().unwrap().err()).collect()
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

// --- known bugs --------------------------------------------------------------

/// What `src` comes to, on Glade.
fn value(src: &str) -> String {
    let src = src.to_string();
    on_big_stack(move || {
        let out = pipeline::run(&src, &OPTS);
        let said: Vec<&str> = out.diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert!(said.is_empty(), "{src}\n{said:?}");
        match out.evaluation {
            Some(Evaluation::Value(v)) => v,
            other => panic!("{src}\nran to {other:?}"),
        }
    })
}

/// "Any number of `p` with `sep` between, and maybe one after": the one after
/// is refused, since what looks for another `p` past it has consumed it.
#[test]
#[ignore = "known bug: Std.String.Parse's sepEndBy refuses a separator at the end"]
fn known_bug_sep_end_by_refuses_one_at_the_end() {
    let src = "use Std.String.Parse as P\nuse Std.String.Parse.Char as C\n\n\
               P.runParser (P.sepEndBy (C.char 'a') (C.char ',')) \"a,a,\" |> Std.Result.toMaybe |> Std.Maybe.map (\\v -> Std.Collections.Vector.len v)\n";
    assert_eq!(value(src), "Just 2");
}

/// `round` adds a half and rounds down, and the sum is itself rounded: up to 1
/// just below a half, and to an even number where floats are whole numbers.
#[test]
#[ignore = "known bug: Std.Num.Float.round is one off just below a half, and from 2^52 on"]
fn known_bug_round_is_not_always_the_nearest() {
    let src = "use Std.Num.Float (round)\n\n(round 0.49999999999999994, round 4503599627370497.0, round (0.0 - 4503599627370497.0))\n";
    assert_eq!(value(src), "(0, 4503599627370497, -4503599627370497)");
}

/// `0.0 - x` where `x` is below zero, and `x` itself otherwise, which `-0.0`
/// is not: it is its own answer, and 1 divided by that is below zero.
#[test]
#[ignore = "known bug: Std.Num.Float.abs leaves -0.0 as it is"]
fn known_bug_abs_keeps_the_sign_of_zero() {
    assert_eq!(value("1.0 / Std.Num.Float.abs (0.0 * (0.0 - 1.0))\n"), "inf");
}

/// White space in JSON is a space, a tab and the two line ends (RFC 8259,
/// section 2); the parser's `space1` takes a form feed and a vertical tab too.
#[test]
#[ignore = "known bug: Std.Json reads a form feed and a vertical tab as white space"]
fn known_bug_json_takes_a_form_feed_for_a_space() {
    let src = "use Std.Json (parse)\nuse Std.Result (isErr)\n\n(isErr (parse \"\\u{c}1\"), isErr (parse \"[1,\\u{b}2]\"))\n";
    assert_eq!(value(src), "(True, True)");
}

/// The least `Int` has no opposite, so `abs` of it is below zero.
#[test]
#[ignore = "known bug: formatDuration of the least Int has a minus in every part"]
fn known_bug_the_longest_duration_is_written_as_one() {
    assert_eq!(value("Std.Time.formatDuration (0 - 9223372036854775807 - 1)\n"), r#""-2562047788015:12:55.808""#);
}

/// The same, in `gcd`: `BigInt`'s says 2.
#[test]
#[ignore = "known bug: Std.Num.Int.gcd of the least Int is below zero"]
fn known_bug_a_divisor_of_the_least_int_is_above_zero() {
    assert_eq!(value("Std.Num.Int.gcd (0 - 9223372036854775807 - 1) 6\n"), "2");
}
