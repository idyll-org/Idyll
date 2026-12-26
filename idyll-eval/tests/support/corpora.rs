//! The programs the reference interpreter is held against others on, and how
//! they are run side by side. `tests/spec.rs`, `tests/machines.rs` and
//! `examples/cut_corpus.rs` each run all of them, and each runs a different
//! set of machines on them.
//!
//! The corpora are the compiler's (`compiler/idyllic/tests/corpus/`), but for
//! `exhaustive.txt`: it is every small layout of tokens, for the parser, and
//! no program of it checks (which `tests/spec.rs` holds it to).

use idyllic::pipeline::{Options, Session};
use idyllic_diagnostics::OutputStyle;
use std::any::Any;
use std::path::Path;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};

/// Steps the reference interpreter is given for one program. One that uses
/// them all is taken never to end.
pub const FUEL: u64 = 5_000_000;

pub const OPTIONS: Options = Options { debug: false, style: OutputStyle::PLAIN, live: false };

/// A program, and a name to find it by: `families-0012`, the thirteenth of
/// `families.txt`, or `tutorial-md-0040`, at that line of `TUTORIAL.md`.
pub struct Program {
    pub name: String,
    pub source: String,
}

impl Program {
    /// Whether the compiler is known to refuse to lower it (`-- refused` and
    /// why): it checks, and there is no Cut of it to run.
    pub fn is_refused(&self) -> bool {
        self.source.starts_with("-- refused")
    }

    /// Whether it is of a corpus every program of which checks. (Of the
    /// others some are there for what is said of them.)
    pub fn has_to_check(&self) -> bool {
        ["families-", "idioms-"].iter().any(|corpus| self.name.starts_with(corpus))
    }
}

/// Whether the answer of the program `source` is one its Cut cannot write
/// out, so that only its type is shown.
pub fn type_only(source: &str) -> bool {
    source.starts_with("-- type only: ")
}

/// Fail, saying each of `failures`, of so many programs, and how to run them
/// again, if there are any.
pub fn none_disagree(failures: &[String], programs: usize) {
    // (a test's thread is called what it is, and its executable the file it
    // is in, then a hyphen and a hash)
    let exe = std::env::current_exe().unwrap_or_default();
    let file = exe.file_stem().map_or_else(String::new, |f| f.to_string_lossy().split('-').next().unwrap_or("").to_string());
    let test = std::thread::current().name().unwrap_or("").to_string();
    assert!(
        failures.is_empty(),
        "{} disagreements in {programs} programs:\n\n{}\n\nrun them again, in idyll-eval/:\n  cargo test --release --test {file} {test}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// A file, named from this package's directory, with `\n` ending its lines.
pub fn read(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).replace("\r\n", "\n")
}

/// Every program of one corpus, in order.
pub fn corpus(name: &str) -> Vec<Program> {
    let text = read(&format!("../compiler/idyllic/tests/corpus/{name}.txt"));
    let programs = text.split("\n%%%\n").enumerate();
    programs.map(|(i, source)| Program { name: format!("{name}-{i:04}"), source: source.to_string() }).collect()
}

/// Each fenced block of the tutorial, which is a REPL session, with its
/// entries in order. (An entry's program is what the session has made by
/// then: see [`in_session`].)
pub fn sessions() -> Vec<Vec<Program>> {
    let mut blocks: Vec<(usize, Vec<Program>)> = Vec::new();
    for ex in super::tutorial_examples::examples(&read("../TUTORIAL.md")) {
        let entry = Program { name: format!("tutorial-md-{:04}", ex.line), source: ex.source };
        match blocks.last_mut() {
            Some((block, entries)) if *block == ex.block => entries.push(entry),
            _ => blocks.push((ex.block, vec![entry])),
        }
    }
    blocks.into_iter().map(|(_, entries)| entries).collect()
}

/// What `f` makes of each entry of a session, entered in order into the same
/// one.
pub fn in_session<T>(entries: &[Program], mut f: impl FnMut(&mut Session, &Program) -> T) -> Vec<T> {
    let mut session = Session::default();
    entries.iter().map(|entry| f(&mut session, entry)).collect()
}

type Job = Box<dyn FnOnce() + Send>;

/// The threads programs are run on, one for each core, whichever tests of
/// this process they are for. Not a few for each test: reading Std back takes
/// a thread a quarter of a second, and a program that shares its core with
/// many could be stopped as one that does not end.
fn threads() -> Sender<Job> {
    static JOBS: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();
    let jobs = JOBS.get_or_init(|| {
        let (send, receive) = channel::<Job>();
        let receive = Arc::new(Mutex::new(receive));
        for _ in 0..std::thread::available_parallelism().map_or(1, usize::from) {
            let receive = receive.clone();
            // (the stack the compiler runs on: `STACK` in its `main.rs`)
            let run = move || loop {
                let Ok(job) = receive.lock().expect("no job is run holding it").recv() else { return };
                job();
            };
            std::thread::Builder::new().stack_size(256 << 20).spawn(run).expect("a thread starts");
        }
        Mutex::new(send)
    });
    jobs.lock().expect("sending does not panic").clone()
}

/// What `f` makes of each of `items`, in order, as many at a time as there
/// are cores. No two programs of the corpora write the same file, or any.
pub fn each<I: Send + 'static, T: Send + 'static>(items: Vec<I>, f: fn(&I) -> T) -> Vec<T> {
    let jobs = threads();
    let (send, receive) = channel::<(usize, Result<T, Box<dyn Any + Send>>)>();
    let count = items.len();
    for (i, item) in items.into_iter().enumerate() {
        let send = send.clone();
        let job = move || {
            let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&item)));
            // (nobody is listening once another item of the same test panicked)
            let _ = send.send((i, made));
        };
        jobs.send(Box::new(job)).expect("the threads wait for work");
    }
    drop(send);
    let mut all: Vec<Option<T>> = (0..count).map(|_| None).collect();
    for (i, made) in receive {
        all[i] = Some(made.unwrap_or_else(|why| {
            let said = why.downcast_ref::<String>().cloned().or_else(|| why.downcast_ref::<&str>().map(|s| s.to_string()));
            // (a program of a corpus is named by its place: `families-0017`)
            panic!("program {i}, counting from 0, stops the compiler: {}", said.unwrap_or_default())
        }));
    }
    all.into_iter().map(|made| made.expect("each is answered")).collect()
}
