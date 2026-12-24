//! What the notebook's screen holds, and how keys change it: the cells and
//! the prose between them, which cell is chosen, how far down it is
//! scrolled, and the prompt at the bottom. Like the finder's
//! [`crate::finder::Picker`] it takes keys and draws frames and knows
//! nothing of a terminal, so it is tested with ratatui's `TestBackend`.
//!
//! Each cell is drawn in a box of its own, set apart from the prose that
//! describes it: a code cell's box is titled `idyll`, a run cell's `eval`,
//! with its output under a rule in the same box, and a sketch's is dashed.
//!
//! Tactic mode ([`super::tactic`]) works on the notebook itself: each step
//! is written into the file in the goal's place, and the goal worked on is
//! shown above the prompt.
//!
//! The file tree ([`super::tree`]) is on the left when it is shown, and the
//! file picker floats over the notebook while it is open, as the finder
//! ([`crate::finder`], `Space F`) does. The side pane on the right holds
//! the IR viewer ([`crate::viewer`], `Space i` and `:ir`), or floats over
//! the notebook when the screen has no room for it beside.

use super::doc::{Notebook, Piece};
use super::editor::{CellEditor, Edit, Mode};
use super::learn::{self, Answer};
use super::prompt::{Prompt, Said};
use super::tactic;
use super::tree::{Picked, Picker, Tree, TreeStep};
use super::worker::{Goal, Reply, Request, RunCell, Token};
use crate::finder::{self, Catalog, Choice, Held};
use crate::highlight::Theme;
use crate::viewer::Viewer;
use idyllic::literate::Kind;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph, Widget};
use ratatui::Frame;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long after a change the notebook is saved, and read again.
const SETTLE: Duration = Duration::from_millis(500);

/// How wide the screen has to be for the side pane to go beside the
/// notebook, rather than float over it.
const SIDE_ROOM: u16 = 100;

/// Where keys go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Cells,
    /// in a cell, editing it
    Edit,
    Prompt,
    /// in the file tree
    Tree,
    /// in the side pane
    Side,
}

/// What a key asks of whoever runs the screen.
#[derive(Default)]
pub struct Step {
    pub requests: Vec<Request>,
    pub quit: bool,
    /// a cell to hand to `$EDITOR`
    pub external: Option<usize>,
    /// where to move the notebook: `:w PATH`
    pub move_to: Option<PathBuf>,
    /// a new notebook, in place of this one: `Space n`
    pub new_notebook: bool,
    /// another notebook to open in place of this one (the next lesson)
    pub open: Option<PathBuf>,
    /// the course's contents, in place of this notebook
    pub contents: bool,
    /// a file to hand to `$EDITOR` as it is (`o` in the file tree)
    pub edit_file: Option<PathBuf>,
}

pub struct View {
    pub notebook: Notebook,
    /// the package the notebook is in, if any
    package: Option<PathBuf>,
    /// the chosen piece (a stretch of prose, or a cell), by its index in
    /// [`Notebook::pieces`]
    selected: usize,
    /// whether the editor is on the chosen prose, rather than a cell
    prose_edit: bool,
    /// where in the text the prose being edited is, as the editor has it
    prose_range: std::ops::Range<usize>,
    /// the first row of the notebook on screen
    scroll: usize,
    /// whether the chosen cell is to be kept on screen at the next frame
    follow: bool,
    /// how many rows the last frame had for the notebook
    height: usize,
    pub focus: Focus,
    /// Space was pressed (and then perhaps `c`), and the next key says
    /// what to do
    space: Option<char>,
    /// the cell being edited
    editor: Option<CellEditor>,
    /// when the text last changed, while it is not saved yet
    dirty: Option<Instant>,
    prompt: Prompt,
    /// the last entry at the prompt, what it came to, and whether it was
    /// declarations
    answer: Option<(String, String, bool)>,
    /// each cell's tokens, as the last load coloured them
    tokens: Vec<Vec<Token>>,
    /// what is wrong with the module, as the last load said
    problems: String,
    errors: usize,
    /// the text the worker is working from, counted up at every change
    generation: u64,
    /// whether a load has been answered for this generation
    loaded: bool,
    /// the cells waiting to run, and the one running
    queued: Vec<usize>,
    running: Option<usize>,
    /// a line for the status bar, until the next key
    message: String,
    /// the lesson of the course this notebook is, if it is one
    lesson: Option<usize>,
    /// how many of its hints have been shown
    hints_shown: usize,
    /// what the course said last (a check's verdict, a hint), shown above
    /// the prompt in place of the last entry's answer
    note: Option<(String, String)>,
    /// the goals the last load found
    goals: Vec<Goal>,
    /// the proof tactic mode is on, if it is on
    proof: Option<Proof>,
    /// the file tree, once it has been shown, and whether it is now
    tree: Option<Tree>,
    tree_shown: bool,
    /// the file picker, while it is open
    picker: Option<Picker>,
    /// `Ctrl-w` was pressed, and the next key says which pane to go to
    window: bool,
    /// the declaration finder, while it is open
    finder: Option<Finder>,
    /// what the finder searched last, with the stamp it was asked for with
    catalog: Option<(u64, Arc<Catalog>)>,
    /// counted up whenever what the prompt sees may have changed (a load,
    /// or declarations kept at the prompt): a catalog asked for with an
    /// earlier stamp is out of date
    known: u64,
    /// the `use` lines that names chosen in the finder need, entered
    /// before the next entry at the prompt
    needs: Vec<String>,
    /// whether code has been entered at the prompt, for `:ir` alone to show
    entered: bool,
    /// the side pane, while it is open, and where the keys were before it
    /// took them
    side: Option<Side>,
    side_from: Focus,
    /// how many times `:ir` has been asked for
    asked: u64,
    plain: bool,
}

/// The declaration finder, floating over the notebook.
enum Finder {
    /// what it searches is asked for, and not here yet: the keys typed
    /// meanwhile, for it to take when it opens
    Waiting(Vec<KeyEvent>),
    /// open, over the catalog it was opened with
    Open { catalog: Arc<Catalog>, held: Held },
}

/// What the side pane holds.
enum Side {
    /// `:ir` is asked for, and not answered yet: which asking it is, and
    /// the code's first line
    Waiting(u64, String),
    /// what the code is at each stage of the compiler
    Ir(Viewer),
}

/// A proof in tactic mode: the goals still to do, the first worked on.
#[derive(Debug)]
struct Proof {
    goals: Vec<String>,
    /// the notebook's text and the goals, before each step
    before: Vec<(String, Vec<String>)>,
    /// the text as it was when the proof began (`:abandon` puts it back)
    original: String,
    /// a tactic sent to the worker and not answered yet
    pending: Option<String>,
    /// a step taken and written, and the goals there were before it, until
    /// the load after it says what goals it made
    placed: Option<Vec<String>>,
    /// what the last step said, when it was not taken
    said: String,
}

impl View {
    pub fn new(notebook: Notebook, package: Option<PathBuf>) -> View {
        // the first cell is chosen to start with
        let first = notebook.pieces().iter().position(|p| matches!(p, Piece::Cell(_))).unwrap_or(0);
        let notebook_path = notebook.path.clone();
        View {
            notebook,
            package,
            selected: first,
            prose_edit: false,
            prose_range: 0..0,
            scroll: 0,
            follow: true,
            height: 20,
            focus: Focus::Cells,
            space: None,
            editor: None,
            dirty: None,
            prompt: Prompt::default(),
            answer: None,
            tokens: Vec::new(),
            problems: String::new(),
            errors: 0,
            generation: 0,
            loaded: false,
            queued: Vec::new(),
            running: None,
            message: String::new(),
            lesson: learn::lesson_at(&notebook_path),
            hints_shown: 0,
            note: None,
            goals: Vec::new(),
            proof: None,
            tree: None,
            tree_shown: false,
            picker: None,
            window: false,
            finder: None,
            catalog: None,
            known: 0,
            needs: Vec::new(),
            entered: false,
            side: None,
            side_from: Focus::Cells,
            asked: 0,
            plain: std::env::var_os("NO_COLOR").is_some(),
        }
    }

    /// With `tree` as its file tree, shown or not, the notebook chosen in
    /// it: a notebook opened from another one keeps the tree as it was.
    pub fn with_tree(mut self, mut tree: Tree, shown: bool) -> Self {
        tree.reveal(&self.notebook.path);
        self.tree = Some(tree);
        self.tree_shown = shown;
        self
    }

    /// The file tree, to hand on to the next notebook, and whether it is
    /// shown.
    pub fn take_tree(&mut self) -> Option<(Tree, bool)> {
        let shown = self.tree_shown;
        self.tree_shown = false;
        if self.focus == Focus::Tree {
            self.focus = Focus::Cells;
        }
        self.tree.take().map(|t| (t, shown))
    }

    /// Whether the file tree is on the screen.
    pub fn tree_shown(&self) -> bool {
        self.tree_shown && self.tree.is_some()
    }

    /// The project's folder, where the tree and the picker start: the
    /// package's, or else the notebook's own.
    fn project(&self) -> PathBuf {
        if let Some(t) = &self.tree {
            return t.root.clone();
        }
        if let Some(p) = &self.package {
            return p.clone();
        }
        match self.notebook.path.parent() {
            Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
            _ => PathBuf::from("."),
        }
    }

    /// `Space e`: show the file tree, and go to it, or hide it.
    fn toggle_tree(&mut self) {
        if self.tree_shown() {
            self.tree_shown = false;
            if self.focus == Focus::Tree {
                self.focus = Focus::Cells;
            }
            return;
        }
        let root = self.project();
        let tree = self.tree.get_or_insert_with(|| Tree::new(&root));
        // (files may have come and gone since it was last shown)
        tree.refresh();
        tree.reveal(&self.notebook.path);
        self.tree_shown = true;
        self.focus = Focus::Tree;
    }

    /// A file chosen in the tree or the picker: a notebook opens in place
    /// of this one, and anything else is said not to, for now.
    fn open_file(&mut self, path: PathBuf, step: &mut Step) {
        let same = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        if !idyllic::literate::is_literate(&path) {
            let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            self.message = format!("{name}: only notebooks (.lidl) open here for now; o in the file tree opens a file in $EDITOR");
        } else if same(&path) == same(&self.notebook.path) {
            self.focus = Focus::Cells;
            self.message = "that is the notebook open".into();
        } else {
            step.open = Some(path);
        }
    }

    /// Without colour, whatever the environment says.
    pub fn plain(mut self) -> Self {
        self.plain = true;
        self
    }

    /// What the screen shows, in order: the notebook's pieces, and the prose
    /// being edited, even when it is blank for now.
    fn pieces(&self) -> Vec<Piece> {
        let mut pieces = self.notebook.pieces();
        if self.prose_edit && self.editor.is_some() {
            let r = self.prose_range.clone();
            let there = pieces.iter().any(|p| matches!(p, Piece::Prose(q) if q.start >= r.start && q.start <= r.end));
            if !there {
                let start_of = |p: &Piece| match p {
                    Piece::Prose(q) => q.start,
                    Piece::Cell(i) => self.notebook.cells()[*i].fence.start,
                };
                let at = pieces.iter().position(|p| start_of(p) > r.start).unwrap_or(pieces.len());
                pieces.insert(at, Piece::Prose(r));
            }
        }
        pieces
    }

    /// The chosen cell, if a cell is chosen.
    pub fn selected_cell(&self) -> Option<usize> {
        match self.pieces().get(self.selected) {
            Some(Piece::Cell(i)) => Some(*i),
            _ => None,
        }
    }

    /// The chosen piece.
    fn piece(&self) -> Option<Piece> {
        self.pieces().get(self.selected).cloned()
    }

    /// Choose the piece that is cell `cell`.
    fn choose_cell(&mut self, cell: usize) {
        if let Some(k) = self.pieces().iter().position(|p| *p == Piece::Cell(cell)) {
            self.choose(k);
        }
    }

    /// Where something new goes after the chosen piece.
    fn after_chosen(&self) -> usize {
        match self.piece() {
            Some(Piece::Cell(i)) => self.notebook.cell_end(i),
            Some(Piece::Prose(r)) => self.notebook.text[r.end..].find('\n').map_or(self.notebook.text.len(), |n| r.end + n + 1),
            None => self.notebook.text.len(),
        }
    }

    /// What the notebook is, for the worker: sent at the start and after
    /// every change to the file.
    pub fn load(&mut self) -> Request {
        self.generation += 1;
        self.known += 1;
        self.loaded = false;
        self.tokens.clear();
        self.queued.clear();
        self.running = None;
        if let Some(p) = self.proof.as_mut() {
            p.pending = None;
        }
        let cells = (0..self.notebook.cells().len()).map(|i| self.notebook.cell_text(i).to_string()).collect();
        let file = self.notebook.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        Request::Load { generation: self.generation, file, code: self.notebook.read.code.clone(), cells, package: self.package.clone() }
    }

    /// The file changed under the notebook: what to send the worker.
    pub fn reloaded(&mut self) -> Request {
        let n = self.pieces().len();
        self.selected = self.selected.min(n.saturating_sub(1));
        self.message = "read again: the file changed".into();
        self.load()
    }

    /// A request to run `cells` (run cells, in order) and every run cell
    /// before the first of them, those only entered.
    fn run(&mut self, cells: &[usize]) -> Option<Request> {
        let first = *cells.first()?;
        let runs = self.notebook.runs();
        let cells: Vec<RunCell> = runs
            .iter()
            .filter(|&&i| i <= *cells.last().unwrap_or(&first))
            .map(|&i| RunCell {
                cell: i,
                text: self.notebook.cell_text(i).to_string(),
                hash: self.notebook.hash(i),
                run: cells.contains(&i),
            })
            .collect();
        self.queued = cells.iter().filter(|c| c.run).map(|c| c.cell).collect();
        Some(Request::Run { generation: self.generation, cells })
    }

    /// What the worker said, and what to send it on account of that: what
    /// keys typed ahead of the finder ask for, once it has opened and a
    /// name is chosen.
    pub fn reply(&mut self, reply: Reply) -> Vec<Request> {
        let mut requests = Vec::new();
        match reply {
            Reply::Loaded { generation, problems, errors, tokens, goals } if generation == self.generation => {
                self.tokens = tokens;
                let now: Vec<String> = goals.iter().map(|g| g.name.clone()).collect();
                if let Some(p) = self.proof.as_mut() {
                    match p.placed.take() {
                        Some(had) => p.goals = tactic::after_step(&p.goals, &had, &now),
                        // (one filled in, or taken out, by an edit)
                        None => p.goals.retain(|g| now.contains(g)),
                    }
                }
                self.goals = goals;
                self.problems = problems;
                self.errors = errors;
                self.loaded = true;
            }
            Reply::Running { generation, cell } if generation == self.generation => {
                self.running = Some(cell);
            }
            Reply::Ran { generation, cell, hash, said } if generation == self.generation => {
                self.queued.retain(|&c| c != cell);
                // an output written is not a change to the cells, so what
                // the worker was sent still holds
                if self.notebook.set_outputs(&[(cell, hash, said)])
                    && let Err(e) = self.notebook.save()
                {
                    self.message = format!("could not save {}: {e}", self.notebook.path.display());
                }
            }
            Reply::Done { generation } if generation == self.generation => {
                self.running = None;
                self.queued.clear();
            }
            Reply::Answered { entry, said, declares } => {
                if declares {
                    self.known += 1;
                }
                self.note = None;
                self.answer = Some((entry, said, declares));
            }
            Reply::Catalog { stamp, catalog } => {
                let catalog: Arc<Catalog> = Arc::from(catalog);
                self.catalog = Some((stamp, catalog.clone()));
                // (one a little out of date is still worth searching, and
                // the next opening asks again)
                if matches!(self.finder, Some(Finder::Waiting(_)))
                    && let Some(Finder::Waiting(typed)) = self.finder.take()
                {
                    let held = self.fresh_picker(&catalog);
                    self.finder = Some(Finder::Open { catalog, held });
                    // the finder's keys, and once it has closed, the
                    // notebook's, as far as they only ask the worker
                    for key in typed {
                        let step = self.key(key);
                        let more = step.quit || step.external.is_some() || step.move_to.is_some() || step.new_notebook || step.open.is_some() || step.contents || step.edit_file.is_some();
                        requests.extend(step.requests);
                        if more {
                            break;
                        }
                    }
                }
            }
            Reply::Ir { ask, title, tabs, errors } => self.ir_shown(ask, title, tabs, errors),
            Reply::Checked { generation, passed, said } if generation == self.generation => self.checked(passed, said),
            Reply::Tried { generation, chosen, why } if generation == self.generation => self.tried(chosen, why),
            // about text since replaced
            _ => {}
        }
        requests
    }

    pub fn busy(&self) -> bool {
        self.running.is_some() || !self.queued.is_empty() || !self.loaded || self.dirty.is_some()
    }

    /// Whether the notebook has changes not saved yet.
    pub fn unsaved(&self) -> bool {
        self.dirty.is_some()
    }

    /// Say something on the status line.
    pub fn say(&mut self, message: impl Into<String>) {
        self.message = message.into();
    }

    /// Whether a cell is being edited.
    pub fn editing(&self) -> Option<&CellEditor> {
        self.editor.as_ref()
    }

    /// Time passing: a moment after the last change the notebook is saved,
    /// and what to send the worker then.
    pub fn tick(&mut self, now: Instant) -> Option<Request> {
        let changed = self.dirty?;
        if now.duration_since(changed) < SETTLE {
            return None;
        }
        self.save_now()
    }

    /// Save what has changed at once (as the notebook is left): what to
    /// send the worker, if anything was saved.
    pub fn save_now(&mut self) -> Option<Request> {
        self.dirty.take()?;
        if let Err(e) = self.notebook.save() {
            self.message = format!("could not save {}: {e}", self.notebook.path.display());
            return None;
        }
        // an untitled notebook is named from its heading, once it has one
        if let Some(to) = super::library::named_for(&self.notebook.path, &self.notebook.heading())
            && std::fs::rename(&self.notebook.path, &to).is_ok()
        {
            let from = std::mem::replace(&mut self.notebook.path, to);
            super::library::remember(&self.notebook.path, Some(&from));
            self.message = format!("named {} from its heading", self.notebook.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()));
        }
        Some(self.load())
    }

    /// Move the notebook to `to` (`:w PATH`): a folder takes the file's
    /// name, and a path with no extension is given `.lidl`.
    pub fn move_to(&mut self, to: PathBuf) -> Result<(), String> {
        let mut to = if to.is_dir() { to.join(self.notebook.path.file_name().unwrap_or_default()) } else { to };
        if to.extension().is_none() {
            to.set_extension(idyllic::literate::EXTENSION);
        }
        if !idyllic::literate::is_literate(&to) {
            return Err(format!("{} is not a notebook's name: a notebook is a `.lidl` file", to.display()));
        }
        if to.exists() {
            return Err(format!("{} is there already", to.display()));
        }
        std::fs::write(&to, &self.notebook.text).map_err(|e| format!("could not write {}: {e}", to.display()))?;
        let from = std::mem::replace(&mut self.notebook.path, to);
        let _ = std::fs::remove_file(&from);
        self.dirty = None;
        super::library::remember(&self.notebook.path, Some(&from));
        self.message = format!("moved to {}", self.notebook.path.display());
        Ok(())
    }

    /// The notebook's text changed here: it is saved in a moment.
    fn changed(&mut self) {
        self.dirty = Some(Instant::now());
        self.follow = true;
    }

    /// Edit the chosen cell.
    fn edit(&mut self, mode: Mode, at_end: bool) {
        let e = match self.piece() {
            Some(Piece::Cell(i)) => {
                self.prose_edit = false;
                CellEditor::new(i, self.notebook.cell_text(i), mode)
            }
            Some(Piece::Prose(r)) => {
                self.prose_edit = true;
                self.prose_range = r.clone();
                CellEditor::new(usize::MAX, &self.notebook.text[r], mode)
            }
            None => return,
        };
        self.editor = Some(if at_end { e.at_end() } else { e });
        self.focus = Focus::Edit;
        self.follow = true;
    }

    /// A new cell after the chosen one, edited at once.
    fn new_cell(&mut self, kind: Kind, body: &str) {
        let at = self.after_chosen();
        let cell = self.notebook.insert_cell_at(at, kind, body);
        self.choose_cell(cell);
        self.tokens.clear();
        self.changed();
        self.edit(Mode::Insert, true);
    }

    /// New prose after the chosen piece, edited at once, its placeholder
    /// selected for `c` to change.
    fn new_prose(&mut self) {
        let at = self.after_chosen();
        let placeholder = "Text.";
        let start = self.notebook.insert_prose_at(at, placeholder);
        // (it may run on into the prose after it, as one stretch)
        if let Some(k) = self.pieces().iter().position(|p| matches!(p, Piece::Prose(r) if r.contains(&start))) {
            self.choose(k);
        }
        self.tokens.clear();
        self.changed();
        self.edit(Mode::Normal, false);
        let from = start.saturating_sub(self.prose_range.start);
        let from = self.notebook.text[self.prose_range.start..self.prose_range.start + from].chars().count();
        if let Some(e) = self.editor.as_mut() {
            e.select(from, from + placeholder.len());
        }
    }

    /// A cell's text, as `$EDITOR` left it.
    pub fn edited_outside(&mut self, cell: usize, body: &str) {
        if cell < self.notebook.cells().len() && self.notebook.cell_text(cell) != body {
            let body = if body.is_empty() || body.ends_with('\n') { body.to_string() } else { format!("{body}\n") };
            if let Some(i) = self.notebook.set_body(cell, &body) {
                self.choose_cell(i);
            }
            self.tokens.clear();
            self.changed();
        }
    }

    fn edit_key(&mut self, key: KeyEvent) {
        let Some(editor) = self.editor.as_mut() else {
            self.focus = Focus::Cells;
            return;
        };
        match editor.key(key) {
            Edit::Moved => {}
            Edit::Leave => {
                self.editor = None;
                self.focus = Focus::Cells;
                // (prose left blank is no piece of its own any more)
                self.selected = self.selected.min(self.pieces().len().saturating_sub(1));
            }
            Edit::Changed if self.prose_edit => {
                let body = editor.body();
                let body = body.strip_suffix('\n').unwrap_or(&body).to_string();
                let r = self.prose_range.clone();
                let mut text = self.notebook.text.clone();
                text.replace_range(r.clone(), &body);
                self.notebook.replace(text);
                self.prose_range = r.start..r.start + body.len();
                let within = self.prose_range.clone();
                let found = self.pieces().iter().position(|p| matches!(p, Piece::Prose(q) if q.start >= within.start && q.start <= within.end));
                match found {
                    Some(k) => self.selected = k,
                    None => {
                        // emptied, or a fence typed in it made it a cell
                        self.editor = None;
                        self.focus = Focus::Cells;
                        self.selected = self.selected.min(self.pieces().len().saturating_sub(1));
                    }
                }
                self.tokens.clear();
                self.changed();
            }
            Edit::Changed => {
                let (cell, body) = (editor.cell, editor.body());
                match self.notebook.set_body(cell, &body) {
                    Some(i) => {
                        if let Some(e) = self.editor.as_mut() {
                            e.cell = i;
                        }
                        self.choose_cell(i);
                    }
                    None => {
                        // a fence typed in it ended it
                        self.editor = None;
                        self.focus = Focus::Cells;
                        self.message = "the cell's fences changed, so it was left".into();
                    }
                }
                // what the colours were for is gone until the next load
                self.tokens.clear();
                self.changed();
            }
        }
    }

    /// The goals in the code, shown above the prompt (`Space g g`).
    fn list_goals(&mut self) {
        let text = if self.goals.is_empty() {
            "none: write ?name where a part of the code is still to be written".to_string()
        } else {
            self.goals.iter().map(|g| format!("?{} : {}", g.name, g.ty)).collect::<Vec<_>>().join("\n") + "\nSpace g t, or :tactic ?name, fills one a step at a time."
        };
        self.note = Some((format!("goals: {}", self.goals.len()), text));
    }

    /// What each key does after `Space`, or after `Space` and `prefix`: the
    /// menu that floats over the notebook.
    fn menu(&self, prefix: char) -> (&'static str, Vec<(&'static str, &'static str)>) {
        match prefix {
            'c' => ("Space c · cells", vec![("c", "a code cell"), ("e", "an eval cell"), ("s", "a sketch"), ("t", "text"), ("k", "keep the last prompt entry"), ("o", "open in $EDITOR")]),
            'l' => ("Space l · the lesson", vec![("k", "check the exercise"), ("h", "a hint"), ("s", "a solution"), ("n", "the next lesson"), ("p", "the last one"), ("c", "contents")]),
            'g' => ("Space g · goals", vec![("t", "tactic mode on a goal"), ("g", "list the goals")]),
            _ => {
                let mut entries = vec![("r", "run this cell"), ("R", "run every eval cell"), ("i", "this cell at each stage"), ("c", "cells…"), ("g", "goals…")];
                if self.lesson.is_some() {
                    entries.push(("l", "the lesson…"));
                }
                entries.push(("f", "open a file…"));
                entries.push(("F", "find a declaration…"));
                entries.push(("e", if self.tree_shown() { "hide the file tree" } else { "the file tree" }));
                entries.push(("n", "a new notebook"));
                entries.push(("Esc", "nothing"));
                ("Space", entries)
            }
        }
    }

    /// Begin a proof of the goal `?name`, or, with no name, of the first
    /// goal in the chosen cell or else in the notebook.
    fn begin_proof(&mut self, name: Option<&str>) {
        if !self.loaded {
            self.message = "a moment: the code is being checked".into();
            return;
        }
        if self.errors > 0 {
            self.message = "the code has errors: tactic mode begins on code that checks, but for its goals".into();
            return;
        }
        let name = name.map(|n| n.trim_start_matches('?'));
        let in_cell = |g: &&Goal| self.selected_cell().is_some_and(|i| self.notebook.cells()[i].fence.contains(&g.span.0));
        let goal = match name {
            Some(n) => self.goals.iter().find(|g| g.name == n),
            None => self.goals.iter().find(in_cell).or(self.goals.first()),
        };
        let Some(goal) = goal else {
            self.message = match name {
                Some(n) => format!("there is no goal ?{n} in the code"),
                None => "there are no goals in the code: write ?name where a proof is wanted".into(),
            };
            return;
        };
        self.proof = Some(Proof { goals: vec![goal.name.clone()], before: Vec::new(), original: self.notebook.text.clone(), pending: None, placed: None, said: String::new() });
        self.note = None;
        self.answer = None;
        self.focus = Focus::Prompt;
    }

    /// A line typed at the prompt in tactic mode.
    fn tactic_entry(&mut self, entry: &str, step: &mut Step) {
        let entry = entry.trim();
        let entry = entry.strip_prefix(":by ").unwrap_or(entry);
        match entry {
            ":qed" | ":done" => {
                let left = self.proof.take().map_or(0, |p| p.goals.len());
                self.message = match left {
                    0 => "the proof is in the notebook".to_string(),
                    1 => "left tactic mode; one goal of the proof is still in the code".to_string(),
                    n => format!("left tactic mode; {n} goals of the proof are still in the code"),
                };
            }
            ":abandon" => {
                if let Some(p) = self.proof.take() {
                    if p.original != self.notebook.text {
                        self.notebook.replace(p.original);
                        self.settled();
                    }
                    self.message = "the proof is dropped, and the code is as it was".into();
                }
            }
            "undo" | ":undo" => {
                let Some(p) = self.proof.as_mut() else { return };
                match p.before.pop() {
                    Some((text, goals)) => {
                        p.goals = goals;
                        p.said.clear();
                        p.placed = None;
                        self.notebook.replace(text);
                        self.settled();
                    }
                    None => p.said = "nothing to undo".into(),
                }
            }
            _ if entry.starts_with(':') && !entry.starts_with(":t ") => {
                if let Some(p) = self.proof.as_mut() {
                    p.said = format!("{entry}: in tactic mode the prompt takes a tactic, :t E, :qed and :abandon");
                }
            }
            _ if entry.starts_with(":t ") => step.requests.push(Request::Prompt { entry: entry.to_string() }),
            _ => self.tactic(entry, step),
        }
    }

    /// Take a step of the proof: what `text` would put in the goal's place,
    /// sent to the worker to try.
    fn tactic(&mut self, text: &str, step: &mut Step) {
        let Some(p) = self.proof.as_mut() else { return };
        if p.pending.is_some() || p.placed.is_some() || self.dirty.is_some() || !self.loaded {
            p.said = "a moment: the last step is still being checked".into();
            return;
        }
        let Some(focus) = p.goals.first() else {
            p.said = "no goals are left: :qed keeps the proof, and undo takes the last step back".into();
            return;
        };
        let Some(goal) = self.goals.iter().find(|g| &g.name == focus) else {
            p.said = format!("?{focus} is not in the code any more");
            return;
        };
        match tactic::plan(text, goal, &self.notebook.read.code) {
            Ok(plan) => {
                p.pending = Some(text.to_string());
                p.said.clear();
                step.requests.push(Request::Try { generation: self.generation, code: self.notebook.read.code.clone(), goal: goal.clone(), plan });
            }
            Err(why) => p.said = why,
        }
    }

    /// What the worker said of a step.
    fn tried(&mut self, chosen: Option<String>, why: String) {
        let Some(p) = self.proof.as_mut() else { return };
        let tactic = p.pending.take().unwrap_or_default();
        let Some(text) = chosen else {
            p.said = if why.is_empty() { format!("`{tactic}` does not fit ?{}", p.goals.first().map_or("", |g| g)) } else { format!("`{tactic}` is not taken: {why}") };
            return;
        };
        let Some(goal) = p.goals.first().and_then(|f| self.goals.iter().find(|g| &g.name == f)) else { return };
        let (s, e) = goal.span;
        let mut new = self.notebook.text.clone();
        if !(e <= new.len() && new.is_char_boundary(s) && new.is_char_boundary(e)) {
            return;
        }
        new.replace_range(s..e, &text);
        p.before.push((self.notebook.text.clone(), p.goals.clone()));
        p.placed = Some(self.goals.iter().map(|g| g.name.clone()).collect());
        self.notebook.replace(new);
        self.settled();
    }

    /// The text changed here, and is to be saved and checked at once.
    fn settled(&mut self) {
        let now = Instant::now();
        self.dirty = Some(now.checked_sub(SETTLE).unwrap_or(now));
        self.tokens.clear();
        self.follow = true;
    }

    fn the_lesson(&self) -> Option<&'static learn::Lesson> {
        learn::course().lessons.get(self.lesson?)
    }

    /// Check the lesson's exercise.
    fn check_lesson(&mut self, step: &mut Step) {
        let Some(lesson) = self.the_lesson() else {
            self.message = "this notebook is not a lesson: :learn opens the course".into();
            return;
        };
        if lesson.kind == learn::Kind::Predict {
            self.note = Some(("the lesson".into(), "this one is answered at the prompt: :answer, then what you think".into()));
            return;
        }
        let exercise = self.notebook.cells().iter().position(|c| c.id.as_deref() == Some("exercise"));
        if let Some(why) = exercise.and_then(|i| learn::trusted(self.notebook.cell_text(i))) {
            self.checked(false, vec![why]);
            return;
        }
        // what is checked is the file as it is
        if let Some(load) = self.save_now() {
            step.requests.push(load);
        }
        self.note = Some(("checking…".into(), String::new()));
        step.requests.push(Request::Check { generation: self.generation, steps: learn::checks(lesson) });
    }

    /// `:answer` to a lesson that asks for a prediction.
    fn answer_lesson(&mut self, said: &str, step: &mut Step) {
        let Some(lesson) = self.the_lesson() else {
            self.message = "this notebook is not a lesson: :learn opens the course".into();
            return;
        };
        match &lesson.answer {
            Some(Answer::Typed(want)) => {
                self.note = Some(("checking…".into(), String::new()));
                step.requests.push(Request::Check { generation: self.generation, steps: learn::typed_checks(said, want) });
            }
            Some(Answer::Said(yes, no)) => {
                let right = learn::says(said, yes, no);
                self.checked(right, if right { Vec::new() } else { vec![format!("not \"{said}\": think again, or Space l h for a hint")] });
            }
            None => self.note = Some(("the lesson".into(), "this one is checked with Space l k, not answered".into())),
        }
    }

    fn checked(&mut self, passed: bool, said: Vec<String>) {
        let Some(lesson) = self.the_lesson() else { return };
        if passed {
            let kept = learn::mark_done(&lesson.id).err().map(|e| format!("\n(it could not be kept as done: {e})")).unwrap_or_default();
            let next = if self.lesson.is_some_and(|n| n + 1 < learn::course().lessons.len()) { "Space l n goes on to the next lesson." } else { "That was the last lesson." };
            self.note = Some(("done ✓".into(), format!("{}\n{}\n{next}{kept}", said.join("\n"), lesson.why).trim_start().to_string()));
        } else {
            self.note = Some(("not yet".into(), format!("{}\nSpace l h gives a hint.", said.join("\n"))));
        }
    }

    fn hint(&mut self) {
        let Some(lesson) = self.the_lesson() else { return };
        if lesson.hints.is_empty() {
            return;
        }
        let n = self.hints_shown.min(lesson.hints.len() - 1);
        self.hints_shown = n + 1;
        let more = if self.hints_shown < lesson.hints.len() { "Space l h again for another." } else { "Space l s shows a solution." };
        self.note = Some((format!("hint {} of {}", n + 1, lesson.hints.len()), format!("{}\n{more}", lesson.hints[n])));
    }

    fn solution(&mut self) {
        let Some(lesson) = self.the_lesson() else { return };
        let what = if lesson.kind == learn::Kind::Predict { format!(":answer {}", lesson.solution) } else { lesson.solution.trim_end().to_string() };
        self.note = Some(("a solution".into(), format!("{what}\n\n{}", lesson.why)));
    }

    /// Lesson `n`'s notebook, to open in place of this one.
    fn go_to_lesson(&mut self, n: usize, step: &mut Step) {
        match learn::folder().ok_or_else(|| "there is no notebooks folder".to_string()).and_then(|f| learn::open_in(&f, n).map_err(|e| e.to_string())) {
            Ok(path) => step.open = Some(path),
            Err(e) => self.message = format!("the lesson could not be opened: {e}"),
        }
    }

    fn lesson_key(&mut self, key: KeyEvent, step: &mut Step) {
        match key.code {
            KeyCode::Char('k') => self.check_lesson(step),
            KeyCode::Char('h') => self.hint(),
            KeyCode::Char('s') => self.solution(),
            KeyCode::Char('c') => step.contents = true,
            KeyCode::Char('n') => match self.lesson {
                Some(n) if n + 1 < learn::course().lessons.len() => self.go_to_lesson(n + 1, step),
                Some(_) => self.message = "that is the last lesson".into(),
                None => step.contents = true,
            },
            KeyCode::Char('p') => match self.lesson {
                Some(n) if n > 0 => self.go_to_lesson(n - 1, step),
                _ => self.message = "that is the first lesson".into(),
            },
            _ => {}
        }
    }

    /// A finder over `catalog`, as it starts, held for the next key.
    fn fresh_picker(&self, catalog: &Catalog) -> Held {
        let picker = finder::Picker::new(catalog);
        if self.plain { picker.plain().hold() } else { picker.hold() }
    }

    /// `Space F`, or `Ctrl-f`: the declaration finder, over what the prompt
    /// sees. What it searches comes from the worker, asked for again only
    /// when the code or the prompt's declarations have changed since.
    fn open_finder(&mut self, step: &mut Step) {
        match self.catalog.clone() {
            Some((stamp, catalog)) if stamp == self.known => {
                let held = self.fresh_picker(&catalog);
                self.finder = Some(Finder::Open { catalog, held });
            }
            _ => {
                self.finder = Some(Finder::Waiting(Vec::new()));
                step.requests.push(Request::Catalog { stamp: self.known });
            }
        }
    }

    /// A key while the finder is open.
    fn finder_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match self.finder.take() {
            Some(Finder::Open { catalog, held }) => {
                let mut picker = finder::Picker::resume(&catalog, held);
                match picker.key(key) {
                    finder::Step::Continue => {
                        let held = picker.hold();
                        self.finder = Some(Finder::Open { catalog, held });
                    }
                    finder::Step::Cancel => {}
                    finder::Step::Choose(choice) => self.chose(choice),
                }
            }
            Some(Finder::Waiting(mut typed)) => {
                let closes = matches!(key.code, KeyCode::Esc) || (ctrl && matches!(key.code, KeyCode::Char('c' | 'f')));
                if !closes {
                    typed.push(key);
                    self.finder = Some(Finder::Waiting(typed));
                }
            }
            None => {}
        }
    }

    /// A name chosen in the finder: on the prompt at its cursor, and the
    /// prompt has the keys, as the REPL's `Ctrl-F` does. A `use` the name
    /// needs is entered before the line it was chosen for.
    fn chose(&mut self, choice: Choice) {
        if let Some(line) = choice.needs {
            self.message = format!("Enter enters {line} first");
            if !self.needs.contains(&line) {
                self.needs.push(line);
            }
        }
        self.prompt.insert(&choice.text);
        self.focus = Focus::Prompt;
    }

    /// `:ir [stages] [CODE]` and `Space i` (`rest` `None`): what code is at
    /// each stage of the compiler, shown in the side pane once the worker
    /// has worked it out. `CODE` is entered after the prompt's session;
    /// with none, `:ir` shows the last entry at the prompt, or else the
    /// chosen cell, as `Space i` does, after the rest of the notebook's
    /// code.
    fn ir(&mut self, rest: Option<&str>, step: &mut Step) {
        let rest = rest.unwrap_or("").trim();
        let stage = |s: &str| idyllic::inspect::STAGES.iter().any(|(n, _)| *n == s);
        // `:ir core,cut CODE` asks for those stages only
        let (wanted, code): (Vec<String>, &str) = match rest.split_once(char::is_whitespace) {
            Some((first, code)) if first.split(',').all(stage) => (first.split(',').map(str::to_string).collect(), code.trim()),
            None if !rest.is_empty() && rest.split(',').all(stage) => (rest.split(',').map(str::to_string).collect(), ""),
            _ => (Vec::new(), rest),
        };
        let (earlier, code, title) = if !code.is_empty() {
            (None, Some(code.to_string()), code.lines().next().unwrap_or("").to_string())
        } else if self.entered && self.focus == Focus::Prompt {
            // (the worker knows which entry was last, and names it)
            (None, None, "the last entry".to_string())
        } else {
            let Some(cell) = self.selected_cell() else {
                self.message = "Space i shows the chosen cell at each stage of the compiler; choose a cell first, or :ir CODE".into();
                return;
            };
            let text = self.notebook.cell_text(cell).to_string();
            if text.trim().is_empty() {
                self.message = "the cell is empty: there is nothing to show".into();
                return;
            }
            // the rest of the module's code, which the cell's sees
            let others: String = self.notebook.cells().iter().enumerate().filter(|(i, c)| *i != cell && c.kind == Kind::Code).map(|(i, _)| format!("{}\n", self.notebook.cell_text(i).trim_end())).collect();
            let title = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").to_string();
            (Some(others), Some(text), title)
        };
        if self.focus != Focus::Side {
            self.side_from = self.focus;
        }
        self.asked += 1;
        self.side = Some(Side::Waiting(self.asked, title));
        self.focus = Focus::Side;
        step.requests.push(Request::Ir { ask: self.asked, earlier, code, wanted });
    }

    /// What `:ir` came to, in the side pane, if it is still waiting for it.
    fn ir_shown(&mut self, ask: u64, title: String, tabs: Vec<crate::viewer::Tab>, errors: Option<String>) {
        let Some(Side::Waiting(waits, asked)) = &self.side else { return };
        if *waits != ask {
            return;
        }
        let title = if title.is_empty() { asked.clone() } else { title };
        if tabs.is_empty() {
            self.close_side();
            self.note = Some((":ir".into(), errors.unwrap_or_else(|| "there was nothing to show".into())));
            return;
        }
        let viewer = Viewer::new(&title, tabs);
        self.side = Some(Side::Ir(if self.plain { viewer.plain() } else { viewer }));
        if let Some(errors) = errors {
            self.note = Some(("what is wrong with it".into(), errors));
        }
    }

    /// Close the side pane, the keys going back where they were.
    fn close_side(&mut self) {
        self.side = None;
        if self.focus == Focus::Side {
            self.focus = match self.side_from {
                Focus::Prompt => Focus::Prompt,
                Focus::Tree if self.tree_shown() => Focus::Tree,
                _ => Focus::Cells,
            };
        }
    }

    /// A key in the side pane: the viewer's, but `:`, which is the
    /// prompt's.
    fn side_key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Char(':') {
            self.focus = Focus::Prompt;
            self.prompt.set(":");
            return;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let close = match self.side.as_mut() {
            Some(Side::Ir(viewer)) => viewer.key(key),
            Some(Side::Waiting(..)) => matches!(key.code, KeyCode::Esc | KeyCode::Char('q')) || (ctrl && key.code == KeyCode::Char('c')),
            None => {
                self.focus = Focus::Cells;
                false
            }
        };
        if close {
            self.close_side();
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> Step {
        let mut step = Step::default();
        self.message.clear();
        if self.finder.is_some() {
            self.finder_key(key);
            return step;
        }
        if let Some(picker) = self.picker.as_mut() {
            match picker.key(key) {
                Picked::Nothing => {}
                Picked::Close => self.picker = None,
                Picked::Open(path) => {
                    self.picker = None;
                    self.open_file(path, &mut step);
                }
            }
            return step;
        }
        let ctrl_w = key.code == KeyCode::Char('w') && key.modifiers.contains(KeyModifiers::CONTROL);
        if std::mem::take(&mut self.window) {
            self.window_key(key);
            return step;
        }
        if ctrl_w && self.space.is_none() && matches!(self.focus, Focus::Cells | Focus::Tree | Focus::Side) {
            self.window = true;
            return step;
        }
        match self.focus {
            Focus::Cells => self.cells_key(key, &mut step),
            Focus::Edit => self.edit_key(key),
            Focus::Prompt => self.prompt_key(key, &mut step),
            Focus::Tree => self.tree_key(key, &mut step),
            Focus::Side => self.side_key(key),
        }
        step
    }

    /// The key after `Ctrl-w`, as Helix's window keys: `h` the pane to the
    /// left (the file tree, shown if it is not, from the notebook), `l` the
    /// one to the right (the side pane, when it is open), `w` (or `Ctrl-w`
    /// again) the next, round from the right to the left.
    fn window_key(&mut self, key: KeyEvent) {
        let side = self.side.is_some();
        let to = match (key.code, self.focus) {
            (KeyCode::Char('h') | KeyCode::Left, Focus::Side) => Focus::Cells,
            (KeyCode::Char('h') | KeyCode::Left, _) => Focus::Tree,
            (KeyCode::Char('l') | KeyCode::Right, Focus::Tree) => Focus::Cells,
            (KeyCode::Char('l') | KeyCode::Right, _) if side => Focus::Side,
            (KeyCode::Char('l') | KeyCode::Right, _) => Focus::Cells,
            (KeyCode::Char('w'), Focus::Tree) => Focus::Cells,
            (KeyCode::Char('w'), Focus::Side) if self.tree_shown() => Focus::Tree,
            (KeyCode::Char('w'), Focus::Side) => Focus::Cells,
            (KeyCode::Char('w'), _) if side => Focus::Side,
            (KeyCode::Char('w'), _) => Focus::Tree,
            _ => return,
        };
        match to {
            Focus::Tree if !self.tree_shown() => self.toggle_tree(),
            to => self.focus = to,
        }
    }

    fn tree_key(&mut self, key: KeyEvent, step: &mut Step) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        // the Space menu works from the tree as from the cells
        if self.space.is_some() || key.code == KeyCode::Char(' ') {
            self.cells_key(key, step);
            return;
        }
        let Some(tree) = self.tree.as_mut() else {
            self.focus = Focus::Cells;
            return;
        };
        match key.code {
            KeyCode::Esc => self.focus = Focus::Cells,
            KeyCode::Char('q') => step.quit = true,
            KeyCode::Char('c') if ctrl => step.quit = true,
            KeyCode::Char(':') | KeyCode::Tab => {
                self.focus = Focus::Prompt;
                if key.code == KeyCode::Char(':') {
                    self.prompt.set(":");
                }
            }
            KeyCode::Char('o') => match tree.selected() {
                Some(r) if !r.folder => step.edit_file = Some(r.path.clone()),
                _ => self.message = "o opens a file in $EDITOR; choose a file first".into(),
            },
            _ => match tree.key(key) {
                Some(TreeStep::File(path)) => self.open_file(path, step),
                Some(TreeStep::Moved) | None => {}
            },
        }
    }

    fn cells_key(&mut self, key: KeyEvent, step: &mut Step) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let n = self.pieces().len();
        match self.space.take() {
            Some('l') => {
                self.lesson_key(key, step);
                return;
            }
            Some('g') => {
                match key.code {
                    KeyCode::Char('t') => self.begin_proof(None),
                    KeyCode::Char('g') => self.list_goals(),
                    _ => {}
                }
                return;
            }
            Some('c') => {
                match key.code {
                    KeyCode::Char('c') => self.new_cell(Kind::Code, ""),
                    KeyCode::Char('e') => self.new_cell(Kind::Run, ""),
                    KeyCode::Char('s') => self.new_cell(Kind::Sketch, ""),
                    KeyCode::Char('t') => self.new_prose(),
                    KeyCode::Char('k') => match self.answer.clone() {
                        Some((entry, _, declares)) if !entry.starts_with(':') => {
                            self.new_cell(if declares { Kind::Code } else { Kind::Run }, &entry);
                            self.editor = None;
                            self.focus = Focus::Cells;
                        }
                        _ => self.message = "nothing typed at the prompt to keep yet".into(),
                    },
                    KeyCode::Char('o') => match self.selected_cell() {
                        Some(i) => step.external = Some(i),
                        None => self.message = "Space c o opens a cell in $EDITOR; choose one first".into(),
                    },
                    _ => {}
                }
                return;
            }
            Some(_) => {
                self.cells_space(key, step);
                return;
            }
            None => {}
        }
        let page = (self.height / 2).max(1);
        match key.code {
            KeyCode::Char('q') => step.quit = true,
            KeyCode::Char('c') if ctrl => step.quit = true,
            KeyCode::Char('f') if ctrl => self.open_finder(step),
            KeyCode::Char(' ') => self.space = Some(' '),
            KeyCode::Enter if n > 0 => self.edit(Mode::Normal, false),
            KeyCode::Char('i') if n > 0 => self.edit(Mode::Insert, false),
            KeyCode::Char('a') if n > 0 => self.edit(Mode::Insert, true),
            KeyCode::Char('o') => self.new_cell(Kind::Code, ""),
            KeyCode::Char('d') if ctrl => self.scroll_by(page as isize),
            KeyCode::Char('u') if ctrl => self.scroll_by(-(page as isize)),
            KeyCode::PageDown => self.scroll_by(page as isize),
            KeyCode::PageUp => self.scroll_by(-(page as isize)),
            KeyCode::Down | KeyCode::Char('j') if n > 0 => self.choose((self.selected + 1).min(n - 1)),
            KeyCode::Up | KeyCode::Char('k') if n > 0 => self.choose(self.selected.saturating_sub(1)),
            KeyCode::Home | KeyCode::Char('g') if n > 0 => self.choose(0),
            KeyCode::End | KeyCode::Char('G') if n > 0 => self.choose(n - 1),
            KeyCode::Char(':') | KeyCode::Tab => {
                self.focus = Focus::Prompt;
                if key.code == KeyCode::Char(':') {
                    self.prompt.set(":");
                }
            }
            _ => {}
        }
    }

    /// The key after Space.
    fn cells_space(&mut self, key: KeyEvent, step: &mut Step) {
        match key.code {
                KeyCode::Char('c') => {
                    self.space = Some('c');
                    return;
                }
                KeyCode::Char('n') => step.new_notebook = true,
                KeyCode::Char('e') => self.toggle_tree(),
                KeyCode::Char('f') => self.picker = Some(Picker::new(&self.project())),
                KeyCode::Char('F') => self.open_finder(step),
                KeyCode::Char('i') => self.ir(None, step),
                KeyCode::Char('g') => {
                    self.space = Some('g');
                    return;
                }
                KeyCode::Char('l') => {
                    self.space = Some('l');
                    return;
                }
                KeyCode::Char('r') => match self.selected_cell().map(|i| (i, self.notebook.cells()[i].kind)) {
                    Some((i, Kind::Run)) => step.requests.extend(self.run(&[i])),
                    Some(_) => self.message = "Space r runs an eval cell; Space R runs them all".into(),
                    None => {}
                },
                KeyCode::Char('R') => {
                    let runs = self.notebook.runs();
                    match self.run(&runs) {
                        Some(r) => step.requests.push(r),
                        None => self.message = "this notebook has no eval cells to run".into(),
                    }
                }
                _ => {}
        }
    }

    fn choose(&mut self, cell: usize) {
        self.selected = cell;
        self.follow = true;
    }

    fn scroll_by(&mut self, by: isize) {
        self.scroll = (self.scroll as isize + by).max(0) as usize;
        self.follow = false;
    }

    fn prompt_key(&mut self, key: KeyEvent, step: &mut Step) {
        if key.code == KeyCode::Char('f') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.open_finder(step);
            return;
        }
        match self.prompt.key(key) {
            Said::Nothing => {}
            Said::Leave => self.focus = Focus::Cells,
            Said::Entry(entry) if self.proof.is_some() && entry != ":q" && entry != ":quit" => self.tactic_entry(&entry, step),
            Said::Entry(entry) => match entry.as_str() {
                ":q" | ":quit" => step.quit = true,
                ":tactic" => self.begin_proof(None),
                _ if entry.starts_with(":tactic ") => self.begin_proof(Some(entry[8..].trim())),
                ":check" => self.check_lesson(step),
                ":hint" => self.hint(),
                ":solution" => self.solution(),
                ":next" => self.lesson_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE), step),
                ":back" => self.lesson_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE), step),
                ":learn" | ":learn contents" => step.contents = true,
                _ if entry.starts_with(":learn ") => match entry[7..].trim().parse::<usize>() {
                    Ok(n) if n >= 1 && n <= learn::course().lessons.len() => self.go_to_lesson(n - 1, step),
                    _ => self.message = format!(":learn N opens lesson N, from 1 to {}", learn::course().lessons.len()),
                },
                _ if entry.starts_with(":answer ") => self.answer_lesson(entry[8..].trim(), step),
                _ if entry.starts_with(":w ") => step.move_to = Some(PathBuf::from(entry[3..].trim())),
                ":ir" => self.ir(Some(""), step),
                _ if entry.starts_with(":ir ") => self.ir(Some(&entry[4..]), step),
                _ if entry.starts_with(':') && !entry.starts_with(":t ") => {
                    self.message = format!("{entry}: the notebook's prompt takes code, :t E, :ir CODE, :tactic ?goal, :w PATH, :learn, :answer and :q");
                }
                _ => {
                    // what names chosen in the finder need, first
                    for line in self.needs.drain(..) {
                        step.requests.push(Request::Prompt { entry: line });
                    }
                    self.entered |= !entry.starts_with(":t ");
                    step.requests.push(Request::Prompt { entry });
                }
            },
        }
    }

    fn style(&self, s: Style) -> Style {
        if self.plain { Style::default() } else { s }
    }

    fn accent(&self) -> Style {
        self.style(Style::new().fg(Color::Cyan))
    }

    fn dim(&self) -> Style {
        self.style(Style::new().fg(Color::DarkGray))
    }

    pub fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        let below = self.below(area.width);
        let [header, body, answer, prompt, hints] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(3),
            Constraint::Length(below.len() as u16),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(area);
        self.draw_header(frame, header);
        // the tree on the left, when it is shown and there is room for it
        let body = match self.tree.as_mut().filter(|_| self.tree_shown && body.width >= 48) {
            Some(tree) => {
                let w = (body.width / 4).clamp(20, 36);
                let [left, right] = Layout::horizontal([Constraint::Length(w), Constraint::Min(8)]).areas(body);
                tree.draw(frame, left, self.focus == Focus::Tree, &self.notebook.path, self.plain);
                right
            }
            None => body,
        };
        // the side pane on the right, when the screen has room for it
        // beside the notebook; without, it floats over the notebook while
        // it has the keys
        let side_w = (area.width * 2 / 5).clamp(40, 90);
        let wide = area.width >= SIDE_ROOM && body.width >= side_w + 30;
        let (body, side) = if self.side.is_some() && wide {
            let [left, right] = Layout::horizontal([Constraint::Min(30), Constraint::Length(side_w)]).areas(body);
            (left, Some(right))
        } else {
            (body, None)
        };
        self.draw_body(frame, body);
        frame.render_widget(Paragraph::new(below), answer);
        self.draw_prompt(frame, prompt);
        self.draw_hints(frame, hints);
        let over = Rect { height: area.height.saturating_sub(2), ..area };
        match side {
            Some(rect) => self.draw_side(frame, rect),
            None if self.focus == Focus::Side => self.draw_side(frame, finder::popup(over)),
            None => {}
        }
        if let Some(prefix) = self.space {
            self.draw_menu(frame, prefix, body);
        }
        if let Some(picker) = self.picker.as_mut() {
            picker.draw(frame, over, self.plain);
        }
        match self.finder.take() {
            Some(Finder::Open { catalog, held }) => {
                let mut picker = finder::Picker::resume(&catalog, held);
                picker.draw_over(frame, over);
                let held = picker.hold();
                self.finder = Some(Finder::Open { catalog, held });
            }
            Some(Finder::Waiting(typed)) => {
                let so_far: String = typed.iter().filter_map(|k| if let KeyCode::Char(c) = k.code { Some(c) } else { None }).collect();
                let what = if so_far.is_empty() { "a moment: what is in scope is being read".to_string() } else { format!("a moment: what is in scope is being read, and then {so_far}") };
                self.draw_waiting(frame, finder::popup(over), " Find a declaration ", &what);
                self.finder = Some(Finder::Waiting(typed));
            }
            None => {}
        }
    }

    /// The side pane in `area`.
    fn draw_side(&mut self, frame: &mut Frame, area: Rect) {
        let on = self.focus == Focus::Side;
        match self.side.as_mut() {
            Some(Side::Ir(viewer)) => viewer.draw_in(frame, area, on),
            Some(Side::Waiting(_, title)) => {
                let title = format!(" :ir {} ", finder::truncate(title, (area.width as usize).saturating_sub(10).max(8)));
                self.draw_waiting(frame, area, &title, "a moment: the compiler is at work");
            }
            None => {}
        }
    }

    /// A box titled `title` in `area`, saying `what` is being waited for.
    fn draw_waiting(&self, frame: &mut Frame, area: Rect, title: &str, what: &str) {
        frame.render_widget(ratatui::widgets::Clear, area);
        let block = Block::bordered().border_type(BorderType::Rounded).title(Line::styled(title.to_string(), self.style(Style::new().bold())));
        frame.render_widget(Paragraph::new(Line::styled(format!(" {what}"), self.dim())).block(block), area);
    }

    /// The Space menu, floating at the bottom right of the notebook, as
    /// Helix's does: each next key and what it does.
    fn draw_menu(&self, frame: &mut Frame, prefix: char, over: Rect) {
        let (title, entries) = self.menu(prefix);
        let key_w = entries.iter().map(|(k, _)| k.chars().count()).max().unwrap_or(1);
        let lines: Vec<Line> = entries.iter().map(|(k, what)| Line::from(vec![Span::styled(format!(" {k:<key_w$}  "), self.accent().bold()), Span::raw(what.to_string())])).collect();
        let width = (entries.iter().map(|(_, w)| w.chars().count()).max().unwrap_or(0) + key_w + 6).max(title.chars().count() + 4) as u16;
        let height = entries.len() as u16 + 2;
        if width > over.width || height > over.height {
            return;
        }
        let rect = Rect { x: over.x + over.width - width, y: over.y + over.height - height, width, height };
        frame.render_widget(ratatui::widgets::Clear, rect);
        frame.render_widget(Paragraph::new(lines).block(Block::bordered().border_type(BorderType::Rounded).border_style(self.accent()).title(format!(" {title} "))), rect);
    }

    fn draw_header(&self, frame: &mut Frame, area: Rect) {
        let name = self.notebook.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let mut left = vec![
            Span::styled(format!(" {} ", self.notebook.title()), self.style(Style::new().bold())),
            Span::styled(format!("· {name}"), self.dim()),
        ];
        if let (Some(n), Some(lesson)) = (self.lesson, self.the_lesson()) {
            let done = learn::done().contains(&lesson.id);
            left.push(Span::styled(format!(" · lesson {} of {}", n + 1, learn::course().lessons.len()), self.dim()));
            if done {
                left.push(Span::styled(" · done ✓", self.style(Style::new().fg(Color::Green))));
            }
        }
        let left = Line::from(left);
        let state = if !self.loaded {
            Span::styled("checking… ", self.dim())
        } else if self.errors > 0 {
            let s = if self.errors == 1 { "" } else { "s" };
            Span::styled(format!("{} error{s} in the code ", self.errors), self.style(Style::new().fg(Color::Red)))
        } else {
            Span::styled("the code checks ", self.style(Style::new().fg(Color::Green)))
        };
        frame.render_widget(Paragraph::new(left), area);
        frame.render_widget(Paragraph::new(Line::from(state)).right_aligned(), area);
    }

    /// The notebook, drawn whole into a buffer of its own and copied onto
    /// the screen from where it is scrolled to, so that a box half off the
    /// screen is cut as it should be.
    fn draw_body(&mut self, frame: &mut Frame, area: Rect) {
        self.height = area.height as usize;
        let width = area.width;
        if width < 8 {
            return;
        }
        let laid = self.lay_out(width);
        let total = laid.iter().map(|(_, h, _)| *h).sum::<usize>().max(1);
        let mut page = Buffer::empty(Rect::new(0, 0, width, total.min(u16::MAX as usize) as u16));
        let mut y = 0usize;
        let mut chosen = None;
        for (k, (piece, h, lines)) in laid.iter().enumerate() {
            let rect = Rect::new(0, y as u16, width, (*h as u16).saturating_sub(1));
            if k == self.selected {
                chosen = Some((y, *h - 1));
            }
            match piece {
                Piece::Prose(_) if k == self.selected && self.editing_prose() => self.draw_prose_edit(lines.clone(), rect, &mut page),
                Piece::Prose(_) => {
                    Paragraph::new(lines.clone()).render(rect, &mut page);
                    if k == self.selected {
                        // a bar beside the chosen prose
                        for row in rect.y..rect.y + rect.height {
                            if let Some(c) = page.cell_mut((0, row)) {
                                c.set_symbol("▎").set_style(self.accent());
                            }
                        }
                    }
                }
                Piece::Cell(i) => self.draw_cell(*i, lines.clone(), rect, &mut page),
            }
            y += h;
        }
        if self.follow
            && let Some((top, h)) = chosen
        {
            if top < self.scroll || h > self.height {
                self.scroll = top;
            } else if top + h > self.scroll + self.height {
                self.scroll = top + h - self.height;
            }
            self.follow = false;
        }
        // the line being edited stays on screen
        if let (Some(e), Some((top, _))) = (self.editor.as_ref().filter(|_| self.focus == Focus::Edit), chosen) {
            let row = top + 1 + e.position().0;
            if row < self.scroll {
                self.scroll = row.saturating_sub(1);
            } else if row >= self.scroll + self.height {
                self.scroll = row + 2 - self.height.min(row + 2);
            }
        }
        self.scroll = self.scroll.min(total.saturating_sub(self.height));
        // the editor's cursor, where it is on the screen
        let cursor = self.editor.as_ref().filter(|_| self.focus == Focus::Edit).and_then(|e| {
            let (top, _) = chosen?;
            let (line, col) = e.position();
            let y = (top + 1 + line).checked_sub(self.scroll)?;
            (y < self.height).then(|| (area.x + 2 + (col as u16).min(width.saturating_sub(4)), area.y + y as u16))
        });
        if let Some(at) = cursor {
            frame.set_cursor_position(at);
        }
        let buf = frame.buffer_mut();
        for row in 0..area.height {
            let from = self.scroll + row as usize;
            if from >= total {
                break;
            }
            for col in 0..width {
                if let (Some(src), Some(dst)) = (page.cell((col, from as u16)), buf.cell_mut((area.x + col, area.y + row))) {
                    *dst = src.clone();
                }
            }
        }
    }

    /// Each piece, how many rows it takes (a blank one after it included),
    /// and its lines: a stretch of prose wrapped, or a cell's code.
    fn lay_out(&self, width: u16) -> Vec<(Piece, usize, Vec<Line<'static>>)> {
        let mut out = Vec::new();
        for (k, piece) in self.pieces().into_iter().enumerate() {
            match piece {
                // prose being edited is shown as written, in a box, as code is
                Piece::Prose(_) if k == self.selected && self.editing_prose() => {
                    let text = &self.notebook.text[self.prose_range.clone()];
                    let lines: Vec<Line<'static>> = text.split('\n').map(|l| Line::raw(l.to_string())).collect();
                    let h = 2 + lines.len().max(1) + 1;
                    out.push((piece, h, lines));
                }
                Piece::Prose(ref r) => {
                    let text = &self.notebook.text[r.clone()];
                    let lines = self.prose(text, width.saturating_sub(2) as usize);
                    let h = lines.len() + 1;
                    out.push((piece, h, lines));
                }
                Piece::Cell(i) => {
                    let lines = self.code(i, width.saturating_sub(4) as usize);
                    let mut h = 2 + lines.len().max(1);
                    if self.notebook.cells()[i].kind == Kind::Run {
                        h += 1 + self.output_lines(i).len();
                    }
                    out.push((piece, h + 1, lines));
                }
            }
        }
        out
    }

    /// Prose, wrapped to `width`, a heading bold and coloured, and code
    /// between backticks coloured.
    fn prose(&self, text: &str, width: usize) -> Vec<Line<'static>> {
        let mut out = Vec::new();
        for line in text.lines() {
            let heading = line.starts_with('#');
            let shown = if heading { line.trim_start_matches('#').trim_start() } else { line };
            for piece in wrap(shown, width.max(8)) {
                let mut spans = vec![Span::raw(" ")];
                if heading {
                    spans.push(Span::styled(piece, self.style(Style::new().bold().fg(Color::Cyan)).add_modifier(Modifier::BOLD)));
                } else {
                    for (i, bit) in piece.split('`').enumerate() {
                        if i % 2 == 1 {
                            spans.push(Span::styled(bit.to_string(), self.style(Style::new().fg(Color::Yellow))));
                        } else {
                            spans.push(Span::raw(bit.to_string()));
                        }
                    }
                }
                out.push(Line::from(spans));
            }
        }
        out
    }

    /// `text` with what is between backticks coloured, the backticks left
    /// out.
    fn backticked(&self, text: &str) -> Vec<Span<'static>> {
        text.split('`')
            .enumerate()
            .map(|(i, bit)| if i % 2 == 1 { Span::styled(bit.to_string(), self.style(Style::new().fg(Color::Yellow))) } else { Span::raw(bit.to_string()) })
            .collect()
    }

    /// A cell's code, coloured by its tokens, each line cut at `width`.
    fn code(&self, cell: usize, width: usize) -> Vec<Line<'static>> {
        let text = self.notebook.cell_text(cell).trim_end_matches(['\n', '\r']);
        let tokens: &[Token] = if self.plain { &[] } else { self.tokens.get(cell).map_or(&[], Vec::as_slice) };
        let theme = Theme::detect();
        let mut out = Vec::new();
        let mut at = 0;
        for line in text.split('\n') {
            let start = at;
            let end = start + line.len();
            at = end + 1;
            let line = line.trim_end_matches('\r');
            let mut spans = Vec::new();
            let mut i = start;
            for &((s, e), ty) in tokens.iter().filter(|((s, e), _)| *e > start && *s < end) {
                let (s, e) = (s.max(start), e.min(start + line.len()));
                if s < i || s >= e || !text.is_char_boundary(s) || !text.is_char_boundary(e) {
                    continue;
                }
                spans.push(Span::raw(text[i..s].to_string()));
                let style = theme.paint(ty).map_or_else(Style::default, |p| {
                    let st = Style::new().fg(Color::Rgb(p.rgb.0, p.rgb.1, p.rgb.2));
                    if p.bold { st.bold() } else { st }
                });
                spans.push(Span::styled(text[s..e].to_string(), style));
                i = e;
            }
            if i < start + line.len() {
                spans.push(Span::raw(text[i..start + line.len()].to_string()));
            }
            let mut l = Line::from(spans);
            if line.chars().count() > width {
                l = truncate_line(l, width);
            }
            out.push(l);
        }
        out
    }

    /// What is shown under a run cell's code: its output, or what is
    /// happening to it.
    fn output_lines(&self, cell: usize) -> Vec<Line<'static>> {
        if self.running == Some(cell) {
            return vec![Line::styled("running…", self.accent())];
        }
        if self.queued.contains(&cell) {
            return vec![Line::styled("waiting to run…", self.dim())];
        }
        match self.notebook.output_text(cell) {
            None => vec![Line::styled("not run yet: Space r runs it", self.dim())],
            Some(text) => {
                let style = if self.notebook.stale(cell) { self.dim() } else { Style::default() };
                let lines: Vec<Line<'static>> = text.trim_end_matches('\n').split('\n').map(|l| Line::styled(l.to_string(), style)).collect();
                if lines.is_empty() { vec![Line::default()] } else { lines }
            }
        }
    }

    fn editing_prose(&self) -> bool {
        self.prose_edit && self.editor.is_some() && self.focus == Focus::Edit
    }

    /// Prose being edited: in a box of its own while it is, its lines as
    /// written, with what is selected shown reversed.
    fn draw_prose_edit(&self, lines: Vec<Line<'static>>, rect: Rect, buf: &mut Buffer) {
        let Some(e) = self.editor.as_ref() else { return };
        let border = self.style(Style::new().fg(Color::Yellow).bold());
        let title = if e.mode == Mode::Insert { " text · insert " } else { " text · normal " };
        let block = Block::bordered().border_type(BorderType::Rounded).border_style(border).title(Line::styled(title, border));
        let inner = block.inner(rect);
        block.render(rect, buf);
        let inner = Rect { x: inner.x + 1, width: inner.width.saturating_sub(1), ..inner };
        Paragraph::new(lines).render(inner, buf);
        if let Some((lo, hi)) = e.selection() {
            for at in lo..hi {
                let (line, col) = e.line_col(at);
                if (line as u16) < inner.height
                    && (col as u16) < inner.width
                    && let Some(c) = buf.cell_mut((inner.x + col as u16, inner.y + line as u16))
                {
                    c.set_style(Style::new().add_modifier(Modifier::REVERSED));
                }
            }
        }
    }

    fn draw_cell(&self, cell: usize, code: Vec<Line<'static>>, rect: Rect, buf: &mut Buffer) {
        let c = &self.notebook.cells()[cell];
        let chosen = self.selected_cell() == Some(cell);
        let editing = self.editor.as_ref().filter(|e| e.cell == cell && !self.prose_edit && self.focus == Focus::Edit);
        let border = if editing.is_some() {
            self.style(Style::new().fg(Color::Yellow).bold())
        } else if chosen {
            self.style(Style::new().fg(Color::Cyan).bold())
        } else {
            self.dim()
        };
        let (kind, ty) = match c.kind {
            Kind::Code => ("idyll", BorderType::Rounded),
            Kind::Run => ("eval", BorderType::Rounded),
            Kind::Sketch => ("sketch", BorderType::LightDoubleDashed),
        };
        let mut title = format!(" {kind}");
        if let Some(id) = &c.id {
            title.push_str(&format!(" · {id}"));
        }
        if let Some(e) = editing {
            title.push_str(if e.mode == Mode::Insert { " · insert" } else { " · normal" });
        }
        title.push(' ');
        let mut block = Block::bordered().border_type(ty).border_style(border).title(Line::styled(title, border));
        if c.kind == Kind::Run && self.notebook.stale(cell) {
            block = block.title(Line::styled(" stale ", self.style(Style::new().fg(Color::Yellow))).right_aligned());
        }
        let inner = block.inner(rect);
        block.render(rect, buf);
        let inner = Rect { x: inner.x + 1, width: inner.width.saturating_sub(1), ..inner };
        let code_h = code.len().max(1) as u16;
        Paragraph::new(code).render(Rect { height: code_h.min(inner.height), ..inner }, buf);
        // what is selected, shown reversed
        if let Some((lo, hi)) = editing.and_then(CellEditor::selection) {
            let e = editing.expect("a selection is an editor's");
            for at in lo..hi {
                let (line, col) = e.line_col(at);
                if (line as u16) < code_h
                    && (col as u16) < inner.width
                    && let Some(c) = buf.cell_mut((inner.x + col as u16, inner.y + line as u16))
                {
                    c.set_style(Style::new().add_modifier(Modifier::REVERSED));
                }
            }
        }
        if c.kind == Kind::Run && inner.height > code_h {
            let rule_y = inner.y + code_h;
            let label = "output ";
            let rule = format!("{label}{}", "─".repeat((inner.width as usize).saturating_sub(label.len() + 1)));
            Paragraph::new(Line::styled(rule, self.dim())).render(Rect { y: rule_y, height: 1, ..inner }, buf);
            let out = self.output_lines(cell);
            let h = inner.height.saturating_sub(code_h + 1);
            Paragraph::new(out).render(Rect { y: rule_y + 1, height: h, ..inner }, buf);
        }
    }

    /// What is shown above the prompt: what the last entry came to, or
    /// what is wrong with the code, at most eight lines.
    fn below(&self, width: u16) -> Vec<Line<'static>> {
        let most = 8;
        let rule = |label: &str| Line::styled(format!("─ {label} {}", "─".repeat((width as usize).saturating_sub(label.len() + 3))), self.dim());
        let mut out = Vec::new();
        if let Some(p) = &self.proof {
            return self.goal_pane(p, width, most);
        }
        let (label, text) = match (&self.note, &self.answer) {
            (Some((label, text)), _) => (label.clone(), text.as_str()),
            (None, Some((entry, said, _))) => (format!("> {entry}"), said.as_str()),
            _ if self.errors > 0 => ("what is wrong with the code".to_string(), self.problems.as_str()),
            _ => return out,
        };
        out.push(rule(&label));
        // (the course's sentences are long: wrapped, where code is not)
        let lines: Vec<String> = if self.note.is_some() {
            text.trim_end().lines().flat_map(|l| wrap(l, (width as usize).saturating_sub(2).max(8))).collect()
        } else {
            text.trim_end().lines().map(str::to_string).collect()
        };
        for l in lines.iter().take(most - 1) {
            if self.note.is_some() {
                // the course's words, with code between backticks coloured
                // as the prose's is
                out.push(Line::from(self.backticked(&format!(" {l}"))));
            } else {
                out.push(Line::raw(format!(" {l}")));
            }
        }
        if lines.len() > most - 1 {
            out.push(Line::styled(format!(" … {} more lines", lines.len() - (most - 1)), self.dim()));
        }
        out
    }

    /// Tactic mode's pane: the goal worked on, under what is in scope there,
    /// and what the last step said.
    fn goal_pane(&self, p: &Proof, width: u16, most: usize) -> Vec<Line<'static>> {
        let label = match p.goals.first() {
            Some(g) => format!("tactic mode · ?{g}"),
            None => "tactic mode · no goals left".into(),
        };
        let mut out = vec![Line::styled(format!("─ {label} {}", "─".repeat((width as usize).saturating_sub(label.chars().count() + 3))), self.accent())];
        let mut lines = Vec::new();
        match p.goals.first().and_then(|f| self.goals.iter().find(|g| &g.name == f)) {
            Some(goal) => {
                for (x, t) in &goal.context {
                    lines.push(Line::raw(format!(" {x} : {t}")));
                }
                lines.push(Line::styled(format!(" ?{} : {}", goal.name, goal.ty), self.style(Style::new().fg(Color::Yellow).bold())));
                match p.goals.len() {
                    1 => {}
                    2 => lines.push(Line::styled(" (and one goal more)", self.dim())),
                    n => lines.push(Line::styled(format!(" (and {} goals more)", n - 1), self.dim())),
                }
            }
            None if p.goals.is_empty() => lines.push(Line::raw(" The proof is done: :qed keeps it, and undo takes the last step back.")),
            None => lines.push(Line::styled(" checking…", self.dim())),
        }
        if p.pending.is_some() || p.placed.is_some() {
            lines.push(Line::styled(" checking…", self.dim()));
        } else if !p.said.is_empty() {
            for l in p.said.lines() {
                lines.extend(wrap(l, (width as usize).saturating_sub(2).max(8)).into_iter().map(|l| Line::styled(format!(" {l}"), self.style(Style::new().fg(Color::Red)))));
            }
        }
        // (what is in scope is cut first: the goal and what was said matter
        // most)
        let room = most - 1;
        if lines.len() > room {
            let cut = lines.len() - room;
            lines.drain(..cut);
        }
        out.extend(lines);
        out
    }

    fn draw_prompt(&self, frame: &mut Frame, area: Rect) {
        let on = self.focus == Focus::Prompt;
        let mark = if on { self.accent().bold() } else { self.dim() };
        let placeholder = if self.proof.is_some() { "Tab, then a tactic: intro x · exact e · apply f · cases x · search · undo" } else { "Tab or : to type at the prompt" };
        self.prompt.draw(frame, area, on, placeholder, mark, self.dim());
    }

    fn draw_hints(&self, frame: &mut Frame, area: Rect) {
        let hints = if !self.message.is_empty() {
            self.message.clone()
        } else if self.picker.is_some() {
            "FILES  type to narrow · ↑↓ choose · Enter open · Esc close".into()
        } else if self.finder.is_some() {
            "FIND  a name, a type like Int -> String, or ? and a type · ↑↓ choose · Enter onto the prompt · Esc close".into()
        } else if self.window && self.side.is_some() {
            "Ctrl-w  h the pane to the left · l the pane to the right · w the next".into()
        } else if self.window {
            "Ctrl-w  h the file tree · l the notebook · w the other".into()
        } else if self.focus == Focus::Side {
            "IR  ←→ stage · ↑↓ scroll · Ctrl-w h the notebook · : the prompt · Esc close".into()
        } else if let Some(prefix) = self.space {
            let (title, _) = self.menu(prefix);
            format!("{title}: the next key says what to do · Esc nothing")
        } else if let Some(e) = self.editor.as_ref().filter(|_| self.focus == Focus::Edit) {
            match e.mode {
                Mode::Insert => "INSERT  type · Enter a new line · Tab two spaces · Esc normal mode".into(),
                Mode::Normal => "NORMAL  hjkl w b e move · x line · d c change · y p · u undo · i a o insert · Esc leave".into(),
            }
        } else if self.focus == Focus::Tree {
            "TREE  j/k move · Enter/l open · h close · o $EDITOR · Ctrl-w l the notebook · Space e hide · Esc back".into()
        } else if self.focus == Focus::Prompt && self.proof.is_some() {
            "TACTIC  intro x · intros · exact e · apply f · cases x · induction x · search · undo · :qed keep · :abandon".into()
        } else if self.focus == Focus::Prompt {
            "Enter run · ↑↓ earlier entries · Ctrl-f find · :t E its type · :ir E its stages · :tactic ?goal · Esc back".into()
        } else {
            if self.lesson.is_some() {
                "j/k cell · Enter edit · Space l k check · Space l h hint · Space r run · Tab prompt · q quit".into()
            } else {
                "j/k cell · Enter edit · o new cell · Space r run · Space f files · Space F find · Space i IR · Tab prompt · q quit".into()
            }
        };
        frame.render_widget(Paragraph::new(Line::styled(format!(" {hints}"), self.dim())), area);
        if let Some(cell) = self.running {
            let at = self.notebook.cells().iter().take(cell + 1).filter(|c| c.kind == Kind::Run).count();
            frame.render_widget(Paragraph::new(Line::styled(format!("running eval cell {at} "), self.accent())).right_aligned(), area);
        }
    }
}

/// `text` cut into lines of at most `width` characters, at spaces where it
/// can be.
fn wrap(text: &str, width: usize) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut out = Vec::new();
    let mut line = String::new();
    let mut len = 0;
    for word in text.split(' ') {
        let w = word.chars().count();
        if len > 0 && len + 1 + w > width {
            out.push(std::mem::take(&mut line));
            len = 0;
        }
        if len > 0 {
            line.push(' ');
            len += 1;
        }
        // a word longer than a line is cut where the line ends
        let mut rest: Vec<char> = word.chars().collect();
        while len + rest.len() > width && width > 0 {
            let take = width - len;
            line.extend(rest.drain(..take));
            out.push(std::mem::take(&mut line));
            len = 0;
        }
        len += rest.len();
        line.extend(rest);
    }
    out.push(line);
    out
}

/// A line cut at `width` characters, with `…` where it was cut.
fn truncate_line(line: Line<'static>, width: usize) -> Line<'static> {
    let mut left = width.saturating_sub(1);
    let mut spans = Vec::new();
    for span in line.spans {
        if left == 0 {
            break;
        }
        let n = span.content.chars().count();
        if n <= left {
            left -= n;
            spans.push(span);
        } else {
            let cut: String = span.content.chars().take(left).collect();
            spans.push(Span::styled(cut, span.style));
            left = 0;
        }
    }
    spans.push(Span::raw("…"));
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    use std::path::Path;

    const BOOK: &str = "# Collatz\n\nHow many steps it takes:\n\n```idyll\nsteps : Int -> Int\nsteps n = n\n```\n\n27 is the slow one.\n\n```idyll eval id=slow\nsteps 27\n```\n\n```idyll skip\nnot yet\n```\n";

    fn view() -> View {
        View::new(Notebook::new(Path::new("Collatz.lidl"), BOOK.to_string()), None).plain()
    }

    fn screen(v: &mut View, w: u16, h: u16) -> Vec<String> {
        let mut t = Terminal::new(TestBackend::new(w, h)).expect("a test terminal");
        t.draw(|f| v.draw(f)).expect("drawn");
        let buf = t.backend().buffer().clone();
        (0..h).map(|y| (0..w).map(|x| buf.cell((x, y)).map_or(" ", |c| c.symbol())).collect::<String>().trim_end().to_string()).collect()
    }

    fn key(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    #[test]
    fn each_cell_is_drawn_in_a_box_of_its_own_apart_from_the_prose() {
        let mut v = view();
        let s = screen(&mut v, 50, 30);
        let at = |needle: &str| s.iter().position(|l| l.contains(needle)).unwrap_or_else(|| panic!("no {needle:?} in\n{}", s.join("\n")));
        // the prose is not boxed
        assert!(s[at("How many steps")].starts_with(" How many steps"));
        // the code cell is, between a top and a bottom border
        let code = at("steps n = n");
        assert!(s[code].starts_with("│ steps n = n"), "{}", s[code]);
        assert!(s[code - 2].starts_with("╭ idyll "), "{}", s.join("\n"));
        assert!(s[code + 1].starts_with("╰"), "{}", s.join("\n"));
        // a run cell is titled with its id, and its output sits under a rule
        let run = at("steps 27");
        assert!(s[run - 1].contains("eval · slow"), "{}", s.join("\n"));
        assert!(s[run + 1].contains("output ──"), "{}", s.join("\n"));
        assert!(s[run + 2].contains("not run yet"), "{}", s.join("\n"));
        // a sketch's box is dashed
        let sketch = at("not yet");
        assert!(s[sketch - 1].contains("sketch"), "{}", s.join("\n"));
        assert!(!s[sketch - 1].starts_with('╭'));
    }

    #[test]
    fn keys_move_between_cells_and_space_r_runs_only_an_eval_cell() {
        let mut v = view();
        assert_eq!(v.selected_cell().unwrap_or(usize::MAX), 0);
        let step = v.key(key(' '));
        assert!(step.requests.is_empty());
        let step = v.key(key('r'));
        assert!(step.requests.is_empty(), "a code cell is not run");
        // the prose between is a stop of its own
        v.key(key('j'));
        assert_eq!(v.selected_cell(), None);
        v.key(key('j'));
        assert_eq!(v.selected_cell().unwrap_or(usize::MAX), 1);
        v.key(key(' '));
        let step = v.key(key('r'));
        match step.requests.as_slice() {
            [Request::Run { cells, .. }] => {
                assert_eq!(cells.len(), 1);
                assert_eq!(cells[0].text, "steps 27\n");
                assert!(cells[0].run);
            }
            _ => panic!("a run of the cell"),
        }
        for _ in 0..4 {
            v.key(key('j'));
        }
        assert_eq!(v.selected_cell().unwrap_or(usize::MAX), 2, "the last cell stays chosen");
        assert!(v.key(key('q')).quit);
    }

    #[test]
    fn an_output_is_written_into_the_file_and_shown_in_the_cells_box() {
        let dir = std::env::temp_dir().join(format!("idyll-notebook-view-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        let path = dir.join("Collatz.lidl");
        std::fs::write(&path, BOOK).expect("written");
        let mut v = View::new(Notebook::open(&path).expect("read"), None).plain();
        let Request::Load { generation, .. } = v.load() else { panic!("a load") };
        v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: Vec::new() });
        v.key(key('j'));
        v.key(key('j'));
        v.key(key(' '));
        let step = v.key(key('r'));
        let Some(Request::Run { cells, .. }) = step.requests.into_iter().next() else { panic!("a run") };
        v.reply(Reply::Running { generation, cell: 1 });
        assert!(screen(&mut v, 50, 30).iter().any(|l| l.contains("running…")));
        v.reply(Reply::Ran { generation, cell: 1, hash: cells[0].hash.clone(), said: "27 : Int".into() });
        v.reply(Reply::Done { generation });
        let on_disk = std::fs::read_to_string(&path).expect("read");
        assert!(on_disk.contains(&format!("```output {}\n27 : Int\n```", cells[0].hash)), "{on_disk}");
        let s = screen(&mut v, 50, 30);
        let out = s.iter().position(|l| l.contains("27 : Int")).expect("the output shown");
        assert!(s[out].starts_with("│ 27 : Int"), "inside the box: {}", s[out]);
        assert!(s[out - 1].contains("output ──"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_answer_about_text_since_replaced_is_dropped() {
        let mut v = view();
        let Request::Load { generation, .. } = v.load() else { panic!("a load") };
        let _ = v.reloaded();
        v.reply(Reply::Loaded { generation, problems: "old".into(), errors: 3, tokens: Vec::new(), goals: Vec::new() });
        assert!(v.busy(), "still waiting for the newer load");
    }

    #[test]
    fn the_prompt_takes_an_entry_and_keeps_its_history() {
        let mut v = view();
        v.key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(v.focus, Focus::Prompt);
        for c in "1 + 1".chars() {
            v.key(key(c));
        }
        let step = v.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(matches!(step.requests.as_slice(), [Request::Prompt { entry }] if entry == "1 + 1"));
        v.reply(Reply::Answered { entry: "1 + 1".into(), said: "2 : Int".into(), declares: false });
        let s = screen(&mut v, 50, 30);
        assert!(s.iter().any(|l| l.starts_with("─ > 1 + 1 ─")), "{}", s.join("\n"));
        assert!(s.iter().any(|l| l == " 2 : Int"));
        v.key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        let step = v.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(matches!(step.requests.as_slice(), [Request::Prompt { entry }] if entry == "1 + 1"));
        v.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(v.focus, Focus::Cells);
    }

    fn press(v: &mut View, keys: &str) {
        for c in keys.chars() {
            let code = match c {
                '⎋' => KeyCode::Esc,
                '⏎' => KeyCode::Enter,
                c => KeyCode::Char(c),
            };
            v.key(KeyEvent::new(code, KeyModifiers::NONE));
        }
    }

    #[test]
    fn a_cell_is_edited_in_place_and_saved_a_moment_after() {
        let dir = std::env::temp_dir().join(format!("idyll-notebook-edit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        let path = dir.join("Collatz.lidl");
        std::fs::write(&path, BOOK).expect("written");
        let mut v = View::new(Notebook::open(&path).expect("read"), None).plain();
        let _ = v.load();
        // the first cell: to its end, and a line more
        press(&mut v, "a⏎steps2 = steps 2");
        assert_eq!(v.focus, Focus::Edit);
        let s = screen(&mut v, 60, 30);
        assert!(s.iter().any(|l| l.starts_with("╭ idyll · insert ")), "{}", s.join("\n"));
        assert_eq!(v.notebook.cell_text(0), "steps : Int -> Int\nsteps n = n\nsteps2 = steps 2\n");
        assert!(v.unsaved());
        assert!(v.tick(Instant::now()).is_none(), "not yet");
        let load = v.tick(Instant::now() + SETTLE);
        assert!(matches!(load, Some(Request::Load { .. })), "saved, and read again");
        assert!(std::fs::read_to_string(&path).expect("read").contains("steps2 = steps 2\n```"));
        press(&mut v, "⎋⎋");
        assert_eq!(v.focus, Focus::Cells);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prose_is_chosen_and_edited_as_a_cell_is() {
        let mut v = view();
        press(&mut v, "k");
        assert_eq!(v.selected_cell(), None);
        let s = screen(&mut v, 50, 30);
        assert!(s.iter().any(|l| l.starts_with("▎Collatz")), "a bar beside it: {}", s.join("\n"));
        // emptied, it is still there to type in
        press(&mut v, "⏎%d");
        assert_eq!(v.focus, Focus::Edit);
        press(&mut v, "uggxc# Steps⎋");
        let s = screen(&mut v, 50, 30);
        assert!(s.iter().any(|l| l.starts_with("╭ text · normal")), "{}", s.join("\n"));
        // (`x` takes the line break too, as Helix's does)
        assert!(v.notebook.text.starts_with("# Steps\nHow many steps it takes:\n\n```idyll"), "{}", v.notebook.text);
        press(&mut v, "⎋");
        assert_eq!(v.focus, Focus::Cells);
        // new prose after the first cell, its placeholder selected
        press(&mut v, "j ctcA new paragraph.⎋⎋");
        assert!(v.notebook.text.contains("steps n = n\n```\n\nA new paragraph.\n\n27 is"), "{}", v.notebook.text);
    }

    #[test]
    fn space_c_e_adds_an_eval_cell_after_the_chosen_one() {
        let mut v = view();
        press(&mut v, " ce1 + 1⎋⎋");
        assert_eq!(v.notebook.cells().len(), 4);
        assert_eq!(v.selected_cell().unwrap_or(usize::MAX), 1);
        assert_eq!(v.notebook.cells()[1].kind, Kind::Run);
        assert_eq!(v.notebook.cell_text(1), "1 + 1\n");
        assert_eq!(v.notebook.cell_text(2), "steps 27\n", "the cells after it move down one");
    }

    #[test]
    fn the_last_entry_at_the_prompt_is_kept_as_a_cell() {
        let mut v = view();
        v.reply(Reply::Answered { entry: "double x = x * 2".into(), said: "double : Int -> Int".into(), declares: true });
        press(&mut v, " ck");
        assert_eq!(v.notebook.cells()[1].kind, Kind::Code);
        assert_eq!(v.notebook.cell_text(1), "double x = x * 2\n");
        assert_eq!(v.focus, Focus::Cells);
    }

    #[test]
    fn a_long_line_of_prose_is_wrapped_at_spaces() {
        assert_eq!(wrap("one two three four", 9), ["one two", "three", "four"]);
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
    }

    #[test]
    fn tactic_mode_shows_the_goal_and_sends_each_step_to_be_tried() {
        let mut v = view();
        let generation = match v.load() {
            Request::Load { generation, .. } => generation,
            _ => panic!("a load"),
        };
        let goal = Goal { name: "p".into(), ty: "Eq Nat (S n) (S n)".into(), context: vec![("n".into(), "Nat".into())], span: (0, 0) };
        v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: vec![goal] });
        v.key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        for c in ":tactic ?p".chars() {
            v.key(key(c));
        }
        v.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let s = screen(&mut v, 60, 30);
        assert!(s.iter().any(|l| l.starts_with("─ tactic mode · ?p ─")), "{}", s.join("\n"));
        assert!(s.iter().any(|l| l == " n : Nat"), "{}", s.join("\n"));
        assert!(s.iter().any(|l| l == " ?p : Eq Nat (S n) (S n)"), "{}", s.join("\n"));
        for c in "exact Refl".chars() {
            v.key(key(c));
        }
        let step = v.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(matches!(step.requests.as_slice(), [Request::Try { plan: tactic::Plan::Try { attempts, .. }, .. }] if attempts == &["(Refl)".to_string()]));
        // the checker did not take it
        v.reply(Reply::Tried { generation, chosen: None, why: "a mismatch".into() });
        let s = screen(&mut v, 60, 30);
        assert!(s.iter().any(|l| l.contains("`exact Refl` is not taken: a mismatch")), "{}", s.join("\n"));
        // an unknown tactic is said so, and nothing is sent
        for c in "frobnicate".chars() {
            v.key(key(c));
        }
        let step = v.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(step.requests.is_empty());
        for c in ":abandon".chars() {
            v.key(key(c));
        }
        v.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let s = screen(&mut v, 60, 30);
        assert!(!s.iter().any(|l| l.contains("tactic mode")), "{}", s.join("\n"));
    }

    #[test]
    fn space_opens_a_menu_of_what_each_next_key_does() {
        let mut v = view();
        v.key(key(' '));
        let s = screen(&mut v, 60, 30);
        assert!(s.iter().any(|l| l.contains("╭ Space ")), "{}", s.join("\n"));
        assert!(s.iter().any(|l| l.contains("│ r    run this cell")), "{}", s.join("\n"));
        v.key(key('g'));
        let s = screen(&mut v, 60, 30);
        assert!(s.iter().any(|l| l.contains("╭ Space g · goals ")), "{}", s.join("\n"));
        v.key(key('g'));
        let s = screen(&mut v, 60, 30);
        assert!(!s.iter().any(|l| l.contains("╭ Space")), "the menu goes once a key is chosen: {}", s.join("\n"));
        assert!(s.iter().any(|l| l.starts_with("─ goals: 0 ")), "{}", s.join("\n"));
    }

    /// A folder of notebooks and a file that is not one, and the view of
    /// the first notebook in it.
    fn project_view(tag: &str) -> (PathBuf, View) {
        let dir = std::env::temp_dir().join(format!("idyll-notebook-project-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("more")).expect("a scratch directory");
        std::fs::write(dir.join("Collatz.lidl"), BOOK).expect("written");
        std::fs::write(dir.join("Primes.lidl"), "# Primes\n").expect("written");
        std::fs::write(dir.join("Notes.txt"), "notes\n").expect("written");
        std::fs::write(dir.join("more/Deep.lidl"), "# Deep\n").expect("written");
        let v = View::new(Notebook::open(&dir.join("Collatz.lidl")).expect("read"), None).plain();
        (dir, v)
    }

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    #[test]
    fn space_e_shows_the_file_tree_beside_the_notebook_and_ctrl_w_moves_between_them() {
        let (dir, mut v) = project_view("tree");
        let s = screen(&mut v, 80, 30);
        assert!(!s.iter().any(|l| l.contains("Primes.lidl")), "no tree yet: {}", s.join("\n"));
        press(&mut v, " e");
        assert!(v.tree_shown());
        assert_eq!(v.focus, Focus::Tree);
        let s = screen(&mut v, 80, 30);
        let all = s.join("\n");
        // folders first, the notebook open chosen, and the notebook beside
        let row = |name: &str| s.iter().position(|l| l.contains(name)).unwrap_or_else(|| panic!("no {name:?} in\n{all}"));
        assert!(row("▸ more/") < row("│›  Collatz.lidl"), "{all}");
        assert!(row("│›  Collatz.lidl") < row("│   Notes.txt"), "{all}");
        assert!(s.iter().any(|l| l.contains("Notes.txt")), "{all}");
        assert!(s.iter().any(|l| l.contains("│ steps n = n")), "the notebook beside the tree: {all}");
        assert!(s.last().is_some_and(|l| l.contains("TREE")), "{all}");
        // Ctrl-w l, the notebook, and its keys again; Ctrl-w h, the tree
        v.key(ctrl('w'));
        v.key(key('l'));
        assert_eq!(v.focus, Focus::Cells);
        v.key(key('j'));
        assert_eq!(v.selected_cell(), None, "j moves in the notebook");
        v.key(ctrl('w'));
        v.key(key('h'));
        assert_eq!(v.focus, Focus::Tree);
        v.key(ctrl('w'));
        v.key(ctrl('w'));
        assert_eq!(v.focus, Focus::Cells, "Ctrl-w twice, the other one");
        // Space e again hides it
        press(&mut v, " e");
        assert!(!v.tree_shown());
        assert!(!screen(&mut v, 80, 30).iter().any(|l| l.contains("Primes.lidl")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_notebook_chosen_in_the_tree_opens_and_another_file_is_said_not_to() {
        let (dir, mut v) = project_view("open");
        press(&mut v, " e");
        // more/, then into it: Deep.lidl
        press(&mut v, "gll");
        let step = v.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(step.open.map(|p| p.canonicalize().expect("there")), Some(dir.join("more/Deep.lidl").canonicalize().expect("there")));
        // Notes.txt is last but one
        press(&mut v, "Gk");
        let step = v.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(step.open.is_none());
        let s = screen(&mut v, 100, 30);
        assert!(s.last().is_some_and(|l| l.contains("Notes.txt: only notebooks (.lidl) open here for now")), "{}", s.join("\n"));
        let step = v.key(key('o'));
        assert_eq!(step.edit_file.map(|p| p.canonicalize().expect("there")), Some(dir.join("Notes.txt").canonicalize().expect("there")));
        // the notebook open is not opened again
        press(&mut v, "k");
        let step = v.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(step.open.is_none(), "{:?}", v.tree.as_ref().and_then(|t| t.selected()));
        assert_eq!(v.focus, Focus::Cells);
        // Esc, from the tree, is back to the notebook too
        v.key(ctrl('w'));
        v.key(key('h'));
        v.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(v.focus, Focus::Cells);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn space_f_floats_a_picker_over_the_notebook_that_opens_what_is_typed() {
        let (dir, mut v) = project_view("picker");
        press(&mut v, " ");
        let s = screen(&mut v, 60, 30);
        assert!(s.iter().any(|l| l.contains("│ f    open a file…")), "{}", s.join("\n"));
        assert!(s.iter().any(|l| l.contains("│ e    the file tree")), "{}", s.join("\n"));
        press(&mut v, "f");
        let s = screen(&mut v, 60, 30);
        assert!(s.iter().any(|l| l.contains("Open a file · 4 of 4")), "{}", s.join("\n"));
        assert!(s.last().is_some_and(|l| l.contains("FILES")), "{}", s.join("\n"));
        // keys go to the picker while it is open: q is typed, not quit
        press(&mut v, "deep");
        let s = screen(&mut v, 60, 30);
        assert!(s.iter().any(|l| l.contains("Open a file · 1 of 4")), "{}", s.join("\n"));
        assert!(s.iter().any(|l| l.contains("› more/Deep.lidl")), "{}", s.join("\n"));
        let step = v.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(step.open.map(|p| p.canonicalize().expect("there")), Some(dir.join("more/Deep.lidl").canonicalize().expect("there")));
        assert!(!screen(&mut v, 60, 30).iter().any(|l| l.contains("Open a file")), "closed once chosen");
        // Esc closes it, and q is the picker's while it is open
        press(&mut v, " fq");
        assert!(!v.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)).quit);
        assert!(!screen(&mut v, 60, 30).iter().any(|l| l.contains("Open a file")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_tree_goes_on_to_the_next_notebook_as_it_was() {
        let (dir, mut v) = project_view("hand-on");
        press(&mut v, " e");
        let (tree, shown) = v.take_tree().expect("a tree");
        assert!(shown);
        assert_eq!(v.focus, Focus::Cells);
        let next = View::new(Notebook::open(&dir.join("Primes.lidl")).expect("read"), None).plain().with_tree(tree, shown);
        assert!(next.tree_shown());
        let chosen = next.tree.as_ref().and_then(|t| t.selected()).map(|r| r.path.clone());
        assert_eq!(chosen, Some(dir.join("Primes.lidl").canonicalize().expect("there")), "the notebook open is chosen in it");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn press_key(v: &mut View, code: KeyCode) -> Step {
        v.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    /// What the finder searches after `code`, as the worker makes it.
    fn catalog_of(code: &str) -> Box<Catalog> {
        let opts = idyllic::pipeline::Options { debug: false, style: idyllic_diagnostics::OutputStyle::PLAIN, live: false };
        let checked = idyllic::pipeline::check(code, &opts);
        let decls = crate::find::Decl::all(&checked.declarations, &|ty| crate::find::bare(code, ty));
        Box::new(Catalog::new(crate::find::Index::new(decls), code.to_string(), Some(opts)))
    }

    #[test]
    fn space_capital_f_floats_the_finder_and_a_name_chosen_goes_on_the_prompt() {
        let mut v = view();
        let _ = v.load();
        press(&mut v, " ");
        let s = screen(&mut v, 60, 30);
        assert!(s.iter().any(|l| l.contains("│ F    find a declaration…")), "{}", s.join("\n"));
        assert!(s.iter().any(|l| l.contains("│ i    this cell at each stage")), "{}", s.join("\n"));
        // what it searches is asked of the worker, and a moment shown
        let step = v.key(key('F'));
        let stamp = match step.requests.as_slice() {
            [Request::Catalog { stamp }] => *stamp,
            _ => panic!("the catalog asked for"),
        };
        let s = screen(&mut v, 100, 30);
        assert!(s.iter().any(|l| l.contains("a moment")), "{}", s.join("\n"));
        assert!(s.last().is_some_and(|l| l.contains("FIND")), "{}", s.join("\n"));
        // keys typed while it waits are the finder's, once it opens
        press(&mut v, "ste");
        assert_eq!(v.focus, Focus::Cells);
        assert!(screen(&mut v, 100, 30).iter().any(|l| l.contains("and then ste")));
        v.reply(Reply::Catalog { stamp, catalog: catalog_of("steps : Int -> Int\nsteps n = n\n") });
        let s = screen(&mut v, 100, 30);
        assert!(s.iter().any(|l| l.contains("Find a declaration")), "{}", s.join("\n"));
        assert!(s.iter().any(|l| l.contains("│❯ ste ")), "{}", s.join("\n"));
        press(&mut v, "ps");
        let s = screen(&mut v, 100, 30);
        assert!(s.iter().any(|l| l.contains("fun    steps")), "{}", s.join("\n"));
        press_key(&mut v, KeyCode::Enter);
        assert_eq!(v.focus, Focus::Prompt, "the prompt has the keys");
        assert_eq!(v.prompt.text(), "steps");
        assert!(!screen(&mut v, 100, 30).iter().any(|l| l.contains("Find a declaration")), "closed once chosen");
        // again, from the prompt, with Ctrl-f: nothing has changed, so
        // nothing is asked, and the name goes in at the cursor
        press(&mut v, " 2");
        let step = v.key(ctrl('f'));
        assert!(step.requests.is_empty(), "the catalog is up to date");
        press(&mut v, "steps");
        press_key(&mut v, KeyCode::Enter);
        assert_eq!(v.prompt.text(), "steps 2steps");
        // Esc closes it, choosing nothing; after a load it is asked again
        press_key(&mut v, KeyCode::Esc);
        let _ = v.load();
        let step = v.key(key('F'));
        assert!(step.requests.is_empty(), "F at the cells is no key of its own");
        let step = v.key(ctrl('f'));
        assert!(matches!(step.requests.as_slice(), [Request::Catalog { stamp: s }] if *s > stamp));
        press_key(&mut v, KeyCode::Esc);
        assert!(v.finder.is_none());
    }

    #[test]
    fn keys_typed_before_the_finder_opens_are_taken_when_it_does() {
        let mut v = view();
        let step = v.key(ctrl('f'));
        let stamp = match step.requests.as_slice() {
            [Request::Catalog { stamp }] => *stamp,
            _ => panic!("the catalog asked for"),
        };
        // a name, chosen, then more of the line, entered
        press(&mut v, "steps");
        press_key(&mut v, KeyCode::Enter);
        press(&mut v, " 2");
        press_key(&mut v, KeyCode::Enter);
        let sent = v.reply(Reply::Catalog { stamp, catalog: catalog_of("steps : Int -> Int\nsteps n = n\n") });
        assert!(matches!(sent.as_slice(), [Request::Prompt { entry }] if entry == "steps 2"), "{} sent", sent.len());
        assert_eq!(v.focus, Focus::Prompt);
        assert!(v.finder.is_none());
    }

    #[test]
    fn a_name_that_needs_a_use_has_it_entered_before_the_line() {
        let mut v = view();
        v.chose(Choice { text: "len".into(), needs: Some("use Std.Collections.Vector (len)".into()) });
        assert_eq!(v.focus, Focus::Prompt);
        let step = press_key(&mut v, KeyCode::Enter);
        let entries: Vec<&str> = step.requests.iter().filter_map(|r| if let Request::Prompt { entry } = r { Some(entry.as_str()) } else { None }).collect();
        assert_eq!(entries, ["use Std.Collections.Vector (len)", "len"]);
        assert!(v.needs.is_empty());
    }

    fn tabs() -> Vec<crate::viewer::Tab> {
        let tab = |name: &str| crate::viewer::Tab { name: name.into(), about: format!("what {name} is"), text: format!("{name} of the cell\n") };
        vec![tab("tokens"), tab("core"), tab("cut")]
    }

    #[test]
    fn space_i_shows_the_cell_at_each_stage_in_a_pane_beside_the_notebook() {
        let mut v = view();
        // the eval cell: after the module's code
        press(&mut v, "jj");
        match v.key(key(' ')).requests.as_slice() {
            [] => {}
            _ => panic!("Space alone asks nothing"),
        }
        let step = v.key(key('i'));
        match step.requests.as_slice() {
            [Request::Ir { earlier: Some(earlier), code: Some(code), wanted, .. }] => {
                assert_eq!(earlier, "steps : Int -> Int\nsteps n = n\n");
                assert_eq!(code, "steps 27\n");
                assert!(wanted.is_empty());
            }
            _ => panic!("the cell's stages asked for"),
        }
        assert_eq!(v.focus, Focus::Side);
        let s = screen(&mut v, 120, 30);
        let all = s.join("\n");
        assert!(s.iter().any(|l| l.contains("│ steps n = n") && l.ends_with("│")), "the pane beside the notebook: {all}");
        assert!(s.iter().any(|l| l.contains("╭ :ir steps 27 ")), "{all}");
        assert!(s.iter().any(|l| l.contains("a moment")), "{all}");
        v.reply(Reply::Ir { ask: v.asked, title: "steps 27".into(), tabs: tabs(), errors: None });
        let s = screen(&mut v, 120, 30);
        let all = s.join("\n");
        assert!(s.iter().any(|l| l.contains("│ steps n = n")), "{all}");
        assert!(s.iter().any(|l| l.contains("│tokens of the cell")), "{all}");
        assert!(s.last().is_some_and(|l| l.contains("IR")), "{all}");
        // its keys are the viewer's: the next stage
        press_key(&mut v, KeyCode::Right);
        assert!(screen(&mut v, 120, 30).iter().any(|l| l.contains("core of the cell")));
        // Ctrl-w h, the notebook, its keys again; Ctrl-w l, the pane
        v.key(ctrl('w'));
        v.key(key('h'));
        assert_eq!(v.focus, Focus::Cells);
        v.key(key('k'));
        assert_eq!(v.selected_cell(), None, "k moves in the notebook");
        let s = screen(&mut v, 120, 30);
        assert!(s.iter().any(|l| l.contains("core of the cell")), "the pane stays beside it: {}", s.join("\n"));
        v.key(ctrl('w'));
        v.key(key('l'));
        assert_eq!(v.focus, Focus::Side);
        v.key(ctrl('w'));
        v.key(ctrl('w'));
        assert_eq!(v.focus, Focus::Cells, "the next, round to the left: no tree, so the notebook");
        v.key(ctrl('w'));
        v.key(key('w'));
        assert_eq!(v.focus, Focus::Side);
        // q closes it, and the keys go back where they were
        v.key(key('q'));
        assert_eq!(v.focus, Focus::Cells);
        assert!(!screen(&mut v, 120, 30).iter().any(|l| l.contains(":ir")));
        // prose chosen: nothing to show
        let step = press_key(&mut v, KeyCode::Char(' '));
        assert!(step.requests.is_empty());
        assert!(v.key(key('i')).requests.is_empty());
        assert!(v.message.contains("choose a cell"), "{}", v.message);
    }

    #[test]
    fn on_a_narrow_screen_the_side_pane_floats_over_the_notebook_while_it_has_the_keys() {
        let mut v = view();
        let _ = v.key(key(' '));
        let _ = v.key(key('i'));
        v.reply(Reply::Ir { ask: v.asked, title: "steps : Int -> Int".into(), tabs: tabs(), errors: Some("an error, said".into()) });
        let s = screen(&mut v, 80, 30);
        let all = s.join("\n");
        assert!(s.iter().any(|l| l.contains("tokens of the cell")), "{all}");
        assert!(!s.iter().any(|l| l.contains("│ steps n = n")), "over the notebook: {all}");
        // what is wrong with the code is said above the prompt
        assert!(s.iter().any(|l| l.contains("what is wrong with it")), "{all}");
        v.key(ctrl('w'));
        v.key(key('h'));
        let s = screen(&mut v, 80, 30);
        assert!(!s.iter().any(|l| l.contains("tokens of the cell")), "behind the notebook: {}", s.join("\n"));
        v.key(ctrl('w'));
        v.key(key('l'));
        press_key(&mut v, KeyCode::Esc);
        assert!(v.side.is_none());
        assert_eq!(v.focus, Focus::Cells);
    }

    #[test]
    fn ir_at_the_prompt_shows_code_the_last_entry_or_the_chosen_cell() {
        let mut v = view();
        let enter = |v: &mut View, line: &str| {
            v.key(key(':'));
            for c in line.chars().skip(1) {
                v.key(key(c));
            }
            press_key(v, KeyCode::Enter)
        };
        let step = enter(&mut v, ":ir core,cut steps 3");
        match step.requests.as_slice() {
            [Request::Ir { earlier: None, code: Some(code), wanted, .. }] => {
                assert_eq!(code, "steps 3");
                assert_eq!(wanted, &["core", "cut"]);
            }
            _ => panic!("the stages of the code"),
        }
        // the pane had the keys; Esc gives them back to the prompt
        assert_eq!(v.focus, Focus::Side);
        press_key(&mut v, KeyCode::Esc);
        assert_eq!(v.focus, Focus::Prompt);
        press_key(&mut v, KeyCode::Esc);
        // nothing entered yet: the chosen cell
        let step = enter(&mut v, ":ir");
        assert!(matches!(step.requests.as_slice(), [Request::Ir { earlier: Some(_), code: Some(c), .. }] if c.starts_with("steps : Int")));
        // nothing to show: said above the prompt, and the pane closed
        v.reply(Reply::Ir { ask: v.asked, title: String::new(), tabs: Vec::new(), errors: Some("nothing here".into()) });
        assert!(v.side.is_none());
        assert_eq!(v.focus, Focus::Prompt);
        assert!(v.below(60).iter().any(|l| l.to_string().contains("nothing here")));
        // once something is entered, :ir alone is the last entry
        press_key(&mut v, KeyCode::Tab);
        press(&mut v, "steps 6");
        let step = press_key(&mut v, KeyCode::Enter);
        assert!(matches!(step.requests.as_slice(), [Request::Prompt { .. }]));
        press_key(&mut v, KeyCode::Esc);
        let step = enter(&mut v, ":ir");
        assert!(matches!(step.requests.as_slice(), [Request::Ir { earlier: None, code: None, .. }]));
        let s = screen(&mut v, 120, 30);
        assert!(s.iter().any(|l| l.contains(":ir the last entry")), "{}", s.join("\n"));
        // (an answer to an :ir asked before is not this one's)
        v.reply(Reply::Ir { ask: v.asked - 1, title: "older".into(), tabs: tabs(), errors: None });
        assert!(matches!(v.side, Some(Side::Waiting(..))));
        v.reply(Reply::Ir { ask: v.asked, title: "steps 6".into(), tabs: tabs(), errors: None });
        let s = screen(&mut v, 120, 30);
        assert!(s.iter().any(|l| l.contains(":ir steps 6")), "{}", s.join("\n"));
    }
}
