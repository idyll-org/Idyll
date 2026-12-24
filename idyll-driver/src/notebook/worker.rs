//! What checks and runs a notebook, on a thread of its own, so that the
//! screen never waits on the compiler or a run: it is sent [`Request`]s
//! and answers [`Reply`]s, each carrying the generation of the notebook's
//! text it was made from, so that an answer about text since replaced can
//! be told apart and dropped.
//!
//! A run has no hidden state: each one starts a fresh session, enters the
//! module's code (every code cell, at its place in the file), then the run
//! cells in order, so a run cell sees the module and the run cells before
//! it and nothing typed at the prompt. The prompt has a session of its own,
//! over the same module, that keeps what is entered as the REPL does.

use crate::find::{self, Decl};
use crate::highlight::{self, Spelled};
use crate::live;
use crossbeam_channel::{Receiver, Sender};
use idyllic::pipeline::{Mode, Options, Output, Session};
use idyllic_diagnostics::OutputStyle;
use std::path::PathBuf;

/// The stack the worker runs on, as the `idyll` command's own thread has:
/// the compiler walks a program's structure recursively.
const STACK: usize = 256 << 20;

/// A token: where it is in a cell's text, and its token type (see
/// [`crate::lsp::features::TOKEN_TYPES`]).
pub type Token = ((usize, usize), &'static str);

pub enum Request {
    /// Read the notebook: its module's code, as [`idyllic::literate::read`]
    /// makes it, and every cell's text, to be coloured. `package` is the
    /// directory of the package the notebook is in, if it is in one.
    Load { generation: u64, file: String, code: String, cells: Vec<String>, package: Option<PathBuf> },
    /// Run run cells, in order: those marked `run` are run and answered,
    /// and the others only entered, as what the ones after them see.
    Run { generation: u64, cells: Vec<RunCell> },
    /// An entry at the prompt.
    Prompt { entry: String },
    /// Check a lesson's exercise (see [`super::learn`]): each step after the
    /// notebook's code, in order, until one fails.
    Check { generation: u64, steps: Vec<CheckStep> },
}

/// One step of checking an exercise.
#[derive(Clone, Debug)]
pub enum CheckStep {
    /// the notebook's code checks, and has no goal left in it
    NoGoals,
    /// `code`, declarations, checks after it; `fails` says what it means
    /// when it does not
    Declares { code: String, fails: String },
    /// `expr`, run, says `want`, as the prompt says it
    Says { expr: String, want: String },
}

pub struct RunCell {
    pub cell: usize,
    pub text: String,
    /// the hash its output is written with (see [`super::doc::Notebook::hash`])
    pub hash: String,
    pub run: bool,
}

pub enum Reply {
    /// The module read: what is wrong with it, if anything, and each cell's
    /// tokens, by cell.
    Loaded { generation: u64, problems: String, errors: usize, tokens: Vec<Vec<Token>> },
    /// A cell about to run.
    Running { generation: u64, cell: usize },
    /// What a run cell came to.
    Ran { generation: u64, cell: usize, hash: String, said: String },
    /// A run of cells over.
    Done { generation: u64 },
    /// What checking an exercise came to: whether it passed, and what to
    /// say of it.
    Checked { generation: u64, passed: bool, said: Vec<String> },
    /// What an entry at the prompt came to, and whether it was
    /// declarations, kept by the prompt's session.
    Answered { entry: String, said: String, declares: bool },
}

/// What the worker keeps between requests.
struct State {
    opts: Options,
    /// the module's code and package, as last loaded
    code: String,
    package: Option<PathBuf>,
    /// the prompt's session, and the entries it kept, made again on a load
    prompt: Session,
    kept: Vec<String>,
}

/// Start the worker: what to send it, and what it answers.
pub fn start(opts: Options) -> (Sender<Request>, Receiver<Reply>) {
    let (to_worker, requests) = crossbeam_channel::unbounded::<Request>();
    let (replies, from_worker) = crossbeam_channel::unbounded::<Reply>();
    std::thread::Builder::new()
        .name("notebook".into())
        .stack_size(STACK)
        .spawn(move || {
            let mut state = State {
                opts: Options { live: false, style: OutputStyle::PLAIN, ..opts },
                code: String::new(),
                package: None,
                prompt: Session::default(),
                kept: Vec::new(),
            };
            for request in requests {
                // a compiler that gives up says so, and the notebook stays
                let answered = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| state.handle(request, &replies)));
                if answered.is_err() {
                    let _ = replies.send(Reply::Answered { entry: String::new(), said: "the compiler stopped with an error of its own (a bug: please report it)".into(), declares: false });
                }
            }
        })
        .expect("the notebook's worker starts");
    (to_worker, from_worker)
}

impl State {
    fn handle(&mut self, request: Request, replies: &Sender<Reply>) {
        match request {
            Request::Load { generation, file, code, cells, package } => {
                self.code = code;
                self.package = package;
                let (session, checked) = self.module();
                self.prompt = session;
                // what was kept at the prompt is entered again, where it
                // still checks
                let entries = std::mem::take(&mut self.kept);
                for entry in entries {
                    if keeps(&self.prompt.enter_in(&entry, &self.opts, Mode::Lower).output) {
                        self.kept.push(entry);
                    }
                }
                let spelled = spelled(&self.prompt, &self.opts);
                let tokens = cells.iter().map(|text| highlight::tokens(&self.prompt, &spelled, text)).collect();
                let errors = checked.diagnostics.iter().filter(|d| d.is_error()).count();
                let mut sources = checked.sources.clone();
                if !sources.files().is_empty() {
                    sources.set_name(0, &file);
                }
                let problems = idyllic_diagnostics::render_map(&checked.diagnostics, &sources, OutputStyle::PLAIN).trim_end().to_string();
                let _ = replies.send(Reply::Loaded { generation, problems, errors, tokens });
            }
            Request::Run { generation, cells } => {
                let (mut session, _) = self.module();
                for c in cells {
                    if c.run {
                        let _ = replies.send(Reply::Running { generation, cell: c.cell });
                        let entered = session.enter_in(&c.text, &self.opts, Mode::Run);
                        let said = entered.output.display("<interactive>", &entered.source, OutputStyle::PLAIN);
                        let _ = replies.send(Reply::Ran { generation, cell: c.cell, hash: c.hash, said });
                    } else {
                        session.enter_in(&c.text, &self.opts, Mode::Lower);
                    }
                }
                let _ = replies.send(Reply::Done { generation });
            }
            Request::Check { generation, steps } => {
                let (passed, said) = self.check(&steps);
                let _ = replies.send(Reply::Checked { generation, passed, said });
            }
            Request::Prompt { entry } if entry.starts_with(":t ") => {
                let mut entered = self.prompt.enter_in(&entry[3..], &self.opts, Mode::Check);
                entered.output.printed.clear();
                let said = entered.output.display("<interactive>", &entered.source, OutputStyle::PLAIN);
                // `: Int` says of what
                let said = if said.starts_with(": ") { format!("{} {said}", entry[3..].trim()) } else { said };
                let _ = replies.send(Reply::Answered { entry, said, declares: false });
            }
            Request::Prompt { entry } => {
                let entered = self.prompt.enter_in(&entry, &self.opts, Mode::Run);
                let declares = keeps(&entered.output);
                if declares {
                    self.kept.push(entry.clone());
                }
                let said = entered.output.display("<interactive>", &entered.source, OutputStyle::PLAIN);
                let _ = replies.send(Reply::Answered { entry, said, declares });
            }
        }
    }

    /// Check an exercise: whether it passed, and what to say of it.
    fn check(&self, steps: &[CheckStep]) -> (bool, Vec<String>) {
        let (mut session, checked) = self.module();
        let first_error = |out: &Output| out.diagnostics.iter().find(|d| d.is_error()).map(|d| d.message.clone());
        let mut said = Vec::new();
        for step in steps {
            match step {
                CheckStep::NoGoals => {
                    if let Some(why) = first_error(&checked) {
                        return (false, vec![format!("the code does not check yet: {why}")]);
                    }
                    // each with the type it wants, as its label says it
                    let goals: Vec<String> = checked
                        .diagnostics
                        .iter()
                        .filter(|d| d.message.starts_with("goal ?"))
                        .map(|d| d.labels.first().map_or_else(|| d.message.clone(), |l| l.message.clone()))
                        .collect();
                    if !goals.is_empty() {
                        let mut out = vec!["there are goals still to fill:".to_string()];
                        out.extend(goals.into_iter().map(|g| format!("  {g}")));
                        return (false, out);
                    }
                }
                CheckStep::Declares { code, fails } => {
                    let out = session.enter_in(code, &self.opts, Mode::Lower).output;
                    if let Some(why) = first_error(&out) {
                        return (false, vec![fails.clone(), format!("  ({why})")]);
                    }
                }
                CheckStep::Says { expr, want } => {
                    let entered = session.enter_in(expr, &self.opts, Mode::Run);
                    let got = entered.output.display("<interactive>", &entered.source, OutputStyle::PLAIN);
                    if got.trim() != want.trim() {
                        let got = got.trim().lines().next().unwrap_or("nothing").to_string();
                        return (false, vec![format!("`{expr}` says {got}, and the lesson wants {}", want.trim())]);
                    }
                    said.push(format!("`{expr}` is {}", want.trim()));
                }
            }
        }
        (true, said)
    }

    /// A fresh session with the module in it: inside the package, if the
    /// notebook is in one that checks, and with its code entered after.
    /// What checking the code said comes with it.
    fn module(&self) -> (Session, Output) {
        let mut session = match self.package.as_deref().map(|dir| live::load(dir, &self.opts)) {
            Some(Ok((live, checked))) if !checked.has_errors() => Session::in_package(live.loaded),
            _ => Session::default(),
        };
        // (a notebook of no code, or the start screen's prompt, has nothing
        // to enter)
        let code = if self.code.trim().is_empty() { "" } else { self.code.as_str() };
        let checked = if code.is_empty() { session.check(&self.opts) } else { session.enter_in(code, &self.opts, Mode::Lower).output };
        (session, checked)
    }
}

/// Whether an entry was kept by its session: declarations alone, with no
/// errors.
fn keeps(output: &Output) -> bool {
    output.body_type.is_none() && !output.has_errors()
}

/// What a session's names are, by spelling, as the REPL's prompt has them.
fn spelled(session: &Session, opts: &Options) -> Spelled {
    let earlier = session.source();
    let checked = session.check(opts);
    let decls = Decl::all(&checked.declarations, &|ty| find::bare(&earlier, ty));
    Spelled::new(&decls)
}
