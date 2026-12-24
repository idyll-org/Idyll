//! **The notebook**: `idyll notebook File.lidl`, a literate module
//! (docs/LITERATE.md) opened full-screen, its prose as text and each cell in
//! a box of its own, with the REPL's prompt at the bottom.
//!
//! This is the first stage of the notebook IDE's design ("Idyll REPL as a
//! notebook IDE", docs/NOTEBOOK.md says what is built): reading a notebook,
//! running its `idyll eval` cells against its code and writing what each
//! came to into the file as its `output` block, and the prompt over the
//! same module. A cell is edited in place with Helix's keys, or handed to
//! `$EDITOR`, and the notebook is saved a moment after each change; it is
//! read again when another editor changes the file.
//!
//! Bare `idyll` on a terminal opens the start screen ([`start`]): a new
//! notebook, the ones opened lately and those in the notebooks folder, the
//! tour and the line REPL.
//!
//! - [`doc`]: the file, cut into prose and cells, and outputs written back;
//! - [`editor`]: a cell's text, edited in place;
//! - [`library`]: where notebooks are kept, and what a new one is called;
//! - [`prompt`]: the REPL's line, at the bottom;
//! - [`start`]: the start screen;
//! - [`tactic`]: tactic mode's steps, as text put in a goal's place;
//! - [`worker`]: the compiler and the runs, on a thread of their own;
//! - [`view`]: what is on the screen and what keys do, with no terminal.

pub mod doc;
pub mod editor;
pub mod learn;
pub mod library;
pub mod prompt;
pub mod start;
pub mod tactic;
pub mod view;
pub mod worker;

use doc::Notebook;
use idyllic::pipeline::Options;
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use start::{Item, Start};
use std::io::IsTerminal;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime};
use view::View;

/// How often the file is looked at for a change made elsewhere.
const WATCH: Duration = Duration::from_millis(300);

/// Open the notebook at `path` (made, if there is none) until it is left.
/// Whether the full-screen notebook can be drawn here: both standard
/// streams are a terminal.
pub fn has_terminal() -> bool {
    std::io::stdout().is_terminal() && std::io::stdin().is_terminal()
}

/// What leaving the notebook asks for.
pub enum Left {
    Done(ExitCode),
    /// the line REPL, and whether to start its tour
    LineRepl { tour: bool },
}

/// Open the notebook at `path` (made, if there is none) until it is left.
pub fn run(opts: &Options, path: &Path) -> ExitCode {
    if !idyllic::literate::is_literate(path) {
        eprintln!("error: {} is not a notebook: a notebook is a literate module, a `.lidl` file", path.display());
        return ExitCode::FAILURE;
    }
    if !has_terminal() {
        eprintln!("error: the notebook is a full-screen program, and needs a terminal");
        return ExitCode::FAILURE;
    }
    let view = match open(opts, path) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    match screen(opts, Screen::Notebook(view)) {
        Ok(Left::Done(code)) => code,
        // (not asked for from a notebook)
        Ok(Left::LineRepl { .. }) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The start screen, what bare `idyll` opens on a terminal, until it or
/// the notebook opened from it is left.
pub fn start(opts: &Options) -> Left {
    let mut start = Start::new(crate::user_dirs::notebooks_dir(), library::recent());
    if !opts.style.color {
        start = start.plain();
    }
    match screen(opts, Screen::Start(start)) {
        Ok(left) => left,
        Err(e) => {
            eprintln!("error: {e}");
            Left::Done(ExitCode::FAILURE)
        }
    }
}

/// The notebook at `path`, read (or made), and remembered as opened.
fn open(opts: &Options, path: &Path) -> Result<View, String> {
    let notebook = Notebook::open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    library::remember(path, None);
    // a notebook under a package's directory sees the package
    let package = path.parent().and_then(|dir| crate::live::find_root(if dir.as_os_str().is_empty() { Path::new(".") } else { dir }));
    let view = View::new(notebook, package);
    Ok(if opts.style.color { view } else { view.plain() })
}

/// The start screen, without colour if the command has none.
fn plain_if(opts: &Options, start: Start) -> Start {
    if opts.style.color { start } else { start.plain() }
}

/// Lesson `n` of the course, its notebook written into the course's
/// folder the first time.
fn lesson(opts: &Options, n: usize) -> Result<View, String> {
    let folder = learn::folder().ok_or("there is no folder for notebooks: neither HOME nor a config.toml names one")?;
    let path = learn::open_in(&folder, n).map_err(|e| format!("cannot write the lesson into {}: {e}", folder.display()))?;
    open(opts, &path)
}

/// A new notebook, in the notebooks folder.
fn new_notebook(opts: &Options) -> Result<View, String> {
    let folder = crate::user_dirs::notebooks_dir().ok_or("there is no folder for notebooks: neither HOME nor a config.toml names one")?;
    let path = library::untitled(&folder).map_err(|e| format!("cannot make {}: {e}", folder.display()))?;
    open(opts, &path)
}

enum Screen {
    Start(Start),
    Notebook(View),
}

/// When the file last changed, and how long it is.
fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn screen(opts: &Options, first: Screen) -> std::io::Result<Left> {
    use ratatui::crossterm::{cursor, execute, terminal};
    let (to_worker, from_worker) = worker::start(*opts);
    let mut screen = first;
    let _ = to_worker.send(match &mut screen {
        Screen::Start(s) => s.load(),
        Screen::Notebook(v) => v.load(),
    });
    terminal::enable_raw_mode()?;
    let mut out = std::io::stdout();
    execute!(out, terminal::EnterAlternateScreen)?;
    let result = (|| {
        let mut terminal = ratatui::Terminal::new(ratatui::backend::CrosstermBackend::new(std::io::stdout()))?;
        terminal.clear()?;
        let path_of = |s: &Screen| if let Screen::Notebook(v) = s { Some(v.notebook.path.clone()) } else { None };
        let mut seen = path_of(&screen).and_then(|p| stamp(&p));
        let mut looked = Instant::now();
        loop {
            while let Ok(reply) = from_worker.try_recv() {
                match &mut screen {
                    Screen::Start(s) => s.reply(reply),
                    Screen::Notebook(v) => {
                        v.reply(reply);
                        // (what the notebook wrote itself is not a change to read)
                        seen = stamp(&v.notebook.path);
                    }
                }
            }
            if let Screen::Notebook(view) = &mut screen {
                if let Some(load) = view.tick(Instant::now()) {
                    let _ = to_worker.send(load);
                    seen = stamp(&view.notebook.path);
                }
                if looked.elapsed() >= WATCH {
                    looked = Instant::now();
                    let now = stamp(&view.notebook.path);
                    if now != seen {
                        seen = now;
                        if view.unsaved() {
                            // the notebook's changes are saved over it in a moment
                            view.say("the file changed elsewhere too; the notebook's changes are kept");
                        } else if view.notebook.reload() {
                            let _ = to_worker.send(view.reloaded());
                        }
                    }
                }
            }
            terminal.draw(|f| match &mut screen {
                Screen::Start(s) => s.draw(f),
                Screen::Notebook(v) => v.draw(f),
            })?;
            // short, while the worker has something to say
            let busy = matches!(&screen, Screen::Notebook(v) if v.busy());
            let wait = if busy { Duration::from_millis(50) } else { Duration::from_millis(150) };
            if !event::poll(wait)? {
                continue;
            }
            // a key is reported pressed and released on some platforms;
            // only the press is a keystroke
            let Event::Key(k) = event::read()? else { continue };
            if k.kind == KeyEventKind::Release {
                continue;
            }
            // what to open next, if anything
            let mut next: Option<Result<View, String>> = None;
            match &mut screen {
                Screen::Start(start) => {
                    let step = start.key(k);
                    for request in step.requests {
                        let _ = to_worker.send(request);
                    }
                    if step.quit {
                        return Ok(Left::Done(ExitCode::SUCCESS));
                    }
                    match step.chosen {
                        Some(Item::LineRepl) => return Ok(Left::LineRepl { tour: false }),
                        Some(Item::Tour) => return Ok(Left::LineRepl { tour: true }),
                        Some(Item::New) => next = Some(new_notebook(opts)),
                        Some(Item::Learn) => {
                            let _ = to_worker.send(start.load());
                            *start = plain_if(opts, Start::contents(learn::done()));
                        }
                        Some(Item::Back) => *start = plain_if(opts, Start::new(crate::user_dirs::notebooks_dir(), library::recent())),
                        Some(Item::Lesson(n)) => next = Some(lesson(opts, n)),
                        Some(Item::Open(path)) => {
                            next = Some(if idyllic::literate::is_literate(&path) {
                                open(opts, &path)
                            } else {
                                Err(format!("{} is not a notebook: a notebook is a `.lidl` file", path.display()))
                            })
                        }
                        None => {}
                    }
                }
                Screen::Notebook(view) => {
                    let step = view.key(k);
                    for request in step.requests {
                        let _ = to_worker.send(request);
                    }
                    if let Some(cell) = step.external {
                        // the terminal is the editor's until it is done
                        execute!(std::io::stdout(), cursor::Show, terminal::LeaveAlternateScreen)?;
                        terminal::disable_raw_mode()?;
                        let edited = in_editor(view.notebook.cell_text(cell));
                        terminal::enable_raw_mode()?;
                        execute!(std::io::stdout(), terminal::EnterAlternateScreen)?;
                        terminal.clear()?;
                        match edited {
                            Ok(body) => view.edited_outside(cell, &body),
                            Err(e) => view.say(e),
                        }
                    }
                    if let Some(to) = step.move_to
                        && let Err(e) = view.move_to(to)
                    {
                        view.say(e);
                    }
                    if step.new_notebook {
                        let _ = view.save_now();
                        next = Some(new_notebook(opts));
                    }
                    if let Some(path) = step.open {
                        let _ = view.save_now();
                        next = Some(open(opts, &path));
                    }
                    if step.contents {
                        let _ = view.save_now();
                        let start = plain_if(opts, Start::contents(learn::done()));
                        let _ = to_worker.send(start.load());
                        screen = Screen::Start(start);
                        continue;
                    }
                    if step.quit {
                        // (nothing to check any more: only saved)
                        let _ = view.save_now();
                        return Ok(Left::Done(ExitCode::SUCCESS));
                    }
                }
            }
            match next {
                Some(Ok(mut view)) => {
                    let _ = to_worker.send(view.load());
                    seen = stamp(&view.notebook.path);
                    screen = Screen::Notebook(view);
                }
                Some(Err(e)) => match &mut screen {
                    Screen::Start(s) => s.say(e),
                    Screen::Notebook(v) => v.say(e),
                },
                None => {}
            }
        }
    })();
    execute!(out, cursor::Show, terminal::LeaveAlternateScreen)?;
    terminal::disable_raw_mode()?;
    result
}

/// A cell's text edited in `$VISUAL` or `$EDITOR` (`vi` without either),
/// in a file of its own named as Idyll, so that the editor colours it.
fn in_editor(text: &str) -> Result<String, String> {
    let editor = std::env::var("VISUAL").or_else(|_| std::env::var("EDITOR")).unwrap_or_else(|_| "vi".to_string());
    let file = std::env::temp_dir().join(format!("idyll-notebook-{}-cell.idl", std::process::id()));
    std::fs::write(&file, text).map_err(|e| format!("could not write {}: {e}", file.display()))?;
    // `$EDITOR` may carry its own arguments: `code --wait`
    let mut words = editor.split_whitespace();
    let program = words.next().unwrap_or("vi");
    let status = std::process::Command::new(program).args(words).arg(&file).status();
    let body = std::fs::read_to_string(&file);
    let _ = std::fs::remove_file(&file);
    match status {
        Ok(s) if s.success() => body.map_err(|e| format!("could not read the cell back: {e}")),
        Ok(s) => Err(format!("{editor} stopped with {s}, so the cell is as it was")),
        Err(e) => Err(format!("could not start {editor}: {e}")),
    }
}
