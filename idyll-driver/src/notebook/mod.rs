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
//! - [`doc`]: the file, cut into prose and cells, and outputs written back;
//! - [`editor`]: a cell's text, edited in place;
//! - [`worker`]: the compiler and the runs, on a thread of their own;
//! - [`view`]: what is on the screen and what keys do, with no terminal.

pub mod doc;
pub mod editor;
pub mod view;
pub mod worker;

use doc::Notebook;
use idyllic::pipeline::Options;
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use std::io::IsTerminal;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime};
use view::View;

/// How often the file is looked at for a change made elsewhere.
const WATCH: Duration = Duration::from_millis(300);

/// Open the notebook at `path` (made, if there is none) until it is left.
pub fn run(opts: &Options, path: &Path) -> ExitCode {
    if !idyllic::literate::is_literate(path) {
        eprintln!("error: {} is not a notebook: a notebook is a literate module, a `.lidl` file", path.display());
        return ExitCode::FAILURE;
    }
    if !std::io::stdout().is_terminal() || !std::io::stdin().is_terminal() {
        eprintln!("error: the notebook is a full-screen program, and needs a terminal");
        return ExitCode::FAILURE;
    }
    let notebook = match Notebook::open(path) {
        Ok(nb) => nb,
        Err(e) => {
            eprintln!("error: cannot open {}: {e}", path.display());
            return ExitCode::FAILURE;
        }
    };
    // a notebook under a package's directory sees the package
    let package = path.parent().and_then(|dir| crate::live::find_root(if dir.as_os_str().is_empty() { Path::new(".") } else { dir }));
    let mut view = View::new(notebook, package);
    if !opts.style.color {
        view = view.plain();
    }
    match screen(opts, view) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// When the file last changed, and how long it is.
fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn screen(opts: &Options, mut view: View) -> std::io::Result<()> {
    use ratatui::crossterm::{cursor, execute, terminal};
    let (to_worker, from_worker) = worker::start(*opts);
    let _ = to_worker.send(view.load());
    terminal::enable_raw_mode()?;
    let mut out = std::io::stdout();
    execute!(out, terminal::EnterAlternateScreen)?;
    let result = (|| {
        let mut terminal = ratatui::Terminal::new(ratatui::backend::CrosstermBackend::new(std::io::stdout()))?;
        terminal.clear()?;
        let mut seen = stamp(&view.notebook.path);
        let mut looked = Instant::now();
        loop {
            while let Ok(reply) = from_worker.try_recv() {
                view.reply(reply);
                // (what the notebook wrote itself is not a change to read)
                seen = stamp(&view.notebook.path);
            }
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
            terminal.draw(|f| view.draw(f))?;
            // short, while the worker has something to say
            let wait = if view.busy() { Duration::from_millis(50) } else { Duration::from_millis(150) };
            if !event::poll(wait)? {
                continue;
            }
            match event::read()? {
                // a key is reported pressed and released on some platforms;
                // only the press is a keystroke
                Event::Key(k) if k.kind != KeyEventKind::Release => {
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
                    if step.quit {
                        // (nothing to check any more: only saved)
                        let _ = view.save_now();
                        return Ok(());
                    }
                }
                _ => {}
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
