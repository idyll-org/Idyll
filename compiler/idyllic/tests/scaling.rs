//! How checking and lowering grow with the size of a program: linearly in
//! the number of its definitions.
//!
//! Everything a definition sees is in scope as it is checked and lowered:
//! the builtins, the standard library and every definition before it. What
//! costs the size of the scope at each step (copying a context, a meta
//! taking a copy of the types in scope, walking every slot to find one)
//! makes a program of `N` definitions cost `N²`: `IdyllBoot/` took minutes, and
//! 2000 small definitions 16 seconds and 1.7 GB. This keeps it linear,
//! comparing a program with four times the definitions of another, which
//! does not depend on how fast the machine is.

use idyllic::pipeline::{self, Options};
use idyllic_diagnostics::OutputStyle;
use std::time::{Duration, Instant};

/// `n` small definitions, each with a `let` and a lambda (so a binder or two
/// is opened, and a meta or two made, in each), and a `main` using some.
fn wide(n: usize) -> String {
    let mut src = String::new();
    for k in 0..n {
        src += &format!("g{k} : Int -> Int\ng{k} x = if x == 0 then 1 else (let y = x - 1 in \\z -> z + y + {k}) 3\n\n");
    }
    let used: Vec<String> = (0..n).step_by((n / 10).max(1)).map(|k| format!("g{k} 2")).collect();
    src + &format!("main : () -> () ! Eff\nmain () = printInt ({})\n", used.join(" + "))
}

fn rss() -> Option<u64> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    statm.split_whitespace().nth(1)?.parse::<u64>().ok().map(|pages| pages * 4096)
}

/// How long checking and lowering `src` takes, if it is done within
/// `most_time` and 1 GB more memory than there was (2000 definitions took
/// 1.7 GB when this grew quadratically); the tests stop here if it is not.
fn lowering_time(src: &str, most_time: Duration) -> Duration {
    let most_memory = rss().unwrap_or(0) + (1 << 30);
    let (done, finished) = std::sync::mpsc::channel();
    let src = src.to_string();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || {
            let start = Instant::now();
            let out = pipeline::compile(&src, &Options { debug: false, style: OutputStyle::PLAIN, live: false });
            let took = start.elapsed();
            assert!(out.diagnostics.iter().all(|d| !d.is_error()), "{:?}", out.diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>());
            assert!(out.cut.is_some(), "not lowered");
            done.send(took).unwrap();
        })
        .expect("a thread");
    let start = Instant::now();
    loop {
        match finished.recv_timeout(Duration::from_millis(50)) {
            Ok(took) => return took,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => panic!("checking or lowering failed"),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
        if start.elapsed() > most_time || rss().is_some_and(|now| now > most_memory) {
            eprintln!("checking and lowering took more than {most_time:?}, or 1 GB more memory: stopping");
            std::process::exit(1);
        }
    }
}

#[test]
fn checking_and_lowering_grow_linearly_with_the_number_of_definitions() {
    // (the standard library compiled first, so as not to count it)
    pipeline::compile("x = 1\n", &Options { debug: false, style: OutputStyle::PLAIN, live: false });
    let (small, large) = (wide(500), wide(2000));
    // the fastest of a few, as what else the machine does only adds
    let fastest = |src: &str| (0..3).map(|_| lowering_time(src, Duration::from_secs(30))).min().unwrap();
    let (t1, t2) = (fastest(&small), fastest(&large));
    // four times the definitions: four times the time if linear (a little
    // less, for what any program costs), sixteen if quadratic (it was 9)
    let ratio = t2.as_secs_f64() / t1.as_secs_f64();
    eprintln!("500 definitions: {t1:?}, 2000: {t2:?}, ratio {ratio:.2}");
    assert!(ratio < 6.0, "2000 definitions took {ratio:.2} times as long as 500 ({t1:?}, {t2:?}): more than linear");
}
