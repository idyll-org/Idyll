//! Running what a package runs while it is compiled: the calls of its
//! macros (`crate::macros`) and its derives (`crate::derive`), each a
//! program of one expression, checked against the package's dependencies
//! and run on the reference interpreter.
//!
//! In a build a run has its steps and its memory, and is waited for. An
//! editor cannot wait: the language server has one thread, which answers
//! nothing while a macro runs, and it analyses the package again after
//! every edit. So on a thread that [`keep_runs`]:
//!
//! - what a run came to is kept, and the same program run again against the
//!   same packages is not run;
//! - while the editor waits for an answer ([`answering`]), an analysis has
//!   [`ANSWERING`] for all its runs, and what is left then is put off: it
//!   expands to nothing, with a warning that says so ([`unfinished`]), and
//!   the analysis says of itself that it is not all there is ([`put_off`]);
//! - while the editor waits for nothing ([`quietly`]), a run has all the
//!   steps it has in a build, but stops, put off, the moment the editor
//!   sends something. So a macro that a build runs is run here too, and
//!   what is wrong in the end is what a build says is.

use crate::pipeline::{self, Deps, Options, PackageSource, Stage};
use idyll_eval::{EvalError, Value};
use idyllic_diagnostics::Diagnostic;
use idyllic_span::Span;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How long the runs of one analysis may take in all while an editor waits
/// for what it finds.
pub const ANSWERING: Duration = Duration::from_secs(2);

/// How much more memory a run may take than the process held when it
/// started, before it is stopped, where that can be read (it is the whole
/// process's, so it is generous).
const MEMORY: u64 = 2 << 30;

/// How many runs are kept before those that the last few analyses made no
/// use of are let go, and how many analyses those are.
const KEPT: usize = 256;
const KEPT_FOR: u64 = 8;

/// What a run came to.
#[derive(Clone)]
pub(crate) enum Ran {
    /// its program does not check: the first thing wrong with it
    Wrong(Diagnostic),
    /// what it answered
    Answered(Rc<Value>),
    /// it stopped with no answer, and why
    Stopped(String),
    /// it was still going after the steps or the memory it may take
    RanAway(String),
    /// it was not finished, or not started: an editor is waiting
    PutOff,
    /// nothing, and the compiler has said why
    Nothing,
}

/// Run `source`, a program of one expression, against `deps`, for at most
/// `fuel` steps. `about` is what else it means: what `source` does not say
/// and `deps` cannot tell.
pub(crate) fn run(source: &PackageSource, deps: Deps<'_>, opts: &Options, about: usize, fuel: u64) -> Ran {
    let started = Instant::now();
    let key = match EDITOR.with_borrow_mut(|e| e.as_mut().map(|e| e.before(source, deps, about))) {
        None => return running(source, deps, opts, fuel, started),
        Some(Err(known)) => return known,
        Some(Ok(key)) => key,
    };
    let ran = running(source, deps, opts, fuel, started);
    EDITOR.with_borrow_mut(|e| {
        if let Some(e) = e {
            e.after(key, &ran, started.elapsed());
        }
    });
    ran
}

fn running(source: &PackageSource, deps: Deps<'_>, opts: &Options, fuel: u64, started: Instant) -> Ran {
    let built = pipeline::build(source, deps, opts, false, Stage::Link);
    if let Some(wrong) = built.diagnostics.into_iter().find(|d| d.is_error()) {
        return Ran::Wrong(wrong);
    }
    let Some(checked) = built.checked else { return Ran::Nothing };
    let start = resident();
    // (which of the two stopped it, if either did)
    let (put_off, ran_away) = (Cell::new(false), Cell::new(false));
    let mut watch = |_| {
        put_off.set(EDITOR.with_borrow(|e| e.as_ref().is_some_and(|e| e.waits(started.elapsed()))));
        if put_off.get() {
            return Some(String::new());
        }
        let (Some(start), Some(now)) = (start, resident()) else { return None };
        ran_away.set(now > start + MEMORY);
        ran_away.get().then(|| format!("it took more than {} MiB of memory", MEMORY >> 20))
    };
    let mut world = idyllic_world::World::captured();
    let ran = idyll_eval::evaluate_watched(&checked, fuel, &mut world, &mut watch);
    match ran {
        _ if put_off.get() => Ran::PutOff,
        Some(Ok(outcome)) => Ran::Answered(outcome.value),
        Some(Err(EvalError::OutOfFuel)) => Ran::RanAway(format!("it took more than {fuel} steps")),
        Some(Err(e)) if ran_away.get() => Ran::RanAway(e.to_string()),
        Some(Err(e)) => Ran::Stopped(e.to_string()),
        None => Ran::Nothing,
    }
}

/// What is said of `what`, called at `at`, whose run was put off.
pub(crate) fn unfinished(what: &str, at: Span) -> Diagnostic {
    Diagnostic::warning(format!("{what} has not been run to its end in the editor"))
        .label(at, "what this writes is left out until it has")
        .help(format!(
            "an editor waits no longer than {} seconds for a package's macros and derives: the rest is run while nothing is asked of it, and the errors that may be for want of it wait until then (docs/MACROS.md)",
            ANSWERING.as_secs()
        ))
}

/// How much memory the process holds, in bytes, where that can be read.
fn resident() -> Option<u64> {
    if cfg!(target_os = "linux") {
        let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
        let pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
        Some(pages * 4096)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// For an editor
// ---------------------------------------------------------------------------

/// How long a run may take, in an editor.
enum Until {
    /// so long, for all there are
    Spent(Duration),
    /// as long as in a build, or until this says that the editor waits
    Asked(Box<dyn Fn() -> bool>),
}

/// What a thread that analyses for an editor has of the runs.
struct Editor {
    until: Until,
    /// what each program came to, by [`Editor::key`], and the last analysis
    /// that asked
    known: HashMap<u64, (Ran, u64)>,
    /// those that take longer than [`ANSWERING`] alone: not tried again
    /// while the editor waits
    slow: HashSet<u64>,
    /// how many analyses there have been
    analyses: u64,
    /// whether a run was put off in this one
    put_off: bool,
}

thread_local! {
    static EDITOR: RefCell<Option<Editor>> = const { RefCell::new(None) };
}

/// This thread analyses for an editor from now on. Said again when a
/// package it has read is let go: what was run against it is forgotten.
pub fn keep_runs() {
    EDITOR.set(Some(Editor { until: Until::Spent(ANSWERING), known: HashMap::new(), slow: HashSet::new(), analyses: 0, put_off: false }));
}

/// The analysis that comes next is one the editor waits for.
pub fn answering() {
    begin(Until::Spent(ANSWERING));
}

/// The analysis that comes next is one it does not wait for, until `asked`
/// says that it waits for something.
pub fn quietly(asked: impl Fn() -> bool + 'static) {
    begin(Until::Asked(Box::new(asked)));
}

fn begin(until: Until) {
    EDITOR.with_borrow_mut(|e| {
        if let Some(e) = e {
            e.until = until;
            e.analyses += 1;
            e.put_off = false;
        }
    });
}

/// Whether a run was put off in the analysis going on: what it finds is
/// then not all there is, and not to be kept.
pub fn put_off() -> bool {
    EDITOR.with_borrow(|e| e.as_ref().is_some_and(|e| e.put_off))
}

/// `f`, its runs as a build's are: for what is compiled, not analysed.
pub fn as_built<R>(f: impl FnOnce() -> R) -> R {
    /// Puts back what was there, whichever way `f` ends.
    struct Outer(Option<Editor>);
    impl Drop for Outer {
        fn drop(&mut self) {
            EDITOR.set(self.0.take());
        }
    }
    let _outer = Outer(EDITOR.take());
    f()
}

impl Editor {
    /// What `source` is known by, if it is to be run; what it came to, if it
    /// is not.
    fn before(&mut self, source: &PackageSource, deps: Deps<'_>, about: usize) -> Result<u64, Ran> {
        let key = Editor::key(source, deps, about);
        if let Some((ran, asked)) = self.known.get_mut(&key) {
            *asked = self.analyses;
            return Err(ran.clone());
        }
        // (once one is put off the rest are: what it would have defined,
        // they may ask for)
        let waits = match &self.until {
            Until::Spent(left) => left.is_zero() || self.slow.contains(&key),
            Until::Asked(asked) => asked(),
        };
        if self.put_off || waits {
            self.put_off = true;
            return Err(Ran::PutOff);
        }
        Ok(key)
    }

    fn after(&mut self, key: u64, ran: &Ran, took: Duration) {
        let mut all = false;
        if let Until::Spent(left) = &mut self.until {
            all = *left == ANSWERING;
            *left = left.saturating_sub(took);
        }
        if let Ran::PutOff = ran {
            self.put_off = true;
            if all {
                self.slow.insert(key);
            }
            return;
        }
        self.slow.remove(&key);
        if self.known.len() >= KEPT {
            let since = self.analyses.saturating_sub(KEPT_FOR);
            self.known.retain(|_, (_, asked)| *asked >= since);
        }
        self.known.insert(key, (ran.clone(), self.analyses));
    }

    /// Whether a run that has gone for `taken` is to stop for the editor.
    fn waits(&self, taken: Duration) -> bool {
        match &self.until {
            Until::Spent(left) => taken > *left,
            Until::Asked(asked) => asked(),
        }
    }

    /// What a run is known by: what it says, and the packages it is run
    /// against, which are where they are for as long as an editor has the
    /// package (see [`keep_runs`]).
    fn key(source: &PackageSource, deps: Deps<'_>, about: usize) -> u64 {
        let mut h = std::hash::DefaultHasher::new();
        source.name.hash(&mut h);
        source.modules.iter().for_each(|m| m.text.hash(&mut h));
        about.hash(&mut h);
        deps.all.iter().for_each(|p| (*p as *const _ as usize).hash(&mut h));
        deps.first_unique.hash(&mut h);
        h.finish()
    }
}
