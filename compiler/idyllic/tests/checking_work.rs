//! How much the type checker works a program out while it checks it: a
//! value too big to build, or a type that would take too long to reduce, is
//! a diagnostic (or is left for run time), not a checker that runs out of
//! memory or never ends. The compiler, `idyll names` and the language
//! server run the checker on files nobody has read (TC2-03).

use idyllic::pipeline::{self, Options};
use idyllic_diagnostics::OutputStyle;
use std::time::{Duration, Instant};

const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// What checking `src` (not running it) said, and how long it took.
fn checked(src: &str) -> (Vec<String>, Duration) {
    let started = Instant::now();
    let out = pipeline::compile(src, &OPTIONS);
    let took = started.elapsed();
    let said = out.diagnostics.iter().map(|d| d.labels.first().map_or(d.message.clone(), |l| format!("{}: {}", d.message, l.message))).collect();
    (said, took)
}

/// Forty definitions, each a string appended to itself: the last would be
/// 2^41 bytes. None of them is used, and no type asks for one, so checking
/// builds none so big: a string that long is left to be built at run time,
/// if anything ever asks for it (the checker asked the machine for 2 GiB,
/// and aborted).
#[test]
fn a_string_too_long_to_build_while_checking_is_left_to_run_time() {
    let mut src = String::from("d0 : String\nd0 = \"ab\"\n\n");
    for i in 1..=40 {
        src.push_str(&format!("d{i} : String\nd{i} = stringAppend d{} d{}\n\n", i - 1, i - 1));
    }
    src.push_str("0\n");
    let (said, took) = checked(&src);
    assert!(said.is_empty(), "{said:#?}");
    assert!(took < Duration::from_secs(20), "took {took:?}");
}

/// A type that names `fib 90`, with the naive `fib`: 2^62 calls to work
/// out. The checker stops, and says which definition asked for too much
/// (it ran 21 s and then out of memory).
#[test]
fn a_type_that_takes_too_long_to_work_out_is_an_error() {
    let src = "\
fib : Int -> Int
fib n = if n < 2 then n else fib (n - 1) + fib (n - 2)

data IEq : Int -> Int -> Type where
  IRefl : IEq a a

use IEq.*

p : IEq (fib 90) 0
p = IRefl

0
";
    let (said, took) = checked(src);
    assert!(said.iter().any(|s| s.starts_with("checking p took too much work")), "{said:#?}");
    assert!(took < Duration::from_secs(20), "took {took:?}");
}

/// Within the limit, a type that computes is still worked out: `fib 20`
/// is 6,765, as `IRefl` needs it to be.
#[test]
fn a_type_that_computes_within_the_limit_checks() {
    let src = "\
fib : Int -> Int
fib n = if n < 2 then n else fib (n - 1) + fib (n - 2)

data IEq : Int -> Int -> Type where
  IRefl : IEq a a

use IEq.*

p : IEq (fib 20) 6765
p = IRefl

0
";
    let (said, _) = checked(src);
    assert!(said.is_empty(), "{said:#?}");
}
