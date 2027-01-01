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

use super::tactic::{self, Plan};
use crate::find::{self, Decl, Index};
use crate::finder::Catalog;
use crate::highlight::{self, Spelled};
use crate::live;
use crate::viewer::Tab;
use idyllic::inspect;
use crossbeam_channel::{Receiver, Sender};
use idyllic::pipeline::{Mode, Options, Output, Session};
use idyllic_diagnostics::OutputStyle;
use std::path::PathBuf;

/// The stack the worker runs on, as the `idyll` command's own thread has:
/// the compiler walks a program's structure recursively.
const STACK: usize = 256 << 20;

/// A token: where it is in a cell's text, and its token type (see
/// [`crate::lsp::colours::TOKEN_TYPES`]).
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
    /// What is in the tour's try box, as it is typed: its type, or what it
    /// declares, after the prompt's session, with nothing run or kept.
    TypeOf { input: String },
    /// What is in the tour's try box, entered: run as an entry at the
    /// prompt is, in the prompt's session, which keeps what it declares.
    TryOut { entry: String },
    /// Check a lesson's exercise (see [`super::learn`]): each step after the
    /// notebook's code, in order, until one fails.
    Check { generation: u64, steps: Vec<CheckStep> },
    /// Check what is in a lesson's answer box as it is typed, or its
    /// exercise as it is edited: as `Check` does, but saying whether what
    /// failed was only not finished yet. `input` comes back with the
    /// answer, to tell an answer about text since typed over.
    Live { generation: u64, input: String, steps: Vec<CheckStep> },
    /// Tactic mode's step (see [`super::tactic`]): what `plan` says put in
    /// the place of `goal` in `code`, each in turn, and the first the code
    /// checks with kept.
    Try { generation: u64, code: String, goal: Goal, plan: Plan },
    /// What the finder searches (`Space F`): the declarations the prompt
    /// sees, the module's and its package's among them. `stamp` comes back
    /// with it, to tell whether it is still up to date.
    Catalog { stamp: u64 },
    /// `:ir` (`Space i`): `code` at each of the `wanted` stages of the
    /// compiler (every stage, if none), after `earlier`, or after the
    /// prompt's session without it; with no `code`, the last entry at the
    /// prompt, after what was before it. `ask` comes back with the answer,
    /// to tell it from the answer to an `:ir` asked before it.
    Ir { ask: u64, earlier: Option<String>, code: Option<String>, wanted: Vec<String> },
    /// Hover (`K`, `Space l h`): the type and doc comment of the name at
    /// byte `at` of `text`, the notebook's file at `path`, as the language
    /// server has them (in-process, with [`crate::lsp::features`]).
    Hover { ask: u64, path: PathBuf, text: String, at: usize },
    /// Go to definition (`g d`, `Space l d`): where the name at byte `at`
    /// of `text` is defined.
    Definition { ask: u64, path: PathBuf, text: String, at: usize },
    /// Completion (typing in a cell, `Tab`): what may be written at byte
    /// `at` of `text`, as the language server offers it: after `x |>`, what
    /// takes the type of `x`; in a `use`, the modules; else what is in scope.
    Complete { ask: u64, path: PathBuf, text: String, at: usize },
    /// Go to the definition of a declaration the finder found (`Ctrl-g`
    /// there), asked from the file at `path`, whose text is `text`: where
    /// it is defined, as [`Request::Definition`] answers.
    Locate { ask: u64, path: PathBuf, text: String, sought: crate::finder::Sought },
    /// Proof search (`Space g p`): every term the checker takes in the
    /// place of `goal` in `code`, tactic mode's `search` candidates first
    /// and then what proof search finds.
    Search { generation: u64, code: String, goal: Goal },
}

/// How much a diagnostic matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Error,
    Warning,
    /// a goal, `?name`: a warning, but one written on purpose
    Goal,
}

/// What the checker said of a place in the notebook's code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub level: Level,
    pub message: String,
    /// what its primary label and its help add, a line each
    pub detail: Vec<String>,
    /// where it is in the code, as bytes, which are the file's
    pub span: (usize, usize),
}

/// Where a name is defined, as go to definition found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// the file, and the byte and line (one-based) of the name in it
    pub path: PathBuf,
    pub at: usize,
    pub line: usize,
    /// whether it is in the notebook asked about
    pub here: bool,
}

/// A name completion offers: what is written in its place, its type, and
/// what is matched against what is typed (the last segment of `V.map`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub label: String,
    pub detail: Option<String>,
    pub filter: String,
}

/// A goal, `?name`, left in the code: where it is, the type it wants, and
/// what is in scope there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Goal {
    pub name: String,
    pub ty: String,
    /// each variable in scope and its type
    pub context: Vec<(String, String)>,
    /// where it is in the code, as bytes, which are the file's
    pub span: (usize, usize),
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
    /// `code`, declarations made of the answer `answer`, checks after it,
    /// with no goal in it; when it does not, and what is wrong is what text
    /// on the way to an answer has wrong (see [`half_typed`]), the answer is
    /// not finished yet, and otherwise it is wrong
    Complete { answer: String, code: String },
}

/// What a lesson's answer box says of what is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// not an answer yet (half typed, or with goals left), and why
    Unfinished(String),
    /// an answer, and wrong, and why
    Wrong(String),
    /// right, and what to say of it
    Right(Vec<String>),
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
    Loaded {
        generation: u64,
        problems: String,
        errors: usize,
        tokens: Vec<Vec<Token>>,
        /// the goals left in the code, in order
        goals: Vec<Goal>,
        /// what the checker said of a place in the notebook's own code, in
        /// order: what `problems` says of the notebook, with where it is
        diagnostics: Vec<Problem>,
    },
    /// A cell about to run.
    Running { generation: u64, cell: usize },
    /// What a run cell came to.
    Ran { generation: u64, cell: usize, hash: String, said: String },
    /// What a tactic's step came to: the attempt the code checked with, or
    /// what was wrong with the first.
    Tried { generation: u64, chosen: Option<String>, why: String },
    /// A run of cells over.
    Done { generation: u64 },
    /// What checking an exercise came to: whether it passed, and what to
    /// say of it.
    Checked { generation: u64, passed: bool, said: Vec<String> },
    /// What the live check of `input` came to.
    Live { generation: u64, input: String, verdict: Verdict },
    /// What an entry at the prompt came to, and whether it was
    /// declarations, kept by the prompt's session.
    Answered { entry: String, said: String, declares: bool },
    /// The type of `input`, from the try box (`: Int`), or what it
    /// declares (`half : Int -> Int`), or nothing when it does not check;
    /// and its tokens, as a cell's are, whether it checks or not.
    TypeOf { input: String, said: Option<String>, tokens: Vec<Token> },
    /// What the try box's entry came to, whether it failed (did not check,
    /// or stopped as it ran), and whether it was declarations, kept.
    TriedOut { entry: String, said: String, failed: bool, declares: bool },
    /// What the finder searches, made for the request with `stamp`.
    Catalog { stamp: u64, catalog: Box<Catalog> },
    /// What `:ir` came to: the code's first line, a tab for each stage, and
    /// what is wrong with the code, if anything is. No tabs, and `errors`
    /// says why, when there was nothing to show.
    Ir { ask: u64, title: String, tabs: Vec<Tab>, errors: Option<String> },
    /// What hover found: the language server's markdown, or nothing.
    Hover { ask: u64, said: Option<String> },
    /// Where go to definition found the name defined, or why it did not.
    Definition { ask: u64, place: Option<Place>, why: String },
    /// What completion offers, best first, each to replace the file's text
    /// from byte `start` to the cursor; nothing when the notebook could not
    /// be read.
    Completed { ask: u64, start: usize, items: Vec<Offer> },
    /// What proof search found for the goal `?goal`: the terms the checker
    /// takes in its place, or why there are none.
    Found { generation: u64, goal: String, terms: Vec<String>, why: String },
}

/// What the worker keeps between requests.
struct State {
    opts: Options,
    /// the module's code and package, as last loaded, and the notebook's
    /// file name
    code: String,
    file: String,
    package: Option<PathBuf>,
    /// the prompt's session, and the entries it kept, made again on a load
    prompt: Session,
    kept: Vec<String>,
    /// the prompt's names by spelling, and the session's code they are of:
    /// made once the session changes, not once a key in the try box
    spelled: Option<(String, Spelled)>,
    /// each data type in scope with its constructors, once tactic mode has
    /// asked, until the code changes
    datas: Option<Vec<(String, Vec<(String, usize)>)>>,
    /// the last entry at the prompt that was code, and the session's code
    /// before it: what `:ir` alone shows
    last: Option<(String, String)>,
    /// the language server's own state, for hover and go to definition: the
    /// notebook as a file it has open, its package read once
    lsp: crate::lsp::state::State,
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
                file: String::new(),
                package: None,
                prompt: Session::default(),
                kept: Vec::new(),
                spelled: None,
                datas: None,
                last: None,
                lsp: crate::lsp::state::State::default(),
            };
            for request in requests {
                let instead = instead(&request);
                // a compiler that gives up says so, and the notebook stays
                let answered = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| state.handle(request, &replies)));
                if answered.is_err() {
                    // (the language server's state may be half changed: it is
                    // read again)
                    state.lsp = crate::lsp::state::State::default();
                    for reply in instead {
                        let _ = replies.send(reply);
                    }
                }
            }
        })
        .expect("the notebook's worker starts");
    (to_worker, from_worker)
}

/// What answers `request` when the compiler panics on it: what waits on
/// an answer is answered even so, saying what happened.
fn instead(request: &Request) -> Vec<Reply> {
    let why = "the compiler stopped with an error of its own (a bug: please report it)";
    let said = || Reply::Answered { entry: String::new(), said: why.into(), declares: false };
    let one = match request {
        Request::Catalog { stamp } => Reply::Catalog { stamp: *stamp, catalog: Box::default() },
        Request::Ir { ask, .. } => Reply::Ir { ask: *ask, title: String::new(), tabs: Vec::new(), errors: Some(why.into()) },
        Request::Hover { ask, .. } => Reply::Hover { ask: *ask, said: None },
        Request::Definition { ask, .. } | Request::Locate { ask, .. } => Reply::Definition { ask: *ask, place: None, why: why.into() },
        Request::Complete { ask, at, .. } => Reply::Completed { ask: *ask, start: *at, items: Vec::new() },
        Request::Search { generation, goal, .. } => Reply::Found { generation: *generation, goal: goal.name.clone(), terms: Vec::new(), why: why.into() },
        Request::Live { generation, input, .. } => Reply::Live { generation: *generation, input: input.clone(), verdict: Verdict::Unfinished(why.into()) },
        Request::Check { generation, .. } => Reply::Checked { generation: *generation, passed: false, said: vec![why.into()] },
        // (a run is said to have stopped, and then over)
        Request::Run { generation, .. } => return vec![said(), Reply::Done { generation: *generation }],
        Request::Try { generation, .. } => Reply::Tried { generation: *generation, chosen: None, why: why.into() },
        Request::TypeOf { input } => Reply::TypeOf { input: input.clone(), said: None, tokens: Vec::new() },
        Request::TryOut { entry } => Reply::TriedOut { entry: entry.clone(), said: why.into(), failed: true, declares: false },
        _ => said(),
    };
    vec![one]
}

impl State {
    fn handle(&mut self, request: Request, replies: &Sender<Reply>) {
        match request {
            Request::Load { generation, file, code, cells, package } => {
                self.code = code;
                self.file = file.clone();
                self.package = package;
                let (session, checked, _) = self.usable();
                self.prompt = session;
                // what was kept at the prompt is entered again, where it
                // still checks
                let entries = std::mem::take(&mut self.kept);
                for entry in entries {
                    if keeps(&self.prompt.enter_in(&entry, &self.opts, Mode::Lower).output) {
                        self.kept.push(entry);
                    }
                }
                let spelled = spelled_now(&mut self.spelled, &self.prompt, &self.opts);
                let tokens = cells.iter().map(|text| highlight::tokens(&self.prompt, spelled, text)).collect();
                let errors = checked.diagnostics.iter().filter(|d| d.is_error()).count();
                let mut sources = checked.sources.clone();
                if !sources.files().is_empty() {
                    sources.set_name(0, &file);
                }
                let problems = idyllic_diagnostics::render_map(&checked.diagnostics, &sources, OutputStyle::PLAIN).trim_end().to_string();
                let goals = goals_in(&checked);
                let diagnostics = problems_in(&checked);
                self.datas = None;
                let _ = replies.send(Reply::Loaded { generation, problems, errors, tokens, goals, diagnostics });
            }
            Request::Run { generation, cells } => {
                let (mut session, _, left_out) = self.usable();
                for c in cells {
                    if c.run {
                        let _ = replies.send(Reply::Running { generation, cell: c.cell });
                        let entered = session.enter_in(&c.text, &self.opts, Mode::Run);
                        let mut said = entered.output.display("<interactive>", &entered.source, OutputStyle::PLAIN);
                        if entered.output.has_errors() && !left_out.is_empty() {
                            said.push_str(&left_out_note(&left_out));
                        }
                        let _ = replies.send(Reply::Ran { generation, cell: c.cell, hash: c.hash, said });
                    } else {
                        session.enter_in(&c.text, &self.opts, Mode::Lower);
                    }
                }
                let _ = replies.send(Reply::Done { generation });
            }
            Request::Try { generation, code, goal, plan } => {
                let (chosen, why) = self.attempt(&code, &goal, plan);
                let _ = replies.send(Reply::Tried { generation, chosen, why });
            }
            Request::Check { generation, steps } => {
                let (passed, said) = match self.check(&steps) {
                    Verdict::Right(said) => (true, said),
                    Verdict::Unfinished(why) | Verdict::Wrong(why) => (false, why.lines().map(str::to_string).collect()),
                };
                let _ = replies.send(Reply::Checked { generation, passed, said });
            }
            Request::Live { generation, input, steps } => {
                let verdict = self.check(&steps);
                let _ = replies.send(Reply::Live { generation, input, verdict });
            }
            Request::Prompt { entry } if entry.starts_with(":t ") => {
                let mut entered = self.prompt.enter_in(&entry[3..], &self.opts, Mode::Check);
                entered.output.printed.clear();
                let said = entered.output.display("<interactive>", &entered.source, OutputStyle::PLAIN);
                // `: Int` says of what
                let said = if said.starts_with(": ") { format!("{} {said}", entry[3..].trim()) } else { said };
                let _ = replies.send(Reply::Answered { entry, said, declares: false });
            }
            Request::Catalog { stamp } => {
                let catalog = Box::new(self.catalog());
                let _ = replies.send(Reply::Catalog { stamp, catalog });
            }
            Request::Ir { ask, earlier, code, wanted } => {
                let _ = replies.send(self.ir(ask, earlier, code, &wanted));
            }
            Request::Hover { ask, path, text, at } => {
                let said = self.at(&path, text, at, |at| {
                    let v = crate::lsp::features::hover(at);
                    v.pointer("/contents/value").and_then(|v| v.as_str()).map(str::to_string)
                });
                let _ = replies.send(Reply::Hover { ask, said: said.flatten() });
            }
            Request::Complete { ask, path, text, at } => {
                let items = self.at(&path, text.clone(), at, |at| offers(&crate::lsp::features::completion(at))).unwrap_or_default();
                let start = crate::lsp::features::completion_start(&text, at.min(text.len()));
                let _ = replies.send(Reply::Completed { ask, start, items });
            }
            Request::Definition { ask, path, text, at } => {
                let found = self.at(&path, text, at, |at| {
                    use crate::lsp::features::Home;
                    let place = |path: &std::path::Path, text: &str, at: usize, here: bool| Place { path: path.to_path_buf(), at, line: text[..at.min(text.len())].matches('\n').count() + 1, here };
                    match crate::lsp::features::definition_home(at)? {
                        Home::Module(m, (s, _)) => Some(place(&at.pkg.read.modules[m].disk, &at.facts.analysis.sources.file(m).text, s, m == at.module)),
                        Home::File(file, text, (s, _)) => Some(place(&file, &text, s, false)),
                    }
                });
                let (place, why) = match found {
                    Some(Some(place)) => (Some(place), String::new()),
                    Some(None) => (None, "no definition is known for what is here: put the cursor on a name".to_string()),
                    None => (None, "the language server could not read the notebook".to_string()),
                };
                let _ = replies.send(Reply::Definition { ask, place, why });
            }
            Request::Locate { ask, path, text, sought } => {
                let (place, why) = match self.locate(&path, text, &sought) {
                    Ok(place) => (Some(place), String::new()),
                    Err(why) => (None, why),
                };
                let _ = replies.send(Reply::Definition { ask, place, why });
            }
            Request::Search { generation, code, goal } => {
                let (terms, why) = self.search(&code, &goal);
                let _ = replies.send(Reply::Found { generation, goal: goal.name, terms, why });
            }
            Request::TypeOf { input } => {
                // (as `:t` says it, its first line: `: Int`, or the first
                // name declared, `half : Int -> Int`)
                let mut entered = self.prompt.enter_in(&input, &self.opts, Mode::Check);
                entered.output.printed.clear();
                let said = if entered.output.has_errors() { None } else { entered.output.display("<interactive>", &entered.source, OutputStyle::PLAIN).lines().next().map(str::to_string).filter(|l| !l.is_empty()) };
                let tokens = highlight::tokens(&self.prompt, spelled_now(&mut self.spelled, &self.prompt, &self.opts), &input);
                let _ = replies.send(Reply::TypeOf { input, said, tokens });
            }
            Request::TryOut { entry } => {
                self.last = Some((self.prompt.source(), entry.clone()));
                let entered = self.prompt.enter_in(&entry, &self.opts, Mode::Run);
                let declares = keeps(&entered.output);
                if declares {
                    self.kept.push(entry.clone());
                }
                let failed = entered.output.has_errors() || matches!(entered.output.evaluation, Some(idyllic::pipeline::Evaluation::Failed(_)));
                let said = entered.output.display("<interactive>", &entered.source, OutputStyle::PLAIN);
                let _ = replies.send(Reply::TriedOut { entry, said, failed, declares });
            }
            Request::Prompt { entry } => {
                self.last = Some((self.prompt.source(), entry.clone()));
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

    /// `f` of the notebook's file at `path`, holding `text`, at byte `at`, as
    /// the language server reads it: `None` when it cannot read it.
    fn at<R>(&mut self, path: &std::path::Path, text: String, at: usize, f: impl FnOnce(&crate::lsp::features::At) -> R) -> Option<R> {
        use crate::lsp::state::canonical;
        let disk = canonical(path);
        let uri = crate::lsp::text::uri_of(&disk);
        if self.lsp.docs.contains_key(&uri) {
            self.lsp.edit(&uri, text);
        } else {
            self.lsp.open(&uri, disk.clone(), text);
        }
        let (p, m) = self.lsp.package_of(&disk)?;
        let (pkg, facts) = self.lsp.analysed(p)?;
        // (what the requests read is Idyll: a literate file's code cells,
        // blanked around, at the file's own offsets)
        let code = idyllic::literate::code(&disk.to_string_lossy(), &pkg.read.modules[m].text).into_owned();
        let at = crate::lsp::features::At { pkg, facts: &facts, module: m, text: &code, offset: at.min(code.len()), encoding: crate::lsp::text::Encoding::Utf8 };
        Some(f(&at))
    }

    /// Where the declaration the finder found is defined, asked from the
    /// file at `path` (`text`): the notebook's own at its line in it; Std's
    /// in its module written out, where the finder says it is; and any
    /// other found as the language server finds what a name means.
    fn locate(&mut self, path: &std::path::Path, text: String, sought: &crate::finder::Sought) -> Result<Place, String> {
        use crate::lsp::features::Home;
        let short = sought.name.rsplit_once('.').map_or(sought.name.as_str(), |(_, last)| last).trim_start_matches('(').trim_end_matches(')');
        // the byte where `short` is, on the line `line` (one-based) of
        // `text` or one of the few after it (past an attribute, `@pub`, or
        // a signature's first line), or where the line's text starts
        let place = |path: &std::path::Path, text: &str, line: usize, here: bool| {
            let start: usize = text.split_inclusive('\n').take(line.saturating_sub(1)).map(str::len).sum();
            let start = start.min(text.len());
            let mut at = start;
            for (n, l) in text[start..].split_inclusive('\n').take(6).enumerate() {
                if let Some(col) = word_in(l, short) {
                    return Place { path: path.to_path_buf(), at: at + col, line: line + n, here };
                }
                at += l.len();
            }
            let first = text[start..].lines().next().unwrap_or("");
            Place { path: path.to_path_buf(), at: start + first.len() - first.trim_start().len(), line, here }
        };
        if sought.module.is_empty() {
            return match &sought.location {
                Some((_, line)) if idyllic::literate::is_literate(path) => Ok(place(path, &text, *line, true)),
                _ => Err(format!("{} was entered at the prompt, so it has no file to go to", sought.name)),
            };
        }
        // Std's, where the finder has it: `lib/Std/src/Collections/List.idl`
        if let Some((file, line)) = &sought.location
            && let Some(module) = std_module(file)
            && let Some((disk, std_text)) = crate::std_copy::file(&module)
        {
            return Ok(place(&disk, &std_text, *line, false));
        }
        let home = sought.home().map(|(home, _)| home.to_string());
        let found = self.at(path, text, 0, |at| {
            let here = at.module;
            crate::lsp::features::named_home(at, home.as_deref(), short).map(|h| match h {
                Home::Module(m, (s, _)) => {
                    let t = &at.facts.analysis.sources.file(m).text;
                    Place { path: at.pkg.read.modules[m].disk.clone(), at: s, line: t[..s.min(t.len())].matches('\n').count() + 1, here: m == here }
                }
                Home::File(file, t, (s, _)) => Place { path: file, at: s, line: t[..s.min(t.len())].matches('\n').count() + 1, here: false },
            })
        });
        match found {
            Some(Some(place)) => Ok(place),
            Some(None) => Err(format!("no source is known for {}: it is built into the compiler", sought.name)),
            None => Err("the language server could not read this file".to_string()),
        }
    }

    /// Proof search for `goal` in `code`: every term the checker takes in
    /// its place, tactic mode's `search` candidates first, and what proof
    /// search finds after them; or why there are none.
    fn search(&self, code: &str, goal: &Goal) -> (Vec<String>, String) {
        let (s, e) = goal.span;
        if !(s <= e && e <= code.len() && code.is_char_boundary(s) && code.is_char_boundary(e)) {
            return (Vec::new(), format!("?{} is not where it was", goal.name));
        }
        let checks = |attempt: &str| {
            let mut text = code.to_string();
            text.replace_range(s..e, attempt);
            let (_, checked) = self.module_of(&text);
            !checked.has_errors()
        };
        let mut found: Vec<String> = Vec::new();
        if let Ok(Plan::Try { attempts, .. }) = tactic::plan("search", goal, code) {
            for attempt in attempts {
                if !found.contains(&attempt) && checks(&attempt) {
                    found.push(attempt);
                }
            }
        }
        let ty = goal.context.iter().rev().fold(goal.ty.clone(), |t, (x, xt)| format!("({x} : {xt}) -> {t}"));
        let earlier = format!("{}\n", self.blanked_without(code, goal.span));
        let (session, _) = self.module_of(&earlier);
        let decls = {
            let before = session.source();
            let checked = session.check(&self.opts);
            Decl::all(&checked.declarations, &|t| find::bare(&before, t))
        };
        let applied: String = goal.context.iter().map(|(x, _)| format!(" {x}")).collect();
        for term in crate::prove::prove(&earlier, &ty, &decls, &self.opts, 8).unwrap_or_default() {
            let attempt = if applied.is_empty() { term } else { format!("(({term}){applied})") };
            if !found.contains(&attempt) && checks(&attempt) {
                found.push(attempt);
            }
        }
        let why = if found.is_empty() { format!("proof search found nothing the checker takes for ?{}", goal.name) } else { String::new() };
        (found, why)
    }

    /// What the finder searches: the prompt's declarations, as the REPL's
    /// finder has them (a package's root module's code is what its types
    /// are read against).
    fn catalog(&self) -> Catalog {
        let source = self.prompt.source();
        let earlier = match self.prompt.package() {
            Some(p) => format!("{}\n{source}", p.root_code()),
            None => source.clone(),
        };
        let checked = self.prompt.check(&self.opts);
        let mut decls = Decl::all(&checked.declarations, &|ty| find::bare(&earlier, ty));
        // the module's own are where the notebook has them: its code keeps
        // the file's lines
        for d in decls.iter_mut().filter(|d| d.module.is_empty()) {
            d.location = line_of(&self.code, &d.name).map(|n| (self.file.clone(), n));
        }
        Catalog::new(Index::new(decls), source, Some(self.opts))
    }

    /// `:ir`: what `code` is at each stage, as the REPL's `:ir` shows it.
    fn ir(&self, ask: u64, earlier: Option<String>, code: Option<String>, wanted: &[String]) -> Reply {
        let (earlier, code) = match (earlier, code) {
            (_, None) => match &self.last {
                Some(last) => last.clone(),
                None => return Reply::Ir { ask, title: String::new(), tabs: Vec::new(), errors: Some("nothing has been entered at the prompt yet: :ir CODE shows CODE, and Space i the cursor's cell".into()) },
            },
            (Some(earlier), Some(code)) => (earlier, code),
            (None, Some(code)) => (self.prompt.source(), code),
        };
        let wanted: Vec<&str> = wanted.iter().map(String::as_str).collect();
        let inspection = inspect::inspect(&earlier, &code, &self.opts, &wanted);
        let about = |name: &str| inspect::STAGES.iter().find(|(n, _)| *n == name).map_or("", |(_, a)| a).to_string();
        let tabs = inspection
            .stages
            .into_iter()
            .map(|(name, text)| Tab { name: name.to_string(), about: about(name), text: text.unwrap_or_else(|why| format!("({why})")) })
            .collect();
        let title = code.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim_end().to_string();
        Reply::Ir { ask, title, tabs, errors: inspection.errors.map(|e| e.trim_end().to_string()) }
    }

    /// Check an exercise, or an answer: whether it passed, and what to say
    /// of it, or whether it is not finished yet, and why.
    fn check(&self, steps: &[CheckStep]) -> Verdict {
        let (mut session, checked) = self.module();
        let first_error = |out: &Output| out.diagnostics.iter().find(|d| d.is_error()).map(|d| d.message.clone());
        // each goal with the type it wants, as its label says it
        let goals_in = |out: &Output| -> Vec<String> { out.diagnostics.iter().filter(|d| d.message.starts_with("goal ?")).map(|d| d.labels.first().map_or_else(|| d.message.clone(), |l| l.message.clone())).collect() };
        let mut said = Vec::new();
        for step in steps {
            match step {
                CheckStep::NoGoals => {
                    if let Some(why) = first_error(&checked) {
                        return Verdict::Unfinished(format!("the code does not check yet: {why}"));
                    }
                    let goals = goals_in(&checked);
                    if !goals.is_empty() {
                        let mut out = vec!["there are goals still to fill:".to_string()];
                        out.extend(goals.into_iter().map(|g| format!("  {g}")));
                        return Verdict::Unfinished(out.join("\n"));
                    }
                }
                CheckStep::Complete { answer, code } => {
                    let out = session.enter_in(code, &self.opts, Mode::Lower).output;
                    if out.has_errors() || runs_out(answer) {
                        // (the names in scope are read only when a name is not)
                        let mut names = None;
                        let mut begun = |word: &str| {
                            let names = names.get_or_insert_with(|| {
                                let earlier = session.source();
                                let checked = session.check(&self.opts);
                                crate::complete::Names::new(&Decl::all(&checked.declarations, &|t| find::bare(&earlier, t)), &[])
                            });
                            // (the built-in types, `Bool` and `Int`, are no declarations)
                            names.candidates("", word).iter().any(|n| n != word) || idyllic_builtins::Builtin::ALL.iter().any(|b| b.name() != word && b.name().starts_with(word))
                        };
                        return half_typed(answer, &out.diagnostics, &mut begun);
                    }
                    if !goals_in(&out).is_empty() {
                        return Verdict::Unfinished("a goal is no answer".into());
                    }
                }
                CheckStep::Declares { code, fails } => {
                    let out = session.enter_in(code, &self.opts, Mode::Lower).output;
                    if let Some(why) = first_error(&out) {
                        return Verdict::Wrong(format!("{fails}\n  ({why})"));
                    }
                }
                CheckStep::Says { expr, want } => {
                    let entered = session.enter_in(expr, &self.opts, Mode::Run);
                    let got = entered.output.display("<interactive>", &entered.source, OutputStyle::PLAIN);
                    if got.trim() != want.trim() {
                        let got = got.trim().lines().next().unwrap_or("nothing").to_string();
                        return Verdict::Wrong(format!("`{expr}` says {got}, and the lesson wants {}", want.trim()));
                    }
                    said.push(format!("`{expr}` is {}", want.trim()));
                }
            }
        }
        Verdict::Right(said)
    }

    /// What a tactic's plan comes to in the place of `goal`: the text the
    /// code checked with, or what was wrong with the first tried.
    fn attempt(&mut self, code: &str, goal: &Goal, plan: Plan) -> (Option<String>, String) {
        let (s, e) = goal.span;
        if !(s <= e && e <= code.len() && code.is_char_boundary(s) && code.is_char_boundary(e)) {
            return (None, format!("?{} is not where it was", goal.name));
        }
        let (attempts, search) = match plan {
            Plan::Try { attempts, search } => (attempts, search),
            Plan::Cases { var, ty } => {
                let datas = self.datas.get_or_insert_with(|| datas_of(&self.prompt, &self.opts));
                // a type of the notebook's own before one of the same name
                // further away
                let found = datas.iter().rev().find(|(t, _)| *t == ty).or_else(|| datas.iter().find(|(t, _)| t.rsplit('.').next() == Some(ty.as_str())));
                let Some((_, ctors)) = found else {
                    return (None, format!("{var} is a {ty}, which is no data type to match on"));
                };
                let taken: Vec<String> = goal.context.iter().map(|(x, _)| x.clone()).collect();
                (vec![tactic::cases(code, s, &goal.name, &var, ctors, &taken)], false)
            }
        };
        let mut why = String::new();
        let tried = |attempt: &str, why: &mut String| {
            let mut text = code.to_string();
            text.replace_range(s..e, attempt);
            let (_, checked) = self.module_of(&text);
            match checked.diagnostics.iter().find(|d| d.is_error()) {
                None => true,
                Some(d) => {
                    if why.is_empty() {
                        *why = d.labels.first().map_or_else(|| d.message.clone(), |l| format!("{}: {}", d.message, l.message));
                    }
                    false
                }
            }
        };
        for attempt in &attempts {
            if tried(attempt, &mut why) {
                return (Some(attempt.clone()), String::new());
            }
        }
        if search {
            // proof search, of the goal's type with what is in scope as
            // arguments (a definition is not a proof of itself, so what is
            // searched is the code before the goal's)
            let ty = goal.context.iter().rev().fold(goal.ty.clone(), |t, (x, xt)| format!("({x} : {xt}) -> {t}"));
            let earlier = format!("{}\n", self.blanked_without(code, goal.span));
            let (session, _) = self.module_of(&earlier);
            let decls = {
                let before = session.source();
                let checked = session.check(&self.opts);
                Decl::all(&checked.declarations, &|t| find::bare(&before, t))
            };
            let applied: String = goal.context.iter().map(|(x, _)| format!(" {x}")).collect();
            for term in crate::prove::prove(&earlier, &ty, &decls, &self.opts, 8).unwrap_or_default() {
                let attempt = format!("(({term}){applied})");
                if tried(&attempt, &mut why) {
                    return (Some(attempt), String::new());
                }
            }
            why = format!("search found nothing for ?{}", goal.name);
        }
        (None, why)
    }

    /// A fresh session with the module in it: inside the package, if the
    /// notebook is in one that checks, and with its code entered after.
    /// What checking the code said comes with it.
    fn module(&self) -> (Session, Output) {
        self.module_of(&self.code)
    }

    /// `code`, with everything from the goal at `span` to the end of its
    /// declaration left out: what proof search may use (a definition is
    /// not a proof of itself).
    fn blanked_without(&self, code: &str, span: (usize, usize)) -> String {
        // the declarations before the goal's line, by layout: from the last
        // line at column 0 before it
        let line_start = code[..span.0].rfind('\n').map_or(0, |i| i + 1);
        let mut decl_start = line_start;
        while decl_start > 0 {
            let prev = code[..decl_start - 1].rfind('\n').map_or(0, |i| i + 1);
            let line = &code[prev..decl_start - 1];
            decl_start = prev;
            if line.starts_with(|c: char| !c.is_whitespace()) && !line.contains(':') {
                continue;
            }
            if line.starts_with(|c: char| !c.is_whitespace()) {
                break;
            }
        }
        code[..decl_start].to_string()
    }

    /// The module as far as it checks, for the prompt and the eval cells: the
    /// code, and when it has errors, the code again with each top-level
    /// declaration an error is in left out (as blanks, so that offsets stay),
    /// until what is left checks. What checking the whole code said comes with
    /// it, and the first line of each declaration left out.
    fn usable(&self) -> (Session, Output, Vec<String>) {
        let (mut session, checked) = self.module();
        if !checked.has_errors() {
            return (session, checked, Vec::new());
        }
        let declarations = declarations(&self.code);
        let mut out = vec![false; declarations.len()];
        let mut code = self.code.clone();
        let mut more = errors_at(&checked);
        // (each round leaves out a declaration at least, or stops)
        loop {
            let mut fewer = false;
            for at in more {
                if let Some(i) = declarations.iter().position(|(r, _)| r.contains(&at))
                    && !out[i]
                {
                    out[i] = true;
                    fewer = true;
                    blank(&mut code, declarations[i].0.clone());
                }
            }
            if !fewer {
                break;
            }
            let again;
            (session, again) = self.module_of(&code);
            if !again.has_errors() {
                break;
            }
            more = errors_at(&again);
        }
        let left_out = declarations.into_iter().zip(out).filter(|(_, o)| *o).map(|((_, first), _)| first).collect();
        (session, checked, left_out)
    }

    /// The same, of `code`.
    fn module_of(&self, code: &str) -> (Session, Output) {
        let mut session = match self.package.as_deref().map(|dir| live::load(dir, &self.opts)) {
            Some(Ok((live, checked))) if !checked.has_errors() => Session::in_package(live.loaded),
            _ => Session::default(),
        };
        // (a notebook of no code, or the start screen's prompt, has nothing
        // to enter)
        let code = if code.trim().is_empty() { "" } else { code };
        let checked = if code.is_empty() { session.check(&self.opts) } else { session.enter_in(code, &self.opts, Mode::Lower).output };
        (session, checked)
    }
}

/// Where each error `checked` says is, in the module's own text (its first
/// file): those it places there.
fn errors_at(checked: &Output) -> Vec<usize> {
    checked
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .filter_map(|d| match checked.sources.locate(d.labels.first()?.span.start) {
            Some((0, at)) => Some(at),
            _ => None,
        })
        .collect()
}

/// The module's top-level declarations, by layout: each from a line at
/// column 0 to the next one, with a function's signature and its equations
/// (lines that start with the same name) as one; and each one's first line.
fn declarations(code: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let mut starts: Vec<(usize, &str)> = Vec::new();
    let mut at = 0;
    for line in code.split_inclusive('\n') {
        if line.starts_with(|c: char| !c.is_whitespace()) && !line.starts_with("--") {
            starts.push((at, line));
        }
        at += line.len();
    }
    let name = |line: &str| -> Option<String> {
        let word: String = line.chars().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '\'').collect();
        word.starts_with(|c: char| c.is_lowercase() || c == '_').then_some(word).filter(|w| !idyllic_lexer::keyword::words().any(|k| k == w))
    };
    let mut out: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    let mut last: Option<String> = None;
    for (n, &(start, line)) in starts.iter().enumerate() {
        let end = starts.get(n + 1).map_or(code.len(), |&(s, _)| s);
        let this = name(line);
        match out.last_mut() {
            Some((range, _)) if this.is_some() && this == last => range.end = end,
            _ => out.push((start..end, line.trim_end().to_string())),
        }
        last = this;
    }
    out
}

/// `range` of `code` made spaces, its line breaks kept.
fn blank(code: &mut String, range: std::ops::Range<usize>) {
    // (a character of more than one byte is made as many spaces)
    let blanked: String = code[range.clone()].chars().map(|c| if c == '\n' || c == '\r' { c.to_string() } else { " ".repeat(c.len_utf8()) }).collect();
    code.replace_range(range, &blanked);
}

/// What a run says after its error when declarations were left out of the
/// code for theirs.
fn left_out_note(left_out: &[String]) -> String {
    let each: Vec<String> = left_out.iter().map(|l| format!("  {l}")).collect();
    format!("\n(the code has errors, so these declarations were left out of this run:\n{}\nfix them, and run this again)", each.join("\n"))
}

/// What an answer, `answer`, is when checking it as a type said
/// `diagnostics`: not finished yet when every error is one that text on the
/// way to an answer has (a name not in scope that begins one in scope, as
/// `Ve` begins `Vec`, as `begun` says, or a type still short of an argument,
/// as `Vec (S Z)` is), or when the text runs out in the middle of something
/// (see [`runs_out`]); and otherwise wrong, with the first error that says
/// so.
fn half_typed(answer: &str, diagnostics: &[idyllic_diagnostics::Diagnostic], begun: &mut dyn FnMut(&str) -> bool) -> Verdict {
    let said = |d: &idyllic_diagnostics::Diagnostic| match d.labels.first() {
        Some(l) if !l.message.is_empty() && l.message != "used here" => format!("{}: {}", d.message, l.message),
        _ => d.message.clone(),
    };
    let errors: Vec<_> = diagnostics.iter().filter(|d| d.is_error()).collect();
    if runs_out(answer) {
        return Verdict::Unfinished("it stops in the middle".into());
    }
    let on_the_way = |d: &idyllic_diagnostics::Diagnostic, begun: &mut dyn FnMut(&str) -> bool| {
        if let Some(name) = d.message.strip_prefix("name not in scope: ") {
            return begun(name.trim());
        }
        // `expected Type, but this has type Nat -> Type -> Type`: arguments
        // still to come
        d.message == "type mismatch" && d.labels.first().and_then(|l| l.message.strip_prefix("expected ")).and_then(|l| l.split_once(", but this has type ")).is_some_and(|(want, has)| result_of(has).is_some_and(|r| r == want.trim()))
    };
    match errors.iter().find(|d| !on_the_way(d, begun)) {
        Some(d) => Verdict::Wrong(said(d)),
        None => Verdict::Unfinished(errors.first().map_or_else(String::new, |d| d.message.clone())),
    }
}

/// Whether `answer` stops in the middle of something: a bracket still open,
/// or an operator with nothing after it (`Nat ->`, `Nat -`).
fn runs_out(answer: &str) -> bool {
    let open = answer.chars().fold(0i32, |n, c| match c {
        '(' | '[' | '{' => n + 1,
        ')' | ']' | '}' => n - 1,
        _ => n,
    });
    open > 0 || answer.trim_end().ends_with(|c: char| "-=<>:|\\.,!&*+/@$%^~".contains(c))
}

/// What a function type finally gives, after its arrows at the top (`Type`
/// of `Nat -> Type -> Type`); `None` when it is no function type.
fn result_of(ty: &str) -> Option<&str> {
    let bytes = ty.as_bytes();
    let mut depth = 0i32;
    let mut last = None;
    for i in 0..bytes.len() {
        match bytes[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'-' if depth == 0 && bytes.get(i + 1) == Some(&b'>') => last = Some(i + 2),
            _ => {}
        }
    }
    last.map(|at| ty[at..].trim())
}

/// The line (one-based) of `code` that declares `name`: where a
/// definition's first line is, or the type a constructor is of.
fn line_of(code: &str, name: &str) -> Option<usize> {
    let (head, last) = name.split_once('.').map_or((name, name), |(h, _)| (h, name.rsplit('.').next().unwrap_or(name)));
    let defines = |l: &str| l.strip_prefix(last).is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', ':']));
    let declares = |l: &str| {
        let mut words = l.split_whitespace();
        matches!(words.next(), Some("data" | "codata" | "type" | "effect" | "trait" | "record")) && words.next() == Some(head)
    };
    let lines: Vec<&str> = code.lines().map(|l| l.strip_prefix("@pub ").unwrap_or(l)).collect();
    let at = if head == last { lines.iter().position(|l| defines(l) || declares(l)) } else { lines.iter().position(|l| declares(l)) };
    at.map(|n| n + 1)
}

/// Whether an entry was kept by its session: declarations alone, with no
/// errors.
fn keeps(output: &Output) -> bool {
    output.body_type.is_none() && !output.has_errors()
}

/// The prompt's names by spelling, as `kept` has them, made again only once
/// its session has changed.
fn spelled_now<'a>(kept: &'a mut Option<(String, Spelled)>, prompt: &Session, opts: &Options) -> &'a Spelled {
    let source = prompt.source();
    if kept.as_ref().is_none_or(|(of, _)| *of != source) {
        *kept = Some((source, spelled(prompt, opts)));
    }
    &kept.as_ref().expect("made").1
}

/// What a session's names are, by spelling, as the REPL's prompt has them.
fn spelled(session: &Session, opts: &Options) -> Spelled {
    let earlier = session.source();
    let checked = session.check(opts);
    let decls = Decl::all(&checked.declarations, &|ty| find::bare(&earlier, ty));
    Spelled::new(&decls)
}

/// The goals a check found, in order, each with where it is and what is in
/// scope (read off the checker's own message for it).
fn goals_in(checked: &Output) -> Vec<Goal> {
    let mut out = Vec::new();
    for d in &checked.diagnostics {
        let Some(name) = d.message.strip_prefix("goal ?") else { continue };
        let Some(label) = d.labels.first() else { continue };
        // (spans are the entry's own; an entry is compiled after nothing
        // but `use` lines, which the session takes off)
        let span = match checked.sources.locate(label.span.start) {
            Some((0, at)) => (at, at + (label.span.end - label.span.start)),
            _ => continue,
        };
        let ty = label.message.split_once(" : ").map_or_else(String::new, |(_, t)| t.to_string());
        let mut context = Vec::new();
        for help in &d.help {
            for line in help.lines().skip_while(|l| !l.starts_with("in scope")).skip(1) {
                let line = line.trim();
                let line = line.split("  (grade").next().unwrap_or(line);
                if let Some((x, t)) = line.split_once(" : ") {
                    context.push((x.trim().to_string(), t.trim().to_string()));
                }
            }
        }
        out.push(Goal { name: name.to_string(), ty, context, span });
    }
    out
}

/// What a check said of places in the entry's own code (the notebook's),
/// in order, goals marked as goals.
fn problems_in(checked: &Output) -> Vec<Problem> {
    let mut out = Vec::new();
    for d in &checked.diagnostics {
        let Some(label) = d.labels.first() else { continue };
        let span = match checked.sources.locate(label.span.start) {
            Some((0, at)) => (at, at + (label.span.end - label.span.start)),
            _ => continue,
        };
        let level = if d.message.starts_with("goal ?") {
            Level::Goal
        } else if d.is_error() {
            Level::Error
        } else {
            Level::Warning
        };
        let mut detail = Vec::new();
        if level == Level::Goal {
            // what it wants, as its label says it: `?p : T`
            out.push(Problem { level, message: label.message.clone(), detail, span });
            continue;
        }
        if !label.message.trim().is_empty() && label.message != d.message {
            detail.push(label.message.trim().to_string());
        }
        for h in &d.help {
            detail.extend(h.lines().filter(|l| !l.trim().is_empty()).map(|l| l.trim_end().to_string()));
        }
        out.push(Problem { level, message: d.message.clone(), detail, span });
    }
    out
}

/// Each data type in scope and its constructors, with how many explicit
/// arguments each takes.
fn datas_of(session: &Session, opts: &Options) -> Vec<(String, Vec<(String, usize)>)> {
    let earlier = session.source();
    let checked = session.check(opts);
    let decls = Decl::all(&checked.declarations, &|t| find::bare(&earlier, t));
    let mut out: Vec<(String, Vec<(String, usize)>)> = Vec::new();
    for d in decls.iter().filter(|d| d.kind == find::Kind::Constructor) {
        let Some((ty, _)) = d.name.rsplit_once('.') else { continue };
        // (one from elsewhere under where it is from: the prelude's `Nat`
        // is another type than a `Nat` of the notebook's own)
        let ty = if d.module.is_empty() { ty.to_string() } else { format!("{}.{ty}", d.module) };
        let arity = explicit_arrows(&d.detail);
        match out.iter_mut().find(|(t, _)| *t == ty) {
            Some((_, cs)) => cs.push((d.spelling.clone(), arity)),
            None => out.push((ty, vec![(d.spelling.clone(), arity)])),
        }
    }
    out
}

/// How many explicit arguments a type takes: its arrows at the top, those
/// after a binder in braces left out.
pub fn explicit_arrows(ty: &str) -> usize {
    let mut depth = 0i32;
    let mut count = 0;
    let mut implicit = false;
    let bytes = ty.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b'{' if depth == 0 => {
                implicit = true;
                depth += 1;
            }
            b'{' => depth += 1,
            b'}' => depth -= 1,
            b'-' if depth == 0 && bytes.get(i + 1) == Some(&b'>') => {
                if !std::mem::take(&mut implicit) {
                    count += 1;
                }
                i += 1;
            }
            b'!' if depth == 0 => break,
            _ => {}
        }
        i += 1;
    }
    count
}

/// The language server's completion items as offers, in the order of
/// their `sortText` (best first).
fn offers(v: &serde_json::Value) -> Vec<Offer> {
    let mut items: Vec<&serde_json::Value> = v["items"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let key = |i: &serde_json::Value| i["sortText"].as_str().or(i["label"].as_str()).unwrap_or("").to_string();
    items.sort_by_key(|i| key(i));
    items
        .into_iter()
        .filter_map(|i| {
            let label = i["label"].as_str()?.to_string();
            let filter = i["filterText"].as_str().unwrap_or(&label).to_string();
            Some(Offer { label, detail: i["detail"].as_str().map(str::to_string), filter })
        })
        .collect()
}

/// The module of Std whose file, in the repository, is `file`:
/// `lib/Std/src/Collections/List.idl` is `Std.Collections.List`, and
/// `lib/Std/src/Lib.idl` is `Std`.
fn std_module(file: &str) -> Option<String> {
    let path = file.strip_prefix("lib/Std/src/")?.strip_suffix(".idl")?;
    let std = idyllic::stdlib::NAME;
    Some(if path == "Lib" { std.to_string() } else { format!("{std}.{}", path.replace('/', ".")) })
}

/// Where `word` is in `line` as a whole word, as a byte.
fn word_in(line: &str, word: &str) -> Option<usize> {
    let part = |c: char| c.is_alphanumeric() || c == '_' || c == '\'';
    let mut from = 0;
    while let Some(i) = line[from..].find(word) {
        let at = from + i;
        let before = line[..at].chars().next_back().is_none_or(|c| !part(c));
        let after = line[at + word.len()..].chars().next().is_none_or(|c| !part(c));
        if word.is_empty() || (before && after) {
            return Some(at);
        }
        from = at + word.len().max(1);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_the_compiler_panics_on_is_answered_as_a_check() {
        // the answer box waits on a `Live` answer, and `Space L k` on a
        // `Checked` one: either would wait for good on an `Answered`
        let live = Request::Live { generation: 7, input: "Vec (S Z)".into(), steps: Vec::new() };
        assert!(matches!(&instead(&live)[..], [Reply::Live { generation: 7, input, verdict: Verdict::Unfinished(why) } ] if input == "Vec (S Z)" && why.contains("compiler stopped")));
        let check = Request::Check { generation: 8, steps: Vec::new() };
        assert!(matches!(&instead(&check)[..], [Reply::Checked { generation: 8, passed: false, said }] if said.iter().any(|s| s.contains("compiler stopped"))));
        // and a run, and a tactic's step, end too
        assert!(matches!(&instead(&Request::Run { generation: 9, cells: Vec::new() })[..], [Reply::Answered { .. }, Reply::Done { generation: 9 }]));
        let goal = Goal { name: "g".into(), ty: "Nat".into(), context: Vec::new(), span: (0, 2) };
        assert!(matches!(&instead(&Request::Try { generation: 10, code: "?g".into(), goal, plan: Plan::Try { attempts: Vec::new(), search: false } })[..], [Reply::Tried { generation: 10, chosen: None, why }] if why.contains("compiler stopped")));
    }

    #[test]
    fn a_declaration_is_its_signature_and_equations_and_what_is_indented_under_them() {
        let code = "-- a note\nfib : Int -> Int\nfib n\n  | n < 2 = n\n  | otherwise = 1\n\ndata T = A\n       | B\ndata U = C\nx = 1\n";
        let found: Vec<(&str, String)> = declarations(code).into_iter().map(|(r, first)| (&code[r], first)).collect();
        assert_eq!(found.len(), 4, "{found:?}");
        assert!(found[0].0.starts_with("fib : Int") && found[0].0.ends_with("otherwise = 1\n\n"), "{:?}", found[0]);
        assert_eq!(found[0].1, "fib : Int -> Int");
        assert_eq!(found[1].0, "data T = A\n       | B\n", "two data types are two declarations");
        assert_eq!(found[2].1, "data U = C");
        assert_eq!(found[3].0, "x = 1\n");
        let mut blanked = code.to_string();
        blank(&mut blanked, declarations(code)[1].0.clone());
        assert_eq!(blanked.len(), code.len());
        assert!(blanked.contains("\n\n          \n          \ndata U"), "{blanked:?}");
    }

    #[test]
    fn what_stops_in_the_middle_and_what_still_wants_an_argument() {
        assert!(runs_out("Vec (S (S"));
        assert!(runs_out("Nat ->"));
        assert!(runs_out("Nat - "));
        assert!(!runs_out("Vec (S (S Z)) Bool"));
        assert!(!runs_out("Vec (S (S Z)) Bool)"));
        assert_eq!(result_of("Nat -> Type -> Type"), Some("Type"));
        assert_eq!(result_of("(a : Type) -> Type"), Some("Type"));
        assert_eq!(result_of("(f : Nat -> Nat) -> Nat"), Some("Nat"));
        assert_eq!(result_of("Vec (S Z) Bool"), None);
    }
}
