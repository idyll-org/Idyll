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
//! - what a run came to is kept, and a program that is run again, the same
//!   to the byte and against the same packages, is not;
//! - while the editor waits for an answer ([`When::Answering`]) the runs
//!   have so long in all, and what is left is put off ([`put_off`]): what
//!   is asked is answered with those calls expanding to nothing;
//! - while it waits for nothing ([`When::Quiet`]) each run has all its
//!   steps, but is let go the moment the editor asks for something
//!   ([`Interrupted`]), and run again once it is quiet.

use crate::pipeline::{self, Deps, Options, PackageSource, Stage};
use idyll_eval::{EvalError, Value};
use idyllic_diagnostics::Diagnostic;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How much more memory a run may take than the process held when it
/// started, before it is stopped, where that can be read (it is the whole
/// process's, so it is generous).
const MEMORY: u64 = 2 << 30;

/// How many runs are kept, at most.
const KEPT: usize = 10_000;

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
    let key = match EDITOR.with_borrow_mut(|e| e.as_mut().map(|e| e.before(source, deps, about))) {
        None => None,
        Some(Before::Known(ran)) => return ran,
        Some(Before::PutOff) => return Ran::PutOff,
        Some(Before::Interrupted) => std::panic::resume_unwind(Box::new(Interrupted)),
        Some(Before::Run(key)) => Some(key),
    };
    let started = Instant::now();
    let ran = running(source, deps, opts, fuel, started);
    if let Some(key) = key {
        EDITOR.with_borrow_mut(|e| {
            if let Some(e) = e {
                e.after(key, &ran, started.elapsed());
            }
        });
    }
    ran
}

fn running(source: &PackageSource, deps: Deps<'_>, opts: &Options, fuel: u64, started: Instant) -> Ran {
    let built = pipeline::build(source, deps, opts, false, Stage::Link);
    if let Some(wrong) = built.diagnostics.into_iter().find(|d| d.is_error()) {
        return Ran::Wrong(wrong);
    }
    let Some(checked) = built.checked else { return Ran::Nothing };
    let start = resident();
    // (what stopped it, if this did)
    let (waiting, ran_away) = (Cell::new(None), Cell::new(false));
    let mut watch = |_| {
        waiting.set(EDITOR.with_borrow(|e| e.as_ref().and_then(|e| e.waiting(started.elapsed()))));
        if waiting.get().is_some() {
            return Some(String::new());
        }
        let (Some(start), Some(now)) = (start, resident()) else { return None };
        ran_away.set(now > start + MEMORY);
        ran_away.get().then(|| format!("it took more than {} MiB of memory", MEMORY >> 20))
    };
    let mut world = idyllic_world::World::captured();
    let ran = idyll_eval::evaluate_watched(&checked, fuel, &mut world, &mut watch);
    match waiting.get() {
        Some(Waiting::Answer) => return Ran::PutOff,
        Some(Waiting::Message) => std::panic::resume_unwind(Box::new(Interrupted)),
        None => {}
    }
    match ran {
        Some(Ok(outcome)) => Ran::Answered(outcome.value),
        Some(Err(EvalError::OutOfFuel)) => Ran::RanAway(format!("it took more than {fuel} steps")),
        Some(Err(e)) if ran_away.get() => Ran::RanAway(e.to_string()),
        Some(Err(e)) => Ran::Stopped(e.to_string()),
        None => Ran::Nothing,
    }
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

/// What an analysis was for, in an editor.
pub enum When {
    /// The editor waits for it: its runs may take so long in all.
    Answering(Duration),
    /// The editor waits for nothing, until this says that it does: the run
    /// then going is let go, and the analysis with it, by a panic that
    /// carries [`Interrupted`] (and that no hook is told of).
    Quiet(Box<dyn Fn() -> bool>),
    /// It is to be right, however long it takes.
    Waited,
}

/// What an analysis let go of in the middle of a run unwinds with.
pub struct Interrupted;

/// What a thread that analyses for an editor has of the runs.
struct Editor {
    when: When,
    /// what each program came to, by [`Editor::key`]
    known: HashMap<u64, Ran>,
    /// those that took longer than there was while the editor waited: not
    /// tried again until it does not
    slow: HashSet<u64>,
    /// whether any was put off since [`analysing`] began
    put_off: bool,
}

enum Before {
    Known(Ran),
    PutOff,
    Interrupted,
    Run(u64),
}

/// Who a run is stopped for: the editor waits for the answer that it is
/// part of, or has sent something else.
#[derive(Clone, Copy)]
enum Waiting {
    Answer,
    Message,
}

thread_local! {
    static EDITOR: RefCell<Option<Editor>> = const { RefCell::new(None) };
}

/// Keep what runs on this thread come to, from now on.
pub fn keep_runs() {
    forget();
}

/// Forget what they came to: a package they were run against is gone.
pub fn forget() {
    EDITOR.set(Some(Editor { when: When::Waited, known: HashMap::new(), slow: HashSet::new(), put_off: false }));
}

/// `f`, an analysis for an editor, and whether a run of it was put off. On
/// a thread that does not [`keep_runs`], `f` as it is.
pub fn analysing<R>(when: When, f: impl FnOnce() -> R) -> (R, bool) {
    /// Puts back what was there, whichever way `f` ends.
    struct Outer(Option<(When, bool)>);
    impl Drop for Outer {
        fn drop(&mut self) {
            if let Some((when, put_off)) = self.0.take() {
                EDITOR.with_borrow_mut(|e| {
                    if let Some(e) = e {
                        e.when = when;
                        e.put_off |= put_off;
                    }
                });
            }
        }
    }
    let _outer = Outer(EDITOR.with_borrow_mut(|e| e.as_mut().map(|e| (std::mem::replace(&mut e.when, when), std::mem::take(&mut e.put_off)))));
    let out = f();
    (out, put_off())
}

/// Whether a run was put off in the analysis going on (see [`analysing`]):
/// what it finds is then not all there is, and not to be kept.
pub fn put_off() -> bool {
    EDITOR.with_borrow(|e| e.as_ref().is_some_and(|e| e.put_off))
}

/// `f`, its runs as a build's are: for what is compiled, not analysed.
pub fn as_built<R>(f: impl FnOnce() -> R) -> R {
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
    /// What is known of `source` before it is run.
    fn before(&mut self, source: &PackageSource, deps: Deps<'_>, about: usize) -> Before {
        let key = Editor::key(source, deps, about);
        if let Some(ran) = self.known.get(&key) {
            return Before::Known(ran.clone());
        }
        match &self.when {
            When::Answering(left) if left.is_zero() || self.slow.contains(&key) => {
                self.put_off = true;
                Before::PutOff
            }
            When::Quiet(waiting) if waiting() => Before::Interrupted,
            _ => Before::Run(key),
        }
    }

    fn after(&mut self, key: u64, ran: &Ran, took: Duration) {
        if let When::Answering(left) = &mut self.when {
            *left = left.saturating_sub(took);
        }
        if let Ran::PutOff = ran {
            self.put_off = true;
            self.slow.insert(key);
            return;
        }
        if self.known.len() >= KEPT {
            self.known.clear();
        }
        self.slow.remove(&key);
        self.known.insert(key, ran.clone());
    }

    /// Whom a run that has gone for `taken` is to be stopped for.
    fn waiting(&self, taken: Duration) -> Option<Waiting> {
        match &self.when {
            When::Answering(left) => (taken > *left).then_some(Waiting::Answer),
            When::Quiet(waiting) => waiting().then_some(Waiting::Message),
            When::Waited => None,
        }
    }

    /// What a run is known by: what it says, and the packages it is run
    /// against, which are where they are for as long as an editor has the
    /// package (see [`forget`]).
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
