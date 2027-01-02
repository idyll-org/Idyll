//! **The notebook**: `idyll notebook File.lidl`, a literate module
//! (docs/LITERATE.md) opened full-screen, its prose as text and each cell in
//! a box of its own, with the REPL's prompt at the bottom.
//!
//! This is the first stage of the notebook IDE's design ("Idyll REPL as a
//! notebook IDE", docs/NOTEBOOK.md says what is built): reading a notebook,
//! running its `idyll eval` cells against its code and writing what each
//! came to into the file as its `output` block, and the prompt over the
//! same module. A cell is edited in place with vim's keys (or Helix's), or handed to
//! `$EDITOR`, and the notebook is saved a moment after each change; it is
//! read again when another editor changes the file.
//!
//! Bare `idyll` on a terminal opens the start screen ([`start`]): a new
//! notebook, the line REPL, the tour and the course, and beside them the
//! notebooks opened lately and those in the notebooks folder. `idyll repl` on a terminal opens a package as a
//! project ([`project`]): a notebook, with the file tree at the package's
//! root beside it.
//!
//! - [`buffers`]: the notebooks open at once;
//! - [`doc`]: the file, cut into prose and cells, and outputs written back;
//! - [`editor`]: a cell's text, edited in place;
//! - [`library`]: where notebooks are kept, and what a new one is called;
//! - [`places`]: where the start screen's parts go;
//! - [`prompt`]: the REPL's line, at the bottom;
//! - [`source`]: a module of code, open to be read beside the notebooks;
//! - [`start`]: the start screen;
//! - [`tactic`]: tactic mode's steps, as text put in a goal's place;
//! - [`tour`]: the tour, a notebook a section;
//! - [`tree`]: the file tree, and the file picker;
//! - [`worker`]: the compiler and the runs, on a thread of their own;
//! - [`view`]: what is on the screen and what keys do, with no terminal.

pub mod buffers;
pub mod doc;
pub mod editor;
pub mod learn;
pub mod library;
pub mod link;
pub mod paint;
pub mod places;
pub mod prompt;
pub mod source;
pub mod start;
pub mod tactic;
pub mod tour;
pub mod tree;
pub mod view;
pub mod worker;

use buffers::Buffers;
use doc::Notebook;
use idyllic::pipeline::Options;
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use start::{Item, Start};
use std::io::IsTerminal;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime};
use tree::Tree;
use view::{BufferMove, View};

/// How often the file is looked at for a change made elsewhere.
const WATCH: Duration = Duration::from_millis(300);

/// Whether the full-screen notebook can be drawn here: both standard
/// streams are a terminal.
pub fn has_terminal() -> bool {
    std::io::stdout().is_terminal() && std::io::stdin().is_terminal()
}

/// What leaving the notebook asks for.
pub enum Left {
    Done(ExitCode),
    /// the line REPL
    LineRepl,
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
    match screen(opts, Screen::Notebook(view), None) {
        Ok(Left::Done(code)) => code,
        // (not asked for from a notebook)
        Ok(Left::LineRepl) => ExitCode::SUCCESS,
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
    match screen(opts, Screen::Start(start), None) {
        Ok(left) => left,
        Err(e) => {
            eprintln!("error: {e}");
            Left::Done(ExitCode::FAILURE)
        }
    }
}

/// `idyll repl [path]` on a terminal: the package `path` is in, opened as
/// a project, until it is left. The file tree is at the package's root,
/// beside the notebook `path` names, or else the first in the package's
/// `notebooks/` folder, by name; with neither, the start screen, and what
/// is opened from it has the tree too. `None` when `path` is in no
/// package, or is a workspace, for the line REPL to say so as it always
/// has.
pub fn project(opts: &Options, path: &Path) -> Option<Left> {
    let root = crate::live::find_root(path)?;
    if let Some(manifest) = crate::package::manifest_path(&root)
        && !root.join("src").is_dir()
        && std::fs::read_to_string(manifest).unwrap_or_default().lines().any(|l| l.trim() == "[workspace]")
    {
        return None;
    }
    let notebook = if path.is_file() && idyllic::literate::is_literate(path) {
        Some(path.to_path_buf())
    } else {
        first_notebook(&root.join("notebooks"))
    };
    let first = match notebook {
        Some(p) => match open(opts, &p) {
            Ok(v) => Screen::Notebook(v),
            Err(e) => {
                eprintln!("error: {e}");
                return Some(Left::Done(ExitCode::FAILURE));
            }
        },
        None => Screen::Start(plain_if(opts, Start::new(crate::user_dirs::notebooks_dir(), library::recent()))),
    };
    Some(match screen(opts, first, Some(root)) {
        Ok(left) => left,
        Err(e) => {
            eprintln!("error: {e}");
            Left::Done(ExitCode::FAILURE)
        }
    })
}

/// The first notebook in `dir`, by name, as the file tree lists it: a file
/// of its own, never a link (which [`Notebook::open`] would refuse).
fn first_notebook(dir: &Path) -> Option<PathBuf> {
    let own_file = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file());
    tree::entries(dir).into_iter().find(|(p, folder)| !folder && idyllic::literate::is_literate(p) && own_file(p)).map(|(p, _)| p)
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

/// The file at `path`, a module of code, opened to be read beside the
/// notebooks, on line `line` (one-based) if one is given.
fn open_source(opts: &Options, path: &Path, line: Option<usize>) -> Result<View, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let source = source::Source::new(path, text, line);
    // what its prompt sees: the package it is in, if it is a package's
    let package = match tree::surroundings(path) {
        (_, Some(_)) => None,
        (root, None) => crate::live::find_root(&root).map(|_| root),
    };
    let view = View::of_source(source, package);
    Ok(if opts.style.color { view } else { view.plain() })
}

/// The start screen, without colour if the command has none.
fn plain_if(opts: &Options, start: Start) -> Start {
    if opts.style.color { start } else { start.plain() }
}

/// Lesson `n` of a course, its notebook written into the course's folder
/// the first time.
fn lesson(opts: &Options, which: learn::Which, n: usize) -> Result<View, String> {
    let course = which.course();
    let folder = course.folder().ok_or("there is no folder for notebooks: neither HOME nor a config.toml names one")?;
    let path = course.open_in(&folder, n).map_err(|e| format!("cannot write the {} into {}: {e}", course.noun, folder.display()))?;
    open(opts, &path)
}

/// The tour at step `n`: its section's notebook, written into the tour's
/// folder the first time, the cursor on the step's heading (or, for a
/// section's first step, at the top, where the section says how the tour
/// is taken).
fn tour(opts: &Options, n: usize) -> Result<View, String> {
    let section = crate::tour::STEPS.get(n).ok_or("the tour has no such step")?.section;
    let folder = tour::folder().ok_or("there is no folder for notebooks: neither HOME nor a config.toml names one")?;
    let path = tour::open_in(&folder, section).map_err(|e| format!("cannot write the tour into {}: {e}", folder.display()))?;
    let mut view = open(opts, &path)?;
    if section.first() != Some(n) {
        view.to_step(n);
    }
    Ok(view)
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

/// The screen, from `first` until it is left. With a `project`, each
/// notebook has the file tree at its root, shown.
fn screen(opts: &Options, first: Screen, project: Option<PathBuf>) -> std::io::Result<Left> {
    use ratatui::crossterm::{cursor, execute, terminal};
    let (to_worker, from_worker) = worker::start(*opts);
    let mut screen = match (first, &project) {
        (Screen::Notebook(v), Some(root)) => Screen::Notebook(v.with_tree(Tree::new(root), true)),
        (first, _) => first,
    };
    let _ = to_worker.send(match &mut screen {
        Screen::Start(s) => s.load(),
        Screen::Notebook(v) => v.load(),
    });
    // the notebooks open, the one on the screen with them
    let mut buffers: Buffers<View> = Buffers::default();
    // the file trees of the folders another buffer's file was in, by root,
    // each as it was left, for the tree to go back to as the buffers change
    let mut trees: HashMap<PathBuf, Tree> = HashMap::new();
    if matches!(screen, Screen::Notebook(_)) {
        buffers.opened(None);
    }
    terminal::enable_raw_mode()?;
    let mut out = std::io::stdout();
    execute!(out, terminal::EnterAlternateScreen)?;
    let result = (|| {
        let mut terminal = ratatui::Terminal::new(ratatui::backend::CrosstermBackend::new(std::io::stdout()))?;
        terminal.clear()?;
        let path_of = |s: &Screen| if let Screen::Notebook(v) = s { Some(v.path().to_path_buf()) } else { None };
        let mut seen = path_of(&screen).and_then(|p| stamp(&p));
        let mut looked = Instant::now();
        // `config.toml`, whose settings apply as soon as it is saved, from
        // `:config` or from anywhere else
        let mut config = crate::user_dirs::Watch::config();
        let mut config_looked = Instant::now();
        // the cursor's shape, as it was last set
        let mut shape = cursor::SetCursorStyle::DefaultUserShape;
        // whether the terminal sends what the mouse does: only on the start
        // screen, so that a notebook's text is selected as any other
        let mut mouse = false;
        loop {
            while let Ok(reply) = from_worker.try_recv() {
                match &mut screen {
                    Screen::Start(s) => s.reply(reply),
                    Screen::Notebook(v) => {
                        for request in v.reply(reply) {
                            let _ = to_worker.send(request);
                        }
                        // (what the notebook wrote itself is not a change to read)
                        seen = stamp(v.path());
                    }
                }
            }
            // a file go to definition found, beside this one: a notebook, or
            // a module of code to read, on the line the name is defined on
            if let Screen::Notebook(view) = &mut screen
                && let Some((path, line)) = view.take_open()
            {
                let _ = view.save_now();
                let next = if idyllic::literate::is_literate(&path) { open(opts, &path) } else { open_source(opts, &path, line) };
                match next {
                    Ok(next) => {
                        go_to(&mut screen, &mut buffers, &mut trees, next, &project, &to_worker, &mut seen);
                        // (one open already is gone back to: it goes to the line too)
                        if let (Screen::Notebook(v), Some(line)) = (&mut screen, line) {
                            v.go_to_line(line);
                        }
                    }
                    Err(e) => view.say(e),
                }
            }
            if let Screen::Notebook(view) = &mut screen {
                if let Some(load) = view.tick(Instant::now()) {
                    let _ = to_worker.send(load);
                    seen = stamp(view.path());
                }
                if looked.elapsed() >= WATCH {
                    looked = Instant::now();
                    let now = stamp(view.path());
                    if now != seen {
                        seen = now;
                        if view.unsaved() {
                            // the notebook's changes are saved over it in a moment
                            view.say("the file changed elsewhere too; the notebook's changes are kept");
                        } else if view.is_source() {
                            if view.reload_file() {
                                view.say("read again: the file changed");
                            }
                        } else if view.reload_file() {
                            let _ = to_worker.send(view.reloaded());
                        }
                    }
                }
            }
            if config_looked.elapsed() >= WATCH {
                config_looked = Instant::now();
                if config.changed() {
                    match &mut screen {
                        Screen::Notebook(view) => view.reload_keys(),
                        Screen::Start(start) => {
                            start.refolder(crate::user_dirs::notebooks_dir(), library::recent());
                        }
                    }
                }
            }
            if let Screen::Notebook(view) = &mut screen {
                let paths = buffers.paths(Some(view.path()), |v| v.path());
                view.set_buffers(paths, buffers.at().unwrap_or(0));
            }
            terminal.draw(|f| match &mut screen {
                Screen::Start(s) => s.draw(f),
                Screen::Notebook(v) => v.draw(f),
            })?;
            let want = shape_of(&screen);
            if want != shape {
                execute!(std::io::stdout(), want)?;
                shape = want;
            }
            if matches!(screen, Screen::Start(_)) != mouse {
                mouse = !mouse;
                if mouse {
                    execute!(std::io::stdout(), event::EnableMouseCapture)?;
                } else {
                    execute!(std::io::stdout(), event::DisableMouseCapture)?;
                }
            }
            // short, while the worker has something to say
            let busy = matches!(&screen, Screen::Notebook(v) if v.busy());
            let wait = if busy { Duration::from_millis(50) } else { Duration::from_millis(150) };
            if !event::poll(wait)? {
                continue;
            }
            // a key is reported pressed and released on some platforms;
            // only the press is a keystroke
            let input = event::read()?;
            if matches!(&input, Event::Key(k) if k.kind == KeyEventKind::Release) {
                continue;
            }
            // what to open next, if anything
            let mut next: Option<Result<View, String>> = None;
            // another notebook open to go to, or this one to close
            let mut moved: Option<BufferMove> = None;
            match &mut screen {
                Screen::Start(start) => {
                    let step = match input {
                        Event::Key(k) => start.key(k),
                        Event::Mouse(m) => start.mouse(m),
                        _ => continue,
                    };
                    for request in step.requests {
                        let _ = to_worker.send(request);
                    }
                    if step.quit {
                        return Ok(Left::Done(ExitCode::SUCCESS));
                    }
                    match step.chosen {
                        Some(Item::LineRepl) => return Ok(Left::LineRepl),
                        Some(Item::Tour) => next = Some(tour(opts, 0)),
                        Some(Item::New) => next = Some(new_notebook(opts)),
                        Some(Item::Course(which)) => {
                            let _ = to_worker.send(start.load());
                            *start = plain_if(opts, Start::contents(which, which.course().done())).after_click();
                        }
                        Some(Item::Back) => *start = plain_if(opts, Start::new(crate::user_dirs::notebooks_dir(), library::recent())).after_click(),
                        Some(Item::Lesson(which, n)) => next = Some(lesson(opts, which, n)),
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
                    let Event::Key(k) = input else { continue };
                    let step = view.key(k);
                    for request in step.requests {
                        let _ = to_worker.send(request);
                    }
                    if let Some(cell) = step.external {
                        // the terminal is the editor's until it is done
                        shape = cursor::SetCursorStyle::DefaultUserShape;
                        execute!(std::io::stdout(), shape, cursor::Show, terminal::LeaveAlternateScreen)?;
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
                    if let Some(file) = step.edit_file {
                        // (the notebook may be the file)
                        if let Some(load) = view.save_now() {
                            let _ = to_worker.send(load);
                        }
                        shape = cursor::SetCursorStyle::DefaultUserShape;
                        execute!(std::io::stdout(), shape, cursor::Show, terminal::LeaveAlternateScreen)?;
                        terminal::disable_raw_mode()?;
                        let edited = edit_file(&file);
                        terminal::enable_raw_mode()?;
                        execute!(std::io::stdout(), terminal::EnterAlternateScreen)?;
                        terminal.clear()?;
                        match edited {
                            // (it may have been config.toml, from `:config`)
                            Ok(()) => view.reload_keys(),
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
                    if let Some(n) = step.tour {
                        let _ = view.save_now();
                        next = Some(tour(opts, n));
                    }
                    if let Some(which) = step.contents {
                        let _ = view.save_now();
                        let start = plain_if(opts, Start::contents(which, which.course().done()));
                        let _ = to_worker.send(start.load());
                        // (kept open, to be gone back to)
                        if let Screen::Notebook(view) = std::mem::replace(&mut screen, Screen::Start(start)) {
                            buffers.park(view);
                        }
                        continue;
                    }
                    if let Some(said) = step.deleted {
                        // (the notebook is gone, and is not saved again)
                        let mut start = plain_if(opts, Start::new(crate::user_dirs::notebooks_dir(), library::recent()));
                        start.say(said);
                        let _ = to_worker.send(start.load());
                        buffers.forget();
                        screen = Screen::Start(start);
                        continue;
                    }
                    moved = step.buffer;
                    if step.quit {
                        // (nothing to check any more: only saved)
                        let _ = view.save_now();
                        return Ok(Left::Done(ExitCode::SUCCESS));
                    }
                }
            }
            if let Some(m) = moved {
                move_among(&mut screen, &mut buffers, &mut trees, m, &project, &to_worker, &mut seen);
            }
            match next {
                Some(Ok(view)) => go_to(&mut screen, &mut buffers, &mut trees, view, &project, &to_worker, &mut seen),
                Some(Err(e)) => match &mut screen {
                    Screen::Start(s) => s.say(e),
                    Screen::Notebook(v) => v.say(e),
                },
                None => {}
            }
        }
    })();
    execute!(out, event::DisableMouseCapture, cursor::SetCursorStyle::DefaultUserShape, cursor::Show, terminal::LeaveAlternateScreen)?;
    // what the mouse did last may still be on its way, and is not for the
    // line REPL, or the shell, to read as typed
    while event::poll(Duration::from_millis(10)).unwrap_or(false) && event::read().is_ok() {}
    terminal::disable_raw_mode()?;
    result
}

/// The shape the terminal's cursor takes on `screen`: a block in the
/// notebook's normal mode, a bar in its insert mode, and the user's own
/// elsewhere (the prompt, the panes, the start screen).
fn shape_of(screen: &Screen) -> ratatui::crossterm::cursor::SetCursorStyle {
    use ratatui::crossterm::cursor::SetCursorStyle;
    match screen {
        Screen::Notebook(v) => match v.cursor_style() {
            Some(editor::Mode::Normal | editor::Mode::Select) => SetCursorStyle::SteadyBlock,
            Some(editor::Mode::Insert) => SetCursorStyle::SteadyBar,
            None => SetCursorStyle::DefaultUserShape,
        },
        Screen::Start(_) => SetCursorStyle::DefaultUserShape,
    }
}

/// What one notebook hands on to the next shown in its place: the file
/// tree, as it was, and what `y` copied, for `p` there. The tree follows
/// the next one's file: where that is not under the tree's root, the tree
/// is of the folder around it (see [`tree::surroundings`], or the project
/// for a notebook in it), as it was left there, and the one left is kept in
/// `trees` to come back to.
fn hand_on(old: &mut View, next: View, project: &Option<PathBuf>, trees: &mut HashMap<PathBuf, Tree>) -> View {
    let register = old.take_register();
    let mut next = match (old.take_tree(), project) {
        (Some((tree, shown)), _) => {
            let tree = follow(tree, next.path(), project, trees);
            next.with_tree(tree, shown)
        }
        (None, Some(root)) => {
            let tree = follow(Tree::new(root), next.path(), project, trees);
            next.with_tree(tree, true)
        }
        (None, None) => next,
    };
    next.give_register(register);
    next.with_keys(old.keys())
}

/// The tree to show beside `file`: `tree` itself, if `file` is under its
/// root, or else the tree of the folder around `file`, as it was left.
fn follow(tree: Tree, file: &Path, project: &Option<PathBuf>, trees: &mut HashMap<PathBuf, Tree>) -> Tree {
    if tree.holds(file) {
        return tree;
    }
    let (root, label) = match project {
        Some(p) if Tree::new(p).holds(file) => (p.clone(), None),
        _ => tree::surroundings(file),
    };
    let root = root.canonicalize().unwrap_or(root);
    trees.insert(tree.root.clone(), tree);
    trees.remove(&root).unwrap_or_else(|| Tree::new(&root).labelled(label))
}

/// `next` on the screen, and what was there, if anything, put in `next`'s
/// place: what was there.
fn take_view(screen: &mut Screen, next: View) -> Option<View> {
    match std::mem::replace(screen, Screen::Notebook(next)) {
        Screen::Notebook(v) => Some(v),
        Screen::Start(_) => None,
    }
}

/// The notebook on the screen, read again if its file changed while
/// another was shown, sent to the worker, and when its file last changed.
fn shown(screen: &mut Screen, to_worker: &crossbeam_channel::Sender<worker::Request>, seen: &mut Option<(SystemTime, u64)>) {
    if let Screen::Notebook(view) = screen {
        view.reload_file();
        view.forget_completion();
        let _ = to_worker.send(view.load());
        *seen = stamp(view.path());
    }
}

/// `next` on the screen, opened beside what was there (or in its place,
/// in a lesson or the tour, whose notebooks follow one another); a
/// notebook open already is gone back to as it was left.
#[allow(clippy::too_many_arguments)]
fn go_to(screen: &mut Screen, buffers: &mut Buffers<View>, trees: &mut HashMap<PathBuf, Tree>, next: View, project: &Option<PathBuf>, to_worker: &crossbeam_channel::Sender<worker::Request>, seen: &mut Option<(SystemTime, u64)>) {
    if let Some(i) = buffers.find(next.path(), |v| v.path()) {
        switch_to(screen, buffers, trees, i, project, to_worker, seen);
        return;
    }
    // (going to the file on the screen already: only its line, if any)
    if matches!(screen, Screen::Notebook(v) if buffers::same_file(v.path(), next.path())) {
        return;
    }
    // (a source buffer opens beside a lesson or the tour, to go back from)
    let guided = matches!(screen, Screen::Notebook(v) if v.guided()) && !next.is_source();
    let next = match screen {
        Screen::Notebook(old) => hand_on(old, next, project, trees),
        Screen::Start(_) => match project {
            Some(root) => next.with_tree(Tree::new(root), true),
            None => next,
        },
    };
    let old = take_view(screen, next);
    match old {
        // (in its place)
        Some(_) if guided && buffers.at().is_some() => {}
        old => buffers.opened(old),
    }
    shown(screen, to_worker, seen);
}

/// The notebook open at place `to` on the screen, what was there kept.
#[allow(clippy::too_many_arguments)]
fn switch_to(screen: &mut Screen, buffers: &mut Buffers<View>, trees: &mut HashMap<PathBuf, Tree>, to: usize, project: &Option<PathBuf>, to_worker: &crossbeam_channel::Sender<worker::Request>, seen: &mut Option<(SystemTime, u64)>) {
    if let Screen::Notebook(v) = screen {
        if v.running() {
            v.say("cells are running here: go to another notebook once the run is done");
            return;
        }
        let _ = v.save_now();
    }
    let at = buffers.at();
    let Some(next) = buffers.switch(to, None) else { return };
    let next = match screen {
        Screen::Notebook(old) => hand_on(old, next, project, trees),
        Screen::Start(_) => next,
    };
    if let (Some(at), Some(old)) = (at, take_view(screen, next)) {
        buffers.put(at, old);
    }
    shown(screen, to_worker, seen);
}

/// `g n`, `g p` and `:bc`: the next or the last notebook open, or this one
/// closed and the next shown.
#[allow(clippy::too_many_arguments)]
fn move_among(screen: &mut Screen, buffers: &mut Buffers<View>, trees: &mut HashMap<PathBuf, Tree>, to: BufferMove, project: &Option<PathBuf>, to_worker: &crossbeam_channel::Sender<worker::Request>, seen: &mut Option<(SystemTime, u64)>) {
    let Screen::Notebook(view) = screen else { return };
    if buffers.len() < 2 {
        view.say(match to {
            BufferMove::Close => "this is the only notebook open: :q leaves",
            _ => "this is the only notebook open: Space f opens another beside it",
        });
        return;
    }
    match to {
        BufferMove::Next | BufferMove::Previous => {
            if let Some(i) = buffers.step(if to == BufferMove::Next { 1 } else { -1 }) {
                switch_to(screen, buffers, trees, i, project, to_worker, seen);
            }
        }
        BufferMove::Close => {
            if view.running() {
                view.say("cells are running here: close it once the run is done");
                return;
            }
            let _ = view.save_now();
            let name = view.path().file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let Some(next) = buffers.close() else { return };
            let next = hand_on(view, next, project, trees);
            *screen = Screen::Notebook(next);
            shown(screen, to_worker, seen);
            if let Screen::Notebook(v) = screen {
                v.say(format!("closed {name}"));
            }
        }
    }
}

/// The editor to hand text to: `$VISUAL`, `$EDITOR`, or `vi` without
/// either.
fn editor() -> String {
    std::env::var("VISUAL").or_else(|_| std::env::var("EDITOR")).unwrap_or_else(|_| "vi".to_string())
}

/// A new file holding `text`, for a cell to be edited in: by a name no one
/// can guess, and made new (the system's folder for temporary files is
/// everyone's), so that a link left there is never written through.
fn cell_file(text: &str) -> std::io::Result<PathBuf> {
    use std::hash::{BuildHasher, Hasher};
    use std::io::Write;
    let mut tries = 0;
    loop {
        // (a hasher's keys are random)
        let salt = std::collections::hash_map::RandomState::new().build_hasher().finish();
        let file = std::env::temp_dir().join(format!("NotebookCell{}-{salt:016x}.idl", std::process::id()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        match options.open(&file) {
            Ok(mut made) => {
                made.write_all(text.as_bytes())?;
                return Ok(file);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && tries < 100 => tries += 1,
            Err(e) => return Err(e),
        }
    }
}

/// `file` edited in `$VISUAL` or `$EDITOR`, as it is.
fn edit_file(file: &Path) -> Result<(), String> {
    let editor = editor();
    // `$EDITOR` may carry its own arguments: `code --wait`
    let mut words = editor.split_whitespace();
    let program = words.next().unwrap_or("vi");
    match std::process::Command::new(program).args(words).arg(file).status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("{editor} stopped with {s}")),
        Err(e) => Err(format!("could not start {editor}: {e}")),
    }
}

/// A cell's text edited in `$VISUAL` or `$EDITOR` (`vi` without either),
/// in a file of its own named as Idyll, so that the editor colours it.
fn in_editor(text: &str) -> Result<String, String> {
    let editor = editor();
    let file = cell_file(text).map_err(|e| format!("could not write a file for the cell: {e}"))?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::cursor::SetCursorStyle;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    #[test]
    fn the_tree_follows_a_buffer_to_the_folder_around_its_file_and_back() {
        let dir = std::env::temp_dir().join(format!("idyll-follow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (project, other) = (dir.join("project"), dir.join("other"));
        std::fs::create_dir_all(project.join("notes")).expect("a folder");
        std::fs::create_dir_all(other.join("src")).expect("a folder");
        std::fs::write(project.join("notes/A.lidl"), "# A\n").expect("written");
        std::fs::write(other.join("src/M.idl"), "x = 1\n").expect("written");
        let home = Some(project.canonicalize().expect("there"));
        let mut trees = HashMap::new();
        let mut tree = Tree::new(&project);
        tree.reveal(&project.join("notes/A.lidl"));
        // a file under the tree's root keeps the tree
        let tree = follow(tree, &project.join("notes/A.lidl"), &home, &mut trees);
        assert_eq!(tree.root, project.canonicalize().expect("there"));
        // a file elsewhere: the tree of the package around it (a folder
        // with `src/` is one)
        let mut tree = follow(tree, &other.join("src/M.idl"), &home, &mut trees);
        assert_eq!(tree.root, other.canonicalize().expect("there"));
        tree.reveal(&other.join("src/M.idl"));
        assert!(tree.selected().is_some_and(|r| r.path.ends_with("M.idl")));
        // and back: the project's, as it was left, its folder still open
        let tree = follow(tree, &project.join("notes/A.lidl"), &home, &mut trees);
        assert_eq!(tree.root, project.canonicalize().expect("there"));
        assert!(tree.rows().iter().any(|r| r.path.ends_with("A.lidl")), "notes/ is still open");
        assert!(trees.contains_key(&other.canonicalize().expect("there")), "the other is kept to go back to");
        // Std's sources, written out, are called Std
        let (disk, _) = crate::std_copy::file("Std.Collections.List").expect("written out");
        let (root, label) = tree::surroundings(&disk);
        assert_eq!(label.as_deref(), Some("Std"));
        assert!(disk.canonicalize().expect("there").starts_with(&root));
        let std_tree = follow(tree, &disk, &home, &mut trees);
        assert_eq!(std_tree.root, root);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_module_of_code_opens_to_be_read_on_its_line() {
        let file = std::env::temp_dir().join(format!("idyll-open-source-{}.idl", std::process::id()));
        std::fs::write(&file, "x = 1\ny = 2\n").expect("written");
        let opts = idyllic::pipeline::Options { debug: false, style: idyllic_diagnostics::OutputStyle::PLAIN, live: false };
        let v = open_source(&opts, &file, Some(2)).expect("opened");
        assert!(v.is_source());
        assert_eq!(v.path(), file.as_path());
        assert!(open_source(&opts, &file.with_extension("missing"), None).is_err());
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn the_cursor_is_a_block_in_normal_mode_and_a_bar_in_insert_mode() {
        let mut screen = Screen::Notebook(View::new(Notebook::new(Path::new("T.lidl"), "# T\n".to_string()), None).plain());
        assert_eq!(shape_of(&screen), SetCursorStyle::SteadyBlock);
        let Screen::Notebook(v) = &mut screen else { unreachable!() };
        v.key(KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE));
        assert_eq!(shape_of(&screen), SetCursorStyle::SteadyBar);
        let Screen::Notebook(v) = &mut screen else { unreachable!() };
        v.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        v.key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(shape_of(&screen), SetCursorStyle::DefaultUserShape, "the prompt has the keys");
    }

    /// The first notebook of a package's `notebooks/` folder is a file of
    /// its own: a link there is passed over, not opened.
    #[cfg(unix)]
    #[test]
    fn the_first_notebook_is_never_a_link() {
        let dir = std::env::temp_dir().join(format!("idyll-first-notebook-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("notebooks")).expect("a scratch directory");
        std::os::unix::fs::symlink("../victim.txt", dir.join("notebooks/A.lidl")).expect("linked");
        std::fs::write(dir.join("notebooks/B.lidl"), "# B\n").expect("written");
        assert_eq!(first_notebook(&dir.join("notebooks")), Some(dir.join("notebooks/B.lidl")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The file a cell is edited in is a new one: a link left where it
    /// might be looked for is not written through.
    #[cfg(unix)]
    #[test]
    fn a_cell_is_edited_in_a_new_file_and_never_through_a_link() {
        let dir = std::env::temp_dir().join(format!("idyll-cell-file-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        std::fs::write(dir.join("victim.txt"), "victim\n").expect("written");
        let planted = std::env::temp_dir().join(format!("NotebookCell{}.idl", std::process::id()));
        let _ = std::fs::remove_file(&planted);
        std::os::unix::fs::symlink(dir.join("victim.txt"), &planted).expect("linked");
        let file = cell_file("x = 1\n").expect("written");
        assert_eq!(std::fs::read_to_string(dir.join("victim.txt")).expect("read"), "victim\n");
        assert_ne!(file, planted);
        assert_eq!(std::fs::read_to_string(&file).expect("read"), "x = 1\n");
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_file(&planted);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
