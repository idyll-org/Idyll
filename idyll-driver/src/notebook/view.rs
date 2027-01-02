//! What the notebook's screen holds, and how keys change it: the cells and
//! the prose between them, the one cursor (always in the editor of the
//! piece it is in, and going on into the next piece when `j` or `k` goes
//! past its edge), how far down it is scrolled, and the prompt at the
//! bottom. Like the finder's [`crate::finder::Picker`] it takes keys and
//! draws frames and knows nothing of a terminal, so it is tested with
//! ratatui's `TestBackend`.
//!
//! Each cell is drawn in a box of its own, set apart from the prose that
//! describes it: a code cell's box is titled `idyll`, a run cell's `eval`,
//! with its output under a rule in the same box, and a sketch's is dashed.
//! The box of the cell the cursor is in is bright. Prose is never boxed:
//! it is drawn styled (a heading's `#`s left out, code between backticks
//! coloured), but for the line the cursor is on, shown as written. The
//! editor's mode is on the hints line, and in the cursor's shape.
//!
//! Tactic mode ([`super::tactic`]) works on the notebook itself: each step
//! is written into the file in the goal's place, and the goal worked on is
//! shown above the prompt.
//!
//! What the checker says of the code is shown in the cells it is about:
//! each place underlined, and each message under the cell's code, as a
//! run's output is. Hover (`K`) and go to definition (`g d`) ask the
//! language server's own functions ([`crate::lsp::features`]), on the
//! worker, and the goals pane (`Space g g`) lists the goals in the side
//! pane.
//!
//! The file tree ([`super::tree`]) is on the left when it is shown, and the
//! file picker floats over the notebook while it is open, as the finder
//! ([`crate::finder`], `Space F`) does. The side pane on the right holds
//! the IR viewer ([`crate::viewer`], `Space i` and `:ir`), or floats over
//! the notebook when the screen has no room for it beside.

use super::doc::{self, Notebook, Piece};
use super::editor::{CellEditor, Edit, Keys, Mode};
use super::learn::{self, Answer, Which};
use super::paint::{self, coloured};
use super::prompt::{Prompt, Said};
use super::source::{Source, SourceKey};
use super::tactic;
use super::tour;
use super::library::{deletable, file_name, Bin};
use super::tree::{Picked, Picker, Tree, TreeStep};
use super::worker::{Goal, Level, Offer, Place, Problem, Reply, Request, RunCell, Token, Verdict};
use crate::finder::{self, Catalog, Choice, Held};
use crate::tour::{Section, STEPS};
use crate::viewer::Viewer;
use idyllic::literate::Kind;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Padding, Paragraph, Widget};
use ratatui::Frame;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long after a change the notebook is saved, and read again.
const SETTLE: Duration = Duration::from_millis(500);

/// How long the answer box's text has to stay as it is before the box
/// shows what was said of it (red or green) and a right answer keeps the
/// lesson done: so that an answer met on the way to another (`y` on the
/// way to `yes`, `Type` on the way to `Type 1`) does not flash.
const BOX_SETTLE: Duration = Duration::from_millis(350);

/// How wide the screen has to be for the side pane to go beside the
/// notebook, rather than float over it.
const SIDE_ROOM: u16 = 100;

/// The last generation any notebook's load has had. Every notebook opened
/// talks to the same worker, so its loads take their generations from
/// here, and an answer about the notebook left (a check of the last
/// lesson's exercise, say) is never taken for one about the notebook open.
static GENERATIONS: AtomicU64 = AtomicU64::new(0);

/// Where keys go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    /// in the notebook, where its one cursor is: in the editor of the
    /// piece it is in
    Edit,
    Prompt,
    /// in a lesson's answer box
    Answer,
    /// in the file tree
    Tree,
    /// in the side pane
    Side,
}

/// Where the cursor goes in a piece it is put in: on its first line or its
/// last, at a column (or the line's end, if it is shorter), or at a byte of
/// the file (or as near it as the piece goes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    First(usize),
    Last(usize),
    Byte(usize),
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
    /// a course's contents, in place of this notebook
    pub contents: Option<Which>,
    /// a file to hand to `$EDITOR` as it is (`o` in the file tree)
    pub edit_file: Option<PathBuf>,
    /// a step of the tour to open, in its section's notebook (`:tour`, or
    /// `Space T n` past a section's last step)
    pub tour: Option<usize>,
    /// the notebook was deleted, and where it went, to say on the start
    /// screen, which takes its place
    pub deleted: Option<String>,
    /// another notebook open to go to, or this one to close (`g n`, `g p`,
    /// `:bc`)
    pub buffer: Option<BufferMove>,
}

/// Where to go among the notebooks open (see [`super::buffers`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferMove {
    /// `g n`, `:bn`
    Next,
    /// `g p`, `:bp`
    Previous,
    /// `:bc`
    Close,
}

pub struct View {
    pub notebook: Notebook,
    /// the package the notebook is in, if any
    package: Option<PathBuf>,
    /// the piece the cursor is in (a stretch of prose, or a cell), by its
    /// index in [`View::pieces`]
    selected: usize,
    /// whether the editor is on prose, rather than a cell
    prose_edit: bool,
    /// where in the text the prose being edited is, as the editor has it
    prose_range: std::ops::Range<usize>,
    /// how many cells are before the prose being edited, and how far into
    /// the stretch after the last of them it starts: where it is, found
    /// again after the text changes other than by the editor
    prose_after: usize,
    prose_lead: usize,
    /// where the cursor was in the file after the last key or move: where
    /// it goes back to, as near as it can, when the text changes under it
    /// and its piece is gone
    was_at: usize,
    /// the first row of the notebook on screen
    scroll: usize,
    /// whether the chosen cell is to be kept on screen at the next frame
    follow: bool,
    /// how many rows the last frame had for the notebook, and how many
    /// columns
    height: usize,
    width: usize,
    /// the row each piece started on in the last frame, and how many rows
    /// there were in all
    rows: Vec<usize>,
    pub focus: Focus,
    /// Space was pressed (and then perhaps `c`), and the next key says
    /// what to do
    space: Option<char>,
    /// the editor of the piece the cursor is in: there is always one, but
    /// for a moment while it moves to another piece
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
    /// the lesson this notebook is, and its course, if it is one
    lesson: Option<(Which, usize)>,
    /// the problem whose worked solution this notebook is, if it is one
    walkthrough_of: Option<(Which, usize)>,
    /// where a course's notebooks are (see [`learn::FolderOf`])
    course_folder: learn::FolderOf,
    /// how many of its hints have been shown
    hints_shown: usize,
    /// where the lessons done are kept (see [`learn::mark_done_in`])
    progress: Option<PathBuf>,
    /// the lesson's answer box (in a lesson that asks for a prediction):
    /// what is typed in it
    answer_box: Prompt,
    /// what was last said of the box, with the text it was said of (in a
    /// lesson with an exercise, of the exercise, with no text): the box
    /// shows it only while its text is still that
    box_said: Option<(String, Verdict)>,
    /// the text a live check is out for: one at a time, so that a check
    /// never piles up behind keys typed faster than the checker answers (in
    /// a lesson with an exercise, the empty text, while the exercise's check
    /// is out)
    box_asked: Option<String>,
    /// when the box's text last changed, until it has stayed as it is for
    /// [`BOX_SETTLE`] or the box is left: till then the box shows no colour,
    /// and a right answer does not keep the lesson done yet
    box_typed: Option<Instant>,
    /// whether what the box last said right has kept the lesson done
    box_kept: bool,
    /// the section of the tour this notebook is, if it is one: its answer
    /// box is the try box
    tour: Option<Section>,
    /// the step `Space T t` last offered an example of, and how many
    tried: (Option<usize>, usize),
    /// what the worker last said of the try box's text as it was typed (its
    /// type, or nothing when it does not check), with the text it was said
    /// of
    try_type: Option<(String, Option<String>)>,
    /// the tokens the worker last sent of the try box's text, with the text
    /// they are of: all of them coloured while it is still the box's text,
    /// and as it is typed on, those in what it still begins with
    try_tokens: Option<(String, Vec<Token>)>,
    /// what was last run from the try box, whether it failed, and the first
    /// line of why; and how many runs from it are out (each answered in
    /// turn, so the box runs until the last is)
    try_ran: Option<(String, bool, String)>,
    try_running: usize,
    /// whether the cursor's line is to be scrolled to the top at the next
    /// frame (a step of the tour gone to)
    to_top: bool,
    /// the notebooks open (this one with them), in order, and which is
    /// this one: what `Space b` chooses from and the header counts
    buffers: (Vec<PathBuf>, usize),
    /// what `y` copied in another notebook, for this one's `p`, until the
    /// cursor is in a piece here
    carried: Option<String>,
    /// whose keys the editor has: `keys = "..."` in `config.toml`, vim's
    /// unless it says Helix's (the tests here are in Helix's keys, which
    /// they were written in, unless they say otherwise)
    keys: Keys,
    /// the cells `Space c d` took out, the last last: where each was, and
    /// its text, for `Space c u` to put back
    deleted_cells: Vec<(usize, String)>,
    /// `j` past the last line: scroll to the end of the notebook at the next
    /// frame
    scroll_to_end: bool,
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
    /// the notebook in the file tree asked about deleting, until the answer
    deleting: Option<PathBuf>,
    /// how a notebook is deleted
    bin: Bin,
    /// the file picker, while it is open
    picker: Option<Picker>,
    /// the tour's sections, while their pane is open
    sections: Option<tour::Sections>,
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
    /// what the checker said of each cell, as the last load said it, and
    /// whether the cells are still as they were then (their places are
    /// underlined only while they are)
    diagnostics: Vec<Diag>,
    fresh: bool,
    /// how many cells there were then, and how many errors are in no cell
    diag_cells: usize,
    elsewhere: usize,
    /// each cell's body, where it was in the file at the last load
    bodies: Vec<std::ops::Range<usize>>,
    /// the hover card, while it is up
    card: Option<Card>,
    /// how many times hover or go to definition has been asked for, and
    /// the definition waited for
    told: u64,
    defining: Option<u64>,
    /// where on the screen the card goes: the editor's cursor, or the
    /// chosen cell's first line, as the last frame drew it
    anchor: Option<(u16, u16)>,
    /// completion's offers, while a word is being written in a cell (shown
    /// while what is typed matches some), and what was asked and not
    /// answered yet
    completing: Option<Completing>,
    asking: Option<Asking>,
    /// the goal chosen in the goals pane
    goal_chosen: usize,
    /// proof search's picker, while it is open
    found: Option<Found>,
    /// a file to open beside this one, found by go to definition, and the
    /// line to go to in it (a notebook opens at its start)
    open: Option<(PathBuf, Option<usize>)>,
    /// the file open here to be read, when this is a source buffer rather
    /// than a notebook (its notebook then stands in, empty, and is never
    /// saved)
    source: Option<Source>,
    plain: bool,
}

/// What the checker said of a place in a cell.
#[derive(Clone, Debug)]
struct Diag {
    cell: usize,
    /// the bytes of the cell's text it is about
    span: (usize, usize),
    level: Level,
    message: String,
    detail: Vec<String>,
    /// where it is in the file, one-based
    line: usize,
    col: usize,
}

/// The hover card.
enum Card {
    /// asked for, and not answered yet: which asking it is
    Waiting(u64),
    /// what it says
    Shown(Vec<Line<'static>>),
}

/// What completion offered for the word being written from the byte
/// `start`, and which of those that match what is typed is chosen.
struct Completing {
    start: usize,
    offers: Vec<Offer>,
    chosen: usize,
    /// asked for by a key, not by typing: `Enter` takes an offer, and `Esc`
    /// only puts them away
    by_key: bool,
    /// an offer chosen by a key (`Ctrl-n`, an arrow): `Enter` takes it
    moved: bool,
    /// asked for with nothing of the word written (after `|>`, or by a
    /// key): shown with nothing typed
    empty_ok: bool,
}

/// Each completion asked for, in every notebook open: an answer is told
/// from any other notebook's by it.
static COMPLETION_ASKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A completion asked for and not answered yet.
struct Asking {
    ask: u64,
    /// where the word it is for starts
    start: usize,
    /// asked by a key (`Tab`, `Ctrl-n`), not by typing: an answer of
    /// nothing is said
    by_key: bool,
    /// asked with nothing of the word written
    empty: bool,
    /// asked for again while it was out (and whether by a key): what is
    /// typed is now another word
    again: Option<bool>,
}

/// Proof search's picker, floating over the notebook.
enum Found {
    /// searching for the goal named
    Searching(String),
    /// the terms the checker takes for the goal, and the one chosen
    Terms { goal: String, terms: Vec<String>, chosen: usize },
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
    /// the goals in the notebook, with their types and what is in scope
    Goals,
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
    /// The view of `notebook`, the cursor on the first line of its first
    /// piece (or in empty text, in an empty notebook).
    pub fn new(notebook: Notebook, package: Option<PathBuf>) -> View {
        let notebook_path = notebook.path.clone();
        let mut view = View {
            notebook,
            package,
            selected: 0,
            prose_edit: false,
            prose_range: 0..0,
            prose_after: 0,
            prose_lead: 0,
            was_at: 0,
            scroll: 0,
            follow: true,
            height: 20,
            width: 80,
            rows: Vec::new(),
            focus: Focus::Edit,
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
            walkthrough_of: learn::walkthrough_at(&notebook_path, learn::Course::folder),
            course_folder: learn::Course::folder,
            hints_shown: 0,
            progress: learn::lesson_at(&notebook_path).and_then(|(w, _)| w.course().progress_file()),
            answer_box: Prompt::default(),
            box_said: None,
            box_asked: None,
            box_typed: None,
            box_kept: false,
            tour: tour::section_at(&notebook_path),
            tried: (None, 0),
            try_type: None,
            try_tokens: None,
            try_ran: None,
            try_running: 0,
            to_top: false,
            buffers: (Vec::new(), 0),
            carried: None,
            keys: if cfg!(test) { Keys::Helix } else { Keys::from_config() },
            deleted_cells: Vec::new(),
            scroll_to_end: false,
            note: None,
            goals: Vec::new(),
            proof: None,
            tree: None,
            tree_shown: false,
            deleting: None,
            bin: Bin::default(),
            picker: None,
            sections: None,
            window: false,
            finder: None,
            catalog: None,
            known: 0,
            needs: Vec::new(),
            entered: false,
            side: None,
            side_from: Focus::Edit,
            asked: 0,
            diagnostics: Vec::new(),
            fresh: false,
            diag_cells: 0,
            elsewhere: 0,
            bodies: Vec::new(),
            card: None,
            told: 0,
            defining: None,
            anchor: None,
            completing: None,
            asking: None,
            goal_chosen: 0,
            found: None,
            open: None,
            source: None,
            plain: std::env::var_os("NO_COLOR").is_some(),
        };
        view.open_near(0, Mode::Normal);
        view
    }

    /// A source buffer: `source`, a file of code, open to be read beside
    /// the notebooks, in the package `package` (what its prompt sees).
    pub fn of_source(source: Source, package: Option<PathBuf>) -> View {
        let mut view = View::new(Notebook::stand_in(&source.path), package);
        view.source = Some(source.with_keys(view.keys));
        view
    }

    /// The file open here: the notebook's, or a source buffer's.
    pub fn path(&self) -> &Path {
        self.source.as_ref().map_or(&self.notebook.path, |s| &s.path)
    }

    /// Whether this is a source buffer, a file open to be read.
    pub fn is_source(&self) -> bool {
        self.source.is_some()
    }

    /// In a source buffer, the cursor on line `line` (one-based), marked.
    pub fn go_to_line(&mut self, line: usize) {
        if let Some(s) = self.source.as_mut() {
            s.go_to_line(line);
            self.focus = Focus::Edit;
        }
    }

    /// Read the file again if another editor changed it: whether it had.
    pub fn reload_file(&mut self) -> bool {
        match self.source.as_mut() {
            Some(s) => s.reload(),
            None => self.notebook.reload(),
        }
    }

    /// With `tree` as its file tree, shown or not, the notebook chosen in
    /// it: a notebook opened from another one keeps the tree as it was.
    pub fn with_tree(mut self, mut tree: Tree, shown: bool) -> Self {
        tree.reveal(self.path());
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
            self.focus = Focus::Edit;
        }
        self.tree.take().map(|t| (t, shown))
    }

    /// What `y` copied here, to go on to another notebook's `p`.
    pub fn take_register(&mut self) -> String {
        if let Some(s) = self.source.as_mut() {
            let here = s.take_register();
            return if here.is_empty() { self.carried.take().unwrap_or_default() } else { here };
        }
        let here = self.editor.as_mut().map(CellEditor::take_register).unwrap_or_default();
        if here.is_empty() { self.carried.take().unwrap_or_default() } else { here }
    }

    /// Whose keys the editor has.
    pub fn keys(&self) -> Keys {
        self.keys
    }

    /// Take `keys` as the editor's keys.
    pub fn set_keys(&mut self, keys: Keys) {
        self.keys = keys;
        if let Some(e) = self.editor.as_mut() {
            e.set_keys(keys);
        }
        if let Some(s) = self.source.as_mut() {
            s.set_keys(keys);
        }
    }

    /// The view with `keys` as the editor's keys.
    pub fn with_keys(mut self, keys: Keys) -> Self {
        self.set_keys(keys);
        self
    }

    /// `config.toml` read again, when it changed: its keys taken, and
    /// said if they changed.
    pub fn reload_keys(&mut self) {
        self.use_keys(Keys::from_config());
    }

    /// `keys` taken as the editor's keys, the editor open too, and said if
    /// they changed.
    pub fn use_keys(&mut self, keys: Keys) {
        if keys != self.keys {
            self.set_keys(keys);
            self.say(format!("the editor has {}'s keys now", keys.name()));
        }
    }

    /// What `y` copied in another notebook, for `p` here.
    pub fn give_register(&mut self, register: String) {
        if register.is_empty() {
            return;
        }
        if let Some(s) = self.source.as_mut() {
            s.set_register(register);
            return;
        }
        match self.editor.as_mut() {
            Some(e) => e.set_register(register),
            None => self.carried = Some(register),
        }
    }

    /// The notebooks open, this one among them at `at`.
    pub fn set_buffers(&mut self, paths: Vec<PathBuf>, at: usize) {
        self.buffers = (paths, at);
    }

    /// Whether cells are running, whose outputs are this notebook's to
    /// write.
    pub fn running(&self) -> bool {
        self.running.is_some() || !self.queued.is_empty()
    }

    /// Whether this is a lesson or the tour, whose notebooks follow one
    /// another in place of each other rather than as buffers.
    pub fn guided(&self) -> bool {
        self.lesson.is_some() || self.tour.is_some()
    }

    /// `Space b`: a picker of the notebooks open.
    fn pick_buffer(&mut self) {
        let (paths, _) = &self.buffers;
        if paths.len() < 2 {
            self.message = "this is the only notebook open: Space f opens another beside it".into();
            return;
        }
        // (each shown from the folder they are all in)
        let mut root = paths[0].parent().map(Path::to_path_buf).unwrap_or_default();
        while !paths.iter().all(|p| p.starts_with(&root)) && root.pop() {}
        let files = paths.iter().map(|p| p.strip_prefix(&root).unwrap_or(p).display().to_string()).collect();
        self.picker = Some(Picker::of(&root, files, "Notebooks open"));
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
        if let Some(s) = &self.source {
            return super::tree::surroundings(&s.path).0;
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
                self.focus = Focus::Edit;
            }
            return;
        }
        let root = self.project();
        let label = self.source.as_ref().and_then(|s| super::tree::surroundings(&s.path).1);
        let tree = self.tree.get_or_insert_with(|| Tree::new(&root).labelled(label));
        // (files may have come and gone since it was last shown)
        tree.refresh();
        let path = self.source.as_ref().map_or(&self.notebook.path, |s| &s.path).clone();
        tree.reveal(&path);
        self.tree_shown = true;
        self.focus = Focus::Tree;
    }

    /// A file chosen in the tree or the picker: a notebook opens in place
    /// of this one, and anything else is said not to, for now.
    fn open_file(&mut self, path: PathBuf, step: &mut Step) {
        let code = path.extension().is_some_and(|e| e == "idl");
        if self.is_open(&path) {
            self.focus = Focus::Edit;
            self.message = if code { "that is the file open".into() } else { "that is the notebook open".into() };
        } else if code {
            // a module of code, opened beside the notebooks to be read
            self.open = Some((path, None));
        } else if !idyllic::literate::is_literate(&path) {
            let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            self.message = format!("{name}: only notebooks (.lidl) and Idyll code (.idl) open here for now; o in the file tree opens a file in $EDITOR");
        } else {
            step.open = Some(path);
        }
    }

    /// Without colour, whatever the environment says.
    pub fn plain(mut self) -> Self {
        self.plain = true;
        self.source = self.source.take().map(Source::plain);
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

    /// Where something new goes after the chosen piece: after a cell and
    /// its output, and in text after the cursor's paragraph (its line and
    /// those after it up to a blank line, or the end of the text there).
    fn after_chosen(&self) -> usize {
        let text = &self.notebook.text;
        let end = match self.piece() {
            Some(Piece::Cell(i)) => return self.notebook.cell_end(i),
            Some(Piece::Prose(r)) => text[r.end..].find('\n').map_or(text.len(), |n| r.end + n + 1),
            None => return text.len(),
        };
        let Some(byte) = self.cursor_byte().filter(|_| self.prose_edit) else { return end };
        let line_after = |at: usize| text[at..].find('\n').map_or(text.len(), |n| at + n + 1);
        let mut at = line_after(byte.min(text.len()));
        while at < end && !text[at..line_after(at)].trim().is_empty() {
            at = line_after(at);
        }
        at.min(end)
    }

    /// What the notebook is, for the worker: sent at the start and after
    /// every change to the file.
    pub fn load(&mut self) -> Request {
        self.generation = GENERATIONS.fetch_add(1, Ordering::Relaxed) + 1;
        self.known += 1;
        self.loaded = false;
        self.tokens.clear();
        self.queued.clear();
        self.running = None;
        if let Some(p) = self.proof.as_mut() {
            p.pending = None;
        }
        let cells = (0..self.notebook.cells().len()).map(|i| self.notebook.cell_text(i).to_string()).collect();
        self.bodies = self.notebook.cells().iter().map(|c| c.body.clone()).collect();
        self.fresh = false;
        let file = self.notebook.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        Request::Load { generation: self.generation, file, code: self.notebook.read.code.clone(), cells, package: self.package.clone() }
    }

    /// The file changed under the notebook: what to send the worker.
    pub fn reloaded(&mut self) -> Request {
        self.follow_text();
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
            Reply::Loaded { generation, problems, errors, tokens, goals, diagnostics } if generation == self.generation => {
                self.tokens = tokens;
                self.placed(diagnostics);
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
                requests.extend(self.check_live());
                // what the try box's type is may have changed with the
                // notebook (a question out was asked after it was sent, and
                // its answer is about it as read)
                if self.tour.is_some() {
                    requests.extend(self.type_of_box());
                }
            }
            Reply::Running { generation, cell } if generation == self.generation => {
                self.running = Some(cell);
            }
            Reply::Ran { generation, cell, hash, said } if generation == self.generation => {
                self.queued.retain(|&c| c != cell);
                // an output written is not a change to the cells, so what
                // the worker was sent still holds
                if self.notebook.set_outputs(&[(cell, hash, said)]) {
                    // (the text after it moved)
                    self.follow_text();
                    if let Err(e) = self.notebook.save() {
                        self.message = format!("could not save {}: {e}", self.notebook.path.display());
                    }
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
            Reply::TypeOf { input, said, tokens } => requests.extend(self.typed_box(input, said, tokens)),
            Reply::TriedOut { entry, said, failed, declares } => {
                if declares {
                    self.known += 1;
                }
                self.try_running = self.try_running.saturating_sub(1);
                let first = said.lines().next().unwrap_or("");
                let why = first.rsplit_once("error: ").map_or(first, |(_, w)| w).to_string();
                self.try_ran = Some((entry.clone(), failed, why));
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
                        let more = step.quit || step.external.is_some() || step.move_to.is_some() || step.new_notebook || step.open.is_some() || step.contents.is_some() || step.edit_file.is_some() || step.tour.is_some() || step.deleted.is_some();
                        requests.extend(step.requests);
                        if more {
                            break;
                        }
                    }
                }
            }
            Reply::Ir { ask, title, tabs, errors } => self.ir_shown(ask, title, tabs, errors),
            Reply::Checked { generation, passed, said } if generation == self.generation => self.checked(passed, said),
            Reply::Live { generation, input, verdict } => requests.extend(self.live(generation, input, verdict)),
            Reply::Tried { generation, chosen, why } if generation == self.generation => self.tried(chosen, why),
            Reply::Hover { ask, said } => self.hovered(ask, said),
            Reply::Definition { ask, place, why } => self.defined(ask, place, why),
            Reply::Completed { ask, start, items } => requests.extend(self.completed(ask, start, items)),
            Reply::Found { generation, goal, terms, why } if generation == self.generation => {
                if matches!(&self.found, Some(Found::Searching(g)) if *g == goal) {
                    if terms.is_empty() {
                        self.found = None;
                        self.message = why;
                    } else {
                        self.found = Some(Found::Terms { goal, terms, chosen: 0 });
                    }
                }
            }
            // about text since replaced
            _ => {}
        }
        requests
    }

    pub fn busy(&self) -> bool {
        self.running.is_some() || !self.queued.is_empty() || !self.loaded || self.dirty.is_some() || self.box_asked.is_some() || self.box_typed.is_some() || self.try_running > 0
    }

    /// Whether the notebook has changes not saved yet.
    pub fn unsaved(&self) -> bool {
        self.dirty.is_some()
    }

    /// Say something on the status line.
    pub fn say(&mut self, message: impl Into<String>) {
        self.message = message.into();
    }

    /// The editor's mode while the notebook has the keys, for the
    /// terminal's cursor to take its shape from: a block in normal mode, a
    /// bar in insert mode.
    pub fn cursor_style(&self) -> Option<Mode> {
        let over = self.picker.is_some() || self.finder.is_some() || self.found.is_some() || self.sections.is_some();
        if let Some(s) = &self.source {
            return (self.focus == Focus::Edit && !over).then(|| s.mode());
        }
        self.editor.as_ref().filter(|_| self.focus == Focus::Edit && !over).map(|e| e.mode)
    }

    /// Whether a cell is being edited.
    pub fn editing(&self) -> Option<&CellEditor> {
        self.editor.as_ref()
    }

    /// Time passing: a moment after the last change the notebook is saved,
    /// and what to send the worker then.
    pub fn tick(&mut self, now: Instant) -> Option<Request> {
        if self.box_typed.is_some_and(|typed| now.duration_since(typed) >= BOX_SETTLE) {
            self.box_typed = None;
            self.box_settled();
        }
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
        // (a source buffer's notebook stands in, and is never saved)
        if self.source.is_some() {
            return None;
        }
        if let Err(e) = self.notebook.save() {
            // (it is still to be saved: tried again, and never read over)
            self.dirty = Some(Instant::now());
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
        if self.source.is_some() {
            return Err(":w moves a notebook: this file is open here to be read".into());
        }
        let mut to = if to.is_dir() { to.join(self.notebook.path.file_name().unwrap_or_default()) } else { to };
        if to.extension().is_none() {
            to.set_extension(idyllic::literate::EXTENSION);
        }
        if !idyllic::literate::is_literate(&to) {
            return Err(format!("{} is not a notebook's name: a notebook is a `.lidl` file", to.display()));
        }
        if doc::taken(&to) {
            return Err(format!("{} is there already", to.display()));
        }
        doc::make(&to, &self.notebook.text).map_err(|e| format!("could not write {}: {e}", to.display()))?;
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
        self.fresh = false;
        self.follow = true;
    }

    /// Put the cursor in piece `k` of [`View::pieces`], in normal mode, at
    /// `at`.
    pub fn open_piece(&mut self, k: usize, at: Where) {
        self.open_piece_in(k, at, Mode::Normal);
    }

    /// Put the cursor in piece `k`, at `at`, in `mode`.
    fn open_piece_in(&mut self, k: usize, at: Where, mode: Mode) {
        if let Some(piece) = self.pieces().get(k).cloned() {
            self.open(piece, at, mode);
        }
    }

    /// Put the cursor in `piece` (as the text is now), at `at`, in `mode`:
    /// an editor on it in place of the one there was.
    fn open(&mut self, piece: Piece, at: Where, mode: Mode) {
        let (base, text) = match &piece {
            Piece::Cell(i) => (self.notebook.cells()[*i].body.start, self.notebook.cell_text(*i)),
            Piece::Prose(r) => (r.start, &self.notebook.text[r.clone()]),
        };
        // (what was copied goes on with the cursor; undo stays with the
        // piece it was done in)
        let register = self.editor.as_mut().map(CellEditor::take_register).filter(|r| !r.is_empty()).or_else(|| self.carried.take()).unwrap_or_default();
        let mut e = match piece {
            Piece::Cell(i) => CellEditor::new(i, text, mode),
            Piece::Prose(_) => CellEditor::new(usize::MAX, text, mode).prose(),
        }
        .with_keys(self.keys)
        .with_register(register);
        match at {
            Where::First(column) => e.put_line_col(0, column),
            Where::Last(column) => e.put_line_col(usize::MAX, column),
            Where::Byte(byte) => {
                let mut off = byte.saturating_sub(base).min(text.len());
                while !text.is_char_boundary(off) {
                    off -= 1;
                }
                e.put_cursor(text[..off].chars().count());
            }
        }
        self.editor = Some(e);
        self.prose_edit = matches!(piece, Piece::Prose(_));
        if let Piece::Prose(r) = piece {
            self.set_prose(r);
        } else if let Piece::Cell(i) = piece {
            self.choose_cell(i);
        }
        self.follow = true;
        self.remember();
    }

    /// The prose being edited is at `r` in the text now.
    fn set_prose(&mut self, r: std::ops::Range<usize>) {
        self.prose_after = self.notebook.cells().iter().filter(|c| c.fence.start < r.start).count();
        self.prose_lead = r.start.saturating_sub(self.stretch_start(self.prose_after));
        self.prose_range = r;
        self.reselect_prose();
    }

    /// Where the cursor is now kept in [`View::was_at`].
    fn remember(&mut self) {
        if let Some(at) = self.cursor_byte() {
            self.was_at = at;
        }
    }

    /// Put the cursor in the piece that holds `byte`, at it, or else in the
    /// nearest piece, as near it as the piece goes: in a notebook with no
    /// pieces, in empty text at its end.
    fn open_near(&mut self, byte: usize, mode: Mode) {
        let span = |p: &Piece| match p {
            Piece::Cell(i) => self.notebook.cells()[*i].body.clone(),
            Piece::Prose(r) => r.clone(),
        };
        let far = |p: &Piece| {
            let s = span(p);
            if byte < s.start { s.start - byte } else { byte.saturating_sub(s.end) }
        };
        let near = self.notebook.pieces().into_iter().min_by_key(far);
        match near {
            Some(piece) => {
                let s = span(&piece);
                self.open(piece, Where::Byte(byte.clamp(s.start, s.end)), mode);
            }
            None => {
                let end = self.notebook.text.len();
                self.open(Piece::Prose(end..end), Where::Byte(end), mode);
            }
        }
    }

    /// Where the stretch of prose after `n` cells may start: after the
    /// last of them (and its output), or after the front matter.
    fn stretch_start(&self, n: usize) -> usize {
        match n.checked_sub(1) {
            Some(i) => self.notebook.cell_end(i),
            None => self.notebook.read.front.as_ref().map_or(0, |f| f.block.end),
        }
    }

    /// The prose being edited chosen, as [`View::pieces`] has it now.
    fn reselect_prose(&mut self) {
        let r = self.prose_range.clone();
        if let Some(k) = self.pieces().iter().position(|p| matches!(p, Piece::Prose(q) if q.start >= r.start && q.start <= r.end)) {
            self.selected = k;
        }
    }

    /// Whether the prose being edited is still a stretch of prose of its
    /// own: no fence typed in it has made a cell of part of it, or made it
    /// run on into what was after it.
    fn prose_whole(&self) -> bool {
        let r = &self.prose_range;
        let cells = self.notebook.cells();
        let cut = (0..cells.len()).any(|i| (r.start <= cells[i].fence.start && cells[i].fence.start < r.end) || (cells[i].fence.start < r.start && r.start < self.notebook.cell_end(i)));
        let runs_on = self.notebook.pieces().iter().any(|p| matches!(p, Piece::Prose(q) if q.start >= r.start && q.start <= r.end && q.end > r.end));
        !cut && !runs_on
    }

    /// The text changed other than by the editor (an output written, a goal
    /// filled, the file changed elsewhere): the cursor kept where it was.
    /// While its piece still says what the editor has, the editor stays as
    /// it is; when the piece changed too, the cursor is put back at the
    /// same line and column of what it says now; and when the piece is
    /// gone, in the piece nearest where it was.
    fn follow_text(&mut self) {
        let Some(e) = self.editor.as_ref() else {
            self.open_near(0, Mode::Normal);
            return;
        };
        let (mode, (line, column), cell, body) = (e.mode, e.position(), e.cell, e.body());
        let piece = if self.prose_edit {
            let text = body.strip_suffix('\n').unwrap_or(&body);
            let n = self.prose_after;
            if n > self.notebook.cells().len() {
                None
            } else {
                let from = self.stretch_start(n);
                let to = self.notebook.cells().get(n).map_or(self.notebook.text.len(), |c| c.fence.start);
                let start = from + self.prose_lead;
                if start + text.len() <= to && self.notebook.text.get(start..start + text.len()) == Some(text) {
                    self.prose_range = start..start + text.len();
                    self.reselect_prose();
                    self.remember();
                    return;
                }
                // the prose that says just what it did, nearest where it
                // was (cells may have been added or taken away before it)
                let cells_before = |at: usize| self.notebook.cells().iter().filter(|c| c.fence.start < at).count();
                let same = self.notebook.pieces().into_iter().filter_map(|p| match p {
                    Piece::Prose(q) if !text.is_empty() && self.notebook.text[q.clone()] == *text => Some(q),
                    _ => None,
                }).min_by_key(|q| cells_before(q.start).abs_diff(n));
                if let Some(q) = same {
                    self.set_prose(q);
                    self.remember();
                    return;
                }
                self.notebook.pieces().into_iter().find(|p| matches!(p, Piece::Prose(q) if from <= q.start && q.start <= to))
            }
        } else {
            // the cell, or the one nearest it that says just what it did
            // (cells may have been added or taken away before it)
            let n = self.notebook.cells().len();
            let same = (0..n).filter(|&i| self.notebook.cell_text(i) == body).min_by_key(|&i| i.abs_diff(cell));
            if let Some(i) = same {
                if let Some(e) = self.editor.as_mut() {
                    e.cell = i;
                }
                self.choose_cell(i);
                self.remember();
                return;
            }
            (cell < n).then_some(Piece::Cell(cell))
        };
        match piece {
            Some(piece) => {
                self.open(piece, Where::First(0), mode);
                if let Some(e) = self.editor.as_mut() {
                    e.put_line_col(line, column);
                }
                self.remember();
            }
            // (its piece is gone: as near where it was as there is now)
            None => self.open_near(self.was_at.min(self.notebook.text.len()), mode),
        }
    }

    /// A new cell after the chosen one, edited at once.
    fn new_cell(&mut self, kind: Kind, body: &str) {
        let at = self.after_chosen();
        self.new_cell_at(at, kind, body);
    }

    /// `Space c c`, `Space c e` and `Space c s`: a new, empty cell of `kind`
    /// after the cursor's line, in insert mode at its first line. In text
    /// it goes after that line, splitting the paragraph there; in a cell it
    /// goes after the cell (and its output).
    pub fn new_cell_here(&mut self, kind: Kind) {
        let text = &self.notebook.text;
        let at = match (self.prose_edit, self.cursor_byte()) {
            (true, Some(byte)) => text.get(byte..).and_then(|t| t.find('\n')).map_or(text.len(), |n| byte + n + 1),
            (false, Some(_)) => self.editor.as_ref().map_or(text.len(), |e| self.notebook.cell_end(e.cell)),
            (_, None) => self.after_chosen(),
        };
        self.new_cell_at(at, kind, "");
    }

    /// A new cell of `kind` saying `body` at `at`, the end of a line, edited
    /// at once with the cursor at the end of what it says.
    fn new_cell_at(&mut self, at: usize, kind: Kind, body: &str) {
        let cell = self.notebook.insert_cell_at(at, kind, body);
        self.tokens.clear();
        self.changed();
        let end = self.notebook.cells()[cell].body.end;
        self.open(Piece::Cell(cell), Where::Byte(end), Mode::Insert);
        self.focus = Focus::Edit;
    }

    /// `Space c d`: take the cursor's cell out of the notebook, its output
    /// with it; `Space c u` puts it back.
    fn delete_cell(&mut self) {
        let Some(cell) = self.selected_cell() else {
            self.message = "Space c d deletes a cell: put the cursor in one first".into();
            return;
        };
        if self.running.is_some() || !self.queued.is_empty() {
            self.message = "cells are running: delete one once the run is done".into();
            return;
        }
        let kind = match self.notebook.cells()[cell].kind {
            Kind::Code => "code cell",
            Kind::Run => "eval cell",
            Kind::Sketch => "sketch",
        };
        let (at, removed) = self.notebook.remove_cell(cell);
        self.deleted_cells.push((at, removed));
        self.tokens.clear();
        self.changed();
        self.open_near(at.min(self.notebook.text.len()), Mode::Normal);
        self.message = format!("deleted the {kind}: Space c u brings it back");
    }

    /// `Space c u`: put the cell deleted last back where it was.
    fn restore_cell(&mut self) {
        let Some((at, removed)) = self.deleted_cells.pop() else {
            self.message = "no cell has been deleted to bring back".into();
            return;
        };
        let cell = self.notebook.put_back(at, &removed);
        self.tokens.clear();
        self.changed();
        self.open(Piece::Cell(cell), Where::First(0), Mode::Normal);
        self.focus = Focus::Edit;
        self.message = "the cell is back".into();
    }

    /// New prose after the chosen piece, edited at once, its placeholder
    /// selected for `c` to change.
    fn new_prose(&mut self) {
        let at = self.after_chosen();
        let placeholder = "Text.";
        let start = self.notebook.insert_prose_at(at, placeholder);
        self.tokens.clear();
        self.changed();
        // (it may run on into the prose after it, as one stretch)
        let Some(piece) = self.notebook.pieces().into_iter().find(|p| matches!(p, Piece::Prose(r) if r.contains(&start))) else { return };
        self.open(piece, Where::Byte(start), Mode::Normal);
        self.focus = Focus::Edit;
        if let Some(e) = self.editor.as_mut() {
            let from = e.cursor();
            e.select(from, from + placeholder.chars().count());
        }
    }

    /// A cell's text, as `$EDITOR` left it.
    pub fn edited_outside(&mut self, cell: usize, body: &str) {
        if cell < self.notebook.cells().len() && self.notebook.cell_text(cell) != body {
            let body = if body.is_empty() || body.ends_with('\n') { body.to_string() } else { format!("{body}\n") };
            if let Some(i) = self.notebook.set_body(cell, &body) {
                self.choose_cell(i);
            }
            self.follow_text();
            self.tokens.clear();
            self.changed();
        }
    }

    /// A key in the notebook. In normal mode some are the notebook's, not
    /// the editor's: Space (its menu), `Tab` and `:` (the prompt), `Ctrl-f`
    /// (the finder) and `Ctrl-d` `Ctrl-u` `PgDn` `PgUp` (a page down and
    /// up, the cursor going with it). The editor says when `j` or `k` (or
    /// an arrow) would go past its piece, and the cursor goes on into the
    /// next piece or the one before, at the same column.
    fn edit_key(&mut self, key: KeyEvent, step: &mut Step) {
        if self.space.is_some() {
            self.space_key(key, step);
            return;
        }
        if self.editor.is_none() {
            self.follow_text();
        }
        let Some((mode, waiting)) = self.editor.as_ref().map(|e| (e.mode, e.waiting())) else { return };
        // Alt and a key in insert mode is `Esc` and the key, come together
        // (the terminal reads them as one): the key is normal mode's, the
        // notebook's own keys too
        if mode == Mode::Insert && key.modifiers.contains(KeyModifiers::ALT) && matches!(key.code, KeyCode::Char(_)) {
            self.completing = None;
            self.edit_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), step);
            self.edit_key(KeyEvent::new(key.code, key.modifiers - KeyModifiers::ALT), step);
            return;
        }
        if mode == Mode::Normal && !waiting {
            let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
            let page = (self.height / 2).max(1) as isize;
            match key.code {
                KeyCode::Char(' ') if key.modifiers.is_empty() => {
                    self.space = Some(' ');
                    return;
                }
                KeyCode::Tab if self.answered() || self.tour.is_some() => {
                    self.focus = Focus::Answer;
                    return;
                }
                KeyCode::Char(':') | KeyCode::Tab => {
                    self.focus = Focus::Prompt;
                    if key.code == KeyCode::Char(':') {
                        self.prompt.set(":");
                    }
                    return;
                }
                KeyCode::Char('f') if ctrl => return self.open_finder(step),
                KeyCode::Char('d') if ctrl => return self.scroll_by(page),
                KeyCode::Char('u') if ctrl => return self.scroll_by(-page),
                KeyCode::PageDown => return self.scroll_by(page),
                KeyCode::PageUp => return self.scroll_by(-page),
                _ => {}
            }
        }
        // the completion pop-up's keys, while it is up
        if mode == Mode::Insert && self.completion_key(key) {
            return;
        }
        let Some(editor) = self.editor.as_mut() else { return };
        let edit = editor.key(key);
        if edit != Edit::Changed {
            self.completing = None;
        }
        match edit {
            Edit::Moved => {}
            Edit::Complete => step.requests.extend(self.ask_completion(true)),
            // (Esc and Ctrl-c leave nothing: the notebook is always edited;
            // Ctrl-c says how to quit)
            Edit::Leave if key.code == KeyCode::Char('c') => self.message = ":q quits (or Ctrl-c at the prompt)".into(),
            Edit::Leave => {}
            // a piece moved into is shown whole, when it fits on the screen
            // (a longer one is followed by its cursor's line, not scrolled to
            // its top)
            Edit::Above { column } => {
                if let Some(k) = self.selected.checked_sub(1) {
                    self.open_piece_in(k, Where::Last(column), mode);
                    self.follow = self.fits(k);
                }
            }
            Edit::Below { column } => {
                if self.selected + 1 < self.pieces().len() {
                    self.open_piece_in(self.selected + 1, Where::First(column), mode);
                    self.follow = self.fits(self.selected);
                } else {
                    // past the last line there is no more to go to, but what is
                    // under it (the cell's output, its box's bottom) is
                    // scrolled to
                    self.scroll_to_end = true;
                }
            }
            Edit::Hover => self.hover(step),
            Edit::Definition => self.definition(step),
            Edit::NextBuffer => step.buffer = Some(BufferMove::Next),
            Edit::PreviousBuffer => step.buffer = Some(BufferMove::Previous),
            Edit::Changed if self.prose_edit => {
                let (body, mode) = (editor.body(), editor.mode);
                let body = body.strip_suffix('\n').unwrap_or(&body).to_string();
                let at = self.cursor_byte();
                let r = self.prose_range.clone();
                let mut text = self.notebook.text.clone();
                text.replace_range(r.clone(), &body);
                self.notebook.replace(text);
                self.prose_range = r.start..r.start + body.len();
                if self.prose_whole() {
                    self.reselect_prose();
                } else {
                    // a fence typed in it made a cell of part of it: the
                    // notebook is read again, the cursor where it was
                    self.open_near(at.unwrap_or(r.start), mode);
                }
                self.tokens.clear();
                self.changed();
                // (the cursor's line is kept on screen as it is: following
                // the whole piece would scroll a long one to its top)
                self.follow = false;
            }
            Edit::Changed => {
                self.cell_changed();
                if mode == Mode::Insert {
                    self.typed_for_completion(key, step);
                }
            }
        }
    }

    /// The cell being edited has changed: the notebook takes its text.
    fn cell_changed(&mut self) {
        let Some(editor) = self.editor.as_ref() else { return };
        let (cell, body, mode) = (editor.cell, editor.body(), editor.mode);
        let at = self.cursor_byte();
        match self.notebook.set_body(cell, &body) {
            Some(i) if self.notebook.cell_text(i) == body => {
                if let Some(e) = self.editor.as_mut() {
                    e.cell = i;
                }
                self.choose_cell(i);
            }
            _ => {
                // a fence typed in it changed where it ends
                self.open_near(at.unwrap_or(0), mode);
                self.message = "the cell's fences changed, so the notebook was read again".into();
            }
        }
        // what the colours were for is gone until the next load
        self.tokens.clear();
        self.changed();
        self.follow = false;
    }

    /// After `key` typed in a cell in insert mode: completion is asked for
    /// at the first letter of a name, after a `.` that follows one, and
    /// after a `|>` (what the value can be piped into); and offers for
    /// another word are put away. More of the same word asks nothing: what
    /// was offered is filtered by what is typed.
    fn typed_for_completion(&mut self, key: KeyEvent, step: &mut Step) {
        let Some(at) = self.cursor_in_file() else {
            self.completing = None;
            return;
        };
        let text = &self.notebook.text;
        let start = crate::lsp::features::completion_start(text, at);
        if self.completing.as_ref().is_some_and(|c| c.start != start) {
            self.completing = None;
        }
        if let Some(c) = self.completing.as_mut() {
            c.chosen = 0;
        }
        let Some(before) = text.get(..at) else { return };
        let plain = (key.modifiers - KeyModifiers::SHIFT).is_empty();
        let wanted = match key.code {
            _ if !plain => false,
            KeyCode::Char(c) if c.is_alphabetic() || c == '_' => self.completing.is_none() && start + c.len_utf8() == at,
            KeyCode::Char('.') => before.strip_suffix('.').and_then(|b| b.chars().next_back()).is_some_and(|c| c.is_alphanumeric() || c == '_'),
            KeyCode::Char(' ') => before.trim_end().ends_with("|>"),
            _ => false,
        };
        if wanted {
            step.requests.extend(self.ask_completion(false));
        }
    }

    /// Ask what may be written at the editor's cursor, in a cell; with an
    /// asking still out, ask again once it is answered, if the word is now
    /// another (or a key asks).
    fn ask_completion(&mut self, by_key: bool) -> Option<Request> {
        let at = self.cursor_in_file()?;
        let start = crate::lsp::features::completion_start(&self.notebook.text, at);
        if let Some(a) = self.asking.as_mut() {
            if a.start != start || by_key {
                a.again = Some(a.again.unwrap_or(false) || by_key);
            }
            return None;
        }
        let ask = COMPLETION_ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        self.asking = Some(Asking { ask, start, by_key, empty: start == at, again: None });
        Some(Request::Complete { ask, path: self.notebook.path.clone(), text: self.notebook.text.clone(), at })
    }

    /// Completion as if never asked for: a notebook put away with an asking
    /// out, whose answer went to the notebook shown then, is shown again.
    pub fn forget_completion(&mut self) {
        self.asking = None;
        self.completing = None;
    }

    /// What completion offered, kept if it is for the word being written.
    fn completed(&mut self, ask: u64, start: usize, items: Vec<Offer>) -> Option<Request> {
        let asking = self.asking.take_if(|a| a.ask == ask)?;
        if let Some(by_key) = asking.again {
            return self.ask_completion(by_key);
        }
        let at = self.cursor_in_file()?;
        let insert = self.editor.as_ref().is_some_and(|e| e.mode == Mode::Insert);
        if !insert || crate::lsp::features::completion_start(&self.notebook.text, at) != start {
            return None;
        }
        self.completing = Some(Completing { start, offers: items, chosen: 0, by_key: asking.by_key, moved: false, empty_ok: asking.empty });
        if asking.by_key && self.offered().is_empty() {
            self.completing = None;
            self.message = "nothing to complete here".into();
        }
        None
    }

    /// The offers that match what is written of the word, best first: those
    /// that start with it, then those that have it anywhere, in any case.
    fn offered(&self) -> Vec<&Offer> {
        let (Some(c), Some(at)) = (self.completing.as_ref(), self.cursor_in_file()) else { return Vec::new() };
        let Some(typed) = self.notebook.text.get(c.start..at) else { return Vec::new() };
        if typed.is_empty() && !c.empty_ok {
            return Vec::new();
        }
        let lower = typed.to_lowercase();
        let (mut first, mut then): (Vec<&Offer>, Vec<&Offer>) = (Vec::new(), Vec::new());
        for o in &c.offers {
            if o.filter.starts_with(typed) {
                first.push(o);
            } else if o.filter.to_lowercase().contains(&lower) {
                then.push(o);
            }
        }
        first.extend(then);
        first
    }

    /// A key while completion's pop-up is up: `Tab` takes the chosen offer,
    /// and `Enter` does once one is chosen by a key or the offers were asked
    /// for by one (else it starts a line); `Ctrl-n` `Ctrl-p` and the arrows
    /// choose; `Esc` puts them away, and from offers that came as the word
    /// was typed goes on to normal mode too, as Helix's does. Whether the key
    /// was the pop-up's alone.
    fn completion_key(&mut self, key: KeyEvent) -> bool {
        let n = self.offered().len();
        let Some(c) = self.completing.as_mut().filter(|_| n > 0) else { return false };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let step = |c: &mut Completing, by: usize| {
            c.chosen = (c.chosen + by) % n;
            c.moved = true;
        };
        match key.code {
            KeyCode::Tab => self.take_completion(),
            KeyCode::Enter if c.moved || c.by_key => self.take_completion(),
            KeyCode::Down => step(c, 1),
            KeyCode::Char('n') if ctrl => step(c, 1),
            KeyCode::Up => step(c, n - 1),
            KeyCode::Char('p') if ctrl => step(c, n - 1),
            KeyCode::Esc if c.by_key => self.completing = None,
            KeyCode::Enter | KeyCode::Esc => {
                self.completing = None;
                return false;
            }
            _ => return false,
        }
        true
    }

    /// The chosen offer, in place of what is written of the word.
    fn take_completion(&mut self) {
        let (Some(c), Some(at)) = (self.completing.as_ref(), self.cursor_in_file()) else { return };
        let Some(label) = self.offered().get(c.chosen).map(|o| o.label.clone()) else { return };
        let written = self.notebook.text[c.start..at].chars().count();
        self.completing = None;
        if let Some(e) = self.editor.as_mut() {
            e.replace_back(written, &label);
        }
        self.cell_changed();
    }

    /// A key in a source buffer: the notebook's own keys (Space, `:`,
    /// `Tab`, the finder, a page up or down), and the rest the source's,
    /// which moves its cursor and never changes its text.
    fn source_key(&mut self, key: KeyEvent, step: &mut Step) {
        if self.space.is_some() {
            self.space_key(key, step);
            return;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let page = (self.height / 2).max(1) as isize;
        let Some(source) = self.source.as_mut() else { return };
        let normal = source.mode() == Mode::Normal;
        match key.code {
            KeyCode::Char(' ') if key.modifiers.is_empty() && normal => self.space = Some(' '),
            KeyCode::Char(':') | KeyCode::Tab if normal => {
                self.focus = Focus::Prompt;
                if key.code == KeyCode::Char(':') {
                    self.prompt.set(":");
                }
            }
            KeyCode::Char('f') if ctrl => self.open_finder(step),
            KeyCode::Char('d') if ctrl => source.scroll_by(page),
            KeyCode::Char('u') if ctrl => source.scroll_by(-page),
            KeyCode::PageDown => source.scroll_by(page),
            KeyCode::PageUp => source.scroll_by(-page),
            KeyCode::Char('c') if ctrl => self.message = ":q quits (or Ctrl-c at the prompt)".into(),
            _ => match source.key(key) {
                SourceKey::Moved => {}
                SourceKey::Hover(at) => self.source_hover(at, step),
                SourceKey::Definition(at) => self.source_definition(at, step),
                SourceKey::NextBuffer => step.buffer = Some(BufferMove::Next),
                SourceKey::PreviousBuffer => step.buffer = Some(BufferMove::Previous),
                SourceKey::ReadOnly => self.message = "this file is open here to be read: o in the file tree opens it in $EDITOR".into(),
            },
        }
    }

    /// The key after `Space l`: the language menu.
    fn language_key(&mut self, key: KeyEvent, step: &mut Step) {
        match key.code {
            KeyCode::Char('h') => self.hover(step),
            KeyCode::Char('d') => self.definition(step),
            KeyCode::Char('f') => self.format_cell(),
            _ => {}
        }
    }

    /// Where the editor's cursor is in the file, as a byte, in prose and
    /// in cells alike.
    pub fn cursor_byte(&self) -> Option<usize> {
        let e = self.editor.as_ref()?;
        let base = if self.prose_edit { self.prose_range.start } else { self.notebook.cells().get(e.cell)?.body.start };
        let body = e.body();
        let text = body.strip_suffix('\n').unwrap_or(&body);
        Some(base + text.char_indices().nth(e.cursor()).map_or(text.len(), |(b, _)| b))
    }

    /// The link in the prose the cursor is on, if it is on one.
    fn link_at_cursor(&self) -> Option<super::link::Link> {
        if !self.prose_edit || self.focus != Focus::Edit {
            return None;
        }
        let (line, col) = self.editor.as_ref()?.position();
        let text = self.notebook.text.get(self.prose_range.clone())?;
        super::link::link_at(text.split('\n').nth(line)?, col)
    }

    /// Open what a link goes to: a notebook, from this one's folder. One a
    /// course ships and that is not written yet (a lesson a walkthrough
    /// links to) is written first, as it ships.
    fn follow(&mut self, target: &str, step: &mut Step) {
        let Some(path) = super::link::resolve(&self.notebook.path, target) else {
            self.message = format!("{target} is a web address: open it in a browser");
            return;
        };
        if !idyllic::literate::is_literate(&path) {
            self.message = format!("{target} is not a notebook: a link opens a `.lidl` file");
            return;
        }
        if !doc::taken(&path) {
            // (written only into its course's own folder, wherever the link
            // says it is)
            let inside = |c: &learn::Course| (self.course_folder)(c).is_some_and(|f| path.starts_with(&f));
            let Some((_, text)) = learn::shipped(&path).filter(|(c, _)| inside(c)) else {
                self.message = format!("there is no notebook at {}", path.display());
                return;
            };
            let written = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| doc::make(&path, text));
            if let Err(e) = written {
                self.message = format!("{} could not be written: {e}", path.display());
                return;
            }
        }
        step.open = Some(path);
    }

    /// Where the editor's cursor is in the file, as a byte, when it is in
    /// a cell (not prose) and the notebook has the keys.
    fn cursor_in_file(&self) -> Option<usize> {
        self.cursor_byte().filter(|_| !self.prose_edit && self.focus == Focus::Edit)
    }

    /// `K` and `Space l h`: what the name at the editor's cursor is, its type
    /// and doc comment, in a card. With the cursor in a cell while the
    /// notebook does not have the keys (`Space l h` from the file tree), the
    /// cell's first goal, or else the first name it declares.
    fn hover(&mut self, step: &mut Step) {
        if let Some(at) = self.source.as_ref().map(Source::cursor_byte) {
            return self.source_hover(at, step);
        }
        let at = match self.cursor_in_file() {
            Some(at) => at,
            None => {
                if self.focus == Focus::Edit {
                    self.message = "hover is for code: this is text".into();
                    return;
                }
                let Some(cell) = self.selected_cell() else {
                    self.message = "K says what a name is: put the cursor in a cell, on the name".into();
                    return;
                };
                let body = self.notebook.cells()[cell].body.clone();
                if let Some(goal) = self.goals.iter().find(|g| body.contains(&g.span.0)) {
                    self.card = Some(Card::Shown(self.goal_card(goal)));
                    return;
                }
                match first_declared(self.notebook.cell_text(cell)) {
                    Some(at) => body.start + at,
                    None => {
                        self.message = "the cell declares nothing: edit it and put the cursor on a name, then K".into();
                        return;
                    }
                }
            }
        };
        self.told += 1;
        self.card = Some(Card::Waiting(self.told));
        step.requests.push(Request::Hover { ask: self.told, path: self.notebook.path.clone(), text: self.notebook.text.clone(), at });
    }

    /// The file open here and its text, as the language server is asked
    /// about it: a source buffer's, or the notebook's.
    fn asked_of(&self) -> (PathBuf, String) {
        match &self.source {
            Some(s) => (s.path.clone(), s.text.clone()),
            None => (self.notebook.path.clone(), self.notebook.text.clone()),
        }
    }

    /// `K` in a source buffer: what the name at byte `at` of it is.
    fn source_hover(&mut self, at: usize, step: &mut Step) {
        let (path, text) = self.asked_of();
        self.told += 1;
        self.card = Some(Card::Waiting(self.told));
        step.requests.push(Request::Hover { ask: self.told, path, text, at });
    }

    /// `g d` in a source buffer: the definition of the name at byte `at`.
    fn source_definition(&mut self, at: usize, step: &mut Step) {
        let (path, text) = self.asked_of();
        self.told += 1;
        self.defining = Some(self.told);
        self.message = "a moment: looking for the definition".into();
        step.requests.push(Request::Definition { ask: self.told, path, text, at });
    }

    /// `Ctrl-g` in the finder: the definition of the declaration chosen.
    fn locate(&mut self, sought: finder::Sought, step: &mut Step) {
        let (path, text) = self.asked_of();
        self.told += 1;
        self.defining = Some(self.told);
        self.message = format!("a moment: looking for where {} is defined", sought.name);
        step.requests.push(Request::Locate { ask: self.told, path, text, sought });
    }

    /// What hover found, in its card, if the card still waits for it.
    fn hovered(&mut self, ask: u64, said: Option<String>) {
        if !matches!(self.card, Some(Card::Waiting(n)) if n == ask) {
            return;
        }
        match said {
            Some(md) if !md.trim().is_empty() => self.card = Some(Card::Shown(self.markdown(&md))),
            _ => {
                self.card = None;
                self.message = "nothing is known of what is here: put the cursor on a name".into();
            }
        }
    }

    /// A goal's card: what is in scope there, and the type it wants.
    fn goal_card(&self, goal: &Goal) -> Vec<Line<'static>> {
        let mut out: Vec<Line<'static>> = goal.context.iter().map(|(x, t)| Line::raw(format!("{x} : {t}"))).collect();
        if !out.is_empty() {
            out.push(Line::styled("─".repeat(8), self.dim()));
        }
        out.push(Line::styled(format!("?{} : {}", goal.name, goal.ty), self.style(Style::new().fg(Color::Yellow).bold())));
        out.push(Line::styled("a goal · Space g p searches for it · Space g t tactic mode", self.dim()));
        out
    }

    /// The language server's markdown as lines: code blocks as code, a rule
    /// for `---`, and `*kind*` dim.
    fn markdown(&self, md: &str) -> Vec<Line<'static>> {
        let mut out = Vec::new();
        let mut code = false;
        // (blank lines are kept only in the doc comment, after the rule)
        let mut doc = false;
        for line in md.lines() {
            if line.starts_with("```") {
                code = !code;
                continue;
            }
            if code {
                out.push(Line::styled(line.to_string(), self.style(Style::new().fg(Color::Yellow).bold())));
            } else if line.trim() == "---" {
                doc = true;
                out.push(Line::styled("─".repeat(8), self.dim()));
            } else if line.starts_with('*') && !doc {
                out.push(Line::from(self.backticked(&line.replace('*', ""))).style(self.dim()));
            } else if line.trim().is_empty() {
                if doc && out.last().is_some_and(|l: &Line| !l.spans.is_empty() && !l.spans.iter().all(|s| s.content.starts_with('─'))) {
                    out.push(Line::default());
                }
            } else {
                out.push(Line::from(self.backticked(line)));
            }
        }
        while out.last().is_some_and(|l| l.spans.is_empty()) {
            out.pop();
        }
        out
    }

    /// `g d` and `Space l d`: go to the definition of the name at the
    /// editor's cursor.
    fn definition(&mut self, step: &mut Step) {
        if let Some(at) = self.source.as_ref().map(Source::cursor_byte) {
            return self.source_definition(at, step);
        }
        if let Some(link) = self.link_at_cursor() {
            return self.follow(&link.target, step);
        }
        let Some(at) = self.cursor_in_file() else {
            self.message = "g d goes to the definition of the name at the cursor, or opens the link at it: put the cursor on a name in a cell, or on a link".into();
            return;
        };
        self.told += 1;
        self.defining = Some(self.told);
        self.message = "a moment: looking for the definition".into();
        step.requests.push(Request::Definition { ask: self.told, path: self.notebook.path.clone(), text: self.notebook.text.clone(), at });
    }

    /// Where go to definition found the name: in this notebook, its cell
    /// chosen and the cursor put there; in a notebook elsewhere, that one
    /// opened; anywhere else, said where.
    fn defined(&mut self, ask: u64, place: Option<Place>, why: String) {
        if self.defining != Some(ask) {
            return;
        }
        self.defining = None;
        let Some(place) = place else {
            self.message = why;
            return;
        };
        if let Some(s) = self.source.as_mut().filter(|_| place.here) {
            s.go_to_byte(place.at);
            self.focus = Focus::Edit;
            self.message = format!("defined here, at line {}", place.line);
            return;
        }
        if place.here {
            let Some(cell) = self.notebook.cells().iter().position(|c| c.body.start <= place.at && place.at <= c.body.end) else {
                self.message = format!("it is defined at line {}, which is in no cell", place.line);
                return;
            };
            let same = self.editor.as_ref().is_some_and(|e| e.cell == cell && !self.prose_edit);
            if same {
                let text = self.notebook.cell_text(cell);
                let byte = place.at - self.notebook.cells()[cell].body.start;
                let ch = text.get(..byte).map_or(0, |t| t.chars().count());
                if let Some(e) = self.editor.as_mut() {
                    e.put_cursor(ch);
                }
            } else {
                self.open(Piece::Cell(cell), Where::Byte(place.at), Mode::Normal);
            }
            self.follow = true;
            self.message = format!("defined here, at line {}", place.line);
            return;
        }
        let shown = place.path.display().to_string();
        if idyllic::literate::is_literate(&place.path) && place.path.is_file() {
            self.message = format!("defined in {shown}:{}, opened", place.line);
            self.open = Some((place.path, None));
        } else if place.path.is_file() {
            // a module of code, opened beside this one to be read
            self.open = Some((place.path, Some(place.line)));
        } else {
            self.message = format!("defined in {shown}:{}", place.line);
        }
    }

    /// A file go to definition asks to open beside this one, and the line
    /// to go to in it: a notebook, or a module of code to read.
    pub fn take_open(&mut self) -> Option<(PathBuf, Option<usize>)> {
        self.open.take()
    }

    /// `Space l f`: the chosen code cell set out with `idyll fmt`, as the
    /// formatter sets out a literate module's cells, each as a file.
    fn format_cell(&mut self) {
        let Some(cell) = self.editor.as_ref().filter(|_| !self.prose_edit && self.focus == Focus::Edit).map(|e| e.cell).or(self.selected_cell()) else {
            self.message = "Space l f sets out a code cell: put the cursor in one first".into();
            return;
        };
        if self.notebook.cells()[cell].kind != Kind::Code {
            self.message = "Space l f sets out code cells (idyll fmt leaves eval cells and sketches as they are)".into();
            return;
        }
        let text = self.notebook.cell_text(cell).to_string();
        match idyllic_format::format(&text) {
            Ok(out) if out == text => self.message = "the cell is set out already".into(),
            Ok(out) => {
                let Some(i) = self.notebook.set_body(cell, &out) else { return };
                self.choose_cell(i);
                // the editor, if it is on the cell, has the text set out
                if let Some(e) = self.editor.as_mut().filter(|e| e.cell == cell && !self.prose_edit) {
                    let (at, mode) = (e.cursor(), e.mode);
                    let mut fresh = CellEditor::new(i, &out, mode).with_keys(self.keys).with_register(e.take_register());
                    fresh.put_cursor(at);
                    *e = fresh;
                }
                self.tokens.clear();
                self.changed();
                self.message = "set out with idyll fmt".into();
            }
            Err(_) => self.message = "the cell does not parse as it is, so idyll fmt leaves it".into(),
        }
    }

    /// What the last load's diagnostics say of each cell: each placed in
    /// the cell its span starts in, as the cells were then.
    fn placed(&mut self, problems: Vec<Problem>) {
        self.diagnostics.clear();
        self.elsewhere = 0;
        let text = &self.notebook.text;
        for p in problems {
            let found = self.bodies.iter().position(|b| b.start <= p.span.0 && p.span.0 <= b.end && b.start < b.end);
            let Some(cell) = found else {
                if p.level == Level::Error {
                    self.elsewhere += 1;
                }
                continue;
            };
            let body = &self.bodies[cell];
            let span = (p.span.0 - body.start, p.span.1.min(body.end).max(p.span.0) - body.start);
            let before = text.get(..p.span.0).unwrap_or("");
            let line = before.matches('\n').count() + 1;
            let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
            self.diagnostics.push(Diag { cell, span, level: p.level, message: p.message, detail: p.detail, line, col });
        }
        self.diag_cells = self.bodies.len();
        self.fresh = true;
        // the chosen cell, grown by what is said of it, kept on screen
        if self.selected_cell().is_some_and(|c| self.diagnostics.iter().any(|d| d.cell == c)) {
            self.follow = true;
        }
    }

    /// The diagnostics of cell `cell`, as the last load placed them, while
    /// the cells are those they were placed in.
    fn diags_of(&self, cell: usize) -> impl Iterator<Item = &Diag> + '_ {
        let same = self.diag_cells == self.notebook.cells().len();
        self.diagnostics.iter().filter(move |d| same && d.cell == cell)
    }

    /// What is shown under a cell's code of what the checker said of it,
    /// each line at most `width` wide: a rule naming how many, and each
    /// message, its place first.
    fn diag_lines(&self, cell: usize, width: usize) -> Vec<Line<'static>> {
        let diags: Vec<&Diag> = self.diags_of(cell).collect();
        if diags.is_empty() {
            return Vec::new();
        }
        let width = width.max(8);
        let mut out = Vec::new();
        let count = |level: Level, one: &str, many: &str| {
            let n = diags.iter().filter(|d| d.level == level).count();
            (n > 0).then(|| format!("{n} {}", if n == 1 { one } else { many }))
        };
        let label: Vec<String> = [count(Level::Error, "error", "errors"), count(Level::Warning, "warning", "warnings"), count(Level::Goal, "goal", "goals")].into_iter().flatten().collect();
        let label = format!("{} ", label.join(" · "));
        out.push(Line::styled(format!("{label}{}", "─".repeat(width.saturating_sub(label.chars().count() + 1))), self.dim()));
        for d in diags {
            let (mark, style) = match d.level {
                Level::Error => ("error", self.style(Style::new().fg(Color::Red))),
                Level::Warning => ("warning", self.style(Style::new().fg(Color::Yellow))),
                Level::Goal => ("goal", self.dim()),
            };
            let head = format!("{}:{} {mark}: {}", d.line, d.col, d.message);
            out.extend(wrap(&head, width).into_iter().map(|l| Line::styled(l, style)));
            for more in d.detail.iter().take(3) {
                out.extend(wrap(more.trim(), width.saturating_sub(2).max(8)).into_iter().map(|l| Line::styled(format!("  {l}"), self.dim())));
            }
        }
        let most = 12;
        if out.len() > most {
            let n = out.len() - (most - 1);
            out.truncate(most - 1);
            out.push(Line::styled(format!("… {n} more lines"), self.dim()));
        }
        out
    }

    /// `Space g g`: the goals pane, in the side pane, with the keys.
    fn open_goals(&mut self) {
        if self.focus != Focus::Side {
            self.side_from = self.focus;
        }
        if !matches!(self.side, Some(Side::Goals)) {
            // the goal in the chosen cell, to start with
            let cell = self.selected_cell().map(|i| self.notebook.cells()[i].fence.start..self.notebook.cell_end(i));
            self.goal_chosen = cell.and_then(|r| self.goals.iter().position(|g| r.contains(&g.span.0))).unwrap_or(0);
        }
        self.side = Some(Side::Goals);
        self.focus = Focus::Side;
    }

    /// The goal `Space g t` and `Space g p` work on: the one chosen in the
    /// goals pane, while it has the keys, or else the first in the chosen
    /// cell, or else the first in the notebook.
    fn goal_at_hand(&self) -> Option<&Goal> {
        if self.focus == Focus::Side && matches!(self.side, Some(Side::Goals)) {
            return self.goals.get(self.goal_chosen.min(self.goals.len().saturating_sub(1)));
        }
        let in_cell = |g: &&Goal| self.selected_cell().is_some_and(|i| self.notebook.cells()[i].fence.start <= g.span.0 && g.span.0 < self.notebook.cell_end(i));
        self.goals.iter().find(in_cell).or(self.goals.first())
    }

    /// `Space g p`: proof search on the goal at hand, its terms offered in a
    /// picker once the worker has them.
    fn search_goal(&mut self, step: &mut Step) {
        if !self.loaded {
            self.message = "a moment: the code is being checked".into();
            return;
        }
        if self.errors > 0 {
            self.message = "the code has errors: proof search fills a goal in code that checks, but for its goals".into();
            return;
        }
        let Some(goal) = self.goal_at_hand().cloned() else {
            self.message = "there are no goals in the code: write ?name where a proof is wanted".into();
            return;
        };
        self.found = Some(Found::Searching(goal.name.clone()));
        step.requests.push(Request::Search { generation: self.generation, code: self.notebook.read.code.clone(), goal });
    }

    /// A key while proof search's picker is open.
    fn found_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let Some(found) = self.found.as_mut() else { return };
        let close = matches!(key.code, KeyCode::Esc | KeyCode::Char('q')) || (ctrl && key.code == KeyCode::Char('c'));
        match found {
            Found::Searching(_) => {
                if close {
                    self.found = None;
                }
            }
            Found::Terms { goal, terms, chosen } => match key.code {
                _ if close => self.found = None,
                KeyCode::Down | KeyCode::Char('j') => *chosen = (*chosen + 1).min(terms.len() - 1),
                KeyCode::Char('n') if ctrl => *chosen = (*chosen + 1).min(terms.len() - 1),
                KeyCode::Up | KeyCode::Char('k') => *chosen = chosen.saturating_sub(1),
                KeyCode::Char('p') if ctrl => *chosen = chosen.saturating_sub(1),
                KeyCode::Enter => {
                    let (goal, term) = (goal.clone(), terms[*chosen].clone());
                    self.found = None;
                    self.fill(&goal, &term);
                }
                _ => {}
            },
        }
    }

    /// Put `term` in the place of the goal `?goal`, and check the code again.
    fn fill(&mut self, goal: &str, term: &str) {
        let Some(g) = self.goals.iter().find(|g| g.name == goal) else {
            self.message = format!("?{goal} is not in the code any more");
            return;
        };
        let (s, e) = g.span;
        let mut text = self.notebook.text.clone();
        if !(s <= e && e <= text.len() && text.is_char_boundary(s) && text.is_char_boundary(e)) {
            return;
        }
        text.replace_range(s..e, term);
        self.notebook.replace(text);
        self.settled();
        self.message = format!("?{goal} is filled with {term}");
    }

    /// What each key does after `Space`, or after `Space` and `prefix`: the
    /// menu that floats over the notebook.
    fn menu(&self, prefix: char) -> (&'static str, Vec<(&'static str, &'static str)>) {
        match prefix {
            'c' => ("Space c · cells", vec![("c", "a code cell"), ("e", "an eval cell"), ("s", "a sketch"), ("t", "text"), ("d", "delete the cell"), ("u", "bring back the cell deleted last"), ("k", "keep the last prompt entry"), ("o", "open in $EDITOR")]),
            'L' if self.lesson.is_none() && self.walkthrough_of.is_some() => {
                ("Space L · practice", vec![("p", "back to the problem"), ("n", "the next problem"), ("c", "contents")])
            }
            'L' => {
                // (a lesson with an exercise has nothing to type in its box)
                let practice = self.the_lesson().is_some_and(|l| l.which == Which::Practice);
                let solution = if self.the_lesson().is_some_and(|l| !l.walkthrough.is_empty()) { "the worked solution" } else { "a solution" };
                let (next, title) = if practice { ("the next one", "Space L · practice") } else { ("the next lesson", "Space L · the lesson") };
                let mut entries = vec![("a", "the answer box"), ("k", "check the exercise"), ("h", "a hint"), ("s", solution), ("n", next), ("p", "the last one"), ("c", "contents")];
                entries.retain(|(k, _)| *k != "a" || self.answered());
                (title, entries)
            }
            'T' => ("Space T · the tour", vec![("n", "the next step"), ("p", "the last one"), ("t", "an example in the try box"), ("c", "the sections…")]),
            'l' => ("Space l · language", vec![("h", "what the name is (hover)"), ("d", "go to its definition"), ("f", "set out the cell (idyll fmt)")]),
            'g' => ("Space g · goals", vec![("g", "the goals pane"), ("p", "proof search on a goal"), ("t", "tactic mode on a goal")]),
            _ => {
                let mut entries = vec![("r", "run this cell"), ("R", "run every eval cell"), ("i", "this cell at each stage"), ("c", "cells…"), ("g", "goals…"), ("l", "language…")];
                if self.lesson.is_some() {
                    entries.push(("L", "the lesson…"));
                } else if self.walkthrough_of.is_some() {
                    entries.push(("L", "practice…"));
                }
                if self.tour.is_some() {
                    entries.push(("T", "the tour…"));
                }
                entries.push(("f", "open a file…"));
                if self.buffers.0.len() > 1 {
                    entries.push(("b", "the notebooks open…"));
                }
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
        let goal = match name {
            Some(n) => self.goals.iter().find(|g| g.name == n),
            None => self.goal_at_hand(),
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

    /// The text changed here, other than by the editor, and is to be
    /// saved and checked at once.
    fn settled(&mut self) {
        let now = Instant::now();
        self.dirty = Some(now.checked_sub(SETTLE).unwrap_or(now));
        self.fresh = false;
        self.tokens.clear();
        self.follow_text();
        self.follow = true;
    }

    /// The step of the tour the cursor is in, in a section's notebook.
    fn tour_step(&self) -> Option<usize> {
        tour::step_at(&self.notebook.text, self.tour?, self.cursor_byte().unwrap_or(0))
    }

    /// Put the cursor on step `n`'s heading, at the top of the screen, if
    /// it is in this notebook; and with the step in another section, open
    /// its notebook.
    fn go_to_step(&mut self, n: usize, step: &mut Step) {
        let Some(s) = STEPS.get(n) else { return };
        if self.tour != Some(s.section) {
            step.tour = Some(n);
        } else if !self.to_step(n) {
            self.message = format!("step {}'s heading, ## {}, is not in this notebook any more", n + 1, s.title);
        }
    }

    /// Put the cursor on step `n`'s heading, at the top of the screen:
    /// whether it is in this notebook.
    pub fn to_step(&mut self, n: usize) -> bool {
        let Some(at) = tour::heading_in(&self.notebook.text, n) else { return false };
        self.focus = Focus::Edit;
        self.open_near(at, Mode::Normal);
        self.follow = true;
        self.to_top = true;
        true
    }

    /// Whether `Space T n` and `Space T p` can go to step `n`: it is in
    /// another section's notebook, or its heading is in this one (a step
    /// whose heading the reader took out, or a later Idyll renamed, is gone
    /// past).
    fn step_is_there(&self, n: usize) -> bool {
        self.tour != Some(STEPS[n].section) || tour::heading_in(&self.notebook.text, n).is_some()
    }

    /// `Space T`, the tour's keys.
    fn tour_key(&mut self, key: KeyEvent, step: &mut Step) {
        let here = self.tour_step();
        match key.code {
            KeyCode::Char('n') => match here.and_then(|n| (n + 1..STEPS.len()).find(|&k| self.step_is_there(k))) {
                Some(k) => self.go_to_step(k, step),
                None => self.message = "that is the last step: the tour grows as Idyll does, and TUTORIAL.md has everything in detail".into(),
            },
            KeyCode::Char('p') => match here.and_then(|n| (0..n).rev().find(|&k| self.step_is_there(k))) {
                Some(k) => self.go_to_step(k, step),
                None => self.message = "that is the first step".into(),
            },
            KeyCode::Char('t') => step.requests.extend(self.offer_example()),
            KeyCode::Char('c') => self.sections = self.tour.map(tour::Sections::new),
            _ => {}
        }
    }

    /// `Space T t`, as the line REPL's `:try`: the step's next example of
    /// one line in the try box, to read, change and run, of those
    /// [`tour::offered`] says it can take (an example of more lines is in
    /// the step's cells). What to ask the worker.
    fn offer_example(&mut self) -> Option<Request> {
        let n = self.tour_step()?;
        let short = match tour::offered(n) {
            Ok(short) => short,
            Err(why) => {
                self.message = why;
                return None;
            }
        };
        let k = if self.tried.0 == Some(n) { self.tried.1 } else { 0 };
        self.tried = (Some(n), k + 1);
        self.answer_box.set(short[k % short.len()]);
        self.focus = Focus::Answer;
        self.type_of_box()
    }

    /// A key in the tour's try box: what is typed has its type asked as it
    /// is typed; `Enter` runs it, keeping it in the box; `Tab` goes on to
    /// the prompt, and `Esc` back to the document.
    fn try_key(&mut self, key: KeyEvent, step: &mut Step) {
        match key.code {
            KeyCode::Esc => self.focus = Focus::Edit,
            KeyCode::Tab => self.focus = Focus::Prompt,
            _ => {
                let before = self.answer_box.text().to_string();
                match self.answer_box.key(key) {
                    Said::Nothing => {}
                    Said::Leave => self.focus = Focus::Edit,
                    Said::Entry(entry) => {
                        self.answer_box.set(entry.clone());
                        if entry.starts_with(":t ") {
                            step.requests.push(Request::Prompt { entry });
                        } else if entry.starts_with(':') {
                            self.message = "the try box takes code (and :t E): Tab goes to the prompt, for the rest".into();
                        } else {
                            self.try_running += 1;
                            step.requests.push(Request::TryOut { entry });
                        }
                    }
                }
                if self.answer_box.text() != before {
                    step.requests.extend(self.type_of_box());
                }
            }
        }
    }

    /// Ask the worker the type of what is in the try box, if no question is
    /// out already (when it is answered, the box's text then is asked).
    fn type_of_box(&mut self) -> Option<Request> {
        let text = self.answer_box.text().trim().to_string();
        if text.is_empty() || text.starts_with(':') || self.box_asked.is_some() {
            return None;
        }
        self.box_asked = Some(text.clone());
        Some(Request::TypeOf { input: text })
    }

    /// What the worker said of the try box's text: kept if it is about the
    /// text as it is, and otherwise the box asked about again.
    fn typed_box(&mut self, input: String, said: Option<String>, tokens: Vec<Token>) -> Option<Request> {
        if self.box_asked.as_ref() == Some(&input) {
            self.box_asked = None;
        }
        // (the newest, whatever it is of: what the box's text still begins
        // with is coloured by it)
        self.try_tokens = Some((input.clone(), tokens));
        if input == self.answer_box.text().trim() {
            self.try_type = Some((input, said));
            None
        } else {
            self.type_of_box()
        }
    }

    fn the_lesson(&self) -> Option<&'static learn::Lesson> {
        let (which, n) = self.lesson?;
        which.course().lessons.get(n)
    }

    /// The course of the lesson this notebook is, or of the problem whose
    /// worked solution it is, or else the course on dependent types.
    fn the_course(&self) -> &'static learn::Course {
        self.lesson.or(self.walkthrough_of).map_or(Which::Types, |(w, _)| w).course()
    }

    /// Check the lesson's exercise.
    fn check_lesson(&mut self, step: &mut Step) {
        let Some(lesson) = self.the_lesson() else {
            self.message = format!("this notebook is not a lesson: :learn opens {}, and :practice {}", learn::NAME, learn::PRACTICE);
            return;
        };
        if lesson.kind == learn::Kind::Predict {
            self.note = Some(("the lesson".into(), "this one is answered in the box at the bottom: Tab or Space L a goes to it".into()));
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
            self.message = format!("this notebook is not a lesson: :learn opens {}, and :practice {}", learn::NAME, learn::PRACTICE);
            return;
        };
        match &lesson.answer {
            Some(Answer::Typed(want)) => {
                self.note = Some(("checking…".into(), String::new()));
                step.requests.push(Request::Check { generation: self.generation, steps: learn::live_typed_checks(said, want) });
            }
            Some(Answer::Said(yes, no)) => {
                let right = learn::says(said, yes, no);
                self.checked(right, if right { Vec::new() } else { vec![format!("not \"{said}\": think again, or Space L h for a hint")] });
            }
            None => self.note = Some(("the lesson".into(), "this one is checked with Space L k, not answered".into())),
        }
    }

    fn checked(&mut self, passed: bool, said: Vec<String>) {
        let Some(lesson) = self.the_lesson() else { return };
        let noun = self.the_course().noun;
        // (a practice problem's tests are many: what they came to, in a line)
        let said = if lesson.which == Which::Practice { learn::tests_said(lesson, passed, said) } else { said };
        if passed {
            let kept = self.progress.as_deref().and_then(|f| learn::mark_done_in(f, &lesson.id).err()).map(|e| format!("\n(it could not be kept as done: {e})")).unwrap_or_default();
            let next = if self.lesson.is_some_and(|(_, n)| n + 1 < self.the_course().lessons.len()) { format!("Space L n goes on to the next {noun}.") } else { format!("That was the last {noun}.") };
            let worked = if lesson.walkthrough.is_empty() { "" } else { "\nSpace L s opens a worked solution, to compare with yours." };
            self.note = Some(("done ✓".into(), format!("{}\n{}{worked}\n{next}{kept}", said.join("\n"), lesson.why).trim_start().to_string()));
        } else {
            self.note = Some(("not yet".into(), format!("{}\nSpace L h gives a hint.", said.join("\n"))));
        }
    }

    /// Whether the notebook is a lesson answered in its answer box, rather
    /// than in an exercise cell.
    fn answered(&self) -> bool {
        self.the_lesson().is_some_and(|l| l.kind == learn::Kind::Predict)
    }

    /// A key in the answer box: what is typed is checked as it is typed;
    /// `Tab` goes on to the prompt, and `Esc` or `Enter` back to the
    /// document, as nothing needs entering.
    fn answer_key(&mut self, key: KeyEvent, step: &mut Step) {
        match key.code {
            KeyCode::Esc | KeyCode::Enter => self.focus = Focus::Edit,
            KeyCode::Tab => self.focus = Focus::Prompt,
            // (the box keeps no history)
            KeyCode::Up | KeyCode::Down => {}
            _ => {
                let before = self.answer_box.text().to_string();
                if self.answer_box.key(key) == Said::Leave {
                    self.focus = Focus::Edit;
                }
                if self.answer_box.text() != before {
                    self.box_typed = Some(Instant::now());
                    step.requests.extend(self.check_live());
                }
            }
        }
        // the box left: what was said of it shows at once
        if self.focus != Focus::Answer && self.box_typed.take().is_some() {
            self.box_settled();
        }
    }

    /// Check the answer box, or the exercise, as it is now: at once for an
    /// answer in words, and on the worker for a type, if no check is out
    /// already (when that one is answered, the box's text then is checked);
    /// and the exercise when the code checks with no goals left. What to
    /// send the worker, if anything.
    fn check_live(&mut self) -> Option<Request> {
        let lesson = self.the_lesson()?;
        let text = self.answer_box.text().to_string();
        match &lesson.answer {
            _ if lesson.kind != learn::Kind::Predict => {
                let exercise = self.notebook.cells().iter().position(|c| c.id.as_deref() == Some("exercise"));
                let verdict = if !self.loaded || self.errors > 0 {
                    Verdict::Unfinished("the code does not check yet".into())
                } else if !self.goals.is_empty() {
                    let n = self.goals.len();
                    Verdict::Unfinished(if n == 1 { "a goal is still to fill".into() } else { format!("{n} goals are still to fill") })
                } else if let Some(why) = exercise.and_then(|i| learn::trusted(self.notebook.cell_text(i))) {
                    Verdict::Wrong(why)
                } else {
                    let steps = learn::checks(lesson);
                    self.box_asked = Some(String::new());
                    return Some(Request::Live { generation: self.generation, input: String::new(), steps });
                };
                self.box_asked = None;
                self.said_of_box(String::new(), verdict);
                None
            }
            Some(Answer::Said(yes, no)) => {
                let verdict = learn::heard(&text, yes, no);
                self.said_of_box(text, verdict);
                None
            }
            Some(Answer::Typed(want)) => {
                if text.trim().is_empty() {
                    self.box_said = Some((text, Verdict::Unfinished(String::new())));
                    return None;
                }
                if self.box_asked.is_some() {
                    return None;
                }
                self.box_asked = Some(text.clone());
                Some(Request::Live { generation: self.generation, input: text.clone(), steps: learn::live_typed_checks(text.trim(), want) })
            }
            None => None,
        }
    }

    /// What a live check came to: kept if it is about the box's text as it
    /// is, checked against the notebook as it is (or about the exercise as
    /// it was last loaded), and otherwise dropped, and the box checked
    /// again. What to send the worker, if anything.
    fn live(&mut self, generation: u64, input: String, verdict: Verdict) -> Option<Request> {
        if !self.answered() {
            if generation == self.generation {
                self.box_asked = None;
                self.said_of_box(input, verdict);
            }
            return None;
        }
        if self.box_asked.as_ref() == Some(&input) {
            self.box_asked = None;
        }
        if input == self.answer_box.text() && generation == self.generation {
            self.said_of_box(input, verdict);
            None
        } else {
            self.check_live()
        }
    }

    /// Keep what was said of the box, and, once the box has settled, the
    /// lesson as done if it is newly right (see [`View::box_settled`]).
    fn said_of_box(&mut self, input: String, verdict: Verdict) {
        // (a practice problem's tests are many: which failed, by its number)
        let verdict = match (self.the_lesson().filter(|l| l.which == Which::Practice), verdict) {
            (Some(l), Verdict::Wrong(why)) => Verdict::Wrong(learn::tests_said(l, false, vec![why]).join(" ")),
            (_, v) => v,
        };
        let was_right = matches!(&self.box_said, Some((i, Verdict::Right(_))) if *i == input);
        if !(was_right && matches!(verdict, Verdict::Right(_))) {
            self.box_kept = false;
        }
        self.box_said = Some((input, verdict));
        if self.box_typed.is_none() {
            self.box_settled();
        }
    }

    /// The box's text has stayed as it is (or the box was left): when what
    /// was said of it is right, and has not kept the lesson done yet, keep
    /// it done, as a right `:answer` or `Space L k` keeps it.
    fn box_settled(&mut self) {
        let text = self.answer_box.text();
        let Some((input, Verdict::Right(said))) = &self.box_said else { return };
        if self.box_kept || (self.answered() && input != text) {
            return;
        }
        let said = said.clone();
        self.box_kept = true;
        self.checked(true, said);
    }

    fn hint(&mut self) {
        let Some(lesson) = self.the_lesson() else { return };
        if lesson.hints.is_empty() {
            return;
        }
        let n = self.hints_shown.min(lesson.hints.len() - 1);
        self.hints_shown = n + 1;
        let more = if self.hints_shown < lesson.hints.len() { "Space L h again for another." } else { "Space L s shows a solution." };
        self.note = Some((format!("hint {} of {}", n + 1, lesson.hints.len()), format!("{}\n{more}", lesson.hints[n])));
    }

    fn solution(&mut self, step: &mut Step) {
        let Some(lesson) = self.the_lesson() else { return };
        if let Some((which, n)) = self.lesson.filter(|_| !lesson.walkthrough.is_empty()) {
            let course = which.course();
            match course.folder().ok_or_else(|| "there is no notebooks folder".to_string()).and_then(|f| course.walkthrough_in(&f, n).map_err(|e| e.to_string())) {
                Ok(path) => step.open = Some(path),
                Err(e) => self.message = format!("the worked solution could not be opened: {e}"),
            }
            return;
        }
        let what = if lesson.kind == learn::Kind::Predict { format!("In the answer box: {}", lesson.solution) } else { lesson.solution.trim_end().to_string() };
        self.note = Some(("a solution".into(), format!("{what}\n\n{}", lesson.why)));
    }

    /// Lesson `n` of this lesson's course, to open in place of this one.
    fn go_to_lesson(&mut self, n: usize, step: &mut Step) {
        let course = self.the_course();
        self.go_to_lesson_of(course, n, step);
    }

    /// Lesson `n` of `course`, to open in place of this notebook.
    fn go_to_lesson_of(&mut self, course: &learn::Course, n: usize, step: &mut Step) {
        match course.folder().ok_or_else(|| "there is no notebooks folder".to_string()).and_then(|f| course.open_in(&f, n).map_err(|e| e.to_string())) {
            Ok(path) => step.open = Some(path),
            Err(e) => self.message = format!("the lesson could not be opened: {e}"),
        }
    }

    fn lesson_key(&mut self, key: KeyEvent, step: &mut Step) {
        // a worked solution: on to the next problem, back to its own, or
        // the contents
        if let (None, Some((w, n))) = (self.lesson, self.walkthrough_of) {
            let c = w.course();
            match key.code {
                KeyCode::Char('n') if c.lessons.get(n + 1).is_some_and(|l| !l.walkthrough.is_empty()) => self.go_to_lesson_of(c, n + 1, step),
                KeyCode::Char('n') => self.message = "that was the last problem".into(),
                KeyCode::Char('p') => self.go_to_lesson_of(c, n, step),
                KeyCode::Char('c') => step.contents = Some(w),
                _ => self.message = "this is a worked solution: Space L p goes back to its problem".into(),
            }
            return;
        }
        match key.code {
            KeyCode::Char('k') => self.check_lesson(step),
            KeyCode::Char('a') if self.answered() => self.focus = Focus::Answer,
            KeyCode::Char('a') => self.message = "this lesson is answered in its exercise cell, which the box at the bottom follows: Space L k checks it".into(),
            KeyCode::Char('h') => self.hint(),
            KeyCode::Char('s') => self.solution(step),
            KeyCode::Char('c') => step.contents = Some(self.the_course().which),
            KeyCode::Char('n') => match self.lesson {
                Some((w, n)) if n + 1 < w.course().lessons.len() => self.go_to_lesson(n + 1, step),
                Some((w, _)) => self.message = format!("that is the last {}", w.course().noun),
                None => step.contents = Some(Which::Types),
            },
            KeyCode::Char('p') => match self.lesson {
                Some((_, n)) if n > 0 => self.go_to_lesson(n - 1, step),
                _ => self.message = format!("that is the first {}", self.the_course().noun),
            },
            _ => {}
        }
    }

    /// A finder over `catalog`, as it starts, held for the next key.
    fn fresh_picker(&self, catalog: &Catalog) -> Held {
        let picker = finder::Picker::new(catalog).jumps();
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
    fn finder_key(&mut self, key: KeyEvent, step: &mut Step) {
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
                    finder::Step::Jump(sought) => self.locate(sought, step),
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
                self.message = "Space i shows the cursor's cell at each stage of the compiler; put the cursor in a cell first, or :ir CODE".into();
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
                _ => Focus::Edit,
            };
        }
    }

    /// A key in the side pane: the viewer's, but `:`, which is the
    /// prompt's; or the goals pane's.
    fn side_key(&mut self, key: KeyEvent, step: &mut Step) {
        if key.code == KeyCode::Char(':') {
            self.focus = Focus::Prompt;
            self.prompt.set(":");
            return;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if matches!(self.side, Some(Side::Goals)) {
            self.goals_key(key, step);
            return;
        }
        let close = match self.side.as_mut() {
            Some(Side::Goals) => false,
            Some(Side::Ir(viewer)) => viewer.key(key),
            Some(Side::Waiting(..)) => matches!(key.code, KeyCode::Esc | KeyCode::Char('q')) || (ctrl && key.code == KeyCode::Char('c')),
            None => {
                self.focus = Focus::Edit;
                false
            }
        };
        if close {
            self.close_side();
        }
    }

    /// A key in the goals pane: `j` `k` choose a goal, `Enter` puts the
    /// cursor on it, `t` begins tactic mode on it, `p` searches for it, and
    /// the Space menu works as from the notebook.
    fn goals_key(&mut self, key: KeyEvent, step: &mut Step) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if self.space.is_some() || key.code == KeyCode::Char(' ') {
            self.space_key(key, step);
            return;
        }
        let n = self.goals.len();
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.close_side(),
            KeyCode::Char('c') if ctrl => self.close_side(),
            KeyCode::Tab => self.focus = Focus::Prompt,
            KeyCode::Down | KeyCode::Char('j') if n > 0 => self.goal_chosen = (self.goal_chosen + 1).min(n - 1),
            KeyCode::Up | KeyCode::Char('k') => self.goal_chosen = self.goal_chosen.saturating_sub(1),
            KeyCode::Home | KeyCode::Char('g') => self.goal_chosen = 0,
            KeyCode::End | KeyCode::Char('G') => self.goal_chosen = n.saturating_sub(1),
            KeyCode::Enter => match self.goals.get(self.goal_chosen).map(|g| g.span.0) {
                Some(at) => match self.notebook.cells().iter().position(|c| c.body.start <= at && at <= c.body.end) {
                    Some(cell) => {
                        self.open(Piece::Cell(cell), Where::Byte(at), Mode::Normal);
                        self.focus = Focus::Edit;
                    }
                    None => self.message = "that goal is in no cell".into(),
                },
                None => self.message = "there are no goals: write ?name where a part of the code is still to be written".into(),
            },
            KeyCode::Char('t') => match self.goals.get(self.goal_chosen).map(|g| g.name.clone()) {
                Some(name) => self.begin_proof(Some(&name)),
                None => self.message = "there are no goals to prove".into(),
            },
            KeyCode::Char('p') => self.search_goal(step),
            _ => {}
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> Step {
        let mut step = Step::default();
        self.message.clear();
        // the answer to the question about deleting, before anything else
        // takes the key: only `y` deletes, and any other key keeps it, and
        // is only the answer
        if let Some(path) = self.deleting.take() {
            if key.code == KeyCode::Char('y') && key.modifiers.is_empty() {
                self.delete(&path, &mut step);
            } else {
                self.message = format!("kept {}", file_name(&path));
            }
            return step;
        }
        // the hover card goes at the next key, which does what it does
        // (but Esc, which only closes it)
        if self.card.take().is_some() && key.code == KeyCode::Esc {
            return step;
        }
        if self.found.is_some() {
            self.found_key(key);
            return step;
        }
        if self.finder.is_some() {
            self.finder_key(key, &mut step);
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
        if let Some(sections) = self.sections.as_mut() {
            match sections.key(key) {
                tour::Picked::Nothing => {}
                tour::Picked::Close => self.sections = None,
                tour::Picked::Step(n) => {
                    self.sections = None;
                    self.go_to_step(n, &mut step);
                }
            }
            return step;
        }
        let ctrl_w = key.code == KeyCode::Char('w') && key.modifiers.contains(KeyModifiers::CONTROL);
        if std::mem::take(&mut self.window) {
            self.window_key(key);
            return step;
        }
        let normal = self.editor.as_ref().is_some_and(|e| e.mode == Mode::Normal);
        if ctrl_w && self.space.is_none() && (matches!(self.focus, Focus::Tree | Focus::Side) || (self.focus == Focus::Edit && normal)) {
            self.window = true;
            return step;
        }
        match self.focus {
            Focus::Edit if self.source.is_some() => self.source_key(key, &mut step),
            Focus::Edit => self.edit_key(key, &mut step),
            Focus::Prompt => self.prompt_key(key, &mut step),
            Focus::Answer if self.tour.is_some() => self.try_key(key, &mut step),
            Focus::Answer => self.answer_key(key, &mut step),
            Focus::Tree => self.tree_key(key, &mut step),
            Focus::Side => self.side_key(key, &mut step),
        }
        self.remember();
        step
    }

    /// The key after `Ctrl-w`, as Helix's window keys: `h` the pane to the
    /// left (the file tree, shown if it is not, from the notebook), `l` the
    /// one to the right (the side pane, when it is open), `w` (or `Ctrl-w`
    /// again) the next, round from the right to the left.
    fn window_key(&mut self, key: KeyEvent) {
        let side = self.side.is_some();
        let to = match (key.code, self.focus) {
            (KeyCode::Char('h') | KeyCode::Left, Focus::Side) => Focus::Edit,
            (KeyCode::Char('h') | KeyCode::Left, _) => Focus::Tree,
            (KeyCode::Char('l') | KeyCode::Right, Focus::Tree) => Focus::Edit,
            (KeyCode::Char('l') | KeyCode::Right, _) if side => Focus::Side,
            (KeyCode::Char('l') | KeyCode::Right, _) => Focus::Edit,
            (KeyCode::Char('w'), Focus::Tree) => Focus::Edit,
            (KeyCode::Char('w'), Focus::Side) if self.tree_shown() => Focus::Tree,
            (KeyCode::Char('w'), Focus::Side) => Focus::Edit,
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
        // the Space menu works from the tree as from the notebook
        if self.space.is_some() || key.code == KeyCode::Char(' ') {
            self.space_key(key, step);
            return;
        }
        let Some(tree) = self.tree.as_mut() else {
            self.focus = Focus::Edit;
            return;
        };
        match key.code {
            KeyCode::Esc => self.focus = Focus::Edit,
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
            // (Backspace is the Mac's delete key)
            KeyCode::Delete | KeyCode::Backspace => match tree.selected() {
                Some(r) if !r.folder && deletable(&r.path) => self.deleting = Some(r.path.clone()),
                _ => self.message = "only a notebook file can be deleted".into(),
            },
            _ => match tree.key(key) {
                Some(TreeStep::File(path)) => self.open_file(path, step),
                Some(TreeStep::Moved) | None => {}
            },
        }
    }

    /// Whether `path` is the notebook open.
    fn is_open(&self, path: &Path) -> bool {
        let same = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        same(path) == same(self.path())
    }

    /// Whether deleting `path` deletes the notebook open: not when it is
    /// only a link to it, which goes to the trash itself.
    fn deletes_open(&self, path: &Path) -> bool {
        path == self.notebook.path || (self.is_open(path) && !path.is_symlink())
    }

    /// Delete the notebook at `path`, chosen in the file tree: move it to
    /// the trash. The notebook open is saved first, so that the trash has
    /// all that was typed in it, and is left if it was deleted.
    fn delete(&mut self, path: &Path, step: &mut Step) {
        let open = self.deletes_open(path);
        let mut path = path.to_path_buf();
        if open {
            let before = self.notebook.path.clone();
            step.requests.extend(self.save_now());
            if std::fs::read_to_string(&self.notebook.path).ok().as_deref() != Some(&self.notebook.text) {
                self.message = format!("kept {}: what is open here could not be saved to it first", file_name(&path));
                return;
            }
            // (saving it may have named it from its heading)
            if self.notebook.path != before {
                path = self.notebook.path.clone();
            }
        }
        // a test's goes to a trash folder beside it, never in the real one
        let library = if cfg!(test) { None } else { crate::user_dirs::notebooks_dir() };
        match self.bin.delete(&path, library.as_deref()) {
            Ok(said) if open => step.deleted = Some(said),
            Ok(said) | Err(said) => self.message = said,
        }
        if let Some(tree) = self.tree.as_mut() {
            tree.refresh();
        }
    }

    /// Space, and the keys after it: the Space menu, from the notebook,
    /// the tree or the goals pane.
    fn space_key(&mut self, key: KeyEvent, step: &mut Step) {
        // a source buffer has no cells to make, run or prove
        if self.source.is_some() && self.space == Some(' ') && matches!(key.code, KeyCode::Char('c' | 'g' | 'r' | 'R' | 'i' | 'L' | 'T')) {
            self.space = None;
            self.message = "this file is open here to be read: cells, runs and goals are a notebook's (g p goes back to one)".into();
            return;
        }
        if self.source.is_some() && self.space == Some('l') && key.code == KeyCode::Char('f') {
            self.space = None;
            self.message = "this file is open here to be read, not set out".into();
            return;
        }
        match self.space.take() {
            None => {
                if key.code == KeyCode::Char(' ') {
                    self.space = Some(' ');
                }
            }
            Some('L') => self.lesson_key(key, step),
            Some('T') => self.tour_key(key, step),
            Some('l') => self.language_key(key, step),
            Some('g') => match key.code {
                KeyCode::Char('t') => self.begin_proof(None),
                KeyCode::Char('g') => self.open_goals(),
                KeyCode::Char('p') => self.search_goal(step),
                _ => {}
            },
            Some('c') => match key.code {
                KeyCode::Char('c') => self.new_cell_here(Kind::Code),
                KeyCode::Char('e') => self.new_cell_here(Kind::Run),
                KeyCode::Char('s') => self.new_cell_here(Kind::Sketch),
                KeyCode::Char('t') => self.new_prose(),
                KeyCode::Char('d') => self.delete_cell(),
                KeyCode::Char('u') => self.restore_cell(),
                KeyCode::Char('k') => match self.answer.clone() {
                    Some((entry, _, declares)) if !entry.starts_with(':') => {
                        self.new_cell(if declares { Kind::Code } else { Kind::Run }, &entry);
                        // (kept as it was typed: nothing more to type, and
                        // the cursor on its last character, as normal mode
                        // has it, not past it)
                        if let Some(e) = self.editor.as_mut() {
                            e.mode = Mode::Normal;
                            e.put_cursor(e.cursor().saturating_sub(1));
                        }
                    }
                    _ => self.message = "nothing typed at the prompt to keep yet".into(),
                },
                KeyCode::Char('o') => match self.selected_cell() {
                    Some(i) => step.external = Some(i),
                    None => self.message = "Space c o opens a cell in $EDITOR: put the cursor in one first".into(),
                },
                _ => {}
            },
            Some(_) => self.after_space(key, step),
        }
    }

    /// The key after Space.
    fn after_space(&mut self, key: KeyEvent, step: &mut Step) {
        match key.code {
                KeyCode::Char('c') => {
                    self.space = Some('c');
                    return;
                }
                KeyCode::Char('n') => step.new_notebook = true,
                KeyCode::Char('e') => self.toggle_tree(),
                KeyCode::Char('f') => self.picker = Some(Picker::new(&self.project())),
                KeyCode::Char('b') => self.pick_buffer(),
                KeyCode::Char('F') => self.open_finder(step),
                KeyCode::Char('i') => self.ir(None, step),
                KeyCode::Char('g') => {
                    self.space = Some('g');
                    return;
                }
                KeyCode::Char(c @ ('l' | 'L')) => {
                    self.space = Some(c);
                    return;
                }
                KeyCode::Char('T') if self.tour.is_some() => {
                    self.space = Some('T');
                    return;
                }
                KeyCode::Char('T') => self.message = "Space T is the tour's keys: :tour opens the tour".into(),
                KeyCode::Char('r') => match self.selected_cell().map(|i| (i, self.notebook.cells()[i].kind)) {
                    Some((i, Kind::Run)) => step.requests.extend(self.run(&[i])),
                    Some((_, Kind::Code)) => self.message = "this is a code cell, part of the module: Space r runs an eval cell (Space c e makes one), Space R runs them all".into(),
                    Some(_) => self.message = "Space r runs an eval cell; Space R runs them all".into(),
                    None => self.message = "Space r runs the eval cell the cursor is in: put the cursor in one first (Space R runs them all)".into(),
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

    /// Whether piece `k` fits on the screen whole, as the last frame drew it.
    fn fits(&self, k: usize) -> bool {
        match (self.rows.get(k), self.rows.get(k + 1)) {
            (Some(&top), Some(&next)) => next - top <= self.height,
            _ => true,
        }
    }

    /// Scroll by `by` rows, down or up, the cursor going with the screen:
    /// it stays on the row it was on, in whatever piece is there now.
    fn scroll_by(&mut self, by: isize) {
        let from = self.scroll;
        self.follow = false;
        // (where the pieces are is known from the last frame, if it drew
        // the pieces there are now)
        let Some(&total) = self.rows.last().filter(|_| self.rows.len() == self.pieces().len() + 1) else {
            self.scroll = (from as isize + by).max(0) as usize;
            return;
        };
        self.scroll = (from as isize + by).clamp(0, total.saturating_sub(self.height) as isize) as usize;
        let (Some(e), Some(&top), Some((spot, _))) = (self.editor.as_ref(), self.rows.get(self.selected), self.cursor_spot(self.width)) else { return };
        let (column, mode) = (e.position().1, e.mode);
        let row = ((top + spot) as isize + self.scroll as isize - from as isize).clamp(0, total.saturating_sub(1) as isize) as usize;
        let tops = &self.rows[..self.rows.len() - 1];
        let k = tops.iter().rposition(|&t| t <= row).unwrap_or(0);
        // the line drawn on that row (a cell's first row is its border, and
        // a line of prose may be wrapped to more than one)
        let Some(piece) = self.pieces().get(k).cloned() else { return };
        let into = (row - tops[k]).saturating_sub(usize::from(matches!(piece, Piece::Cell(_))));
        let mut line = 0;
        let mut below = 0;
        for (n, rows) in self.piece_rows(k, &piece, self.width).iter().enumerate() {
            below += rows.len();
            line = n;
            if into < below {
                break;
            }
        }
        if k != self.selected {
            self.open_piece_in(k, Where::First(0), mode);
            self.follow = false;
        }
        if let Some(e) = self.editor.as_mut() {
            e.put_line_col(line, column);
        }
    }

    fn prompt_key(&mut self, key: KeyEvent, step: &mut Step) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if key.code == KeyCode::Char('f') && ctrl {
            self.open_finder(step);
            return;
        }
        // Ctrl-c at an empty prompt leaves the notebook, as `:q` does (but
        // in tactic mode, where it only leaves the prompt)
        if key.code == KeyCode::Char('c') && ctrl && self.prompt.text().is_empty() && self.proof.is_none() {
            step.quit = true;
            return;
        }
        match self.prompt.key(key) {
            Said::Nothing => {}
            Said::Leave => self.focus = Focus::Edit,
            Said::Entry(entry) if self.proof.is_some() && entry != ":q" && entry != ":quit" => self.tactic_entry(&entry, step),
            Said::Entry(entry) => match entry.as_str() {
                ":q" | ":quit" => step.quit = true,
                ":config" | ":settings" => match crate::user_dirs::config_to_edit() {
                    Ok(file) => step.edit_file = Some(file),
                    Err(why) => self.message = why,
                },
                ":bn" | ":bnext" | ":buffer-next" => step.buffer = Some(BufferMove::Next),
                ":bp" | ":bprev" | ":buffer-previous" => step.buffer = Some(BufferMove::Previous),
                ":bc" | ":bclose" | ":buffer-close" => step.buffer = Some(BufferMove::Close),
                ":tactic" => self.begin_proof(None),
                _ if entry.starts_with(":tactic ") => self.begin_proof(Some(entry[8..].trim())),
                ":check" => self.check_lesson(step),
                ":hint" => self.hint(),
                ":solution" => self.solution(step),
                ":next" if self.tour.is_some() => self.tour_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE), step),
                ":back" if self.tour.is_some() => self.tour_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE), step),
                ":try" if self.tour.is_some() => step.requests.extend(self.offer_example()),
                ":tour" => self.go_to_step(0, step),
                // (the line REPL's way out of its tour: here the tour is its
                // notebooks, left as any notebook is)
                ":tour off" | ":tour end" | ":tour stop" if self.tour.is_some() => self.message = "the tour is these notebooks: leave it with :q, or open another notebook with Space f".into(),
                ":tour off" | ":tour end" | ":tour stop" => self.message = "this notebook is not in the tour: :tour opens it".into(),
                _ if entry.starts_with(":tour ") => {
                    let what = entry[6..].trim();
                    match (Section::named(what).and_then(Section::first), what.parse::<usize>()) {
                        (Some(n), _) => self.go_to_step(n, step),
                        (None, Ok(n)) if n >= 1 && n <= STEPS.len() => self.go_to_step(n - 1, step),
                        _ => self.message = format!(":tour N goes to step N, from 1 to {}, and :tour grades (or basics, dependent, matching, effects, modules) to where a section starts", STEPS.len()),
                    }
                }
                ":next" => self.lesson_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE), step),
                ":back" => self.lesson_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE), step),
                _ if let Some((which, rest)) = super::start::course_command(&entry) => {
                    let c = which.course();
                    match rest {
                        "" | "contents" => step.contents = Some(which),
                        n => match n.parse::<usize>() {
                            Ok(n) if n >= 1 && n <= c.lessons.len() => self.go_to_lesson_of(c, n - 1, step),
                            _ => self.message = format!(":{} N opens {} N, from 1 to {}", c.command, c.noun, c.lessons.len()),
                        },
                    }
                }
                _ if entry.starts_with(":answer ") => self.answer_lesson(entry[8..].trim(), step),
                _ if entry.starts_with(":w ") => step.move_to = Some(PathBuf::from(entry[3..].trim())),
                ":ir" => self.ir(Some(""), step),
                _ if entry.starts_with(":ir ") => self.ir(Some(&entry[4..]), step),
                _ if entry.starts_with(':') && !entry.starts_with(":t ") => {
                    self.message = format!("{entry}: the notebook's prompt takes code, :t E, :ir CODE, :tactic ?goal, :w PATH, :learn, :answer, :tour and :q");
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
        let boxed = if self.lesson.is_some() || self.tour.is_some() { 3 } else { 0 };
        let [header, body, answer, answer_box, prompt, hints] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(3),
            Constraint::Length(below.len() as u16),
            Constraint::Length(boxed),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(area);
        self.draw_header(frame, header);
        // the tree on the left, when it is shown and there is room for it
        let current = self.path().to_path_buf();
        let body = match self.tree.as_mut().filter(|_| self.tree_shown && body.width >= 48) {
            Some(tree) => {
                let w = (body.width / 4).clamp(20, 36);
                let [left, right] = Layout::horizontal([Constraint::Length(w), Constraint::Min(8)]).areas(body);
                tree.draw(frame, left, self.focus == Focus::Tree, &current, self.plain);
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
        if self.tour.is_some() {
            self.draw_try_box(frame, answer_box);
        } else if boxed > 0 {
            self.draw_answer_box(frame, answer_box);
        }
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
        self.draw_card(frame, body);
        self.draw_completion(frame, body);
        self.draw_found(frame, over);
        if let Some(picker) = self.picker.as_mut() {
            picker.draw(frame, over, self.plain);
        }
        if let Some(sections) = &self.sections {
            // over everything but the hints, which say its keys
            sections.draw(frame, Rect { height: area.height.saturating_sub(1), ..area }, self.plain);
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
            Some(Side::Goals) => self.draw_goals(frame, area, on),
            Some(Side::Waiting(_, title)) => {
                let title = format!(" :ir {} ", finder::truncate(title, (area.width as usize).saturating_sub(10).max(8)));
                self.draw_waiting(frame, area, &title, "a moment: the compiler is at work");
            }
            None => {}
        }
    }

    /// The hover card, floating under its anchor (or over it, when there is
    /// no room under), within `over`.
    fn draw_card(&self, frame: &mut Frame, over: Rect) {
        let lines = match &self.card {
            Some(Card::Shown(lines)) => lines.clone(),
            Some(Card::Waiting(_)) => vec![Line::styled("a moment…", self.dim())],
            None => return,
        };
        let most_w = (over.width as usize).saturating_sub(2).min(80);
        // long lines wrapped, at spaces
        let mut shown: Vec<Line<'static>> = Vec::new();
        for l in lines {
            let text: String = l.spans.iter().map(|s| s.content.as_ref()).collect();
            if text.chars().count() + 4 <= most_w {
                shown.push(l);
            } else {
                let style = l.spans.first().map_or(l.style, |s| s.style.patch(l.style));
                shown.extend(wrap(&text, most_w.saturating_sub(4).max(8)).into_iter().map(|t| Line::styled(t, style)));
            }
        }
        let most_h = (over.height as usize).saturating_sub(2).min(14);
        if shown.len() > most_h.saturating_sub(2) {
            let n = shown.len() - most_h.saturating_sub(3);
            shown.truncate(most_h.saturating_sub(3));
            shown.push(Line::styled(format!("… {n} more lines"), self.dim()));
        }
        let width = (shown.iter().map(Line::width).max().unwrap_or(0) + 4).clamp(16, most_w.max(16)) as u16;
        let height = shown.len() as u16 + 2;
        if width > over.width || height > over.height {
            return;
        }
        let (ax, ay) = self.anchor.unwrap_or((over.x + 2, over.y));
        let x = ax.min(over.x + over.width - width).max(over.x);
        let y = if ay + 1 + height <= over.y + over.height { ay + 1 } else { ay.saturating_sub(height).max(over.y) };
        let rect = Rect { x, y, width, height };
        frame.render_widget(ratatui::widgets::Clear, rect);
        let block = Block::bordered().border_type(BorderType::Rounded).border_style(self.accent());
        let inner = block.inner(rect);
        frame.render_widget(block, rect);
        frame.render_widget(Paragraph::new(shown), Rect { x: inner.x + 1, width: inner.width.saturating_sub(1), ..inner });
    }

    /// Completion's pop-up, under the editor's cursor (or over it, when
    /// there is no room under), lined up with the word being written: each
    /// offer and its type, the chosen one marked.
    fn draw_completion(&self, frame: &mut Frame, over: Rect) {
        let offered = self.offered();
        let (Some(c), Some((ax, ay)), Some(at)) = (self.completing.as_ref(), self.anchor, self.cursor_in_file()) else { return };
        if offered.is_empty() || self.focus != Focus::Edit || self.editor.as_ref().is_none_or(|e| e.mode != Mode::Insert) {
            return;
        }
        const ROWS: usize = 8;
        let most_w = (over.width as usize).min(72);
        let label_w = offered.iter().map(|o| o.label.chars().count()).max().unwrap_or(0).min(32);
        let first = c.chosen.saturating_sub(ROWS - 1);
        let lines: Vec<Line<'static>> = offered
            .iter()
            .enumerate()
            .skip(first)
            .take(ROWS)
            .map(|(i, o)| {
                let label = finder::truncate(&o.label, label_w);
                let room = most_w.saturating_sub(label_w + 6);
                let detail = o.detail.as_deref().map(|d| finder::truncate(without_implicits(d), room)).unwrap_or_default();
                let row = format!(" {label:<label_w$}  {detail}");
                if i == c.chosen {
                    Line::styled(row, self.accent().bold().add_modifier(Modifier::REVERSED))
                } else {
                    Line::from(vec![Span::raw(format!(" {label:<label_w$}  ")), Span::styled(detail, self.dim())])
                }
            })
            .collect();
        let width = (lines.iter().map(Line::width).max().unwrap_or(0) + 1).min(most_w) as u16;
        let height = lines.len() as u16;
        if width == 0 || width > over.width || height > over.height {
            return;
        }
        let back = self.notebook.text.get(c.start..at).map_or(0, |t| Span::raw(t).width()) as u16 + 1;
        let x = ax.saturating_sub(back).min(over.x + over.width - width).max(over.x);
        let y = if ay + 1 + height <= over.y + over.height { ay + 1 } else { ay.saturating_sub(height).max(over.y) };
        let rect = Rect { x, y, width, height };
        frame.render_widget(ratatui::widgets::Clear, rect);
        frame.render_widget(Paragraph::new(lines).style(self.style(Style::new().bg(Color::DarkGray))), rect);
    }

    /// Proof search's picker, floating over the notebook.
    fn draw_found(&self, frame: &mut Frame, over: Rect) {
        let Some(found) = &self.found else { return };
        let area = finder::popup(over);
        let wanted = match found {
            Found::Searching(_) => 3,
            Found::Terms { terms, .. } => terms.len() as u16 + 3,
        };
        let area = Rect { height: area.height.min(16).min(wanted), ..area };
        match found {
            Found::Searching(goal) => self.draw_waiting(frame, area, &format!(" Proof search · ?{goal} "), "a moment: searching, and checking each term found"),
            Found::Terms { goal, terms, chosen } => {
                frame.render_widget(ratatui::widgets::Clear, area);
                let s = if terms.len() == 1 { "" } else { "s" };
                let title = format!(" Proof search · ?{goal} · {} term{s} the checker takes ", terms.len());
                let block = Block::bordered().border_type(BorderType::Rounded).border_style(self.accent()).title(Line::styled(title, self.style(Style::new().bold())));
                let inner = block.inner(area);
                frame.render_widget(block, area);
                let room = (inner.height as usize).saturating_sub(1).max(1);
                let first = chosen.saturating_sub(room - 1);
                let mut lines: Vec<Line<'static>> = terms
                    .iter()
                    .enumerate()
                    .skip(first)
                    .take(room)
                    .map(|(i, t)| {
                        let t = finder::truncate(t, (inner.width as usize).saturating_sub(4).max(8));
                        if i == *chosen { Line::styled(format!("▸ {t}"), self.accent().bold().add_modifier(Modifier::REVERSED)) } else { Line::raw(format!("  {t}")) }
                    })
                    .collect();
                lines.push(Line::styled(" ↑↓ choose · Enter fill the goal · Esc close", self.dim()));
                frame.render_widget(Paragraph::new(lines), inner);
            }
        }
    }

    /// The goals pane in `area`: each goal, its type and what is in scope
    /// there, the chosen one marked.
    fn draw_goals(&self, frame: &mut Frame, area: Rect, on: bool) {
        frame.render_widget(ratatui::widgets::Clear, area);
        let border = if on { self.accent() } else { self.dim() };
        let n = self.goals.len();
        let title = format!(" goals · {n} ");
        let block = Block::bordered().border_type(BorderType::Rounded).border_style(border).title(Line::styled(title, self.style(Style::new().bold())));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let inner = Rect { x: inner.x + 1, width: inner.width.saturating_sub(1), ..inner };
        let w = (inner.width as usize).max(8);
        let mut lines: Vec<Line<'static>> = Vec::new();
        let mut top_of_chosen = 0;
        if self.goals.is_empty() {
            for l in wrap("No goals. A goal, ?name, is a part of the code not written yet: the checker says what type is wanted there and what is in scope.", w) {
                lines.push(Line::styled(l, self.dim()));
            }
        }
        let chosen = self.goal_chosen.min(n.saturating_sub(1));
        for (i, g) in self.goals.iter().enumerate() {
            if i == chosen {
                top_of_chosen = lines.len();
            }
            let here = i == chosen;
            let head = self.style(Style::new().fg(Color::Yellow).bold());
            let head = if here && on { head.add_modifier(Modifier::REVERSED) } else { head };
            let mark = if here { "▸ " } else { "  " };
            for (k, l) in wrap(&format!("?{} : {}", g.name, g.ty), w.saturating_sub(2)).into_iter().enumerate() {
                lines.push(Line::from(vec![Span::styled(if k == 0 { mark } else { "  " }, self.accent()), Span::styled(l, head)]));
            }
            let line = self.notebook.text.get(..g.span.0).map_or(0, |t| t.matches('\n').count() + 1);
            let cell = self.notebook.cells().iter().position(|c| c.body.start <= g.span.0 && g.span.0 <= c.body.end);
            let whose = match cell.and_then(|c| self.notebook.cells()[c].id.clone()) {
                Some(id) => format!("    line {line} · cell {id}"),
                None => format!("    line {line}"),
            };
            lines.push(Line::styled(whose, self.dim()));
            for (x, t) in &g.context {
                for l in wrap(&format!("{x} : {t}"), w.saturating_sub(4)) {
                    lines.push(Line::raw(format!("    {l}")));
                }
            }
            lines.push(Line::default());
        }
        // the chosen goal kept on screen
        let h = inner.height as usize;
        let skip = if top_of_chosen + 3 > h { top_of_chosen + 3 - h } else { 0 };
        let lines: Vec<Line<'static>> = lines.into_iter().skip(skip).collect();
        let footer = Line::styled("Enter go · t tactic mode · p search", self.dim());
        if h > 2 {
            frame.render_widget(Paragraph::new(lines), Rect { height: inner.height - 1, ..inner });
            frame.render_widget(Paragraph::new(footer), Rect { y: inner.y + inner.height - 1, height: 1, ..inner });
        } else {
            frame.render_widget(Paragraph::new(lines), inner);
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
        if let Some(s) = &self.source {
            let name = s.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let (from, where_) = match super::tree::surroundings(&s.path) {
                (_, Some(label)) => (label, s.path.strip_prefix(super::tree::surroundings(&s.path).0).map_or_else(|_| s.path.display().to_string(), |p| p.display().to_string())),
                (root, None) => (root.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()), s.path.strip_prefix(&root).map_or_else(|_| s.path.display().to_string(), |p| p.display().to_string())),
            };
            let mut left = vec![Span::styled(format!(" {name} "), self.style(Style::new().bold())), Span::styled(format!("· {from} · {where_} · read-only"), self.dim())];
            if self.buffers.0.len() > 1 {
                left.push(Span::styled(format!(" · {} of {} open", self.buffers.1 + 1, self.buffers.0.len()), self.dim()));
            }
            let (line, col) = s.position();
            frame.render_widget(Paragraph::new(Line::from(left)), area);
            frame.render_widget(Paragraph::new(Line::styled(format!("{line}:{col} "), self.dim())).right_aligned(), area);
            return;
        }
        let name = self.notebook.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let mut left = vec![
            Span::styled(format!(" {} ", self.notebook.title()), self.style(Style::new().bold())),
            Span::styled(format!("· {name}"), self.dim()),
        ];
        if self.buffers.0.len() > 1 {
            left.push(Span::styled(format!(" · {} of {} open", self.buffers.1 + 1, self.buffers.0.len()), self.dim()));
        }
        if let (Some((w, n)), Some(lesson)) = (self.lesson, self.the_lesson()) {
            let done = self.progress.as_deref().is_some_and(|f| learn::done_in(f).contains(&lesson.id));
            let c = w.course();
            // (the practice set's problems come first, and its lessons on
            // the ideas they use after them)
            let problems = c.lessons.iter().filter(|l| !l.walkthrough.is_empty()).count();
            let place = match w {
                Which::Practice if lesson.walkthrough.is_empty() => " · a lesson of the practice set".to_string(),
                Which::Practice => format!(" · problem {} of {problems}", n + 1),
                Which::Types => format!(" · {} {} of {}", c.noun, n + 1, c.lessons.len()),
            };
            left.push(Span::styled(place, self.dim()));
            if done {
                left.push(Span::styled(" · done ✓", self.style(Style::new().fg(Color::Green))));
            }
        }
        if let (Some(section), Some(n)) = (self.tour, self.tour_step()) {
            left.push(Span::styled(format!(" · tour · step {} of {} · {}", n + 1, STEPS.len(), section.title()), self.dim()));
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
        self.width = area.width as usize;
        if let Some(s) = self.source.as_mut() {
            let cursor = s.draw(frame, area, self.focus == Focus::Edit);
            if let Some(at) = cursor {
                frame.set_cursor_position(at);
            }
            self.anchor = cursor;
            return;
        }
        let width = area.width;
        if width < 8 {
            return;
        }
        let laid = self.lay_out(width);
        self.rows = laid.iter().scan(0, |y, (_, h, _)| { let top = *y; *y += h; Some(top) }).collect();
        self.rows.push(laid.iter().map(|(_, h, _)| *h).sum());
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
                Piece::Prose(_) if k == self.selected && self.editing_prose() => {
                    Paragraph::new(lines.clone()).render(rect, &mut page);
                    self.draw_prose_selection(rect, &mut page);
                }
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
        // a step of the tour gone to: its heading at the top
        if std::mem::take(&mut self.to_top)
            && let (Some((row, _)), Some((top, _))) = (self.cursor_spot(width as usize), chosen)
        {
            self.scroll = top + row;
        }
        if std::mem::take(&mut self.scroll_to_end) {
            self.scroll = total.saturating_sub(self.height);
        }
        // the line being edited stays on screen
        let spot = self.cursor_spot(width as usize).filter(|_| self.focus == Focus::Edit);
        if let (Some((row, _)), Some((top, _))) = (spot, chosen) {
            let row = top + row;
            if row < self.scroll {
                self.scroll = row.saturating_sub(1);
            } else if row >= self.scroll + self.height {
                self.scroll = row + 2 - self.height.min(row + 2);
            }
        }
        self.scroll = self.scroll.min(total.saturating_sub(self.height));
        // the editor's cursor, where it is on the screen
        let cursor = spot.and_then(|(row, col)| {
            let (top, _) = chosen?;
            let y = (top + row).checked_sub(self.scroll)?;
            (y < self.height).then(|| (area.x + col as u16, area.y + y as u16))
        });
        if let Some(at) = cursor {
            frame.set_cursor_position(at);
        }
        // where a card goes: under the cursor, or the first line of the
        // piece it is in (inside a cell's box)
        self.anchor = cursor.or_else(|| {
            let (top, _) = chosen?;
            let boxed = usize::from(!self.prose_edit);
            let y = (top + boxed).checked_sub(self.scroll)?;
            (y < self.height).then(|| (area.x + 1 + boxed as u16, area.y + y as u16))
        });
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
                Piece::Prose(_) => {
                    let lines: Vec<Line<'static>> = self.piece_rows(k, &piece, width as usize).concat();
                    let h = lines.len().max(1) + 1;
                    out.push((piece, h, lines));
                }
                Piece::Cell(i) => {
                    let lines = self.code(i, width.saturating_sub(4) as usize);
                    let mut h = 2 + lines.len().max(1) + self.diag_lines(i, width.saturating_sub(4) as usize).len();
                    if self.notebook.cells()[i].kind == Kind::Run {
                        h += 1 + self.output_lines(i).len();
                    }
                    out.push((piece, h + 1, lines));
                }
            }
        }
        out
    }

    /// Prose, each of its lines wrapped to `width`, its indent kept: a
    /// heading bold and coloured, and code between backticks coloured, but
    /// for line `raw` (the cursor's), drawn as it is written.
    fn prose(&self, text: &str, width: usize, raw: Option<usize>) -> Vec<Vec<Line<'static>>> {
        let width = width.max(8);
        let mut out = Vec::new();
        for (n, line) in text.split('\n').enumerate() {
            let line = line.strip_suffix('\r').unwrap_or(line);
            if raw == Some(n) {
                out.push(wrap_at(line, width).into_iter().map(|(_, piece)| Line::from(vec![Span::raw(" "), Span::raw(piece)])).collect());
                continue;
            }
            let heading = line.starts_with('#');
            let shown = if heading { line.trim_start_matches('#').trim_start() } else { line };
            let mut rows = Vec::new();
            // (code between backticks may be wrapped in the middle, and goes
            // on on the next row)
            let mut in_code = false;
            for (_, piece) in wrap_at(shown, width) {
                let mut spans = vec![Span::raw(" ")];
                if heading {
                    spans.push(Span::styled(piece, self.style(Style::new().bold().fg(Color::Cyan)).add_modifier(Modifier::BOLD)));
                } else {
                    let starts_in_code = in_code;
                    in_code ^= piece.matches('`').count() % 2 == 1;
                    for (i, bit) in piece.split('`').enumerate() {
                        if (i % 2 == 1) != starts_in_code {
                            spans.push(Span::styled(bit.to_string(), self.style(Style::new().fg(Color::Yellow))));
                        } else {
                            spans.extend(self.linked(bit));
                        }
                    }
                }
                rows.push(Line::from(spans));
            }
            out.push(rows);
        }
        out
    }

    /// Each line of piece `k` of [`View::pieces`], as the rows it is drawn
    /// in at `width`, the notebook's: a cell's code a row a line, and
    /// prose wrapped, the cursor's line as written while it is in it.
    fn piece_rows(&self, k: usize, piece: &Piece, width: usize) -> Vec<Vec<Line<'static>>> {
        match piece {
            Piece::Prose(_) if k == self.selected && self.editing_prose() => {
                let line = self.editor.as_ref().map(CellEditor::line);
                self.prose(&self.notebook.text[self.prose_range.clone()], width.saturating_sub(2), line)
            }
            Piece::Prose(r) => self.prose(&self.notebook.text[r.clone()], width.saturating_sub(2), None),
            Piece::Cell(i) => self.code(*i, width.saturating_sub(4)).into_iter().map(|l| vec![l]).collect(),
        }
    }

    /// Where the cursor is drawn in its piece: the row, from the piece's
    /// first, and the column, from the notebook's left edge. In prose it is
    /// on its line as written, wrapped; in a cell, inside the box.
    fn cursor_spot(&self, width: usize) -> Option<(usize, usize)> {
        let e = self.editor.as_ref()?;
        let (line, col) = e.position();
        if !self.prose_edit {
            return Some((1 + line, 2 + col.min(width.saturating_sub(4))));
        }
        let text = &self.notebook.text[self.prose_range.clone()];
        let above: usize = self.piece_rows(self.selected, &Piece::Prose(self.prose_range.clone()), width).iter().take(line).map(Vec::len).sum();
        let shown = text.split('\n').nth(line).unwrap_or("");
        let shown = shown.strip_suffix('\r').unwrap_or(shown);
        let (row, into) = prose_place(shown, true, width.saturating_sub(2), col);
        Some((above + row, (1 + into).min(width.saturating_sub(1))))
    }

    /// Prose with its links (`[text](target)`) drawn as links: the text
    /// underlined and coloured, the target dim, so that the line keeps its
    /// width. (A link cut where the line wraps is drawn plain.)
    fn linked(&self, text: &str) -> Vec<Span<'static>> {
        let found = super::link::links(text);
        if found.is_empty() {
            return vec![Span::raw(text.to_string())];
        }
        let chars: Vec<char> = text.chars().collect();
        let take = |r: std::ops::Range<usize>| chars[r].iter().collect::<String>();
        let mut out = Vec::new();
        let mut at = 0;
        for link in found {
            out.push(Span::raw(take(at..link.at.start)));
            // (the `(` before the target)
            let paren = link.at.end - link.target.chars().count() - 2;
            out.push(Span::styled(take(link.at.start..paren), self.style(Style::new().fg(Color::Cyan).add_modifier(Modifier::UNDERLINED))));
            out.push(Span::styled(take(paren..link.at.end), self.dim()));
            at = link.at.end;
        }
        out.push(Span::raw(take(at..chars.len())));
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
        // (only the last line break, as the editor has it, so that a blank
        // last line is drawn where the cursor can be on it)
        let text = self.notebook.cell_text(cell);
        let text = text.strip_suffix('\n').map_or(text, |t| t.strip_suffix('\r').unwrap_or(t));
        let tokens: &[Token] = if self.plain { &[] } else { self.tokens.get(cell).map_or(&[], Vec::as_slice) };
        let mut out = Vec::new();
        let mut at = 0;
        for line in text.split('\n') {
            let start = at;
            let end = start + line.len();
            at = end + 1;
            let line = line.trim_end_matches('\r');
            let here: Vec<Token> = tokens
                .iter()
                .filter(|((s, e), _)| *e > start && *s < end)
                .map(|&((s, e), ty)| ((s.max(start) - start, e.min(end) - start), ty))
                .collect();
            let mut l = Line::from(coloured(line, &here));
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
                // (what is out of date is dim, and nothing is painted in a
                // notebook drawn plain)
                let paint = !self.notebook.stale(cell) && !self.plain;
                let style = if self.notebook.stale(cell) { self.dim() } else { Style::default() };
                let lines: Vec<Line<'static>> =
                    text.trim_end_matches('\n').split('\n').map(|l| if paint { Line::from(paint::said(l)) } else { Line::styled(l.to_string(), style) }).collect();
                if lines.is_empty() { vec![Line::default()] } else { lines }
            }
        }
    }

    fn editing_prose(&self) -> bool {
        self.prose_edit && self.editor.is_some() && self.focus == Focus::Edit
    }

    /// What is selected in the prose being edited, drawn in `rect` (where
    /// the prose is) reversed: on the cursor's line, each character as
    /// written; on the others, as near each as the prose shown has it.
    fn draw_prose_selection(&self, rect: Rect, buf: &mut Buffer) {
        let Some(e) = self.editor.as_ref() else { return };
        let Some((lo, hi)) = e.selection() else { return };
        let width = rect.width as usize;
        let text = &self.notebook.text[self.prose_range.clone()];
        let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
        let tops: Vec<usize> = self.piece_rows(self.selected, &Piece::Prose(self.prose_range.clone()), width).iter().scan(0, |y, rows| { let top = *y; *y += rows.len(); Some(top) }).collect();
        for at in lo..hi {
            let (line, col) = e.line_col(at);
            let (Some(shown), Some(top)) = (lines.get(line), tops.get(line)) else { continue };
            let (row, into) = prose_place(shown, line == e.line(), width.saturating_sub(2), col);
            let (x, y) = (1 + into, top + row);
            if x < width
                && y < rect.height as usize
                && let Some(c) = buf.cell_mut((rect.x + x as u16, rect.y + y as u16))
            {
                c.set_style(Style::new().add_modifier(Modifier::REVERSED));
            }
        }
    }

    fn draw_cell(&self, cell: usize, code: Vec<Line<'static>>, rect: Rect, buf: &mut Buffer) {
        let c = &self.notebook.cells()[cell];
        let chosen = self.selected_cell() == Some(cell);
        let editing = self.editor.as_ref().filter(|e| e.cell == cell && !self.prose_edit && self.focus == Focus::Edit);
        // the cell the cursor is in is bright; the others dim
        let border = if chosen { self.style(Style::new().fg(Color::Cyan).bold()) } else { self.dim() };
        let (kind, ty) = match c.kind {
            Kind::Code => ("idyll", BorderType::Rounded),
            Kind::Run => ("eval", BorderType::Rounded),
            Kind::Sketch => ("sketch", BorderType::LightDoubleDashed),
        };
        let mut title = format!(" {kind}");
        if let Some(id) = &c.id {
            title.push_str(&format!(" · {id}"));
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
        // what the checker said: each place underlined, while the cell is
        // as it was checked, and each message under the code
        if self.fresh {
            let text = self.notebook.cell_text(cell);
            for d in self.diags_of(cell) {
                let colour = match d.level {
                    Level::Error => Color::Red,
                    Level::Warning => Color::Yellow,
                    Level::Goal => Color::Magenta,
                };
                let mark = self.style(Style::new().fg(colour)).add_modifier(Modifier::UNDERLINED);
                let (s, e) = d.span;
                let e = if e > s { e } else { text[s.min(text.len())..].chars().next().map_or(s, |c| s + c.len_utf8()) };
                let Some(part) = text.get(s..e.min(text.len())) else { continue };
                let line = text[..s].matches('\n').count();
                let mut col = text[..s].rsplit('\n').next().map_or(0, |l| l.chars().count());
                let mut row = line;
                for ch in part.chars() {
                    if ch == '\n' {
                        row += 1;
                        col = 0;
                        continue;
                    }
                    if (row as u16) < code_h.min(inner.height)
                        && (col as u16) < inner.width
                        && let Some(c) = buf.cell_mut((inner.x + col as u16, inner.y + row as u16))
                    {
                        c.set_style(mark);
                    }
                    col += 1;
                }
            }
        }
        let diags = self.diag_lines(cell, inner.width.saturating_sub(1) as usize);
        let code_h = if diags.is_empty() || inner.height <= code_h {
            code_h
        } else {
            let h = (diags.len() as u16).min(inner.height - code_h);
            Paragraph::new(diags).render(Rect { y: inner.y + code_h, height: h, ..inner }, buf);
            code_h + h
        };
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
            // each error placed in its cell is said there: here, only where
            _ if self.errors > 0 && self.elsewhere == 0 && self.fresh && self.diagnostics.iter().any(|d| d.level == Level::Error) => {
                out.push(rule("what is wrong with the code, under each cell"));
                let errors: Vec<&Diag> = self.diagnostics.iter().filter(|d| d.level == Level::Error).collect();
                for d in errors.iter().take(most - 1) {
                    let line = format!(" line {}: {}", d.line, d.message);
                    out.push(Line::raw(finder::truncate(&line, (width as usize).saturating_sub(1).max(8))));
                }
                if errors.len() > most - 1 {
                    out.push(Line::styled(format!(" … {} more", errors.len() - (most - 1)), self.dim()));
                }
                return out;
            }
            _ if self.errors > 0 => ("what is wrong with the code".to_string(), self.problems.as_str()),
            _ => return out,
        };
        match self.answer.as_ref().filter(|_| self.note.is_none()) {
            Some((entry, _, _)) => out.push(self.entry_rule(entry, width)),
            None => out.push(rule(&label)),
        }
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
            } else if self.plain {
                out.push(Line::raw(format!(" {l}")));
            } else {
                out.push(Line::from([vec![Span::raw(" ")], paint::said(l)].concat()));
            }
        }
        if lines.len() > most - 1 {
            out.push(Line::styled(format!(" … {} more lines", lines.len() - (most - 1)), self.dim()));
        }
        out
    }

    /// The rule over what an entry came to, `─ > entry ───`: the entry
    /// coloured as it was in the try box, when it was the box's.
    fn entry_rule(&self, entry: &str, width: u16) -> Line<'static> {
        let label = format!("> {entry}");
        let rest = format!(" {}", "─".repeat((width as usize).saturating_sub(label.chars().count() + 3)));
        let tokens = self.try_tokens.as_ref().filter(|(of, _)| !self.plain && of == entry.trim()).map(|(_, t)| t);
        match tokens {
            Some(tokens) if !entry.contains('\n') => {
                let lead = entry.len() - entry.trim_start().len();
                let shifted: Vec<Token> = tokens.iter().map(|&((s, e), ty)| ((s + lead, e + lead), ty)).collect();
                let entry = coloured(entry, &shifted).into_iter().map(|s| if s.style.fg.is_some() { s } else { s.style(self.dim()) });
                Line::from([vec![Span::styled("─ > ", self.dim())], entry.collect(), vec![Span::styled(rest, self.dim())]].concat())
            }
            _ => Line::styled(format!("─ {label}{rest}"), self.dim()),
        }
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

    /// The lesson's answer box: what is typed in it, in a box whose border
    /// says what it is, neutral while it is no answer yet (or being
    /// checked), red when it is wrong, green when it is right, and says so
    /// in words in its title too. A lesson with an exercise has the box
    /// with nothing to type in it, following the exercise.
    fn draw_answer_box(&self, frame: &mut Frame, area: Rect) {
        let Some(lesson) = self.the_lesson() else { return };
        let on = self.focus == Focus::Answer;
        let predict = lesson.kind == learn::Kind::Predict;
        let text = self.answer_box.text();
        let said = self.box_said.as_ref().filter(|(i, _)| !predict || i == text).map(|(_, v)| v);
        let room = (area.width as usize).saturating_sub(16).max(8);
        // (an exercise's verdict is about the code as last checked: while an
        // edit is unsaved, loading or being checked, it is not said)
        let checking = if predict { said.is_none() } else { self.dirty.is_some() || !self.loaded || self.box_asked.is_some() };
        let unfinished = if predict { "not an answer yet" } else { "not finished yet" };
        let (state, colour) = match said {
            _ if predict && text.trim().is_empty() => (String::new(), None),
            _ if checking => ("checking…".to_string(), None),
            // (while the text is still changing, an answer on the way is
            // not said right or wrong)
            Some(Verdict::Right(_) | Verdict::Wrong(_)) if self.box_typed.is_some() => (String::new(), None),
            Some(Verdict::Right(_)) => (if predict { "✓ right".to_string() } else { "✓ the exercise passes".to_string() }, Some(Color::Green)),
            Some(Verdict::Wrong(why)) => (format!("✗ {}", why.lines().next().unwrap_or("not yet")), Some(Color::Red)),
            Some(Verdict::Unfinished(why)) if !why.is_empty() => (format!("{unfinished}: {}", why.lines().next().unwrap_or("")), None),
            Some(Verdict::Unfinished(_)) => (unfinished.to_string(), None),
            None => (String::new(), None),
        };
        let border = match colour {
            Some(c) => self.style(Style::new().fg(c)),
            None if on => Style::default(),
            None => self.dim(),
        };
        let state_style = if colour.is_some() { border } else { self.dim() };
        let mut block = Block::bordered().border_type(BorderType::Rounded).border_style(border).padding(Padding::horizontal(1)).title(Line::styled(if predict { " answer " } else { " exercise " }, if on { border.bold() } else { border }));
        if !state.is_empty() {
            block = block.title_top(Line::styled(format!(" {} ", finder::truncate(&state, room)), state_style).right_aligned());
        }
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let line = if predict {
            if text.is_empty() && !on {
                let what = if matches!(lesson.answer, Some(Answer::Typed(_))) { "a type" } else { "in words" };
                Line::styled(format!("Tab or Space L a, then your answer, {what}: it is checked as you type"), self.dim())
            } else {
                Line::raw(text.to_string())
            }
        } else {
            Line::styled("the exercise cell above, checked a moment after each change · Space L k says more", self.dim())
        };
        // an answer wider than the box is scrolled to keep the cursor in it
        let cursor = self.answer_box.cursor() as u16;
        let scroll = (cursor + 1).saturating_sub(inner.width);
        frame.render_widget(Paragraph::new(line).scroll((0, scroll)), inner);
        if on {
            frame.set_cursor_position((inner.x + cursor - scroll, inner.y));
        }
    }

    /// The tour's try box: what is typed in it, with its type in the title
    /// as it is typed, in a neutral border; once run, green if it ran and
    /// red if it did not, saying why, until it is changed.
    fn draw_try_box(&self, frame: &mut Frame, area: Rect) {
        let on = self.focus == Focus::Answer;
        let text = self.answer_box.text();
        let key = text.trim();
        let room = (area.width as usize).saturating_sub(16).max(8);
        let (state, colour) = match self.try_ran.as_ref().filter(|(t, _, _)| t == key) {
            // (the worker cannot yet be interrupted, so a loop runs on)
            _ if self.try_running > 0 => ("running… (Esc leaves the box; a loop in it can't be stopped yet)".to_string(), None),
            Some((_, false, _)) => ("✓ ran".to_string(), Some(Color::Green)),
            Some((_, true, why)) => (format!("✗ {why}"), Some(Color::Red)),
            None => match self.try_type.as_ref().filter(|(t, _)| t == key) {
                Some((_, Some(ty))) => (ty.clone(), None),
                _ => (String::new(), None),
            },
        };
        let border = match colour {
            Some(c) => self.style(Style::new().fg(c)),
            None if on => Style::default(),
            None => self.dim(),
        };
        let state_style = if colour.is_some() { border } else { self.dim() };
        let mut block = Block::bordered().border_type(BorderType::Rounded).border_style(border).padding(Padding::horizontal(1)).title(Line::styled(" try ", if on { border.bold() } else { border }));
        if !state.is_empty() {
            block = block.title_top(Line::styled(format!(" {} ", finder::truncate(&state, room)), state_style).right_aligned());
        }
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let line = if text.is_empty() && !on { Line::styled("Tab, then code to try: Enter runs it · Space T t puts the step's next example here", self.dim()) } else { Line::from(self.try_text(text)) };
        let cursor = self.answer_box.cursor() as u16;
        let scroll = (cursor + 1).saturating_sub(inner.width);
        frame.render_widget(Paragraph::new(line).scroll((0, scroll)), inner);
        if on {
            frame.set_cursor_position((inner.x + cursor - scroll, inner.y));
        }
    }

    /// The try box's text, coloured by the tokens the worker last sent: all
    /// of them if they are of this text, and otherwise those that end in
    /// what it still begins with, before anything typed onto a name.
    fn try_text(&self, text: &str) -> Vec<Span<'static>> {
        let Some((of, tokens)) = self.try_tokens.as_ref().filter(|_| !self.plain) else { return vec![Span::raw(text.to_string())] };
        // (they are of the text trimmed, as it is asked)
        let lead = text.len() - text.trim_start().len();
        let now = text.trim();
        let same = of.bytes().zip(now.bytes()).take_while(|(a, b)| a == b).count();
        let word = |c: char| c.is_alphanumeric() || c == '_' || c == '\'';
        let kept: Vec<Token> = tokens
            .iter()
            .filter(|((_, e), _)| of == now || (*e <= same && !now[*e..].starts_with(word) && !of[*e..].starts_with(word)))
            .map(|&((s, e), ty)| ((s + lead, e + lead), ty))
            .collect();
        coloured(text, &kept)
    }

    fn draw_prompt(&self, frame: &mut Frame, area: Rect) {
        let on = self.focus == Focus::Prompt;
        let mark = if on { self.accent().bold() } else { self.dim() };
        // (where Tab goes to the try box or the answer box, only `:`)
        let placeholder = if self.proof.is_some() {
            "Tab, then a tactic: intro x · exact e · apply f · cases x · search · undo"
        } else if self.tour.is_some() || self.answered() {
            ": to type at the prompt"
        } else {
            "Tab or : to type at the prompt"
        };
        self.prompt.draw(frame, area, on, placeholder, mark, self.dim());
    }

    fn draw_hints(&self, frame: &mut Frame, area: Rect) {
        let hints = if let Some(path) = &self.deleting {
            format!("Delete {}{}? y/n", file_name(path), if self.deletes_open(path) { ", the notebook open" } else { "" })
        } else if !self.message.is_empty() {
            self.message.clone()
        } else if self.picker.is_some() {
            "FILES  type to narrow · ↑↓ choose · Enter open · Esc close".into()
        } else if self.finder.is_some() {
            "FIND  a name, a type like Int -> String, or ? and a type · ↑↓ choose · Enter onto the prompt · Ctrl-g its source · Esc close".into()
        } else if self.sections.is_some() {
            "SECTIONS  ↑↓ or j/k choose · Enter go to its first step · Esc close · at the prompt, :tour N goes to step N".into()
        } else if self.window && self.side.is_some() {
            "Ctrl-w  h the pane to the left · l the pane to the right · w the next".into()
        } else if self.window {
            "Ctrl-w  h the file tree · l the notebook · w the other".into()
        } else if self.found.is_some() {
            "PROOF SEARCH  ↑↓ choose · Enter fill the goal · Esc close".into()
        } else if self.focus == Focus::Side && matches!(self.side, Some(Side::Goals)) {
            "GOALS  j/k choose · Enter its cell · t tactic mode · p proof search · Ctrl-w h the notebook · Esc close".into()
        } else if self.focus == Focus::Side {
            "IR  ←→ stage · ↑↓ scroll · Ctrl-w h the notebook · : the prompt · Esc close".into()
        } else if let Some(prefix) = self.space {
            let (title, _) = self.menu(prefix);
            format!("{title}: the next key says what to do · Esc nothing")
        } else if self.focus == Focus::Edit && self.source.as_ref().is_some_and(|s| s.mode() == Mode::Select) {
            "SELECT  h j k l w b e extend · x the line · y copy · v or Esc back".into()
        } else if self.focus == Focus::Edit && self.source.is_some() {
            "SOURCE  read-only · j/k move · g d its definition · K what it is · g p back · Space b buffers · :bc close".into()
        } else if self.focus == Focus::Edit && !self.offered().is_empty() && self.editor.as_ref().is_some_and(|e| e.mode == Mode::Insert) {
            "COMPLETE  Tab takes it · ↑↓ or Ctrl-n Ctrl-p choose, then Enter takes it too · Esc closes it".into()
        } else if self.focus == Focus::Edit {
            match self.editor.as_ref().map_or(Mode::Normal, |e| e.mode) {
                Mode::Insert => "INSERT  Tab completes · Esc normal mode".into(),
                Mode::Select if self.keys == Keys::Vim => {
                    let lines = self.editor.as_ref().is_some_and(CellEditor::line_visual);
                    format!("{}  moves extend · d delete · y copy · c change · > < indent · o other end · Esc back", if lines { "VISUAL LINE" } else { "VISUAL" })
                }
                Mode::Select => "SELECT  h j k l w b e extend · x the line · y copy · d delete · c change · v or Esc back".into(),
                Mode::Normal if self.tour.is_some() => "NORMAL  i insert · Space menu · Space r run · Tab the try box · Space T n next · : prompt · :q quit".into(),
                Mode::Normal if self.answered() => "NORMAL  j/k move · i insert · Space menu · Space r run · Tab the answer box · : prompt · :q quit".into(),
                Mode::Normal if self.lesson.is_some() => "NORMAL  j/k move · i insert · Space menu · Space r run · Tab prompt · Space L k check · :q quit".into(),
                Mode::Normal => "NORMAL  j/k move · i insert · Space menu · Space r run · Tab prompt · :q quit".into(),
            }
        } else if self.focus == Focus::Answer && self.tour.is_some() {
            "TRY  its type shows as you type · Enter run it · ↑↓ earlier tries · Tab the prompt · Esc the document".into()
        } else if self.focus == Focus::Answer {
            "ANSWER  type your answer: it is checked as you type · Tab the prompt · Enter or Esc the document".into()
        } else if self.focus == Focus::Tree {
            let delete = match self.tree.as_ref().and_then(Tree::selected) {
                Some(r) if !r.folder && deletable(&r.path) => "⌫ delete · ",
                _ => "",
            };
            format!("TREE  j/k move · Enter/l open · {delete}h close · o $EDITOR · Ctrl-w l the notebook · Space e hide · Esc back")
        } else if self.focus == Focus::Prompt && self.proof.is_some() {
            "TACTIC  intro x · intros · exact e · apply f · cases x · induction x · search · undo · :qed keep · :abandon".into()
        } else {
            "Enter run · ↑↓ earlier entries · Ctrl-f find · :t E its type · :ir E its stages · :tactic ?goal · Esc back".into()
        };
        frame.render_widget(Paragraph::new(Line::styled(format!(" {hints}"), self.dim())), area);
        if let Some(cell) = self.running {
            let at = self.notebook.cells().iter().take(cell + 1).filter(|c| c.kind == Kind::Run).count();
            frame.render_widget(Paragraph::new(Line::styled(format!("running eval cell {at} "), self.accent())).right_aligned(), area);
        }
    }
}

/// A type as completion's pop-up shows it: without the implicit and `auto`
/// binders it starts with (`{a : Type} -> `), which are never written and
/// would push what is out of the narrow room there.
fn without_implicits(ty: &str) -> &str {
    let mut rest = ty.trim_start();
    while rest.starts_with('{') {
        let mut depth = 0;
        let Some(end) = rest.char_indices().find_map(|(i, c)| {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            (depth == 0).then_some(i)
        }) else {
            break;
        };
        let Some(after) = rest[end + 1..].trim_start().strip_prefix("->") else { break };
        rest = after.trim_start();
    }
    rest
}

/// Where the first name `text` (a cell's code) declares is, as a byte: the
/// name a line at the margin starts with, after the word that declares it
/// (`data`, `trait` and the like) if there is one, or `None` when no line
/// declares anything.
fn first_declared(text: &str) -> Option<usize> {
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '\'';
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.len();
        if !line.starts_with(|c: char| c.is_alphabetic() || c == '_' || c == '@') {
            continue;
        }
        let mut rest = line;
        let mut offset = start;
        loop {
            let first: String = rest.chars().take_while(|&c| word(c) || c == '@').collect();
            let skip = matches!(first.as_str(), "@pub" | "data" | "codata" | "type" | "effect" | "trait" | "record" | "instance" | "module" | "@terminating" | "@total" | "@inline");
            if first.is_empty() || first == "use" || first == "fixity" || first.starts_with("infix") {
                break;
            }
            if !skip {
                return Some(offset);
            }
            let after = &rest[first.len()..];
            let spaces = after.len() - after.trim_start_matches(' ').len();
            if spaces == 0 {
                break;
            }
            offset += first.len() + spaces;
            rest = &after[spaces..];
        }
    }
    None
}

/// `text` cut into lines of at most `width` characters, at spaces where it
/// can be, the spaces it starts with left out.
fn wrap(text: &str, width: usize) -> Vec<String> {
    wrap_at(text.trim_start_matches(' '), width).into_iter().map(|(_, line)| line).collect()
}

/// `text` cut into lines of at most `width` characters, at spaces where it
/// can be, with the character of `text` each line starts at (the space a
/// line is cut at is in neither line). The spaces `text` starts with are
/// kept, as part of its first word, so an indented line of prose is drawn
/// as it is written.
fn wrap_at(text: &str, width: usize) -> Vec<(usize, String)> {
    if text.is_empty() {
        return vec![(0, String::new())];
    }
    let mut out = Vec::new();
    let mut line = String::new();
    let mut len = 0;
    // where the line being made starts, and where the next word does
    let mut start = 0;
    let mut at = 0;
    let indent = text.len() - text.trim_start_matches(' ').len();
    for (n, word) in text[indent..].split(' ').enumerate() {
        let word = if n == 0 { &text[..indent + word.len()] } else { word };
        let w = word.chars().count();
        if len > 0 && len + 1 + w > width {
            out.push((start, std::mem::take(&mut line)));
            len = 0;
        }
        if len == 0 {
            start = at;
        } else {
            line.push(' ');
            len += 1;
        }
        // a word longer than a line is cut where the line ends
        let mut rest: Vec<char> = word.chars().collect();
        while len + rest.len() > width && width > 0 {
            let take = width - len;
            line.extend(rest.drain(..take));
            out.push((start, std::mem::take(&mut line)));
            start += width;
            len = 0;
        }
        len += rest.len();
        line.extend(rest);
        at += w + 1;
    }
    out.push((start, line));
    out
}

/// Where column `col` of `line`, a line of prose, is drawn among the rows
/// it is wrapped to at `width`: the row, and the column in it. Written as
/// it is (`raw`) every character is drawn; shown as prose, a heading's
/// `#`s and the backticks around code are left out.
fn prose_place(line: &str, raw: bool, width: usize, col: usize) -> (usize, usize) {
    let heading = !raw && line.starts_with('#');
    let (shown, col) = if heading {
        let shown = line.trim_start_matches('#').trim_start();
        (shown, col.saturating_sub(line.chars().count() - shown.chars().count()))
    } else {
        (line, col)
    };
    let rows = wrap_at(shown, width.max(8));
    let row = rows.iter().rposition(|(start, _)| *start <= col).unwrap_or(0);
    let (start, text) = &rows[row];
    let mut into = col.saturating_sub(*start);
    if !raw && !heading {
        into -= text.chars().take(into).filter(|&c| c == '`').count();
    }
    (row, into)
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
        // (the cursor in the prose that is not looked at)
        v.open_piece(2, Where::First(0));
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

    /// A notebook longer than the screen, whose last cell is an eval cell.
    fn long_view() -> View {
        let mut text = String::from("# Long\n");
        for i in 0..8 {
            text.push_str(&format!("\nProse {i}.\n\n```idyll\nf{i} : Int -> Int\nf{i} n = n + {i}\n```\n"));
        }
        text.push_str("\n```idyll eval\nf1 10\n```\n");
        View::new(Notebook::new(Path::new("Long.lidl"), text), None).plain()
    }

    #[test]
    fn a_cell_moved_into_is_shown_whole_and_the_last_ones_output_can_be_reached() {
        let mut v = long_view();
        screen(&mut v, 60, 20);
        // down line by line, as j (or a scroll wheel's arrow keys) goes, to
        // the eval cell's one line
        let mut s = Vec::new();
        for _ in 0..200 {
            v.key(key('j'));
            s = screen(&mut v, 60, 20);
            if v.selected_cell() == Some(8) {
                break;
            }
        }
        assert_eq!(v.selected_cell(), Some(8));
        let shown = s.join("\n");
        assert!(shown.contains("not run yet"), "the cell's output is on the screen with it:\n{shown}");
        assert!(s.iter().any(|l| l.starts_with('╰')) && s.iter().rposition(|l| l.starts_with('╰')) > s.iter().position(|l| l.contains("f1 10")), "and its box's bottom:\n{shown}");
        // a longer output: j past the last line scrolls the rest into view
        v.notebook.replace(v.notebook.text.clone() + "\n```output 0000\n" + &"a line\n".repeat(10) + "the end\n```\n");
        screen(&mut v, 60, 20);
        v.key(key('j'));
        let s = screen(&mut v, 60, 20);
        assert!(s.join("\n").contains("the end"), "{}", s.join("\n"));
    }

    #[test]
    fn space_r_where_there_is_no_eval_cell_says_why_nothing_ran() {
        let mut v = view();
        // in the heading's prose
        press(&mut v, " r");
        assert!(status(&mut v).contains("put the cursor in one"), "{}", status(&mut v));
        // in the code cell
        press(&mut v, "jjj r");
        assert!(status(&mut v).contains("this is a code cell"), "{}", status(&mut v));
    }

    #[test]
    fn space_c_d_deletes_the_cursors_cell_and_space_c_u_brings_it_back() {
        let mut v = view();
        let before = v.notebook.text.clone();
        let cells = v.notebook.cells().len();
        // to the eval cell, which has no output yet
        press(&mut v, "jjjjjj");
        assert_eq!(v.selected_cell(), Some(1));
        press(&mut v, " cd");
        assert_eq!(v.notebook.cells().len(), cells - 1);
        assert!(!v.notebook.text.contains("steps 27"), "{}", v.notebook.text);
        assert!(!v.notebook.text.contains("\n\n\n"), "no blank lines pile up: {:?}", v.notebook.text);
        assert!(v.unsaved(), "saved in a moment");
        assert!(status(&mut v).contains("Space c u brings it back"), "{}", status(&mut v));
        press(&mut v, " cu");
        assert_eq!(v.notebook.text, before);
        assert_eq!(v.selected_cell(), Some(1), "the cursor on the cell put back");
        press(&mut v, " cu");
        assert!(status(&mut v).contains("no cell has been deleted"));
        // its output goes with it
        v.notebook.replace(v.notebook.text.replace("steps 27\n```\n", "steps 27\n```\n\n```output 0000\n27 : Int\n```\n"));
        v.open_piece(v.notebook.pieces().iter().position(|p| *p == Piece::Cell(1)).expect("the eval cell"), Where::First(0));
        press(&mut v, " cd");
        assert!(!v.notebook.text.contains("27 : Int") && !v.notebook.text.contains("```output"), "{}", v.notebook.text);
        // and in prose there is no cell to delete
        let mut v = view();
        press(&mut v, " cd");
        assert!(status(&mut v).contains("put the cursor in one"));
        assert_eq!(v.notebook.text, before);
    }

    #[test]
    fn g_n_g_p_and_bc_move_among_the_notebooks_open_and_space_b_chooses_one() {
        let mut v = view();
        // in the code cell, normal mode
        press(&mut v, "jjj");
        assert_eq!(v.key(key('g')).buffer, None);
        assert_eq!(v.key(key('n')).buffer, Some(BufferMove::Next));
        v.key(key('g'));
        assert_eq!(v.key(key('p')).buffer, Some(BufferMove::Previous));
        for (said, to) in [(":bn", BufferMove::Next), (":bp", BufferMove::Previous), (":bc", BufferMove::Close)] {
            v.key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
            for c in said.chars() {
                v.key(key(c));
            }
            let step = v.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
            assert_eq!(step.buffer, Some(to), "{said}");
            v.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        }
        // alone, Space b says so
        press(&mut v, " b");
        assert!(status(&mut v).contains("the only notebook open"), "{}", status(&mut v));
        // with others open: counted in the header, and chosen from
        let dir = std::env::temp_dir();
        v.set_buffers(vec![dir.join("A.lidl"), dir.join("Collatz.lidl"), dir.join("B.lidl")], 1);
        let s = screen(&mut v, 100, 30);
        assert!(s[0].contains("2 of 3 open"), "{}", s[0]);
        press(&mut v, " b");
        let s = screen(&mut v, 100, 30).join("\n");
        assert!(s.contains("Notebooks open") && s.contains("A.lidl") && s.contains("B.lidl"), "{s}");
        // B, chosen, is to be opened (and so gone to, as it is open)
        press(&mut v, "B");
        let step = v.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(step.open, Some(dir.join("B.lidl")));
    }

    #[test]
    fn v_in_a_cell_says_select_mode_on_the_status_line() {
        let mut v = view();
        press(&mut v, "jjjv");
        assert_eq!(v.editing().map(|e| e.mode), Some(Mode::Select));
        assert!(status(&mut v).starts_with("SELECT"), "{}", status(&mut v));
        assert_eq!(v.cursor_style(), Some(Mode::Select));
        // j takes the selection to the next line, in the cell
        press(&mut v, "jy");
        assert_eq!(v.take_register(), "steps : Int -> Int\ns");
        assert!(status(&mut v).starts_with("NORMAL"));
    }

    #[test]
    fn what_y_copied_goes_on_to_another_notebooks_p() {
        let mut v = view();
        press(&mut v, "jjjxy");
        let copied = v.take_register();
        assert_eq!(copied, "steps : Int -> Int\n");
        let mut w = view();
        // given before the cursor is in a cell, and kept until it is
        w.give_register(copied);
        press(&mut w, "jjjp");
        assert!(w.notebook.text.contains("steps : Int -> Int\nsteps : Int -> Int\n"), "{}", w.notebook.text);
    }

    #[test]
    fn keys_move_between_cells_and_space_r_runs_only_an_eval_cell() {
        let mut v = view();
        // through the heading's lines, into the first cell
        press(&mut v, "jjj");
        assert_eq!(v.selected_cell().unwrap_or(usize::MAX), 0);
        let step = v.key(key(' '));
        assert!(step.requests.is_empty());
        let step = v.key(key('r'));
        assert!(step.requests.is_empty(), "a code cell is not run");
        // its second line, then the prose between
        press(&mut v, "jj");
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
        assert_eq!(v.selected_cell().unwrap_or(usize::MAX), 2, "the cursor stays in the last cell");
        assert!(!v.key(key('q')).quit, "q is no key of the document's: :q at the prompt quits");
    }

    #[test]
    fn an_output_is_written_into_the_file_and_shown_in_the_cells_box() {
        let dir = std::env::temp_dir().join(format!("idyll-notebook-view-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        let path = dir.join("Collatz.lidl");
        std::fs::write(&path, BOOK).expect("written");
        let mut v = View::new(Notebook::open(&path).expect("read"), None).plain();
        let Request::Load { generation, .. } = v.load() else { panic!("a load") };
        v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: Vec::new(), diagnostics: Vec::new() });
        // down to the eval cell
        press(&mut v, "jjjjjj");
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
        v.reply(Reply::Loaded { generation, problems: "old".into(), errors: 3, tokens: Vec::new(), goals: Vec::new(), diagnostics: Vec::new() });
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
        assert_eq!(v.focus, Focus::Edit);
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
        // the first cell's last line: to its end, and a line more
        press(&mut v, "jjjjA⏎steps2 = steps 2");
        assert_eq!(v.focus, Focus::Edit);
        let s = screen(&mut v, 60, 30);
        assert!(s.iter().any(|l| l.starts_with("╭ idyll ─")), "{}", s.join("\n"));
        assert!(s[29].starts_with(" INSERT"), "{}", s[29]);
        assert_eq!(v.notebook.cell_text(0), "steps : Int -> Int\nsteps n = n\nsteps2 = steps 2\n");
        assert!(v.unsaved());
        assert!(v.tick(Instant::now()).is_none(), "not yet");
        let load = v.tick(Instant::now() + SETTLE);
        assert!(matches!(load, Some(Request::Load { .. })), "saved, and read again");
        assert!(std::fs::read_to_string(&path).expect("read").contains("steps2 = steps 2\n```"));
        press(&mut v, "⎋⎋");
        assert_eq!(v.focus, Focus::Edit, "Esc leaves insert mode, not the notebook");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prose_is_edited_where_it_is_as_a_cell_is() {
        let mut v = view();
        assert_eq!(v.selected_cell(), None);
        let s = screen(&mut v, 50, 30);
        assert_eq!(s[1], " # Collatz", "being edited: {}", s.join("\n"));
        // the bar beside it while the prompt has the keys
        press_key(&mut v, KeyCode::Tab);
        let s = screen(&mut v, 50, 30);
        assert!(s.iter().any(|l| l.starts_with("▎Collatz")), "a bar beside it: {}", s.join("\n"));
        press_key(&mut v, KeyCode::Esc);
        // emptied, it is still there to type in
        press(&mut v, "%d");
        assert_eq!(v.focus, Focus::Edit);
        press(&mut v, "uggxc# Steps⎋");
        let s = screen(&mut v, 50, 30);
        assert_eq!(s[1], " # Steps", "{}", s.join("\n"));
        // (`x` takes the line break too, as Helix's does)
        assert!(v.notebook.text.starts_with("# Steps\nHow many steps it takes:\n\n```idyll"), "{}", v.notebook.text);
        press(&mut v, "⎋");
        assert_eq!(v.focus, Focus::Edit);
        // new prose after the first cell, its placeholder selected
        press(&mut v, "jj ctcA new paragraph.⎋⎋");
        assert!(v.notebook.text.contains("steps n = n\n```\n\nA new paragraph.\n\n27 is"), "{}", v.notebook.text);
    }

    #[test]
    fn with_vims_keys_dd_deletes_a_line_and_v_is_visual_mode() {
        let mut v = view().with_keys(Keys::Vim);
        press(&mut v, "dd");
        assert!(v.notebook.text.starts_with("\nHow many steps it takes:"), "{}", v.notebook.text);
        press(&mut v, "u");
        assert!(v.notebook.text.starts_with("# Collatz\n"), "{}", v.notebook.text);
        press(&mut v, "Vj");
        assert!(status(&mut v).starts_with("VISUAL LINE"), "{}", status(&mut v));
        press(&mut v, "v");
        assert!(status(&mut v).starts_with("VISUAL "), "{}", status(&mut v));
        press(&mut v, "⎋");
        assert!(status(&mut v).starts_with("NORMAL"), "{}", status(&mut v));
        // a count or an operator keeps the next key the editor's: `d` then
        // Space is no menu
        press(&mut v, "d ");
        assert!(v.space.is_none());
    }

    #[test]
    fn keys_changed_in_the_config_apply_at_once_to_the_editor_open() {
        let mut v = view();
        press(&mut v, "x");
        assert!(v.editing().is_some_and(|e| e.selection().is_some()), "Helix's x selects the line");
        press(&mut v, "⎋");
        v.use_keys(Keys::Vim);
        assert!(v.message.contains("vim"), "said: {}", v.message);
        assert_eq!(v.editing().map(CellEditor::position), Some((0, 8)), "on the line's last character, as vim's cursor is");
        press(&mut v, "0x");
        assert!(v.notebook.text.starts_with(" Collatz"), "vim's x deletes a character: {}", v.notebook.text);
        v.message.clear();
        v.use_keys(Keys::Vim);
        assert!(v.message.is_empty(), "nothing said when nothing changed");
    }

    #[test]
    fn space_c_e_adds_an_eval_cell_after_the_cursors_cell() {
        let mut v = view();
        press(&mut v, "jjj ce1 + 1⎋⎋");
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
        press(&mut v, "jjj ck");
        assert_eq!(v.notebook.cells()[1].kind, Kind::Code);
        assert_eq!(v.notebook.cell_text(1), "double x = x * 2\n");
        assert_eq!(v.focus, Focus::Edit);
        assert_eq!(v.selected_cell(), Some(1), "the cursor in it");
        assert_eq!(v.editing().map(|e| e.mode), Some(Mode::Normal));
    }

    #[test]
    fn a_long_line_of_prose_is_wrapped_at_spaces() {
        assert_eq!(wrap("one two three four", 9), ["one two", "three", "four"]);
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("  one two", 9), ["one two"]);
        // kept where prose is drawn, with where each line starts
        assert_eq!(wrap_at("  - one two", 9), [(0, "  - one".to_string()), (8, "two".to_string())]);
        assert_eq!(wrap_at("   ", 9), [(0, "   ".to_string())]);
    }

    #[test]
    fn tactic_mode_shows_the_goal_and_sends_each_step_to_be_tried() {
        let mut v = view();
        let generation = match v.load() {
            Request::Load { generation, .. } => generation,
            _ => panic!("a load"),
        };
        let goal = Goal { name: "p".into(), ty: "Eq Nat (S n) (S n)".into(), context: vec![("n".into(), "Nat".into())], span: (0, 0) };
        v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: vec![goal], diagnostics: Vec::new() });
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
        // (Space g g is the goals pane now, which floats over a narrow screen)
        assert!(s.iter().any(|l| l.contains(" goals · 0 ")), "{}", s.join("\n"));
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
        assert_eq!(v.focus, Focus::Edit);
        v.key(key('j'));
        assert_eq!(v.editing().map(|e| e.line()), Some(1), "j moves in the notebook");
        v.key(ctrl('w'));
        v.key(key('h'));
        assert_eq!(v.focus, Focus::Tree);
        v.key(ctrl('w'));
        v.key(ctrl('w'));
        assert_eq!(v.focus, Focus::Edit, "Ctrl-w twice, the other one");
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
        assert!(s.last().is_some_and(|l| l.contains("Notes.txt: only notebooks (.lidl) and Idyll code (.idl) open here for now")), "{}", s.join("\n"));
        let step = v.key(key('o'));
        assert_eq!(step.edit_file.map(|p| p.canonicalize().expect("there")), Some(dir.join("Notes.txt").canonicalize().expect("there")));
        // the notebook open is not opened again
        press(&mut v, "k");
        let step = v.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(step.open.is_none(), "{:?}", v.tree.as_ref().and_then(|t| t.selected()));
        assert_eq!(v.focus, Focus::Edit);
        // Esc, from the tree, is back to the notebook too
        v.key(ctrl('w'));
        v.key(key('h'));
        v.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(v.focus, Focus::Edit);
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
        assert_eq!(v.focus, Focus::Edit);
        let next = View::new(Notebook::open(&dir.join("Primes.lidl")).expect("read"), None).plain().with_tree(tree, shown);
        assert!(next.tree_shown());
        let chosen = next.tree.as_ref().and_then(|t| t.selected()).map(|r| r.path.clone());
        assert_eq!(chosen, Some(dir.join("Primes.lidl").canonicalize().expect("there")), "the notebook open is chosen in it");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The view of [`project_view`], its file tree shown with `name` chosen.
    fn tree_at(tag: &str, name: &str) -> (PathBuf, View) {
        let (dir, mut v) = project_view(tag);
        press(&mut v, " eg");
        while v.tree.as_ref().and_then(|t| t.selected()).is_some_and(|r| !r.path.ends_with(name)) {
            let at = v.tree.as_ref().and_then(|t| t.selected()).cloned();
            press(&mut v, "j");
            assert_ne!(v.tree.as_ref().and_then(|t| t.selected()).cloned(), at, "{name} is in the tree");
        }
        (dir, v)
    }

    /// The line at the bottom of the screen.
    fn status(v: &mut View) -> String {
        screen(v, 120, 30).last().map_or_else(String::new, |l| l.trim().to_string())
    }

    #[test]
    fn delete_in_the_tree_asks_first_and_y_moves_the_notebook_to_the_trash() {
        for asks in [KeyCode::Delete, KeyCode::Backspace] {
            let (dir, mut v) = tree_at("delete", "Primes.lidl");
            let key_of = |p: &Path| p.canonicalize().expect("there").display().to_string();
            std::fs::write(dir.join("recent"), format!("/else/other.lidl\n{}\n", key_of(&dir.join("Primes.lidl")))).expect("written");
            v.bin.recent = Some(dir.join("recent"));
            assert!(status(&mut v).contains("⌫ delete"), "the key is in the hints");
            press_key(&mut v, asks);
            assert_eq!(status(&mut v), "Delete Primes.lidl? y/n");
            assert!(dir.join("Primes.lidl").is_file(), "not before the answer");
            let step = v.key(key('y'));
            assert!(step.deleted.is_none(), "the notebook open stays open");
            assert!(!dir.join("Primes.lidl").exists());
            assert!(dir.join(".trash/Primes.lidl").is_file(), "in the trash, not gone");
            assert!(status(&mut v).starts_with("moved Primes.lidl to "), "{}", status(&mut v));
            assert!(!v.tree.as_ref().expect("a tree").rows().iter().any(|r| r.path.ends_with("Primes.lidl")), "off the tree");
            assert_eq!(v.focus, Focus::Tree);
            assert_eq!(std::fs::read_to_string(dir.join("recent")).ok().as_deref(), Some("/else/other.lidl\n"));
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn any_key_but_y_keeps_the_notebook_and_only_answers() {
        let (dir, mut v) = tree_at("keep", "Primes.lidl");
        for answer in [KeyCode::Char('n'), KeyCode::Esc, KeyCode::Enter, KeyCode::Backspace, KeyCode::Char('q'), KeyCode::Char('j'), KeyCode::Char(' '), KeyCode::Char('Y')] {
            press_key(&mut v, KeyCode::Delete);
            let step = press_key(&mut v, answer);
            assert!(!step.quit && step.open.is_none() && step.deleted.is_none(), "{answer:?} only answers");
            assert!(dir.join("Primes.lidl").is_file(), "{answer:?} keeps it");
            assert_eq!(status(&mut v), "kept Primes.lidl", "{answer:?}");
            assert_eq!(v.focus, Focus::Tree);
        }
        for answer in ['y', 'w'] {
            press_key(&mut v, KeyCode::Delete);
            v.key(ctrl(answer));
            assert!(dir.join("Primes.lidl").is_file(), "Ctrl-{answer} is not y");
            assert_eq!(status(&mut v), "kept Primes.lidl", "Ctrl-{answer}");
        }
        v.key(key('j'));
        assert_eq!(v.focus, Focus::Tree, "Ctrl-w was only the answer");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_or_another_file_is_not_offered_for_deleting() {
        for name in ["more", "Notes.txt"] {
            let (dir, mut v) = tree_at("not-one", name);
            assert!(!status(&mut v).contains("delete"), "{name}: {}", status(&mut v));
            press_key(&mut v, KeyCode::Delete);
            assert_eq!(status(&mut v), "only a notebook file can be deleted");
            v.key(key('y'));
            assert!(dir.join(name).exists());
            assert!(!dir.join(".trash").exists());
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn a_notebook_the_trash_will_not_take_is_kept_and_said_so() {
        for name in ["Primes.lidl", "Collatz.lidl"] {
            let (dir, mut v) = tree_at("no-trash", name);
            v.bin.discard = |_, _| Err(std::io::Error::other("no room"));
            press_key(&mut v, KeyCode::Delete);
            let step = v.key(key('y'));
            assert!(step.deleted.is_none());
            assert!(dir.join(name).is_file());
            assert_eq!(status(&mut v), format!("could not delete {name}: no room"));
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn deleting_the_notebook_open_saves_it_first_and_leaves_it() {
        let (dir, mut v) = project_view("open-one");
        press(&mut v, "ggOjust typed");
        v.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(v.unsaved());
        press(&mut v, " e");
        press_key(&mut v, KeyCode::Delete);
        assert_eq!(status(&mut v), "Delete Collatz.lidl, the notebook open? y/n");
        let step = v.key(key('y'));
        assert!(step.deleted.as_deref().is_some_and(|said| said.starts_with("moved Collatz.lidl to ")), "{:?}", step.deleted);
        assert!(!v.unsaved(), "nothing left to write the file again");
        assert!(!dir.join("Collatz.lidl").exists());
        let kept = std::fs::read_to_string(dir.join(".trash/Collatz.lidl")).expect("in the trash");
        assert!(kept.contains("just typed"), "with what was typed last: {kept}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_notebook_open_kept_after_all_is_loaded_as_it_was_saved() {
        let (dir, mut v) = project_view("kept-open");
        v.bin.discard = |_, _| Err(std::io::Error::other("no room"));
        press(&mut v, "ggOjust typed");
        v.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        press(&mut v, " e");
        press_key(&mut v, KeyCode::Delete);
        let step = v.key(key('y'));
        assert!(matches!(step.requests.as_slice(), [Request::Load { .. }]), "the worker is sent what was saved");
        assert!(std::fs::read_to_string(dir.join("Collatz.lidl")).is_ok_and(|t| t.contains("just typed")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_the_notebook_open_is_deleted_and_not_the_notebook() {
        let (dir, _) = project_view("link");
        std::os::unix::fs::symlink(dir.join("Collatz.lidl"), dir.join("Link.lidl")).expect("linked");
        let mut v = View::new(Notebook::open(&dir.join("Collatz.lidl")).expect("read"), None).plain();
        press(&mut v, " ej");
        press_key(&mut v, KeyCode::Delete);
        assert_eq!(status(&mut v), "Delete Link.lidl? y/n");
        assert!(v.key(key('y')).deleted.is_none());
        assert!(dir.join("Collatz.lidl").is_file());
        assert!(!dir.join("Link.lidl").is_symlink());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_notebook_open_that_cannot_be_saved_is_not_deleted() {
        let (dir, mut v) = project_view("unsaved");
        press(&mut v, "ggOjust typed");
        v.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        press(&mut v, " e");
        // (a folder in the file's place: it cannot be written, whoever runs this)
        std::fs::remove_file(dir.join("Collatz.lidl")).expect("removed");
        std::fs::create_dir(dir.join("Collatz.lidl")).expect("made");
        // twice: the first try to save it does not make it saved
        for _ in 0..2 {
            press_key(&mut v, KeyCode::Delete);
            let step = v.key(key('y'));
            assert!(step.deleted.is_none());
            assert_eq!(status(&mut v), "kept Collatz.lidl: what is open here could not be saved to it first");
        }
        assert!(v.notebook.text.contains("just typed"));
        assert!(v.unsaved(), "still to be saved");
        assert!(!dir.join(".trash").exists());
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
        assert_eq!(v.focus, Focus::Edit);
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
        assert!(step.requests.is_empty(), "F in the notebook is no key of its own");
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
        press(&mut v, "jjjjjj");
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
        assert_eq!(v.focus, Focus::Edit);
        v.key(key('k'));
        assert_eq!(v.selected_cell(), None, "k moves in the notebook");
        let s = screen(&mut v, 120, 30);
        assert!(s.iter().any(|l| l.contains("core of the cell")), "the pane stays beside it: {}", s.join("\n"));
        v.key(ctrl('w'));
        v.key(key('l'));
        assert_eq!(v.focus, Focus::Side);
        v.key(ctrl('w'));
        v.key(ctrl('w'));
        assert_eq!(v.focus, Focus::Edit, "the next, round to the left: no tree, so the notebook");
        v.key(ctrl('w'));
        v.key(key('w'));
        assert_eq!(v.focus, Focus::Side);
        // q closes it, and the keys go back where they were
        v.key(key('q'));
        assert_eq!(v.focus, Focus::Edit);
        assert!(!screen(&mut v, 120, 30).iter().any(|l| l.contains(":ir")));
        // the cursor in text: nothing to show
        let step = press_key(&mut v, KeyCode::Char(' '));
        assert!(step.requests.is_empty());
        assert!(v.key(key('i')).requests.is_empty());
        assert!(v.message.contains("put the cursor in a cell"), "{}", v.message);
    }

    #[test]
    fn on_a_narrow_screen_the_side_pane_floats_over_the_notebook_while_it_has_the_keys() {
        let mut v = view();
        press(&mut v, "jjj");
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
        assert_eq!(v.focus, Focus::Edit);
    }

    #[test]
    fn ir_at_the_prompt_shows_code_the_last_entry_or_the_chosen_cell() {
        let mut v = view();
        // the cursor in the first cell
        press(&mut v, "jjj");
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

    /// A buffer drawn: the screen, with its styles.
    fn drawn(v: &mut View, w: u16, h: u16) -> Buffer {
        let mut t = Terminal::new(TestBackend::new(w, h)).expect("a test terminal");
        t.draw(|f| v.draw(f)).expect("drawn");
        t.backend().buffer().clone()
    }

    /// Where `needle` is on the screen `s`: its row and column.
    fn find(s: &[String], needle: &str) -> (usize, u16) {
        for (y, l) in s.iter().enumerate() {
            if let Some(i) = l.find(needle) {
                return (y, l[..i].chars().count() as u16);
            }
        }
        panic!("no {needle:?} in\n{}", s.join("\n"));
    }

    const BROKEN: &str = "# Broken\n\nProse.\n\n```idyll\nx : Int\nx = \"no\"\n\ny : Int\ny = ?later\n```\n";

    /// A view of [`BROKEN`], loaded with what the checker says of it.
    fn broken() -> (View, u64) {
        let mut v = View::new(Notebook::new(Path::new("Broken.lidl"), BROKEN.to_string()), None).plain();
        let Request::Load { generation, .. } = v.load() else { panic!("a load") };
        let no = BROKEN.find("\"no\"").expect("there");
        let later = BROKEN.find("?later").expect("there");
        let diagnostics = vec![
            Problem { level: Level::Error, message: "type mismatch".into(), detail: vec!["expected Int, found String".into()], span: (no, no + 4) },
            Problem { level: Level::Goal, message: "?later : Int".into(), detail: Vec::new(), span: (later, later + 6) },
        ];
        let goal = Goal { name: "later".into(), ty: "Int".into(), context: vec![("x".into(), "Int".into())], span: (later, later + 6) };
        v.reply(Reply::Loaded { generation, problems: "Broken.lidl:7:5: error: type mismatch".into(), errors: 1, tokens: Vec::new(), goals: vec![goal], diagnostics });
        (v, generation)
    }

    #[test]
    fn what_the_checker_says_is_underlined_in_the_cell_and_said_under_its_code() {
        let (mut v, _) = broken();
        let buf = drawn(&mut v, 70, 30);
        let s: Vec<String> = (0..30).map(|y| (0..70).map(|x| buf.cell((x, y)).map_or(" ", |c| c.symbol())).collect::<String>().trim_end().to_string()).collect();
        // the place is underlined, and what is not wrong is not
        let (y, x) = find(&s, "\"no\"");
        for dx in 0..4 {
            assert!(buf.cell((x + dx, y as u16)).is_some_and(|c| c.modifier.contains(Modifier::UNDERLINED)), "{}", s.join("\n"));
        }
        assert!(!buf.cell((x - 2, y as u16)).is_some_and(|c| c.modifier.contains(Modifier::UNDERLINED)));
        let (gy, gx) = find(&s, "?later");
        assert!(buf.cell((gx, gy as u16)).is_some_and(|c| c.modifier.contains(Modifier::UNDERLINED)), "a goal is marked too");
        // the messages are in the cell's box, under its code, under a rule
        let (ry, _) = find(&s, "1 error · 1 goal ─");
        assert!(s[ry].starts_with("│ 1 error · 1 goal ─"), "{}", s.join("\n"));
        assert!(s[ry + 1].starts_with("│ 7:5 error: type mismatch"), "{}", s.join("\n"));
        assert!(s[ry + 2].contains("expected Int, found String"), "{}", s.join("\n"));
        assert!(s[ry + 3].starts_with("│ 10:5 goal: ?later : Int"), "{}", s.join("\n"));
        assert!(s[ry + 4].starts_with("╰"), "{}", s.join("\n"));
        // and above the prompt, where each is
        assert!(s.iter().any(|l| l.starts_with("─ what is wrong with the code, under each cell")), "{}", s.join("\n"));
        assert!(s.iter().any(|l| l == " line 7: type mismatch"), "{}", s.join("\n"));
        // once the cell changes, its places are no longer underlined
        press(&mut v, "jjjiz⎋");
        let buf = drawn(&mut v, 70, 30);
        let s: Vec<String> = (0..30).map(|y| (0..70).map(|x| buf.cell((x, y)).map_or(" ", |c| c.symbol())).collect::<String>().trim_end().to_string()).collect();
        let (y, x) = find(&s, "\"no\"");
        assert!(!buf.cell((x, y as u16)).is_some_and(|c| c.modifier.contains(Modifier::UNDERLINED)), "{}", s.join("\n"));
    }

    #[test]
    fn an_error_in_no_cell_is_said_in_full_above_the_prompt() {
        let mut v = View::new(Notebook::new(Path::new("Broken.lidl"), BROKEN.to_string()), None).plain();
        let Request::Load { generation, .. } = v.load() else { panic!("a load") };
        let diagnostics = vec![Problem { level: Level::Error, message: "elsewhere".into(), detail: Vec::new(), span: (0, 1) }];
        v.reply(Reply::Loaded { generation, problems: "Pkg.idl:1:1: error: elsewhere".into(), errors: 1, tokens: Vec::new(), goals: Vec::new(), diagnostics });
        let s = screen(&mut v, 70, 30);
        assert!(s.iter().any(|l| l.starts_with("─ what is wrong with the code ─")), "{}", s.join("\n"));
        assert!(s.iter().any(|l| l == " Pkg.idl:1:1: error: elsewhere"), "{}", s.join("\n"));
    }

    #[test]
    fn k_asks_what_a_name_is_and_shows_it_in_a_card() {
        let mut v = view();
        let Request::Load { generation, .. } = v.load() else { panic!("a load") };
        v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: Vec::new(), diagnostics: Vec::new() });
        // in the first cell, the name at the cursor: the first it declares
        press(&mut v, "jjj");
        let step = v.key(key('K'));
        let steps = BOOK.find("steps : Int").expect("there");
        let ask = match step.requests.as_slice() {
            [Request::Hover { ask, at, path, text }] => {
                assert_eq!(*at, steps);
                assert_eq!(path, Path::new("Collatz.lidl"));
                assert_eq!(text, BOOK);
                *ask
            }
            _ => panic!("a hover"),
        };
        v.reply(Reply::Hover { ask, said: Some("```idyll\nsteps : Int -> Int\n```\n\n*function*\n\n---\n\nHow many steps `n` takes.".into()) });
        let s = screen(&mut v, 60, 30);
        // a card under the cell's first line, over what is below it
        let (y, _) = find(&s, "│ ╭");
        assert!(s[y + 1].contains("│ steps : Int -> Int"), "{}", s.join("\n"));
        assert!(s[y + 2].contains("│ function"), "{}", s.join("\n"));
        assert!(s[y + 3].contains("│ ────────"), "{}", s.join("\n"));
        assert!(s.iter().any(|l| l.contains("How many steps n takes.")), "{}", s.join("\n"));
        // the next key puts it away (and Esc does only that)
        v.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        let s = screen(&mut v, 60, 30);
        assert!(!s.iter().any(|l| l.contains("How many steps n")), "{}", s.join("\n"));
        assert_eq!(v.focus, Focus::Edit);
        // eight to the right is `Int`
        press(&mut v, "llllllll");
        let step = v.key(key('K'));
        match step.requests.as_slice() {
            [Request::Hover { at, .. }] => assert_eq!(*at, steps + "steps : ".len()),
            _ => panic!("a hover at the cursor"),
        }
        // Space l h is the same
        let step = { v.key(key(' ')); v.key(key('l')); v.key(key('h')) };
        assert!(matches!(step.requests.as_slice(), [Request::Hover { .. }]));
        // an answer to an earlier asking is dropped
        v.reply(Reply::Hover { ask, said: Some("stale".into()) });
        let s = screen(&mut v, 60, 30);
        assert!(!s.iter().any(|l| l.contains("stale")), "{}", s.join("\n"));
    }

    fn offer(label: &str, detail: &str) -> super::super::worker::Offer {
        super::super::worker::Offer { label: label.into(), detail: (!detail.is_empty()).then(|| detail.into()), filter: label.rsplit('.').next().unwrap_or(label).into() }
    }

    /// A loaded view, its cursor at the end of the first cell's second line
    /// (`steps n = n`), in insert mode.
    fn typing_in_a_cell() -> View {
        let mut v = view();
        let Request::Load { generation, .. } = v.load() else { panic!("a load") };
        v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: Vec::new(), diagnostics: Vec::new() });
        press(&mut v, "jjjjA");
        v
    }

    fn completions(requests: &[Request]) -> Vec<(u64, usize)> {
        requests.iter().filter_map(|r| if let Request::Complete { ask, at, .. } = r { Some((*ask, *at)) } else { None }).collect()
    }

    #[test]
    fn an_offers_type_is_shown_without_its_implicit_binders() {
        assert_eq!(without_implicits("{e : Effect} -> {a : Type} -> (p : a -> Bool) -> List a -> Bool"), "(p : a -> Bool) -> List a -> Bool");
        assert_eq!(without_implicits("{a : Type} -> {auto d : Display {x : a} a} -> (x : a) -> String"), "(x : a) -> String");
        assert_eq!(without_implicits("Int -> Int"), "Int -> Int");
        assert_eq!(without_implicits("{a : Type} -> a"), "a");
    }

    #[test]
    fn typing_a_name_in_a_cell_offers_completions_and_tab_takes_one() {
        let mut v = typing_in_a_cell();
        let end = BOOK.find("steps n = n").expect("there") + "steps n = n".len();
        // a space asks for nothing; the first letter of a name does
        let asked = completions(&typed(&mut v, " + s"));
        let [(ask, at)] = asked.as_slice() else { panic!("one completion asked for: {asked:?}") };
        assert_eq!(*at, end + 4);
        // more of the same name asks nothing more: what comes is filtered
        assert!(completions(&typed(&mut v, "t")).is_empty());
        v.reply(Reply::Completed { ask: *ask, start: end + 3, items: vec![offer("showInt", "Int -> String"), offer("steps", "Int -> Int"), offer("stepsDone", "Bool")] });
        let s = screen(&mut v, 70, 30);
        // under the cursor's line: `steps`, with its type, then `stepsDone`
        let (cursor, _) = find(&s, "steps n = n + st");
        let (done, _) = find(&s, "stepsDone");
        assert_eq!(done, cursor + 2, "{}", s.join("\n"));
        assert!(s[cursor + 1].contains("steps") && s[cursor + 1].contains("Int -> Int"), "{}", s.join("\n"));
        assert!(!s.iter().any(|l| l.contains("showInt")), "filtered out by `st`: {}", s.join("\n"));
        assert!(s.iter().any(|l| l.contains("Tab takes it")), "the keys are said: {}", s.join("\n"));
        // Tab takes the first, in place of what was written
        let step = press_key(&mut v, KeyCode::Tab);
        assert!(completions(&step.requests).is_empty());
        assert!(v.notebook.text.contains("steps n = n + steps\n"), "{}", v.notebook.text);
        let s = screen(&mut v, 70, 30);
        assert!(!s.iter().any(|l| l.contains("stepsDone")), "the pop-up is gone: {}", s.join("\n"));
        assert_eq!(v.editor.as_ref().map(|e| e.mode), Some(Mode::Insert));
    }

    #[test]
    fn after_a_pipe_the_offers_come_at_once_and_ctrl_n_and_enter_choose() {
        let mut v = typing_in_a_cell();
        let end = BOOK.find("steps n = n").expect("there") + "steps n = n".len();
        let asked = completions(&typed(&mut v, " |> "));
        let [(ask, at)] = asked.as_slice() else { panic!("one completion asked for after the pipe: {asked:?}") };
        assert_eq!(*at, end + 4);
        v.reply(Reply::Completed { ask: *ask, start: end + 4, items: vec![offer("steps", "Int -> Int"), offer("showInt", "Int -> String")] });
        v.key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL));
        press_key(&mut v, KeyCode::Enter);
        assert!(v.notebook.text.contains("steps n = n |> showInt\n"), "{}", v.notebook.text);
    }

    #[test]
    fn esc_on_offers_that_came_as_you_typed_is_normal_mode_at_once() {
        let mut v = typing_in_a_cell();
        let asked = completions(&typed(&mut v, " + s"));
        let [(ask, _)] = asked.as_slice() else { panic!("asked") };
        let end = BOOK.find("steps n = n").expect("there") + "steps n = n".len();
        v.reply(Reply::Completed { ask: *ask, start: end + 3, items: vec![offer("steps", "Int -> Int")] });
        let s = screen(&mut v, 70, 30);
        let (y, _) = find(&s, "steps n = n + s");
        assert!(s[y + 1].contains("steps") && s[y + 1].contains("Int -> Int"), "the pop-up: {}", s.join("\n"));
        press_key(&mut v, KeyCode::Esc);
        assert_eq!(v.editor.as_ref().map(|e| e.mode), Some(Mode::Normal));
        let s = screen(&mut v, 70, 30);
        assert!(s[y + 1].starts_with('╰'), "the pop-up is gone: {}", s.join("\n"));
    }

    #[test]
    fn esc_on_offers_asked_for_by_a_key_puts_them_away_only() {
        let mut v = typing_in_a_cell();
        let mut requests = typed(&mut v, " + s");
        requests.extend(press_key(&mut v, KeyCode::Tab).requests);
        let asked = completions(&requests);
        let end = BOOK.find("steps n = n").expect("there") + "steps n = n".len();
        // (the typing's asking, then Tab's once it is answered)
        let [(first, _)] = asked.as_slice() else { panic!("asked once: {asked:?}") };
        let again = v.reply(Reply::Completed { ask: *first, start: end + 3, items: vec![offer("steps", "Int -> Int")] });
        let again = completions(&again);
        let [(second, _)] = again[..] else { panic!("Tab asks again: {again:?}") };
        v.reply(Reply::Completed { ask: second, start: end + 3, items: vec![offer("steps", "Int -> Int")] });
        press_key(&mut v, KeyCode::Esc);
        assert_eq!(v.editor.as_ref().map(|e| e.mode), Some(Mode::Insert));
        let s = screen(&mut v, 70, 30);
        let (y, _) = find(&s, "steps n = n + s");
        assert!(s[y + 1].starts_with('╰'), "the pop-up is gone: {}", s.join("\n"));
    }

    #[test]
    fn enter_on_offers_nobody_chose_from_starts_a_line() {
        let mut v = typing_in_a_cell();
        let asked = completions(&typed(&mut v, " + st"));
        let [(ask, _)] = asked.as_slice() else { panic!("asked") };
        let end = BOOK.find("steps n = n").expect("there") + "steps n = n".len();
        v.reply(Reply::Completed { ask: *ask, start: end + 3, items: vec![offer("steps", "Int -> Int")] });
        press_key(&mut v, KeyCode::Enter);
        assert!(v.notebook.text.contains("steps n = n + st\n\n```"), "a new line: {}", v.notebook.text);
    }

    #[test]
    fn a_word_typed_away_takes_its_offers_with_it() {
        let mut v = typing_in_a_cell();
        let asked = completions(&typed(&mut v, " + s"));
        let [(ask, _)] = asked.as_slice() else { panic!("asked") };
        let end = BOOK.find("steps n = n").expect("there") + "steps n = n".len();
        v.reply(Reply::Completed { ask: *ask, start: end + 3, items: vec![offer("steps", "Int -> Int")] });
        press_key(&mut v, KeyCode::Backspace);
        let s = screen(&mut v, 70, 30);
        let (y, _) = find(&s, "steps n = n +");
        assert!(s[y + 1].starts_with('╰'), "nothing is offered for nothing typed: {}", s.join("\n"));
    }

    #[test]
    fn a_notebook_shown_again_asks_afresh() {
        let mut v = typing_in_a_cell();
        let asked = completions(&typed(&mut v, " + s"));
        assert_eq!(asked.len(), 1);
        // (put away with its asking out, whose answer went to another)
        v.forget_completion();
        let asked = completions(&press_key(&mut v, KeyCode::Tab).requests);
        assert_eq!(asked.len(), 1, "Tab asks: {asked:?}");
    }

    #[test]
    fn tab_asks_and_says_when_there_is_nothing_to_offer_and_a_stale_answer_is_dropped() {
        let mut v = typing_in_a_cell();
        // (an Esc first: what typing asked for is put away)
        let asked = completions(&typed(&mut v, " + zz"));
        let [(first, _)] = asked.as_slice() else { panic!("asked") };
        let end = BOOK.find("steps n = n").expect("there") + "steps n = n".len();
        v.reply(Reply::Completed { ask: *first, start: end + 3, items: Vec::new() });
        let step = press_key(&mut v, KeyCode::Tab);
        let asked = completions(&step.requests);
        let [(second, at)] = asked.as_slice() else { panic!("Tab asks: {asked:?}") };
        assert_eq!(*at, end + 5);
        // an answer to the first asking, come late, is dropped
        v.reply(Reply::Completed { ask: *first, start: end + 3, items: vec![offer("zzTop", "")] });
        let s = screen(&mut v, 70, 30);
        assert!(!s.iter().any(|l| l.contains("zzTop")), "{}", s.join("\n"));
        v.reply(Reply::Completed { ask: *second, start: end + 3, items: Vec::new() });
        assert!(v.message.contains("nothing to complete"), "{}", v.message);
        assert!(v.notebook.text.contains("steps n = n + zz\n"), "Tab typed nothing: {}", v.notebook.text);
    }

    #[test]
    fn g_d_goes_to_a_definition_in_the_notebook_and_says_where_one_elsewhere_is() {
        let mut v = view();
        let Request::Load { generation, .. } = v.load() else { panic!("a load") };
        v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: Vec::new(), diagnostics: Vec::new() });
        // in the eval cell, on `steps`
        press(&mut v, "jjjjjj");
        let step = { v.key(key('g')); v.key(key('d')) };
        let at = BOOK.find("steps 27").expect("there");
        let ask = match step.requests.as_slice() {
            [Request::Definition { ask, at: a, .. }] => {
                assert_eq!(*a, at);
                *ask
            }
            _ => panic!("a definition"),
        };
        let def = BOOK.find("steps n = n").expect("there");
        v.reply(Reply::Definition { ask, place: Some(Place { path: PathBuf::from("Collatz.lidl"), at: def, line: 7, here: true }), why: String::new() });
        assert_eq!(v.selected_cell(), Some(0));
        let e = v.editing().expect("editing the cell defined in");
        assert_eq!(e.cell, 0);
        assert_eq!(e.position(), (1, 0), "on `steps n = n`");
        // elsewhere: said where
        let step = { v.key(key('g')); v.key(key('d')) };
        let [Request::Definition { ask, .. }] = step.requests.as_slice() else { panic!("a definition") };
        v.reply(Reply::Definition { ask: *ask, place: Some(Place { path: PathBuf::from("/cache/std/Prelude.idl"), at: 10, line: 3, here: false }), why: String::new() });
        let s = screen(&mut v, 60, 30);
        assert!(s.iter().any(|l| l.contains("defined in /cache/std/Prelude.idl:3")), "{}", s.join("\n"));
        assert!(v.take_open().is_none());
        // from text, it says how
        press(&mut v, "kk");
        v.key(key(' '));
        v.key(key('l'));
        let step = v.key(key('d'));
        assert!(step.requests.is_empty());
        let s = screen(&mut v, 60, 30);
        assert!(s.iter().any(|l| l.contains("g d goes to the definition")), "{}", s.join("\n"));
    }

    #[test]
    fn ctrl_g_in_the_finder_asks_where_the_name_chosen_is_defined_and_opens_its_file() {
        let mut v = view();
        let step = v.key(ctrl('f'));
        let [Request::Catalog { stamp }] = step.requests.as_slice() else { panic!("the catalog asked for") };
        v.reply(Reply::Catalog { stamp: *stamp, catalog: catalog_of("steps : Int -> Int\nsteps n = n\n") });
        assert!(screen(&mut v, 120, 30).iter().any(|l| l.contains("^g source")), "the finder says how");
        press(&mut v, "List.length");
        let step = v.key(ctrl('g'));
        let ask = match step.requests.as_slice() {
            [Request::Locate { ask, path, sought, .. }] => {
                assert_eq!(sought.name, "Std.Collections.List.length");
                assert_eq!(path, Path::new("Collatz.lidl"));
                *ask
            }
            _ => panic!("where it is defined, asked"),
        };
        assert!(v.finder.is_none(), "the finder closes");
        assert!(status(&mut v).contains("looking for where Std.Collections.List.length is defined"), "{}", status(&mut v));
        // found in a module of code: opened beside the notebook, at its line
        let file = std::env::temp_dir().join(format!("idyll-locate-{}.idl", std::process::id()));
        std::fs::write(&file, "-- a list\nlength : List a -> Int\n").expect("written");
        v.reply(Reply::Definition { ask, place: Some(Place { path: file.clone(), at: 10, line: 2, here: false }), why: String::new() });
        assert_eq!(v.take_open(), Some((file.clone(), Some(2))));
        // and g d in a cell opens one the same way, where it only said so
        press(&mut v, "jjjjjj");
        let step = { v.key(key('g')); v.key(key('d')) };
        let [Request::Definition { ask, .. }] = step.requests.as_slice() else { panic!("a definition") };
        v.reply(Reply::Definition { ask: *ask, place: Some(Place { path: file.clone(), at: 10, line: 2, here: false }), why: String::new() });
        assert_eq!(v.take_open(), Some((file.clone(), Some(2))));
        let _ = std::fs::remove_file(&file);
    }

    fn source_view(tag: &str) -> (PathBuf, View) {
        let file = std::env::temp_dir().join(format!("idyll-source-{tag}-{}.idl", std::process::id()));
        let text: String = (1..=40).map(|i| if i == 20 { "length : List a -> Int\n".to_string() } else { format!("-- line {i}\n") }).collect();
        std::fs::write(&file, &text).expect("written");
        let v = View::of_source(Source::new(&file, text, Some(20)), None).plain();
        (file, v)
    }

    #[test]
    fn a_source_buffer_shows_the_line_gone_to_and_is_only_read() {
        let (file, mut v) = source_view("read");
        let before = std::fs::read_to_string(&file).expect("there");
        assert_eq!(v.path(), file.as_path());
        let s = screen(&mut v, 100, 30);
        assert!(s[0].contains(&format!("{} ", file.file_name().expect("named").to_string_lossy())) && s[0].contains("read-only"), "{}", s.join("\n"));
        assert!(s[0].trim_end().ends_with("20:1"), "where the cursor is: {}", s[0]);
        assert!(s.iter().any(|l| l.contains("▎20 length : List a -> Int")), "{}", s.join("\n"));
        assert!(status(&mut v).starts_with("SOURCE"), "{}", status(&mut v));
        // typing, deleting, a cell, a run: none of them
        for k in ["i", "d", "p", "o", " c"] {
            press(&mut v, k);
            assert!(status(&mut v).contains("open here to be read"), "{k}: {}", status(&mut v));
            press_key(&mut v, KeyCode::Esc);
        }
        press(&mut v, " r");
        assert!(status(&mut v).contains("open here to be read"), "{}", status(&mut v));
        assert!(v.move_to(std::env::temp_dir().join("Elsewhere.lidl")).is_err());
        assert!(v.save_now().is_none());
        assert!(v.tick(Instant::now() + Duration::from_secs(5)).is_none());
        assert_eq!(std::fs::read_to_string(&file).expect("there"), before, "the file is as it was");
        // but the cursor moves, and the prompt is a key away
        press(&mut v, "j");
        assert!(screen(&mut v, 100, 30)[0].trim_end().ends_with("21:1"));
        press(&mut v, ":");
        assert_eq!(v.focus, Focus::Prompt);
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn g_d_and_k_in_a_source_buffer_ask_about_its_own_file() {
        let (file, mut v) = source_view("define");
        let text = std::fs::read_to_string(&file).expect("there");
        press(&mut v, "w");
        let at = text.find("List a").expect("there");
        let step = { v.key(key('g')); v.key(key('d')) };
        let ask = match step.requests.as_slice() {
            [Request::Definition { ask, path, text: t, at: a }] => {
                assert_eq!(path, &file);
                assert_eq!(t, &text);
                assert!(*a <= at && *a >= text.find("length").expect("there"), "on the cursor: {a}");
                *ask
            }
            _ => panic!("a definition, in this file"),
        };
        // defined further on in it: the cursor goes there
        let later = text.find("-- line 35").expect("there");
        v.reply(Reply::Definition { ask, place: Some(Place { path: file.clone(), at: later, line: 35, here: true }), why: String::new() });
        assert!(screen(&mut v, 100, 30)[0].trim_end().ends_with("35:1"), "{}", screen(&mut v, 100, 30)[0]);
        let step = v.key(key('K'));
        assert!(matches!(step.requests.as_slice(), [Request::Hover { path, at, .. }] if path == &file && *at == later));
        // in the finder, Ctrl-g asks from this file too
        let step = v.key(ctrl('f'));
        let [Request::Catalog { stamp }] = step.requests.as_slice() else { panic!("the catalog asked for") };
        v.reply(Reply::Catalog { stamp: *stamp, catalog: catalog_of("") });
        press(&mut v, "showInt");
        let step = v.key(ctrl('g'));
        assert!(matches!(step.requests.as_slice(), [Request::Locate { path, .. }] if path == &file));
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn an_idyll_file_chosen_in_the_tree_opens_to_be_read() {
        let (dir, mut v) = project_view("source");
        std::fs::write(dir.join("Lib.idl"), "x = 1\n").expect("written");
        press(&mut v, " e");
        let lib = v.tree.as_ref().and_then(|t| t.rows().iter().position(|r| r.path.ends_with("Lib.idl"))).expect("listed");
        press(&mut v, "g");
        for _ in 0..lib {
            press(&mut v, "j");
        }
        v.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let opened = v.take_open().map(|(p, line)| (p.canonicalize().expect("there"), line));
        assert_eq!(opened, Some((dir.join("Lib.idl").canonicalize().expect("there"), None)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_definition_in_another_notebook_opens_it() {
        let dir = std::env::temp_dir().join(format!("idyll-notebook-definition-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        let other = dir.join("Other.lidl");
        std::fs::write(&other, "# Other\n").expect("written");
        let mut v = view();
        press(&mut v, "jjj");
        let step = { v.key(key('g')); v.key(key('d')) };
        let [Request::Definition { ask, .. }] = step.requests.as_slice() else { panic!("a definition") };
        v.reply(Reply::Definition { ask: *ask, place: Some(Place { path: other.clone(), at: 0, line: 1, here: false }), why: String::new() });
        assert_eq!(v.take_open(), Some((other, None)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// [`BROKEN`] as if it checked, but for its goal.
    fn checks_but_for_its_goal(v: &mut View, generation: u64) {
        let later = BROKEN.find("?later").expect("there");
        let goal = Goal { name: "later".into(), ty: "Int".into(), context: vec![("x".into(), "Int".into())], span: (later, later + 6) };
        let diagnostics = vec![Problem { level: Level::Goal, message: "?later : Int".into(), detail: Vec::new(), span: (later, later + 6) }];
        v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: vec![goal], diagnostics });
    }

    #[test]
    fn the_goals_pane_lists_each_goal_and_jumps_to_it_searches_it_and_fills_it() {
        let (mut v, generation) = broken();
        checks_but_for_its_goal(&mut v, generation);
        // from the prose, so that the pane starts at the first goal
        v.key(key(' '));
        v.key(key('g'));
        v.key(key('g'));
        assert_eq!(v.focus, Focus::Side);
        let s = screen(&mut v, 120, 30);
        let (y, x) = find(&s, "goals · 1");
        assert!(x > 50, "beside the notebook: {}", s.join("\n"));
        assert!(s[y + 1].contains("▸ ?later : Int"), "{}", s.join("\n"));
        assert!(s[y + 2].contains("line 10"), "{}", s.join("\n"));
        assert!(s[y + 3].contains("x : Int"), "{}", s.join("\n"));
        // Enter puts the cursor on it, and the pane stays
        press(&mut v, "k");
        v.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(v.focus, Focus::Edit);
        assert_eq!(v.selected_cell(), Some(0));
        assert_eq!(v.cursor_byte(), BROKEN.find("?later"));
        assert!(screen(&mut v, 120, 30).iter().any(|l| l.contains("goals · 1")));
        // proof search, on the goal at hand, its terms in a picker
        v.key(key(' '));
        v.key(key('g'));
        v.key(key('g'));
        v.key(key(' '));
        v.key(key('g'));
        let step = v.key(key('p'));
        match step.requests.as_slice() {
            [Request::Search { goal, .. }] => assert_eq!(goal.name, "later"),
            _ => panic!("a search"),
        }
        let s = screen(&mut v, 120, 30);
        assert!(s.iter().any(|l| l.contains("Proof search · ?later")), "{}", s.join("\n"));
        v.reply(Reply::Found { generation, goal: "later".into(), terms: vec!["x".into(), "((\\x -> x) x)".into()], why: String::new() });
        let s = screen(&mut v, 120, 30);
        assert!(s.iter().any(|l| l.contains("▸ x")), "{}", s.join("\n"));
        assert!(s.iter().any(|l| l.contains("((\\x -> x) x)")), "{}", s.join("\n"));
        v.key(key('j'));
        v.key(key('k'));
        v.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(v.notebook.text.contains("y = x\n"), "{}", v.notebook.text);
        assert!(v.unsaved());
        // `t` in the pane begins tactic mode on the chosen goal
        let (mut v, generation) = broken();
        checks_but_for_its_goal(&mut v, generation);
        v.key(key(' '));
        v.key(key('g'));
        v.key(key('g'));
        v.key(key('t'));
        assert_eq!(v.focus, Focus::Prompt);
        let s = screen(&mut v, 120, 30);
        assert!(s.iter().any(|l| l.starts_with("─ tactic mode · ?later")), "{}", s.join("\n"));
    }

    #[test]
    fn proof_search_that_finds_nothing_says_so() {
        let (mut v, generation) = broken();
        // (the code has an error: nothing is sent)
        v.key(key(' '));
        v.key(key('g'));
        assert!(v.key(key('p')).requests.is_empty());
        v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: vec![Goal { name: "g".into(), ty: "Int".into(), context: Vec::new(), span: (0, 2) }], diagnostics: Vec::new() });
        v.key(key(' '));
        v.key(key('g'));
        assert_eq!(v.key(key('p')).requests.len(), 1);
        v.reply(Reply::Found { generation, goal: "g".into(), terms: Vec::new(), why: "proof search found nothing the checker takes for ?g".into() });
        let s = screen(&mut v, 80, 30);
        assert!(!s.iter().any(|l| l.contains("Proof search ·")), "{}", s.join("\n"));
        assert!(s.iter().any(|l| l.contains("found nothing")), "{}", s.join("\n"));
    }

    #[test]
    fn space_l_is_the_language_menu_and_space_capital_l_the_lessons() {
        let book = "# F\n\n```idyll\nx   =   1\n```\n\n```idyll eval\n1 +   1\n```\n";
        let mut v = View::new(Notebook::new(Path::new("F.lidl"), book.to_string()), None).plain();
        press(&mut v, "j");
        v.key(key(' '));
        let s = screen(&mut v, 60, 30);
        assert!(s.iter().any(|l| l.contains("l    language…")), "{}", s.join("\n"));
        assert!(!s.iter().any(|l| l.contains("the lesson…")), "only in a lesson: {}", s.join("\n"));
        v.key(key('l'));
        let s = screen(&mut v, 60, 30);
        assert!(s.iter().any(|l| l.contains("╭ Space l · language ")), "{}", s.join("\n"));
        // f sets out the cell, as idyll fmt does
        v.key(key('f'));
        assert_eq!(v.notebook.cell_text(0), "x = 1\n");
        assert!(v.unsaved());
        // an eval cell is left as it is
        press(&mut v, "jj l");
        v.key(key('f'));
        assert_eq!(v.notebook.cell_text(1), "1 +   1\n");
        // and the language menu's hover is at the editor's cursor
        v.key(key(' '));
        let s = screen(&mut v, 60, 30);
        assert!(s.iter().any(|l| l.contains("l    language…")), "{}", s.join("\n"));
        assert!(s.iter().any(|l| l.contains("run this cell")), "the whole menu: {}", s.join("\n"));
        v.key(key('l'));
        let step = v.key(key('h'));
        let eval = v.notebook.text.find("1 +").expect("there");
        assert!(matches!(step.requests.as_slice(), [Request::Hover { at, .. }] if *at == eval));
        assert!(v.editing().is_some(), "still editing");
    }

    /// The editor's piece: its index in the notebook's cells, or `None`
    /// for prose, and the cursor's line and column.
    fn at(v: &View) -> (Option<usize>, (usize, usize)) {
        let e = v.editing().expect("the cursor is in the document");
        ((!v.prose_edit).then_some(e.cell), e.position())
    }

    #[test]
    fn the_cursor_starts_in_the_document() {
        let v = view();
        assert_eq!(v.focus, Focus::Edit);
        assert_eq!(v.selected, 0);
        assert_eq!(at(&v), (None, (0, 0)), "on the first line of the first piece, the heading");
        assert_eq!(v.editing().map(|e| e.mode), Some(Mode::Normal));
        // a notebook that starts with a cell starts in it
        let v = View::new(Notebook::new(Path::new("C.lidl"), "```idyll\nx = 1\n```\n\nText.\n".to_string()), None).plain();
        assert_eq!(at(&v), (Some(0), (0, 0)));
    }

    #[test]
    fn j_crosses_from_text_into_the_next_cell_and_back() {
        let mut v = view();
        // the heading's three lines, then the cell's first
        press(&mut v, "jj");
        assert_eq!(at(&v), (None, (2, 0)));
        press(&mut v, "j");
        assert_eq!(at(&v), (Some(0), (0, 0)));
        assert_eq!(v.selected_cell(), Some(0));
        press(&mut v, "k");
        assert_eq!(at(&v), (None, (2, 0)), "back on the text's last line");
        // the arrows, in insert mode too, cross as well
        press(&mut v, "i");
        v.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(at(&v), (Some(0), (0, 0)));
        assert_eq!(v.editing().map(|e| e.mode), Some(Mode::Insert), "still inserting");
        v.key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(at(&v), (None, (2, 0)));
        // past the last piece and before the first, nothing moves
        press(&mut v, "⎋");
        for _ in 0..12 {
            press(&mut v, "j");
        }
        assert_eq!(at(&v), (Some(2), (0, 0)), "on the last cell");
        for _ in 0..12 {
            press(&mut v, "k");
        }
        assert_eq!(at(&v), (None, (0, 0)));
    }

    #[test]
    fn the_column_is_kept_across_pieces() {
        let mut v = view();
        // `steps n = n`, at its tenth column
        v.open_piece(1, Where::Last(10));
        assert_eq!(at(&v), (Some(0), (1, 10)));
        press(&mut v, "j");
        assert_eq!(at(&v), (None, (0, 10)), "27 is the slow one.");
        press(&mut v, "j");
        assert_eq!(at(&v), (Some(1), (0, 8)), "`steps 27` is shorter");
        press(&mut v, "k");
        assert_eq!(at(&v), (None, (0, 10)), "the column kept");
    }

    #[test]
    fn space_c_c_splits_the_paragraph_at_the_cursor() {
        let mut v = View::new(Notebook::new(Path::new("Two.lidl"), "One.\nTwo.\n".to_string()), None).plain();
        v.open_piece(0, Where::First(0));
        press(&mut v, " cc");
        assert_eq!(v.notebook.text, "One.\n\n```idyll\n```\n\nTwo.\n");
        assert!(matches!(v.pieces().as_slice(), [Piece::Prose(_), Piece::Cell(0), Piece::Prose(_)]), "{:?}", v.pieces());
        assert_eq!(at(&v), (Some(0), (0, 0)));
        assert_eq!(v.editing().map(|e| e.mode), Some(Mode::Insert));
        press(&mut v, "x = 1");
        assert_eq!(v.notebook.cell_text(0), "x = 1\n");
        assert_eq!(v.notebook.text, "One.\n\n```idyll\nx = 1\n```\n\nTwo.\n");
    }

    #[test]
    fn space_c_e_makes_an_eval_cell_here() {
        // in text, on the heading's line: between it and the line after
        let mut v = view();
        v.open_piece(0, Where::First(0));
        press(&mut v, " ce");
        assert!(v.notebook.text.starts_with("# Collatz\n\n```idyll eval\n```\n\nHow many steps it takes:\n"), "{}", v.notebook.text);
        assert_eq!(v.notebook.cells()[0].kind, Kind::Run);
        assert_eq!(at(&v), (Some(0), (0, 0)));
        assert_eq!(v.editing().map(|e| e.mode), Some(Mode::Insert));
        // in a cell, on its first line: after the whole cell
        let mut v = view();
        v.open_piece(1, Where::First(0));
        press(&mut v, " ce");
        assert!(v.notebook.text.contains("steps n = n\n```\n\n```idyll eval\n```\n\n27 is the slow one."), "{}", v.notebook.text);
        assert_eq!(v.notebook.cells()[1].kind, Kind::Run);
        assert_eq!(at(&v), (Some(1), (0, 0)));
        assert_eq!(v.editing().map(|e| e.mode), Some(Mode::Insert));
    }

    #[test]
    fn o_opens_a_line_in_text() {
        let mut v = View::new(Notebook::new(Path::new("Two.lidl"), "One.\nTwo.\n".to_string()), None).plain();
        v.open_piece(0, Where::First(0));
        press(&mut v, "o");
        assert_eq!(v.editing().map(|e| e.mode), Some(Mode::Insert));
        press(&mut v, "x");
        assert_eq!(v.notebook.text, "One.\nx\nTwo.\n");
        assert!(v.notebook.cells().is_empty(), "no new cell");
        assert_eq!(at(&v), (None, (1, 1)));
    }

    #[test]
    fn esc_does_not_leave_the_document() {
        let mut v = view();
        press(&mut v, "jjj");
        press(&mut v, "⎋⎋⎋");
        assert_eq!(v.focus, Focus::Edit);
        assert_eq!(at(&v), (Some(0), (0, 0)));
        assert!(!v.key(ctrl('c')).quit, "Ctrl-c in the document is the editor's");
        assert_eq!(v.focus, Focus::Edit);
        assert_eq!(v.message, ":q quits (or Ctrl-c at the prompt)", "and says how to quit");
        press(&mut v, "ix⎋⎋");
        assert_eq!(v.focus, Focus::Edit);
        assert_eq!(v.editing().map(|e| e.mode), Some(Mode::Normal));
        assert!(!v.key(key('q')).quit, "q is no key of the document's");
        // the prompt is left with Esc, back to the cursor as it was
        press_key(&mut v, KeyCode::Tab);
        assert_eq!(v.focus, Focus::Prompt);
        press_key(&mut v, KeyCode::Esc);
        assert_eq!(v.focus, Focus::Edit);
        assert_eq!(at(&v), (Some(0), (0, 1)));
        // and the notebook is left from the prompt, with :q or Ctrl-c
        press_key(&mut v, KeyCode::Tab);
        assert!(v.key(ctrl('c')).quit);
        press(&mut v, ":q");
        assert!(press_key(&mut v, KeyCode::Enter).quit);
    }

    #[test]
    fn an_empty_notebook_takes_typing() {
        let mut v = View::new(Notebook::new(Path::new("Empty.lidl"), String::new()), None).plain();
        assert_eq!(v.focus, Focus::Edit);
        assert_eq!(at(&v), (None, (0, 0)), "in empty text");
        press(&mut v, "iHi⎋");
        assert_eq!(v.notebook.text, "Hi");
        assert_eq!(v.notebook.pieces().len(), 1);
        assert_eq!(at(&v), (None, (0, 2)));
    }

    #[test]
    fn deleting_a_paragraph_keeps_the_cursor() {
        let mut v = view();
        v.open_piece(2, Where::First(0));
        press(&mut v, "%d");
        assert!(!v.notebook.text.contains("27 is"), "{}", v.notebook.text);
        assert_eq!(v.focus, Focus::Edit);
        assert_eq!(at(&v), (None, (0, 0)), "still there to type in");
        // once the cursor goes on, the empty text is no piece any more
        press(&mut v, "j");
        assert_eq!(at(&v), (Some(1), (0, 0)));
        assert_eq!(v.pieces().len(), 4);
        press(&mut v, "k");
        assert_eq!(at(&v), (Some(0), (1, 0)), "the cell before it, on its last line");
    }

    #[test]
    fn a_fence_typed_in_text_keeps_the_cursor() {
        let mut v = view();
        v.open_piece(2, Where::First(0));
        press(&mut v, "A⏎```idyll⏎x = 1⏎```");
        assert_eq!(v.focus, Focus::Edit);
        let e = v.editing().expect("still editing");
        assert_eq!(e.mode, Mode::Insert);
        let cell = (0..v.notebook.cells().len()).find(|&i| v.notebook.cell_text(i).trim() == "x = 1").unwrap_or_else(|| panic!("a cell of x = 1 in\n{}", v.notebook.text));
        assert_eq!(at(&v).0, Some(cell), "the cursor in the cell typed");
        assert!(v.notebook.text.contains("27 is the slow one.\n```idyll\n"), "{}", v.notebook.text);
        assert_eq!(v.notebook.cells().len(), 4, "the cells after it as they were: {}", v.notebook.text);
        assert_eq!(v.notebook.cell_text(cell + 1), "steps 27\n");
    }

    #[test]
    fn a_reload_keeps_the_cursor_where_it_was() {
        let mut v = view();
        let _ = v.load();
        v.open_piece(3, Where::First(3));
        assert_eq!(at(&v), (Some(1), (0, 3)));
        let text = v.notebook.text.replace("How many steps it takes:", "How many steps it takes, from any number at all, before it reaches one:");
        v.notebook.replace(text);
        let Request::Load { generation, .. } = v.reloaded() else { panic!("a load") };
        v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: Vec::new(), diagnostics: Vec::new() });
        assert_eq!(at(&v), (Some(1), (0, 3)), "still in the second cell");
        assert_eq!(v.selected_cell(), Some(1));
        // in text, the same
        v.open_piece(2, Where::First(4));
        let text = v.notebook.text.replace("# Collatz", "# The Collatz sequence");
        v.notebook.replace(text);
        let _ = v.reloaded();
        assert_eq!(at(&v), (None, (0, 4)));
        press(&mut v, "i!⎋");
        assert!(v.notebook.text.contains("27 i!s the slow one."), "typed in the right place: {}", v.notebook.text);
        // its text changed too: at the same line and column of what is there now
        let text = v.notebook.text.replace("27 i!s the slow one.", "Twenty-seven is the slow one.");
        v.notebook.replace(text);
        let _ = v.reloaded();
        assert_eq!(at(&v), (None, (0, 5)));
        press(&mut v, "i!⎋");
        assert!(v.notebook.text.contains("Twent!y-seven"), "{}", v.notebook.text);
    }

    #[test]
    fn a_cell_added_above_elsewhere_keeps_the_cursor_in_its_cell() {
        let mut v = view();
        let _ = v.load();
        v.open_piece(3, Where::First(3));
        let text = v.notebook.text.replace("27 is the slow one.", "```idyll\nmore = 2\n```\n\n27 is the slow one.");
        v.notebook.replace(text);
        let _ = v.reloaded();
        assert_eq!(v.notebook.cells().len(), 4);
        assert_eq!(at(&v), (Some(2), (0, 3)), "still in `steps 27`, now the third cell");
        assert_eq!(v.notebook.cell_text(2), "steps 27\n");
    }

    #[test]
    fn a_key_after_g_is_the_editors() {
        let mut v = view();
        press(&mut v, "jjjg ");
        assert!(v.space.is_none(), "Space after g opens no menu");
        press(&mut v, "g:");
        assert_eq!(v.focus, Focus::Edit, ": after g opens no prompt");
        // and the menu is there again after
        press(&mut v, " ");
        assert!(v.space.is_some());
    }

    #[test]
    fn an_output_written_above_the_cursor_keeps_the_text_whole() {
        let book = "# R\n\n```idyll eval\n1 + 1\n```\n\nAfter.\n";
        // (an output written is saved, so the file is in a scratch folder)
        let dir = std::env::temp_dir().join(format!("idyll-notebook-output-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        let mut v = View::new(Notebook::new(&dir.join("R.lidl"), book.to_string()), None).plain();
        let Request::Load { generation, .. } = v.load() else { panic!("a load") };
        v.open_piece(1, Where::First(0));
        press(&mut v, " r");
        v.open_piece(2, Where::First(0));
        press(&mut v, "i");
        let hash = v.notebook.hash(0);
        v.reply(Reply::Ran { generation, cell: 0, hash: hash.clone(), said: "2 : Int".into() });
        press(&mut v, "Now ⎋");
        assert_eq!(v.notebook.text, format!("# R\n\n```idyll eval\n1 + 1\n```\n\n```output {hash}\n2 : Int\n```\n\nNow After.\n"));
        assert_eq!(v.editing().map(|e| e.mode), Some(Mode::Normal));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_page_down_takes_the_cursor_with_the_screen() {
        let book: String = (0..30).map(|i| format!("```idyll\nx{i} = {i}\n```\n\n")).collect();
        let mut v = View::new(Notebook::new(Path::new("Long.lidl"), book), None).plain();
        let _ = screen(&mut v, 60, 24);
        assert_eq!(at(&v), (Some(0), (0, 0)));
        v.key(ctrl('d'));
        let s = screen(&mut v, 60, 24);
        let (cell, _) = at(&v);
        assert!(cell.is_some_and(|c| c > 0), "the cursor went down with the screen: {cell:?}");
        let shown = format!("x{} = ", cell.unwrap_or(0));
        assert!(s.iter().any(|l| l.contains(&shown)), "and is on it: {}", s.join("\n"));
        assert!(!s.iter().any(|l| l.contains("x0 = 0")), "the screen moved: {}", s.join("\n"));
        v.key(ctrl('u'));
        let _ = screen(&mut v, 60, 24);
        assert_eq!(at(&v).0, Some(0), "and back up");
    }

    #[test]
    fn text_being_edited_has_no_box() {
        let mut v = view();
        let s = screen(&mut v, 50, 30);
        assert!(!s.iter().any(|l| l.contains("text · ")), "{}", s.join("\n"));
        // the first box on the screen is the first cell's
        let first = s.iter().find(|l| l.starts_with('╭')).cloned().unwrap_or_default();
        assert!(first.starts_with("╭ idyll"), "{}", s.join("\n"));
        assert_eq!(s[1], " # Collatz", "the cursor's line as written, where a box's border was");
        assert!(s.iter().any(|l| l == " How many steps it takes:"), "{}", s.join("\n"));
    }

    #[test]
    fn only_the_cursors_line_is_raw() {
        let mut v = View::new(Notebook::new(Path::new("T.lidl"), "# Title\nBody.\n".to_string()), None).plain();
        press(&mut v, "j");
        assert_eq!(at(&v), (None, (1, 0)));
        let s = screen(&mut v, 40, 12);
        assert_eq!(&s[1..3], [" Title", " Body."], "{}", s.join("\n"));
        press(&mut v, "k");
        let s = screen(&mut v, 40, 12);
        assert_eq!(&s[1..3], [" # Title", " Body."], "{}", s.join("\n"));
    }

    #[test]
    fn the_mode_is_on_the_status_line() {
        let mut v = view();
        let s = screen(&mut v, 100, 30);
        assert!(s[29].starts_with(" NORMAL  j/k move"), "{}", s[29]);
        assert!(s[29].contains(":q quit"), "{}", s[29]);
        assert!(!s[29].contains("Space L k"), "only in a lesson: {}", s[29]);
        // in a lesson, how to check it too
        v.lesson = Some((Which::Types, 0));
        let s = screen(&mut v, 120, 30);
        assert!(s[29].ends_with("Tab prompt · Space L k check · :q quit"), "{}", s[29]);
        v.lesson = None;
        press(&mut v, "i");
        let s = screen(&mut v, 100, 30);
        assert!(s[29].starts_with(" INSERT  Tab completes · Esc normal mode"), "{}", s[29]);
        // and no box's title says it
        assert!(!s.iter().any(|l| l.contains("· insert") || l.contains("· normal")), "{}", s.join("\n"));
        press(&mut v, "⎋jjj");
        let s = screen(&mut v, 100, 30);
        assert!(s.iter().any(|l| l.starts_with("╭ idyll ─")), "a cell's title is its kind: {}", s.join("\n"));
    }

    /// The screen's cursor, after a frame of `w` by `h`.
    fn cursor_at(v: &mut View, w: u16, h: u16) -> (u16, u16) {
        let mut t = Terminal::new(TestBackend::new(w, h)).expect("a test terminal");
        t.draw(|f| v.draw(f)).expect("drawn");
        let p = t.get_cursor_position().expect("a cursor");
        (p.x, p.y)
    }

    #[test]
    fn a_wrapped_line_puts_the_cursor_on_the_right_row() {
        let book = "One two three four five six seven eight nine ten.\nNext.\n";
        let mut v = View::new(Notebook::new(Path::new("W.lidl"), book.to_string()), None).plain();
        // (28 columns for the text: `One two three four five six`, then the rest)
        let s = screen(&mut v, 30, 12);
        assert_eq!(&s[1..4], [" One two three four five six", " seven eight nine ten.", " Next."], "{}", s.join("\n"));
        assert_eq!(cursor_at(&mut v, 30, 12), (1, 1));
        press(&mut v, "A");
        assert_eq!(cursor_at(&mut v, 30, 12), (1 + 21, 2), "at the end of the second row");
        // j goes on to the next line as written, below both rows
        press(&mut v, "⎋j");
        assert_eq!(at(&v), (None, (1, 5)));
        assert_eq!(cursor_at(&mut v, 30, 12).1, 3);
        // the line it left is wrapped as prose is, on the same two rows
        let s = screen(&mut v, 30, 12);
        assert_eq!(&s[1..4], [" One two three four five six", " seven eight nine ten.", " Next."], "{}", s.join("\n"));
        // and back on it, at its start, the cursor is on its first row
        press(&mut v, "kgh");
        assert_eq!(cursor_at(&mut v, 30, 12), (1, 1));
    }

    #[test]
    fn an_indented_line_is_drawn_with_its_indent_and_the_cursor_on_it() {
        let mut v = View::new(Notebook::new(Path::new("I.lidl"), "  - item\nNext.\n".to_string()), None).plain();
        assert_eq!(at(&v), (None, (0, 0)));
        let s = screen(&mut v, 30, 12);
        assert_eq!(&s[1..3], ["   - item", " Next."], "the cursor's line as written, indent and all: {}", s.join("\n"));
        assert_eq!(cursor_at(&mut v, 30, 12), (1, 1), "on the line's first character, a space");
        press(&mut v, "ll");
        assert_eq!(cursor_at(&mut v, 30, 12), (3, 1), "on the dash");
        // shown as prose, off the cursor's line, it keeps its indent too
        press(&mut v, "j");
        let s = screen(&mut v, 30, 12);
        assert_eq!(&s[1..3], ["   - item", " Next."], "{}", s.join("\n"));
    }

    #[test]
    fn a_line_ending_in_cr_lf_puts_the_cursor_where_it_is_drawn() {
        // 28 columns for the text: the first line just fits, its `\r` left out
        let book = "One two three four five sixx\r\nNext.\r\n";
        let mut v = View::new(Notebook::new(Path::new("C.lidl"), book.to_string()), None).plain();
        // (`A` puts the cursor after the `\r`, as the editor counts it)
        press(&mut v, "A");
        let s = screen(&mut v, 30, 12);
        assert_eq!(&s[1..3], [" One two three four five sixx", " Next."], "{}", s.join("\n"));
        assert_eq!(cursor_at(&mut v, 30, 12).1, 1, "on the one row the line is drawn in");
    }

    #[test]
    fn cursor_style_follows_the_mode() {
        let mut v = view();
        assert_eq!(v.cursor_style(), Some(Mode::Normal));
        press(&mut v, "i");
        assert_eq!(v.cursor_style(), Some(Mode::Insert));
        press(&mut v, "⎋");
        assert_eq!(v.cursor_style(), Some(Mode::Normal));
        press_key(&mut v, KeyCode::Tab);
        assert_eq!(v.cursor_style(), None, "the prompt has the keys");
        press_key(&mut v, KeyCode::Esc);
        assert_eq!(v.cursor_style(), Some(Mode::Normal));
    }

    #[test]
    fn a_cell_gone_from_the_end_puts_the_cursor_near_where_it_was() {
        let book = "# T\n\n```idyll\nx = 1\n```\n\n```idyll\ny = 2\n```\n\nA long last paragraph, long enough that the end of the file is far from where the cell was.\n";
        let mut v = View::new(Notebook::new(Path::new("G.lidl"), book.to_string()), None).plain();
        let _ = v.load();
        v.open_piece(2, Where::First(0));
        assert_eq!(at(&v), (Some(1), (0, 0)));
        let gone = v.notebook.text.replace("```idyll\ny = 2\n```\n\n", "");
        v.notebook.replace(gone);
        let _ = v.reloaded();
        // where `y = 2` was is nine bytes into the paragraph now
        assert_eq!(at(&v), (None, (0, 9)), "near where it was, not at the end of the file");
    }

    #[test]
    fn a_cell_added_above_the_text_keeps_the_cursor_in_its_text() {
        let mut v = view();
        let _ = v.load();
        v.open_piece(2, Where::First(3));
        assert_eq!(at(&v), (None, (0, 3)));
        let text = v.notebook.text.replace("# Collatz\n\n", "# Collatz\n\n```idyll\nmore = 2\n```\n\n");
        v.notebook.replace(text);
        let _ = v.reloaded();
        assert_eq!(v.notebook.cells().len(), 4);
        assert_eq!(at(&v), (None, (0, 3)));
        press(&mut v, "i!⎋");
        assert!(v.notebook.text.contains("27 !is the slow one."), "still in its paragraph: {}", v.notebook.text);
    }

    #[test]
    fn a_fence_typed_in_a_cell_keeps_the_cursor() {
        let mut v = view();
        v.open_piece(1, Where::Last(11));
        let typed = v.notebook.text.find("steps n = n").expect("there") + "steps n = n\n```".len();
        press(&mut v, "A⏎```");
        assert_eq!(v.focus, Focus::Edit);
        assert_eq!(v.editing().map(|e| e.mode), Some(Mode::Insert), "still inserting");
        let at = v.cursor_byte().expect("the cursor in a piece");
        assert!(at.abs_diff(typed) <= 4, "the cursor near where the fence was typed: {at} for {typed} in\n{}", v.notebook.text);
        // and typing goes on there
        press(&mut v, "⎋");
        assert!(v.editing().is_some());
    }

    #[test]
    fn ctrl_c_at_an_empty_prompt_in_tactic_mode_only_leaves_the_prompt() {
        let mut v = view();
        let Request::Load { generation, .. } = v.load() else { panic!("a load") };
        let goal = Goal { name: "p".into(), ty: "Eq Nat (S n) (S n)".into(), context: Vec::new(), span: (0, 0) };
        v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: vec![goal], diagnostics: Vec::new() });
        press_key(&mut v, KeyCode::Tab);
        press(&mut v, ":tactic ?p");
        press_key(&mut v, KeyCode::Enter);
        assert_eq!(v.focus, Focus::Prompt);
        assert!(v.proof.is_some());
        assert!(!v.key(ctrl('c')).quit, "in tactic mode Ctrl-c does not quit");
        assert_eq!(v.focus, Focus::Edit);
        assert!(v.proof.is_some(), "tactic mode goes on");
    }

    #[test]
    fn space_c_k_leaves_the_cursor_on_the_last_character() {
        let mut v = view();
        v.reply(Reply::Answered { entry: "double x = x * 2".into(), said: "double : Int -> Int".into(), declares: true });
        press(&mut v, "jjj ck");
        assert_eq!(at(&v), (Some(1), (0, 15)), "on the last `2`, as normal mode has it");
    }

    #[test]
    fn a_selection_in_text_is_drawn_reversed_on_its_wrapped_rows() {
        let book = "# T\n\nOne two three four five six seven eight nine ten.\n";
        let mut v = View::new(Notebook::new(Path::new("S.lidl"), book.to_string()), None).plain();
        // the long line selected whole: both its rows reversed, the heading not
        press(&mut v, "jjx");
        let buf = drawn(&mut v, 30, 12);
        let reversed = |x: u16, y: u16| buf.cell((x, y)).is_some_and(|c| c.modifier.contains(Modifier::REVERSED));
        assert!(!reversed(1, 1), "the heading");
        assert!((1..28).all(|x| reversed(x, 3)), "`One two three four five six`");
        assert!((1..22).all(|x| reversed(x, 4)), "`seven eight nine ten.`");
        assert!(!reversed(1, 5));
    }

    #[test]
    fn a_page_down_in_text_puts_the_cursor_on_the_line_drawn_there() {
        let book: String = (0..40).map(|i| format!("Paragraph {i}.\n\n")).collect();
        let mut v = View::new(Notebook::new(Path::new("P.lidl"), book), None).plain();
        let _ = screen(&mut v, 60, 24);
        v.key(ctrl('d'));
        let (line, _) = at(&v).1;
        assert!(line > 0, "the cursor went down with the screen");
        let s = screen(&mut v, 60, 24);
        let (_, y) = cursor_at(&mut v, 60, 24);
        assert_eq!(s[y as usize], format!(" {}", v.notebook.text.split('\n').nth(line).unwrap_or("")), "{}", s.join("\n"));
    }

    #[test]
    fn typing_in_a_long_text_keeps_the_cursor_on_its_row() {
        let book: String = (0..60).map(|i| format!("Line {i}.\n")).collect();
        let mut v = View::new(Notebook::new(Path::new("L.lidl"), book), None).plain();
        let _ = screen(&mut v, 40, 20);
        for _ in 0..40 {
            press(&mut v, "j");
            let _ = screen(&mut v, 40, 20);
        }
        for _ in 0..8 {
            press(&mut v, "k");
            let _ = screen(&mut v, 40, 20);
        }
        let before = cursor_at(&mut v, 40, 20);
        press(&mut v, "iZ");
        assert_eq!(cursor_at(&mut v, 40, 20), (before.0 + 1, before.1), "the screen does not jump");
    }

    #[test]
    fn space_c_t_and_space_c_k_go_after_the_cursors_paragraph() {
        let book = "One.\nmore.\n\nTwo.\n\nThree.\n";
        let mut v = View::new(Notebook::new(Path::new("P.lidl"), book.to_string()), None).plain();
        press(&mut v, " ct");
        assert_eq!(v.notebook.text, "One.\nmore.\n\nText.\n\nTwo.\n\nThree.\n");
        let mut v = View::new(Notebook::new(Path::new("P.lidl"), book.to_string()), None).plain();
        v.reply(Reply::Answered { entry: "x = 1".into(), said: "x : Int".into(), declares: true });
        press(&mut v, " ck");
        assert_eq!(v.notebook.text, "One.\nmore.\n\n```idyll\nx = 1\n```\n\nTwo.\n\nThree.\n");
        // on the last paragraph, at the end of the text
        let mut v = View::new(Notebook::new(Path::new("P.lidl"), book.to_string()), None).plain();
        press(&mut v, "jjjjj ct");
        assert_eq!(v.notebook.text, "One.\nmore.\n\nTwo.\n\nThree.\n\nText.\n");
    }

    #[test]
    fn what_is_copied_in_text_is_pasted_in_a_cell() {
        let mut v = View::new(Notebook::new(Path::new("R.lidl"), "Hello world.\n\n```idyll\nx = 1\n```\n".to_string()), None).plain();
        press(&mut v, "ey");
        press(&mut v, "jgh");
        assert_eq!(at(&v), (Some(0), (0, 0)));
        press(&mut v, "p");
        assert_eq!(v.notebook.cell_text(0), "xHello = 1\n");
    }

    #[test]
    fn alt_and_a_key_in_insert_mode_is_esc_and_the_key() {
        let mut v = View::new(Notebook::new(Path::new("A.lidl"), "One.\nTwo.\n".to_string()), None).plain();
        press(&mut v, "ix");
        v.key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::ALT));
        assert_eq!(v.notebook.text, "xOne.\nTwo.\n", "no j typed");
        assert_eq!(v.editing().map(|e| e.mode), Some(Mode::Normal));
        assert_eq!(at(&v), (None, (1, 1)));
        // the notebook's own keys too: Alt-Space is Esc and the menu
        press(&mut v, "i");
        v.key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::ALT));
        assert_eq!(v.space, Some(' '));
    }

    #[test]
    fn enter_in_text_adds_no_code_indent() {
        let mut v = View::new(Notebook::new(Path::new("P.lidl"), "Here is the proof\n".to_string()), None).plain();
        press(&mut v, "A⏎next where⏎x");
        assert_eq!(v.notebook.text, "Here is the proof\nnext where\nx\n");
    }

    #[test]
    fn a_cell_ending_in_a_blank_line_has_the_cursor_inside_its_box() {
        let mut v = View::new(Notebook::new(Path::new("B.lidl"), "```idyll\nx = 1\n\n```\n\nText.\n".to_string()), None).plain();
        assert_eq!(at(&v), (Some(0), (0, 0)));
        press(&mut v, "j");
        assert_eq!(at(&v), (Some(0), (1, 0)), "on the blank line");
        let s = screen(&mut v, 30, 12);
        let bottom = s.iter().position(|l| l.starts_with('╰')).expect("the cell's bottom border");
        let (_, y) = cursor_at(&mut v, 30, 12);
        assert!((y as usize) < bottom, "the cursor (row {y}) is inside the box (bottom {bottom}): {}", s.join("\n"));
        // so is it on a line opened after the last
        press(&mut v, "k");
        press(&mut v, "o");
        let s = screen(&mut v, 30, 12);
        let bottom = s.iter().position(|l| l.starts_with('╰')).expect("the cell's bottom border");
        let (_, y) = cursor_at(&mut v, 30, 12);
        assert!((y as usize) < bottom, "the cursor (row {y}) is inside the box (bottom {bottom}): {}", s.join("\n"));
    }

    /// A view of lesson `n`'s notebook, as `:learn` opens it, keeping the
    /// lessons done in a file of its own (named by `tag`), with colours.
    fn lesson_view(n: usize, tag: &str) -> (View, PathBuf) {
        let lesson = &learn::course().lessons[n];
        let path = Path::new("/nowhere/Learn").join(&lesson.file);
        let mut v = View::new(Notebook::new(&path, learn::text_of(&lesson.file).expect("a notebook").to_string()), None);
        assert_eq!(v.lesson, Some((Which::Types, n)));
        let progress = std::env::temp_dir().join(format!("idyll-answer-box-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_file(&progress);
        v.progress = Some(progress.clone());
        (v, progress)
    }

    fn tab(v: &mut View) -> Step {
        press_key(v, KeyCode::Tab)
    }

    fn typed(v: &mut View, text: &str) -> Vec<Request> {
        text.chars().flat_map(|c| v.key(key(c)).requests).collect()
    }

    /// The answer box's top border: its row, its text, and its colour.
    fn answer_box(v: &mut View, title: &str) -> (usize, String, Option<Color>) {
        let buf = drawn(v, 100, 40);
        let rows: Vec<String> = (0..40).map(|y| (0..100).map(|x| buf.cell((x, y)).map_or(" ", |c| c.symbol())).collect::<String>().trim_end().to_string()).collect();
        let (y, _) = find(&rows, &format!("╭ {title} "));
        let colour = buf.cell((0, y as u16)).map(|c| c.fg);
        (y, rows[y].clone(), colour)
    }

    /// Time enough passing, after the last key, for the box to show what
    /// was said of it.
    fn settle(v: &mut View) {
        v.tick(Instant::now() + BOX_SETTLE);
    }

    fn neutral(colour: Option<Color>) -> bool {
        colour != Some(Color::Red) && colour != Some(Color::Green)
    }

    fn lives(requests: &[Request]) -> Vec<String> {
        requests.iter().filter_map(|r| if let Request::Live { input, .. } = r { Some(input.clone()) } else { None }).collect()
    }

    #[test]
    fn a_predict_lesson_has_an_answer_box_tab_goes_to_it_and_typing_is_checked_live() {
        // lesson 2 is answered with a type
        let (mut v, _) = lesson_view(1, "typed");
        let (y, top, colour) = answer_box(&mut v, "answer");
        assert_eq!(y, 35, "at the bottom, right above the prompt and the hints");
        assert!(colour != Some(Color::Red) && colour != Some(Color::Green), "neutral: {colour:?}");
        assert!(!top.contains('✓') && !top.contains('✗'), "{top}");
        tab(&mut v);
        assert_eq!(v.focus, Focus::Answer);
        let sent = typed(&mut v, "T");
        assert_eq!(lives(&sent), vec!["T".to_string()], "checked as it is typed");
        let s = screen(&mut v, 100, 40);
        assert!(s[39].starts_with(" ANSWER"), "{}", s[39]);
        assert!(s[36].starts_with("│ T"), "a space in from the border, as in a cell: {}", s[36]);
        assert_eq!(cursor_at(&mut v, 100, 40), (3, 36), "after what is typed");
        // half typed: neutral, and no `done`
        v.reply(Reply::Live { generation: v.generation, input: "T".into(), verdict: Verdict::Unfinished("`T` is not in scope".into()) });
        let (_, top, colour) = answer_box(&mut v, "answer");
        assert!(colour != Some(Color::Red) && colour != Some(Color::Green), "neutral while half typed: {colour:?} {top}");
        // Tab goes on to the prompt, and Esc there back to the document
        tab(&mut v);
        assert_eq!(v.focus, Focus::Prompt);
        press_key(&mut v, KeyCode::Esc);
        assert_eq!(v.focus, Focus::Edit);
        // Space L a goes to the box, and Esc back to the document
        press(&mut v, " La");
        assert_eq!(v.focus, Focus::Answer);
        press_key(&mut v, KeyCode::Esc);
        assert_eq!(v.focus, Focus::Edit);
        press(&mut v, " La");
        press_key(&mut v, KeyCode::Enter);
        assert_eq!(v.focus, Focus::Edit, "Enter goes back too: nothing needs entering");
    }

    #[test]
    fn a_wrong_answer_turns_the_box_red_and_the_right_one_green_and_the_lesson_done() {
        let (mut v, progress) = lesson_view(1, "colours");
        tab(&mut v);
        typed(&mut v, "Type");
        // (what was in flight answered, and the box's text sent)
        let more = v.reply(Reply::Live { generation: v.generation, input: "T".into(), verdict: Verdict::Unfinished(String::new()) });
        assert_eq!(lives(&more), vec!["Type".to_string()]);
        v.reply(Reply::Live { generation: v.generation, input: "Type".into(), verdict: Verdict::Wrong("`Type` is not the type wanted".into()) });
        let (_, top, colour) = answer_box(&mut v, "answer");
        assert!(neutral(colour), "not red while the text may still be on its way to `Type 1`: {top}");
        settle(&mut v);
        let (_, top, colour) = answer_box(&mut v, "answer");
        assert_eq!(colour, Some(Color::Red), "{top}");
        assert!(top.contains("✗"), "said in words too: {top}");
        assert!(!progress.exists(), "not done");
        let sent = typed(&mut v, " 1");
        assert_eq!(lives(&sent), vec!["Type ".to_string()]);
        let more = v.reply(Reply::Live { generation: v.generation, input: "Type ".into(), verdict: Verdict::Wrong(String::new()) });
        assert_eq!(lives(&more), vec!["Type 1".to_string()]);
        v.reply(Reply::Live { generation: v.generation, input: "Type 1".into(), verdict: Verdict::Right(Vec::new()) });
        assert!(!progress.exists(), "not done before typing has stopped");
        settle(&mut v);
        let (_, top, colour) = answer_box(&mut v, "answer");
        assert_eq!(colour, Some(Color::Green), "{top}");
        assert!(top.contains("✓"), "{top}");
        let s = screen(&mut v, 100, 40);
        assert!(s.iter().any(|l| l.starts_with("─ done ✓")), "{}", s.join("\n"));
        assert_eq!(std::fs::read_to_string(&progress).ok().as_deref(), Some("types-as-arguments\n"), "kept as done");
        let _ = std::fs::remove_file(&progress);
    }

    #[test]
    fn typing_goes_on_while_a_check_is_in_flight_and_an_answer_for_old_text_is_dropped() {
        let (mut v, progress) = lesson_view(1, "stale");
        tab(&mut v);
        let sent = typed(&mut v, "Type 1");
        assert_eq!(lives(&sent), vec!["T".to_string()], "one check at a time");
        assert_eq!(v.answer_box.text(), "Type 1", "every key taken");
        // the right answer, but for text since typed over: dropped
        let more = v.reply(Reply::Live { generation: v.generation, input: "T".into(), verdict: Verdict::Right(Vec::new()) });
        let (_, top, colour) = answer_box(&mut v, "answer");
        assert!(colour != Some(Color::Green) && !progress.exists(), "{top}");
        assert_eq!(lives(&more), vec!["Type 1".to_string()], "and what is in the box now asked about");
        // nothing in flight after it: the next key asks at once
        v.reply(Reply::Live { generation: v.generation, input: "Type 1".into(), verdict: Verdict::Right(Vec::new()) });
        settle(&mut v);
        let sent = typed(&mut v, "x");
        assert_eq!(lives(&sent), vec!["Type 1x".to_string()]);
        let (_, top, colour) = answer_box(&mut v, "answer");
        assert!(colour != Some(Color::Green), "green no longer, for text it was not about: {top}");
        let _ = std::fs::remove_file(&progress);
    }

    #[test]
    fn a_word_answer_is_checked_on_the_spot() {
        // lesson 11 is answered yes or no
        let (mut v, progress) = lesson_view(10, "words");
        tab(&mut v);
        let sent = typed(&mut v, "maybe");
        assert!(lives(&sent).is_empty(), "no checker needed");
        let (_, _, colour) = answer_box(&mut v, "answer");
        assert!(colour != Some(Color::Red) && colour != Some(Color::Green), "no answer yet: {colour:?}");
        v.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        typed(&mut v, "no");
        settle(&mut v);
        let (_, _, colour) = answer_box(&mut v, "answer");
        assert_eq!(colour, Some(Color::Red));
        v.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        typed(&mut v, "yes");
        settle(&mut v);
        let (_, _, colour) = answer_box(&mut v, "answer");
        assert_eq!(colour, Some(Color::Green));
        assert_eq!(std::fs::read_to_string(&progress).ok().as_deref(), Some("equality\n"));
        let _ = std::fs::remove_file(&progress);
    }

    #[test]
    fn the_box_shows_its_colour_and_keeps_the_lesson_done_only_once_typing_has_stopped() {
        // `y` is one of lesson 11's right words, on the way to `yes`, and
        // `n` and `no` wrong ones, on the way to `nope`
        let (mut v, progress) = lesson_view(10, "settle");
        tab(&mut v);
        for c in "yes".chars() {
            v.key(key(c));
            let (_, top, colour) = answer_box(&mut v, "answer");
            assert!(neutral(colour) && !top.contains('✓'), "neutral at `{}`: {top}", v.answer_box.text());
            assert!(!progress.exists(), "not done at `{}`", v.answer_box.text());
        }
        assert!(v.busy(), "the screen is looked at again soon, to show it once settled");
        // (not yet settled, a moment on)
        v.tick(Instant::now() + BOX_SETTLE / 4);
        assert!(neutral(answer_box(&mut v, "answer").2) && !progress.exists());
        settle(&mut v);
        let (_, top, colour) = answer_box(&mut v, "answer");
        assert_eq!(colour, Some(Color::Green), "{top}");
        assert_eq!(std::fs::read_to_string(&progress).ok().as_deref(), Some("equality\n"));
        let _ = std::fs::remove_file(&progress);
        // leaving the box shows it at once
        v.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        typed(&mut v, "nope");
        assert!(neutral(answer_box(&mut v, "answer").2));
        press_key(&mut v, KeyCode::Esc);
        assert_eq!(answer_box(&mut v, "answer").2, Some(Color::Red));
    }

    #[test]
    fn the_screen_is_looked_at_often_while_a_check_of_the_box_is_out() {
        let (mut v, _) = lesson_view(1, "busy");
        let Request::Load { generation, .. } = v.load() else { panic!("a load") };
        v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: Vec::new(), diagnostics: Vec::new() });
        assert!(!v.busy());
        tab(&mut v);
        typed(&mut v, "T");
        settle(&mut v);
        assert!(v.busy(), "a check is out");
        v.reply(Reply::Live { generation, input: "T".into(), verdict: Verdict::Unfinished(String::new()) });
        assert!(!v.busy(), "answered, and settled");
    }

    #[test]
    fn a_predict_lessons_status_line_says_how_to_reach_the_prompt() {
        let (mut v, _) = lesson_view(1, "hints");
        let s = screen(&mut v, 110, 40);
        assert!(s[39].contains("Tab the answer box") && s[39].contains(": prompt"), "{}", s[39]);
        // where Tab goes to the box, the prompt does not say Tab reaches it
        assert!(s[38].contains(": to type at the prompt") && !s[38].contains("Tab"), "{}", s[38]);
    }

    #[test]
    fn a_define_lessons_menu_has_no_answer_box_entry() {
        let (mut v, _) = lesson_view(4, "menu");
        press(&mut v, " L");
        let s = screen(&mut v, 100, 40);
        assert!(s.iter().any(|l| l.contains("check the exercise")), "{}", s.join("\n"));
        assert!(!s.iter().any(|l| l.contains("the answer box")), "{}", s.join("\n"));
        let (mut p, _) = lesson_view(1, "menu-predict");
        press(&mut p, " L");
        assert!(screen(&mut p, 100, 40).iter().any(|l| l.contains("the answer box")));
    }

    #[test]
    fn answer_at_the_prompt_still_works() {
        let (mut v, progress) = lesson_view(10, "prompt");
        press_key(&mut v, KeyCode::Char(':'));
        typed(&mut v, "answer yes");
        press_key(&mut v, KeyCode::Enter);
        let s = screen(&mut v, 100, 40);
        assert!(s.iter().any(|l| l.starts_with("─ done ✓")), "{}", s.join("\n"));
        assert!(progress.exists());
        let _ = std::fs::remove_file(&progress);
    }

    #[test]
    fn a_define_lessons_box_follows_its_exercise_as_it_is_edited() {
        // lesson 5 asks for `tail`
        let (mut v, progress) = lesson_view(4, "define");
        let (_, top, colour) = answer_box(&mut v, "exercise");
        assert!(colour != Some(Color::Red) && colour != Some(Color::Green), "{top}");
        // Tab still goes to the prompt: there is nothing to type in the box
        tab(&mut v);
        assert_eq!(v.focus, Focus::Prompt);
        press_key(&mut v, KeyCode::Esc);
        // a load with goals left: not finished, and nothing asked
        let Request::Load { generation, .. } = v.load() else { panic!("a load") };
        let goal = Goal { name: "tail".into(), ty: "Vec n a".into(), context: Vec::new(), span: (0, 1) };
        let asked = v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: vec![goal], diagnostics: Vec::new() });
        assert!(lives(&asked).is_empty());
        let (_, top, colour) = answer_box(&mut v, "exercise");
        assert!(colour != Some(Color::Red) && colour != Some(Color::Green), "{top}");
        // a load that checks: the exercise is checked as Space L k checks it
        let Request::Load { generation, .. } = v.load() else { panic!("a load") };
        let asked = v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: Vec::new(), diagnostics: Vec::new() });
        assert!(matches!(asked.as_slice(), [Request::Live { steps, .. }] if steps.len() == learn::checks(v.the_lesson().expect("a lesson")).len()), "asked");
        v.reply(Reply::Live { generation, input: String::new(), verdict: Verdict::Wrong("`tail` says Nil".into()) });
        let (_, top, colour) = answer_box(&mut v, "exercise");
        assert_eq!(colour, Some(Color::Red), "{top}");
        // an answer about an older load is dropped
        v.reply(Reply::Live { generation: generation - 1, input: String::new(), verdict: Verdict::Right(Vec::new()) });
        assert!(!progress.exists());
        v.reply(Reply::Live { generation, input: String::new(), verdict: Verdict::Right(Vec::new()) });
        let (_, top, colour) = answer_box(&mut v, "exercise");
        assert_eq!(colour, Some(Color::Green), "{top}");
        assert_eq!(std::fs::read_to_string(&progress).ok().as_deref(), Some("matching\n"));
        let _ = std::fs::remove_file(&progress);
    }

    #[test]
    fn a_define_lessons_box_is_neutral_while_an_edit_is_unsaved_or_being_checked() {
        let (mut v, progress) = lesson_view(4, "define-edit");
        // with a goal left, it says so as not finished
        let Request::Load { generation, .. } = v.load() else { panic!("a load") };
        let goal = Goal { name: "tail".into(), ty: "Vec n a".into(), context: Vec::new(), span: (0, 1) };
        v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: vec![goal], diagnostics: Vec::new() });
        let (_, top, _) = answer_box(&mut v, "exercise");
        assert!(top.contains("not finished yet: a goal is still to fill"), "{top}");
        // green once it passes
        let Request::Load { generation, .. } = v.load() else { panic!("a load") };
        let asked = v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: Vec::new(), diagnostics: Vec::new() });
        assert_eq!(asked.len(), 1);
        let (_, top, colour) = answer_box(&mut v, "exercise");
        assert!(neutral(colour) && top.contains("checking"), "while its check is out: {top}");
        assert!(v.busy(), "a check is out");
        v.reply(Reply::Live { generation, input: String::new(), verdict: Verdict::Right(Vec::new()) });
        assert_eq!(answer_box(&mut v, "exercise").2, Some(Color::Green));
        // an edit not saved yet: no longer green
        press(&mut v, "ix");
        press_key(&mut v, KeyCode::Esc);
        assert!(v.unsaved());
        let (_, top, colour) = answer_box(&mut v, "exercise");
        assert!(neutral(colour) && top.contains("checking"), "while the edit is unsaved: {top}");
        // and while it loads
        let _ = v.load();
        let (_, top, colour) = answer_box(&mut v, "exercise");
        assert!(neutral(colour) && top.contains("checking"), "while it loads: {top}");
        let _ = std::fs::remove_file(&progress);
    }

    #[test]
    fn an_answer_checked_against_the_notebook_before_an_edit_is_asked_again() {
        let (mut v, progress) = lesson_view(1, "edited");
        let Request::Load { generation, .. } = v.load() else { panic!("a load") };
        v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: Vec::new(), diagnostics: Vec::new() });
        tab(&mut v);
        typed(&mut v, "Type 1");
        let more = v.reply(Reply::Live { generation, input: "T".into(), verdict: Verdict::Unfinished(String::new()) });
        assert_eq!(lives(&more), vec!["Type 1".to_string()]);
        // the notebook changes while `Type 1` is being checked against it
        let Request::Load { generation: now, .. } = v.load() else { panic!("a load") };
        let asked = v.reply(Reply::Loaded { generation: now, problems: String::new(), errors: 0, tokens: Vec::new(), goals: Vec::new(), diagnostics: Vec::new() });
        assert!(lives(&asked).is_empty(), "one check at a time");
        let more = v.reply(Reply::Live { generation, input: "Type 1".into(), verdict: Verdict::Right(Vec::new()) });
        assert!(matches!(more.as_slice(), [Request::Live { generation: g, input, .. }] if *g == now && input == "Type 1"), "asked again, of the notebook as it is: {:?}", lives(&more));
        let (_, top, colour) = answer_box(&mut v, "answer");
        assert!(colour != Some(Color::Green) && !progress.exists(), "{top}");
        v.reply(Reply::Live { generation: now, input: "Type 1".into(), verdict: Verdict::Right(Vec::new()) });
        settle(&mut v);
        let (_, top, colour) = answer_box(&mut v, "answer");
        assert_eq!(colour, Some(Color::Green), "{top}");
        let _ = std::fs::remove_file(&progress);
    }

    #[test]
    fn an_answer_longer_than_the_box_keeps_the_cursor_in_it_and_its_end_in_view() {
        let (mut v, _) = lesson_view(1, "long");
        tab(&mut v);
        let long = format!("{}end", "Vec (S Z) ".repeat(6));
        typed(&mut v, &long);
        let (x, y) = cursor_at(&mut v, 40, 40);
        let (row, _, _) = answer_box(&mut v, "answer");
        assert_eq!(y as usize, row + 1, "on the box's line");
        assert!(x < 39, "inside the box: column {x}");
        let s = screen(&mut v, 40, 40);
        assert!(s[row + 1].contains("end"), "the end typed is shown: {}", s[row + 1]);
    }

    #[test]
    fn an_answer_meant_for_the_last_lesson_is_not_taken_for_the_next() {
        // lesson 5's exercise passes on its first load, and the learner
        // goes on to lesson 6 before the answer comes back
        let (mut five, five_done) = lesson_view(4, "last");
        let Request::Load { generation, .. } = five.load() else { panic!("a load") };
        let asked = five.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: Vec::new(), diagnostics: Vec::new() });
        assert_eq!(asked.len(), 1, "the exercise checked");
        let (mut six, six_done) = lesson_view(5, "next");
        let Request::Load { generation: next, .. } = six.load() else { panic!("a load") };
        assert_ne!(next, generation, "a new notebook's loads never repeat an old one's");
        six.reply(Reply::Live { generation, input: String::new(), verdict: Verdict::Right(Vec::new()) });
        let (_, top, colour) = answer_box(&mut six, "exercise");
        assert!(colour != Some(Color::Green) && !six_done.exists(), "{top}");
        let _ = (std::fs::remove_file(&five_done), std::fs::remove_file(&six_done));
    }

    #[test]
    fn a_notebook_that_is_no_lesson_has_no_answer_box() {
        let mut v = view();
        let s = screen(&mut v, 100, 40);
        assert!(!s.iter().any(|l| l.starts_with("╭ answer") || l.starts_with("╭ exercise")), "{}", s.join("\n"));
        tab(&mut v);
        assert_eq!(v.focus, Focus::Prompt);
    }
    /// Code between backticks that the window wraps in the middle is
    /// coloured on both rows, and what follows it is not.
    #[test]
    fn code_between_backticks_wrapped_in_the_middle_stays_coloured() {
        let book = "# W\n\nSay `Int -> String` finds `showInt` here.\n\nNext.\n";
        let mut v = View::new(Notebook::new(Path::new("W.lidl"), book.to_string()), None);
        v.plain = false;
        // (the cursor off the line, which is then drawn styled)
        v.open_near(book.find("Next").expect("next"), Mode::Normal);
        let buf = drawn(&mut v, 18, 16);
        let rows: Vec<String> = (0..16).map(|y| (0..18).map(|x| buf.cell((x, y)).map_or(" ", |c| c.symbol())).collect::<String>()).collect();
        let (y, x) = find(&rows, "String");
        assert!(!rows[y].contains("Say"), "wrapped inside the code: {}", rows.join("\n"));
        assert_eq!(buf.cell((x, y as u16)).map(|c| c.fg), Some(Color::Yellow), "the code goes on on the next row");
        let (y, x) = find(&rows, "finds");
        assert_ne!(buf.cell((x, y as u16)).map(|c| c.fg), Some(Color::Yellow), "and what follows it is not code");
    }

    // ---------------------------------------------------------------- the tour

    /// A view of the tour's notebook for `section`, as it is first written.
    fn tour_view(section: crate::tour::Section) -> View {
        let path = Path::new("/nowhere/Tour").join(super::super::tour::file(section));
        let mut v = View::new(Notebook::new(&path, super::super::tour::text(section)), None);
        // (as it would be in the tour's own folder)
        v.tour = super::super::tour::section_in(&path, Some(Path::new("/nowhere/Tour")));
        assert_eq!(v.tour, Some(section));
        v
    }

    fn first_of(section: crate::tour::Section) -> usize {
        crate::tour::STEPS.iter().position(|s| s.section == section).expect("steps")
    }

    #[test]
    fn the_tour_opens_in_the_notebook_on_its_first_step_with_a_try_box_at_the_bottom() {
        use crate::tour::{Section, STEPS};
        let mut v = tour_view(Section::Basics).plain();
        let s = screen(&mut v, 100, 40);
        assert!(s[0].contains(&format!("tour · step 1 of {}", STEPS.len())), "{}", s[0]);
        assert!(s[0].contains("the basics"), "{}", s[0]);
        assert!(s.iter().any(|l| l.contains("The tour: the basics")), "{}", s.join("\n"));
        assert!(s.iter().any(|l| l.trim() == "Expressions"), "the first step's heading: {}", s.join("\n"));
        let (y, _) = find(&s, "╭ try ");
        assert_eq!(y, 35, "at the bottom, right above the prompt and the hints");
        assert!(s[36].contains("Tab"), "says how to get to it: {}", s[36]);
        assert!(s[39].contains("Tab the try box") && s[39].contains("Space T n") && s[39].contains(": prompt"), "{}", s[39]);
        assert!(s[38].contains(": to type at the prompt") && !s[38].contains("Tab"), "Tab goes to the try box: {}", s[38]);
        // a notebook that is no tour has no try box
        let mut other = view();
        assert!(other.tour.is_none());
        assert!(!screen(&mut other, 100, 40).iter().any(|l| l.contains("╭ try ")));
    }

    #[test]
    fn space_t_n_and_space_t_p_go_to_the_next_and_the_last_step() {
        use crate::tour::{Section, STEPS};
        let mut v = tour_view(Section::Basics).plain();
        screen(&mut v, 100, 40);
        press(&mut v, " Tn");
        let second = super::super::tour::heading_in(&v.notebook.text, 1).expect("a heading");
        assert_eq!(v.cursor_byte(), Some(second), "the cursor on the next step's heading");
        let s = screen(&mut v, 100, 40);
        assert!(s[0].contains(&format!("step 2 of {}", STEPS.len())), "{}", s[0]);
        assert!(s[1].contains(STEPS[1].title), "its heading at the top: {}", s[1]);
        press(&mut v, " Tp");
        assert!(screen(&mut v, 100, 40)[0].contains("step 1 of"));
        // before the first step there is none
        press(&mut v, " Tp");
        assert!(screen(&mut v, 100, 40)[39].contains("the first step"));
        // past the section's last step, the next section's notebook
        let last = first_of(Section::Grades) - 1;
        let at = super::super::tour::heading_in(&v.notebook.text, last).expect("a heading");
        v.open_near(at, Mode::Normal);
        let step = v.key(key(' '));
        assert!(step.tour.is_none());
        v.key(KeyEvent::new(KeyCode::Char('T'), KeyModifiers::NONE));
        let step = v.key(key('n'));
        assert_eq!(step.tour, Some(last + 1), "the next section's first step");
    }

    /// A step whose heading is not in the reader's copy (taken out, or
    /// renamed in a later Idyll while the copy written stays as it was) is
    /// gone past, to the next heading that is there.
    #[test]
    fn space_t_n_goes_past_a_step_whose_heading_is_not_there() {
        use crate::tour::{Section, STEPS};
        let path = Path::new("/nowhere/Tour").join(super::super::tour::file(Section::Basics));
        let text = super::super::tour::text(Section::Basics).replace(&format!("\n## {}\n", STEPS[1].title), "\n");
        let mut v = View::new(Notebook::new(&path, text), None).plain();
        v.tour = Some(Section::Basics);
        screen(&mut v, 100, 40);
        press(&mut v, " Tn");
        assert_eq!(v.cursor_byte(), super::super::tour::heading_in(&v.notebook.text, 2), "on to step 3: {}", v.message);
        press(&mut v, " Tp");
        assert_eq!(v.cursor_byte(), super::super::tour::heading_in(&v.notebook.text, 0), "back to step 1: {}", v.message);
    }

    #[test]
    fn the_tours_code_cells_are_coloured_by_what_their_names_mean() {
        use crate::tour::Section;
        let mut v = tour_view(Section::Basics);
        v.plain = false;
        let opts = idyllic::pipeline::Options { debug: false, style: idyllic_diagnostics::OutputStyle::PLAIN, live: false };
        let (to, from) = super::super::worker::start(opts);
        to.send(v.load()).expect("sent");
        loop {
            let reply = from.recv_timeout(Duration::from_secs(120)).expect("the worker answers");
            let loaded = matches!(reply, Reply::Loaded { .. });
            v.reply(reply);
            if loaded {
                break;
            }
        }
        assert_eq!(v.errors, 0, "{}", v.problems);
        let at = v.notebook.text.find("inc : Int -> Int").expect("the cell");
        v.open_near(at, Mode::Normal);
        let buf = drawn(&mut v, 100, 40);
        let rows: Vec<String> = (0..40).map(|y| (0..100).map(|x| buf.cell((x, y)).map_or(" ", |c| c.symbol())).collect::<String>()).collect();
        let (y, x) = find(&rows, "inc : Int -> Int");
        let paint = |ty: &str| crate::highlight::Theme::detect().paint(ty).map(|p| Color::Rgb(p.rgb.0, p.rgb.1, p.rgb.2));
        let fg = |dx: u16| buf.cell((x + dx, y as u16)).map(|c| c.fg);
        assert_eq!(fg(0), paint("function"), "`inc` is coloured as the function it is");
        // and in an eval cell, a name a code cell declares, as what it is
        let at = v.notebook.text.find("add (inc 1) 40").expect("the eval cell");
        v.open_near(at, Mode::Normal);
        let buf = drawn(&mut v, 100, 40);
        let rows: Vec<String> = (0..40).map(|y| (0..100).map(|x| buf.cell((x, y)).map_or(" ", |c| c.symbol())).collect::<String>()).collect();
        let (y, x) = find(&rows, "add (inc 1) 40");
        let fg = |dx: u16| buf.cell((x + dx, y as u16)).map(|c| c.fg);
        assert_eq!(fg(0), paint("function"), "`add`, declared in a code cell");
        assert_eq!(fg(5), paint("function"), "`inc` too");
        assert_eq!(fg(9), paint("number"), "and a number as a number");
    }

    fn type_ofs(requests: &[Request]) -> Vec<String> {
        requests.iter().filter_map(|r| if let Request::TypeOf { input } = r { Some(input.clone()) } else { None }).collect()
    }

    #[test]
    fn the_try_box_says_the_type_as_it_is_typed_and_runs_on_enter() {
        use crate::tour::Section;
        let mut v = tour_view(Section::Basics);
        tab(&mut v);
        assert_eq!(v.focus, Focus::Answer);
        let sent = typed(&mut v, "1 + 1");
        assert_eq!(type_ofs(&sent), vec!["1".to_string()], "one question at a time");
        // an answer about text since typed over: the box's text asked about
        let more = v.reply(Reply::TypeOf { input: "1".into(), said: Some(": Int".into()), tokens: Vec::new() });
        assert_eq!(type_ofs(&more), vec!["1 + 1".to_string()]);
        v.reply(Reply::TypeOf { input: "1 + 1".into(), said: Some(": Int".into()), tokens: Vec::new() });
        let (y, top, colour) = answer_box(&mut v, "try");
        assert_eq!(y, 35);
        assert!(top.contains(": Int"), "the type, as it is typed: {top}");
        assert!(neutral(colour), "{colour:?}");
        // Enter runs it, and the text stays
        let step = press_key(&mut v, KeyCode::Enter);
        assert!(step.requests.iter().any(|r| matches!(r, Request::TryOut { entry } if entry == "1 + 1")), "run as an entry");
        assert_eq!(v.answer_box.text(), "1 + 1");
        assert_eq!(v.focus, Focus::Answer);
        v.reply(Reply::TriedOut { entry: "1 + 1".into(), said: "2 : Int".into(), failed: false, declares: false });
        let (_, top, colour) = answer_box(&mut v, "try");
        assert_eq!(colour, Some(Color::Green), "it ran: {top}");
        let s = screen(&mut v, 100, 40);
        assert!(s[..35].iter().any(|l| l.contains("2 : Int")), "what it came to, above the box: {}", s.join("\n"));
        // changed, the box is neutral again; run and wrong, red with why
        typed(&mut v, " + x");
        assert!(neutral(answer_box(&mut v, "try").2));
        press_key(&mut v, KeyCode::Enter);
        v.reply(Reply::TriedOut { entry: "1 + 1 + x".into(), said: "error: name not in scope: x\n  at 1:9".into(), failed: true, declares: false });
        let (_, top, colour) = answer_box(&mut v, "try");
        assert_eq!(colour, Some(Color::Red), "{top}");
        assert!(top.contains("✗ name not in scope: x"), "{top}");
        // ↑ goes back through what was tried; Tab to the prompt, Esc back
        press_key(&mut v, KeyCode::Up);
        assert_eq!(v.answer_box.text(), "1 + 1 + x");
        press_key(&mut v, KeyCode::Up);
        assert_eq!(v.answer_box.text(), "1 + 1");
        tab(&mut v);
        assert_eq!(v.focus, Focus::Prompt);
        press_key(&mut v, KeyCode::Esc);
        tab(&mut v);
        press_key(&mut v, KeyCode::Esc);
        assert_eq!(v.focus, Focus::Edit);
    }

    /// The colour the theme paints a token type, as the buffer has it.
    fn paint(ty: &str) -> Option<Color> {
        crate::highlight::Theme::detect().paint(ty).map(|p| Color::Rgb(p.rgb.0, p.rgb.1, p.rgb.2))
    }

    /// The screen's rows, and the colour of the cell at a row and column.
    fn rows_and_colours(v: &mut View) -> (Vec<String>, impl Fn(usize, u16) -> Option<Color> + use<>) {
        let buf = drawn(v, 100, 40);
        let rows: Vec<String> = (0..40).map(|y| (0..100).map(|x| buf.cell((x, y)).map_or(" ", |c| c.symbol())).collect::<String>()).collect();
        (rows, move |y: usize, x: u16| buf.cell((x, y as u16)).map(|c| c.fg))
    }

    /// What is typed in the try box is coloured as a cell is, by the tokens
    /// the worker sends back with its type; while a key's answer is out,
    /// what was typed before it keeps its colours.
    #[test]
    fn what_is_typed_in_the_try_box_is_coloured_as_it_is_typed() {
        use crate::tour::Section;
        let mut v = tour_view(Section::Basics);
        v.plain = false;
        tab(&mut v);
        typed(&mut v, "add 1 2");
        v.reply(Reply::TypeOf { input: "a".into(), said: None, tokens: vec![((0, 1), "variable")] });
        let tokens = vec![((0, 3), "function"), ((4, 5), "number"), ((6, 7), "number")];
        v.reply(Reply::TypeOf { input: "add 1 2".into(), said: Some(": Int".into()), tokens });
        let (rows, fg) = rows_and_colours(&mut v);
        let (y, x) = find(&rows[30..], "│ add 1 2");
        let (y, x) = (y + 30, x + 2);
        assert_eq!(fg(y, x), paint("function"), "`add`: {}", rows[y]);
        assert_eq!(fg(y, x + 4), paint("number"), "`1`");
        // typed on, with nothing answered yet: the keys are not held up, and
        // what was coloured stays coloured
        let sent = typed(&mut v, " + 3");
        assert_eq!(v.answer_box.text(), "add 1 2 + 3");
        assert_eq!(type_ofs(&sent).len(), 1, "one question out: {:?}", type_ofs(&sent));
        let (rows, fg) = rows_and_colours(&mut v);
        assert!(rows[y].contains("add 1 2 + 3"), "{}", rows[y]);
        assert_eq!(fg(y, x), paint("function"), "`add` still: {}", rows[y]);
        assert_eq!(fg(y, x + 6), paint("number"), "`2` still");
        assert_eq!(fg(y, x + 10), Some(Color::Reset), "`3`, not answered yet");
    }

    /// What a try came to, above the box, and what an eval cell came to,
    /// under it, are painted as the line REPL paints them: the value's
    /// literals and the type; and the entry over it as it was in the box.
    #[test]
    fn what_was_tried_and_what_a_cell_came_to_are_coloured() {
        use crate::tour::Section;
        let mut v = tour_view(Section::Basics);
        v.plain = false;
        tab(&mut v);
        typed(&mut v, "inc 41");
        v.reply(Reply::TypeOf { input: "inc 41".into(), said: Some(": Int".into()), tokens: vec![((0, 3), "function"), ((4, 6), "number")] });
        press_key(&mut v, KeyCode::Enter);
        v.reply(Reply::TriedOut { entry: "inc 41".into(), said: "42 : Int".into(), failed: false, declares: false });
        let (rows, fg) = rows_and_colours(&mut v);
        let (y, x) = find(&rows[..35], " 42 : Int");
        assert_eq!(fg(y, x + 1), paint("number"), "the value: {}", rows[y]);
        assert_eq!(fg(y, x + 6), paint("type"), "its type");
        let (y, x) = find(&rows[..35], "> inc 41");
        assert_eq!(fg(y, x + 2), paint("function"), "the entry, as in the box: {}", rows[y]);
        // an eval cell's output
        let cell = (0..v.notebook.cells().len()).position(|i| v.notebook.cell_text(i).starts_with("1 + 2 * 3")).expect("the cell");
        let hash = v.notebook.hash(cell);
        v.reply(Reply::Ran { generation: v.generation, cell, hash, said: "7 : Int".into() });
        let (rows, fg) = rows_and_colours(&mut v);
        let (y, x) = find(&rows, "│ 7 : Int");
        assert_eq!(fg(y, x + 2), paint("number"), "{}", rows[y]);
        assert_eq!(fg(y, x + 6), paint("type"));
    }

    /// The notebook read again (a code cell changed) may change what is in
    /// the try box's type, as `inc` declared in it would: it is asked again.
    #[test]
    fn the_try_box_is_asked_its_type_again_after_the_notebook_is_read() {
        use crate::tour::Section;
        let mut v = tour_view(Section::Basics);
        tab(&mut v);
        typed(&mut v, "x");
        v.reply(Reply::TypeOf { input: "x".into(), said: None, tokens: Vec::new() });
        let Request::Load { generation, .. } = v.load() else { panic!("a load") };
        let asked = v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: Vec::new(), diagnostics: Vec::new() });
        assert_eq!(type_ofs(&asked), vec!["x".to_string()]);
        // with a question out already, its answer is about the notebook as read
        let Request::Load { generation, .. } = v.load() else { panic!("a load") };
        let asked = v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: Vec::new(), diagnostics: Vec::new() });
        assert!(type_ofs(&asked).is_empty(), "{:?}", type_ofs(&asked));
    }

    /// Run twice before the first is answered, the box is still running
    /// once the first is: only the last answer ends it.
    #[test]
    fn the_try_box_runs_until_every_run_is_answered() {
        use crate::tour::Section;
        let mut v = tour_view(Section::Basics);
        let Request::Load { generation, .. } = v.load() else { panic!("a load") };
        v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new(), goals: Vec::new(), diagnostics: Vec::new() });
        tab(&mut v);
        typed(&mut v, "1");
        press_key(&mut v, KeyCode::Enter);
        press_key(&mut v, KeyCode::Enter);
        v.reply(Reply::TypeOf { input: "1".into(), said: Some(": Int".into()), tokens: Vec::new() });
        v.reply(Reply::TriedOut { entry: "1".into(), said: "1 : Int".into(), failed: false, declares: false });
        assert!(answer_box(&mut v, "try").1.contains("running"), "the second is still out");
        assert!(v.busy());
        v.reply(Reply::TriedOut { entry: "1".into(), said: "1 : Int".into(), failed: false, declares: false });
        let (_, top, colour) = answer_box(&mut v, "try");
        assert_eq!(colour, Some(Color::Green), "{top}");
        assert!(!v.busy());
    }

    #[test]
    fn typing_in_the_try_box_never_waits_on_the_worker() {
        use crate::tour::Section;
        let mut v = tour_view(Section::Basics);
        tab(&mut v);
        typed(&mut v, "2");
        press_key(&mut v, KeyCode::Enter);
        // a question and a run out, and nothing answered: keys still type
        let sent = typed(&mut v, " * 21");
        assert!(type_ofs(&sent).is_empty(), "nothing more asked while a question is out: {:?}", type_ofs(&sent));
        assert_eq!(v.answer_box.text(), "2 * 21");
        let (_, top, _) = answer_box(&mut v, "try");
        assert!(top.contains("running"), "{top}");
        assert!(top.contains("Esc leaves the box") && top.contains("can't be stopped yet"), "says what can be done while it runs: {top}");
        assert!(v.busy(), "the screen is looked at often while the worker is out");
    }

    #[test]
    fn space_t_t_puts_the_steps_next_example_in_the_try_box() {
        use crate::tour::{Section, STEPS};
        let mut v = tour_view(Section::Basics);
        press(&mut v, " Tt");
        assert_eq!(v.focus, Focus::Answer);
        assert_eq!(v.answer_box.text(), STEPS[0].examples[0].source);
        press_key(&mut v, KeyCode::Esc);
        press(&mut v, " Tt");
        assert_eq!(v.answer_box.text(), STEPS[0].examples[1].source, "the next one");
        // (a step's examples of more than one line are in its cells only)
        let at = super::super::tour::heading_in(&v.notebook.text, 6).expect("Definitions");
        press_key(&mut v, KeyCode::Esc);
        v.open_near(at, Mode::Normal);
        press(&mut v, " Tt");
        assert_eq!(v.answer_box.text(), "add (inc 1) 40", "{}", STEPS[5].title);
        // where a step has none for the box, it stays empty: the step says
        // why
        let n = (0..STEPS.len()).find(|&n| super::super::tour::offered(n).is_err()).expect("a step whose examples are all in cells");
        let mut g = tour_view(STEPS[n].section).plain();
        let at = super::super::tour::heading_in(&g.notebook.text, n).expect("its heading");
        g.open_near(at, Mode::Normal);
        press(&mut g, " Tt");
        assert_eq!(g.answer_box.text(), "", "nothing put in the box");
        assert_eq!(g.focus, Focus::Edit);
        assert!(screen(&mut g, 100, 40)[39].contains("this step's examples are in its cells"), "{}", g.message);
    }

    #[test]
    fn colon_tour_at_the_prompt_opens_the_tour_at_a_step_or_a_section() {
        use crate::tour::Section;
        let entry = |v: &mut View, e: &str| {
            v.focus = Focus::Prompt;
            v.prompt.set(e);
            press_key(v, KeyCode::Enter)
        };
        let mut v = view();
        assert_eq!(entry(&mut v, ":tour").tour, Some(0));
        assert_eq!(entry(&mut v, ":tour 5").tour, Some(4));
        assert_eq!(entry(&mut v, ":tour grades").tour, Some(first_of(Section::Grades)));
        // in the tour, a step of the same section is gone to in place
        let mut t = tour_view(Section::Basics);
        assert_eq!(entry(&mut t, ":tour 3").tour, None);
        assert_eq!(t.cursor_byte(), super::super::tour::heading_in(&t.notebook.text, 2));
        assert_eq!(entry(&mut t, ":next").tour, None);
        assert_eq!(t.cursor_byte(), super::super::tour::heading_in(&t.notebook.text, 3));
        entry(&mut t, ":back");
        assert_eq!(t.cursor_byte(), super::super::tour::heading_in(&t.notebook.text, 2));
        entry(&mut t, ":try");
        assert_eq!(t.focus, Focus::Answer);
        assert!(!t.answer_box.text().is_empty());
        // the line REPL's `:tour off`: the tour is its notebooks
        for off in [":tour off", ":tour end", ":tour stop"] {
            assert_eq!(entry(&mut t, off).tour, None);
            assert!(t.message.contains(":q") && t.message.contains("another notebook"), "{off}: {}", t.message);
            assert_eq!(entry(&mut v, off).tour, None);
            assert!(v.message.contains("not in the tour"), "{off}: {}", v.message);
        }
    }

    #[test]
    fn the_tours_menu_is_under_space_t() {
        use crate::tour::Section;
        let mut v = tour_view(Section::Basics).plain();
        press(&mut v, " ");
        assert!(screen(&mut v, 100, 40).iter().any(|l| l.contains("the tour…")));
        press(&mut v, "T");
        let s = screen(&mut v, 100, 40);
        assert!(s.iter().any(|l| l.contains("Space T · the tour")), "{}", s.join("\n"));
        press(&mut v, "c");
        let s = screen(&mut v, 100, 40);
        assert!(s.iter().any(|l| l.contains("pattern matching")), "the sections: {}", s.join("\n"));
    }

    /// The row of the sections' pane that is marked as chosen.
    fn marked(s: &[String]) -> String {
        s.iter().find(|l| l.contains('▸')).unwrap_or_else(|| panic!("nothing chosen: {}", s.join("\n"))).trim_matches(['│', ' ']).to_string()
    }

    #[test]
    fn space_t_c_opens_the_sections_in_a_pane_over_the_notebook_on_the_one_the_reader_is_in() {
        use crate::tour::{Section, STEPS};
        let mut v = tour_view(Section::Dependent).plain();
        press(&mut v, " Tc");
        let s = screen(&mut v, 100, 40);
        assert!(s[0].starts_with("╭ The tour's sections ") && s[0].ends_with('╮'), "over the whole notebook: {}", s[0]);
        assert!(s[38].starts_with('╰') && s[38].ends_with('╯'), "down to the hints: {}", s[38]);
        assert!(!s.iter().any(|l| l.contains("╭ try ") || l.contains("─ the tour ─")), "nothing of the notebook shows: {}", s.join("\n"));
        for (k, section) in Section::ALL.into_iter().enumerate() {
            let first = first_of(section);
            let last = STEPS.iter().rposition(|s| s.section == section).expect("steps");
            let row = s.iter().find(|l| l.contains(&format!("{}. {}", k + 1, section.title()))).unwrap_or_else(|| panic!("no {section:?}: {}", s.join("\n")));
            assert!(row.contains(&format!("steps {} to {}", first + 1, last + 1)), "{row}");
        }
        assert!(marked(&s).contains("3. dependent types"), "{}", marked(&s));
        assert!(s[39].contains("Enter") && s[39].contains("Esc"), "the keys: {}", s[39]);
        assert_eq!(v.cursor_style(), None, "the pane has the keys, not the document");
        assert_eq!(cursor_at(&mut v, 100, 40), (1, 3), "the terminal's cursor is on the section chosen, not in the document under it");
    }

    #[test]
    fn the_arrows_and_j_k_move_through_the_sections_and_stop_at_the_ends() {
        use crate::tour::Section;
        let mut v = tour_view(Section::Basics).plain();
        press(&mut v, " Tc");
        let at = |v: &mut View, code: KeyCode, wanted: &str| {
            press_key(v, code);
            let row = marked(&screen(v, 100, 40));
            assert!(row.contains(wanted), "{code:?} goes to {wanted}: {row}");
        };
        at(&mut v, KeyCode::Up, "1. the basics");
        at(&mut v, KeyCode::Char('j'), "2. grades");
        at(&mut v, KeyCode::Down, "3. dependent types");
        at(&mut v, KeyCode::Char('k'), "2. grades");
        at(&mut v, KeyCode::Up, "1. the basics");
        at(&mut v, KeyCode::Char('G'), "6. modules");
        at(&mut v, KeyCode::Down, "6. modules");
        at(&mut v, KeyCode::Char('g'), "1. the basics");
        at(&mut v, KeyCode::End, "6. modules");
        at(&mut v, KeyCode::Home, "1. the basics");
    }

    #[test]
    fn enter_goes_to_the_first_step_of_the_section_chosen() {
        use crate::tour::Section;
        let mut v = tour_view(Section::Basics).plain();
        screen(&mut v, 100, 40);
        press(&mut v, " Tn Tn Tc");
        // the section the reader is in: its first step, in place
        let step = press_key(&mut v, KeyCode::Enter);
        assert_eq!(step.tour, None);
        assert_eq!(v.cursor_byte(), super::super::tour::heading_in(&v.notebook.text, 0));
        assert_eq!(Some(v.was_at), v.cursor_byte(), "where the cursor goes back to, if the text changes under it");
        assert!(!screen(&mut v, 100, 40)[0].contains("The tour's sections"), "closed");
        // another: its notebook
        press(&mut v, " Tcjj");
        let step = press_key(&mut v, KeyCode::Enter);
        assert_eq!(step.tour, Some(first_of(Section::Dependent)));
    }

    #[test]
    fn leaving_the_sections_leaves_the_notebook_as_it_was() {
        use crate::tour::Section;
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        for close in [KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), key('q'), ctrl_c] {
            let mut v = tour_view(Section::Basics).plain();
            screen(&mut v, 100, 40);
            press(&mut v, " Tn");
            let (before, text, at) = (screen(&mut v, 100, 40), v.notebook.text.clone(), v.cursor_byte());
            press(&mut v, " Tcjj");
            let step = v.key(close);
            assert!(step.tour.is_none() && !step.quit, "{close:?} only closes the pane");
            assert_eq!(screen(&mut v, 100, 40), before, "{close:?}");
            assert_eq!((v.notebook.text.clone(), v.cursor_byte(), v.focus), (text, at, Focus::Edit), "{close:?}");
        }
    }

    /// In a small terminal the section chosen is always one that shows, and
    /// the pane follows the terminal as it changes size.
    #[test]
    fn the_sections_fit_a_small_terminal_and_follow_a_resize() {
        use crate::tour::Section;
        let mut v = tour_view(Section::Basics).plain();
        press(&mut v, " TcG");
        let s = screen(&mut v, 24, 7);
        assert!(s[0].starts_with('╭') && s[5].starts_with('╰'), "{}", s.join("\n"));
        assert!(marked(&s).contains("6. modules"), "{}", s.join("\n"));
        press(&mut v, "g");
        assert!(marked(&screen(&mut v, 24, 7)).contains("1. the basics"));
        press(&mut v, "G");
        let s = screen(&mut v, 100, 40);
        assert!(s.iter().any(|l| l.contains("1. the basics")) && marked(&s).contains("6. modules"), "all of them again: {}", s.join("\n"));
        // with no room for the words, the steps are still said
        let s = screen(&mut v, 30, 12);
        assert!(s.iter().any(|l| l.contains("1. the basics") && l.contains(" 1-")) && marked(&s).ends_with(&format!("-{}", crate::tour::STEPS.len())), "{}", s.join("\n"));
        for (w, h) in [(24, 5), (10, 4), (3, 3), (1, 1)] {
            screen(&mut v, w, h);
        }
        assert!(marked(&screen(&mut v, 24, 5)).contains("6. modules"));
    }

    #[test]
    fn g_d_on_a_link_in_the_text_opens_its_notebook_written_as_the_course_ships_it() {
        let dir = std::env::temp_dir().join(format!("idyll-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let practice = dir.join("Practice");
        std::fs::create_dir_all(practice.join("Solutions")).expect("a scratch folder");
        let lesson = &learn::practice().lessons[0];
        let text = format!("[Back to it](../{}) or [gone](../nothing.lidl)\n", lesson.file);
        let mut v = View::new(Notebook::new(&practice.join(&lesson.walkthrough), text), None).plain();
        v.course_folder = |_| Some(std::env::temp_dir().join(format!("idyll-link-{}", std::process::id())).join("Practice"));
        let step = {
            v.key(key('g'));
            v.key(key('d'))
        };
        let to = practice.join(&lesson.file);
        assert_eq!(step.open, Some(to.clone()), "{}", v.message);
        assert_eq!(std::fs::read_to_string(&to).ok().as_deref(), learn::practice().text_of(&lesson.file), "written as it ships");
        // a notebook of the learner's is kept as it is
        std::fs::write(&to, "mine").expect("written");
        let step = {
            v.key(key('g'));
            v.key(key('d'))
        };
        assert_eq!(step.open, Some(to.clone()));
        assert_eq!(std::fs::read_to_string(&to).ok().as_deref(), Some("mine"));
        // a link to what is neither there nor shipped opens nothing
        press(&mut v, "glh");
        let step = {
            v.key(key('g'));
            v.key(key('d'))
        };
        assert_eq!(step.open, None);
        assert!(v.message.starts_with("there is no notebook at"), "{}", v.message);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `:w` onto a link to a file that is not there writes nothing through
    /// the link: the name is taken, and the notebook stays where it was.
    #[cfg(unix)]
    #[test]
    fn moving_a_notebook_onto_a_link_to_nothing_writes_nothing_through_it() {
        let (dir, mut v) = project_view("move-link");
        std::os::unix::fs::symlink(dir.join("more/victim.txt"), dir.join("Moved.lidl")).expect("linked");
        assert!(v.move_to(dir.join("Moved.lidl")).is_err(), "the name is taken");
        assert!(!dir.join("more/victim.txt").exists(), "nothing was written through the link");
        assert_eq!(v.notebook.path, dir.join("Collatz.lidl"));
        assert!(dir.join("Collatz.lidl").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_worked_solution_goes_on_to_the_next_problem_and_back_to_its_own() {
        let p = learn::practice();
        let mut v = View::new(Notebook::new(Path::new("/nowhere/Practice/Solutions/x.lidl"), "# x\n".to_string()), None).plain();
        v.walkthrough_of = Some((Which::Practice, 3));
        let step = v.key(key(' '));
        assert!(step.open.is_none());
        let step = {
            v.key(key('L'));
            v.key(key('n'))
        };
        assert!(step.open.as_ref().is_some_and(|o| o.ends_with(&p.lessons[4].file)), "{:?} {}", step.open, v.message);
        let step = {
            v.key(key(' '));
            v.key(key('L'));
            v.key(key('p'))
        };
        assert!(step.open.as_ref().is_some_and(|o| o.ends_with(&p.lessons[3].file)), "{:?}", step.open);
        let step = {
            v.key(key(' '));
            v.key(key('L'));
            v.key(key('c'))
        };
        assert_eq!(step.contents, Some(Which::Practice));
    }

    #[test]
    fn a_link_out_of_the_course_folder_writes_nothing() {
        let dir = std::env::temp_dir().join(format!("idyll-link-out-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Practice")).expect("a scratch folder");
        let text = "[far](../elsewhere/deep/Practice/recursion.lidl)\n".to_string();
        let mut v = View::new(Notebook::new(&dir.join("Practice/Mine.lidl"), text), None).plain();
        v.course_folder = |_| Some(std::env::temp_dir().join(format!("idyll-link-out-{}", std::process::id())).join("Practice"));
        let step = {
            v.key(key('g'));
            v.key(key('d'))
        };
        assert_eq!(step.open, None);
        assert!(!dir.join("elsewhere").exists(), "no folder made on the way");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
