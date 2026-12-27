//! Running a property.
//!
//! The same cases every run, unless asked otherwise: what a pull request is
//! told does not depend on luck, and a failure is there the next time it is
//! run. The nightly run asks otherwise, with a seed of its own and more
//! cases, and what it finds is run again with the seed it says.
//!
//! | variable | what it says |
//! |---|---|
//! | `PROPTEST_RNG_SEED` | the seed: a number, 1 if it is not set |
//! | `IDYLL_PROPS_TIMES` | how many times as many cases as a pull request runs |

use crate::known;
use crate::mutate::{self, Mutant};
use proptest::strategy::Strategy;
use proptest::test_runner::{Config, RngSeed, TestCaseError, TestError, TestRunner};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

fn number(name: &str) -> Option<u64> {
    std::env::var(name).ok().map(|v| v.parse().unwrap_or_else(|_| panic!("{name}={v} is not a number")))
}

/// The seed this run draws from.
pub fn seed() -> u64 {
    number("PROPTEST_RNG_SEED").unwrap_or(1)
}

/// How many times as many cases as a pull request's run.
pub fn times() -> u64 {
    number("IDYLL_PROPS_TIMES").unwrap_or(1).max(1)
}

fn config(cases: u32) -> Config {
    Config {
        cases: cases.saturating_mul(u32::try_from(times()).unwrap_or(u32::MAX)),
        rng_seed: RngSeed::Fixed(seed()),
        // a failure says its seed, and is minimized; nothing is written
        failure_persistence: None,
        max_shrink_iters: 2_000,
        // (a failure on Silo builds each smaller program it tries)
        max_shrink_time: 240_000,
        max_global_rejects: 1_000_000,
        ..Config::default()
    }
}

/// How long reading or checking one program may take before it is said to be
/// stuck.
const STUCK: Duration = Duration::from_secs(120);

/// The same of a case of any property, which may build many programs and run
/// them.
const CASE_STUCK: Duration = Duration::from_secs(900);

/// What a thread is at: until when it may take, and what it is.
type Running = Mutex<HashMap<ThreadId, (Instant, String)>>;

/// `f` of `what`, which is shown, and the run stopped, if it does not end
/// `within` so long: a hang would else be told only by the job's own limit,
/// which names no program.
fn watched<T>(test: &str, what: &str, within: Duration, f: impl FnOnce() -> T) -> T {
    static RUNNING: OnceLock<Running> = OnceLock::new();
    /// What the thread was at before, which it is at again after: if `f`
    /// panics too.
    struct Before(Option<(Instant, String)>);
    impl Drop for Before {
        fn drop(&mut self) {
            let mut running = RUNNING.get().expect("it is made").lock().unwrap_or_else(PoisonError::into_inner);
            let me = std::thread::current().id();
            match self.0.take() {
                Some(before) => running.insert(me, before),
                None => running.remove(&me),
            };
        }
    }
    let running = RUNNING.get_or_init(|| {
        std::thread::spawn(|| loop {
            std::thread::sleep(Duration::from_secs(5));
            let running = RUNNING.get().expect("it is made").lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((_, what)) = running.values().find(|(until, _)| Instant::now() > *until) {
                eprintln!("stuck: {what}");
                std::process::abort();
            }
        });
        Mutex::default()
    });
    let now = (Instant::now() + within, format!("still running after {within:?}: {test}, on\n--------\n{what}\n--------"));
    let _before = Before(running.lock().unwrap_or_else(PoisonError::into_inner).insert(std::thread::current().id(), now));
    f()
}

/// How many cases a property really looked at, so that one that finds
/// nothing to look at does not pass.
#[derive(Default)]
pub struct Looked(Cell<u64>);

impl Looked {
    pub fn at_one(&self) {
        self.0.set(self.0.get() + 1);
    }

    pub fn count(&self) -> u64 {
        self.0.get()
    }

    /// Fail if fewer were looked at than `least` for each pull request's
    /// worth of cases.
    pub fn at_least(&self, test: &str, least: u64) {
        self.at_least_in_all(test, least * times());
    }

    /// The same, of a property that looks at the same programs however many
    /// cases there are.
    pub fn at_least_in_all(&self, test: &str, least: u64) {
        let looked = self.0.get();
        eprintln!("{test}: looked at {looked} programs");
        assert!(looked >= least, "{test}: it looked at {looked} programs, not the {least} it should: does it still find any?");
    }
}

/// How to run this case again.
fn again(test: &str) -> String {
    let times = if times() == 1 { String::new() } else { format!(" IDYLL_PROPS_TIMES={}", times()) };
    format!("run it again, in idyll-props/:\n  PROPTEST_RNG_SEED={}{times} cargo test --release {test} -- --include-ignored", seed())
}

/// What `property` says of a value, a panic among what it can say, and where
/// that was.
fn said<T>(property: &impl Fn(T) -> Result<(), String>, value: T) -> Result<(), String> {
    thread_local!(static AT: RefCell<String> = const { RefCell::new(String::new()) });
    static NOTED: OnceLock<()> = OnceLock::new();
    NOTED.get_or_init(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            AT.with(|at| *at.borrow_mut() = info.location().map(|l| format!(", at {l}")).unwrap_or_default());
            before(info);
        }));
    });
    catch_unwind(AssertUnwindSafe(|| property(value))).unwrap_or_else(|why| {
        let text = why.downcast_ref::<String>().cloned().or_else(|| why.downcast_ref::<&str>().map(|s| s.to_string()));
        Err(format!("panicked: {}{}", text.unwrap_or_default(), AT.with(|at| at.borrow().clone())))
    })
}

/// Hold `property` to `cases` values `values` makes. The test fails with the
/// smallest value it finds that it does not hold of, shown by `show`, and with
/// how to run it again. A case that does not end stops the run, and is shown.
pub fn holds<S: Strategy>(test: &str, cases: u32, values: S, show: impl Fn(&S::Value) -> String, property: impl Fn(&S::Value) -> Result<(), String>) {
    let property = |v: &S::Value| watched(test, &format!("{}\n\n{}", show(v), again(test)), CASE_STUCK, || property(v));
    run(test, cases, values, &show, property);
}

fn run<S: Strategy>(test: &str, cases: u32, values: S, show: impl Fn(&S::Value) -> String, property: impl Fn(&S::Value) -> Result<(), String>) {
    let mut runner = TestRunner::new(config(cases));
    let known = RefCell::new(BTreeMap::<&str, u32>::new());
    let result = runner.run(&values, |v| match said(&|v: &S::Value| property(v), &v) {
        Err(why) if known::bug(&why).is_some() => {
            *known.borrow_mut().entry(known::bug(&why).unwrap_or_default()).or_default() += 1;
            Ok(())
        }
        said => said.map_err(TestCaseError::fail),
    });
    let (known, of) = (known.into_inner(), config(cases).cases);
    if !known.is_empty() {
        eprintln!("{test}: of {of} cases, these were a known bug: {known:?}");
    }
    match result {
        // (a few are found by many cases, and one is by a few)
        Ok(()) => assert!(known.values().sum::<u32>() <= 1 + of / 50, "{test}: known bugs keep it from {known:?} of {of} cases"),
        Err(TestError::Fail(why, value)) => panic!("{test}: {why}\n\n{}\n\n{}", show(&value), again(test)),
        Err(TestError::Abort(why)) => panic!("{test}: stopped: {why}"),
    }
}

/// Hold `property` to the text of `cases` programs, each with at most `edits`
/// changes made to it ([`mutate`]). What it fails with is made smaller a line
/// and a token at a time, while it still fails in the same way: with the same
/// first line.
pub fn holds_of_text(test: &str, cases: u32, edits: usize, property: impl Fn(&str) -> Result<(), String>) {
    let kind = |r: &Result<(), String>| r.as_ref().err().map(|why| why.lines().next().unwrap_or("").to_string());
    let property = |text: &str| watched(test, text, STUCK, || property(text));
    let show = |m: &Mutant| {
        let text = m.text();
        let first = kind(&said(&property, text.as_str()));
        let small = mutate::minimized(&text, |t| kind(&said(&property, t)) == first);
        format!("on this, made smaller:\n--------\n{small}\n--------\n{small:?}\n(from {}, {} edits)", m.seed().name, m.edits.len())
    };
    run(test, cases, mutate::mutant(edits), show, |m| property(&m.text()));
}

/// Hold `property` to every one of `items`, and say how many it does not
/// hold of and the first few.
pub fn each<'a, T: 'a>(test: &str, items: impl IntoIterator<Item = &'a T>, name: impl Fn(&T) -> &str, property: impl Fn(&T) -> Result<(), String>) {
    let mut total = 0;
    let mut wrong = Vec::new();
    for item in items {
        total += 1;
        if let Err(why) = said(&|v: &T| watched(test, name(v), STUCK, || property(v)), item) {
            wrong.push(format!("{}: {why}", name(item)));
        }
    }
    assert!(total > 0, "{test}: nothing to check");
    assert!(wrong.is_empty(), "{test}: {} of {total}:\n\n{}", wrong.len(), wrong.iter().take(10).cloned().collect::<Vec<_>>().join("\n\n"));
}
