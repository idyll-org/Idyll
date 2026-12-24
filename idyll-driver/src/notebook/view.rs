//! What the notebook's screen holds, and how keys change it: the cells and
//! the prose between them, which cell is chosen, how far down it is
//! scrolled, and the prompt at the bottom. Like the finder's
//! [`crate::finder::Picker`] it takes keys and draws frames and knows
//! nothing of a terminal, so it is tested with ratatui's `TestBackend`.
//!
//! Each cell is drawn in a box of its own, set apart from the prose that
//! describes it: a code cell's box is titled `idyll`, a run cell's `eval`,
//! with its output under a rule in the same box, and a sketch's is dashed.

use super::doc::{Notebook, Piece};
use super::editor::{CellEditor, Edit, Mode};
use super::worker::{Reply, Request, RunCell, Token};
use crate::highlight::Theme;
use idyllic::literate::Kind;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph, Widget};
use ratatui::Frame;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How long after a change the notebook is saved, and read again.
const SETTLE: Duration = Duration::from_millis(500);

/// Where keys go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Cells,
    /// in a cell, editing it
    Edit,
    Prompt,
}

/// What a key asks of whoever runs the screen.
#[derive(Default)]
pub struct Step {
    pub requests: Vec<Request>,
    pub quit: bool,
    /// a cell to hand to `$EDITOR`
    pub external: Option<usize>,
}

pub struct View {
    pub notebook: Notebook,
    /// the package the notebook is in, if any
    package: Option<PathBuf>,
    /// the chosen cell, by index; nothing is chosen in a notebook of none
    selected: usize,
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
    prompt: String,
    /// where in the prompt, in characters
    cursor: usize,
    history: Vec<String>,
    /// which entry of the history is on the prompt, while going through it
    recalled: Option<usize>,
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
    plain: bool,
}

impl View {
    pub fn new(notebook: Notebook, package: Option<PathBuf>) -> View {
        View {
            notebook,
            package,
            selected: 0,
            scroll: 0,
            follow: true,
            height: 20,
            focus: Focus::Cells,
            space: None,
            editor: None,
            dirty: None,
            prompt: String::new(),
            cursor: 0,
            history: Vec::new(),
            recalled: None,
            answer: None,
            tokens: Vec::new(),
            problems: String::new(),
            errors: 0,
            generation: 0,
            loaded: false,
            queued: Vec::new(),
            running: None,
            message: String::new(),
            plain: std::env::var_os("NO_COLOR").is_some(),
        }
    }

    /// Without colour, whatever the environment says.
    pub fn plain(mut self) -> Self {
        self.plain = true;
        self
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    /// What the notebook is, for the worker: sent at the start and after
    /// every change to the file.
    pub fn load(&mut self) -> Request {
        self.generation += 1;
        self.loaded = false;
        self.tokens.clear();
        self.queued.clear();
        self.running = None;
        let cells = (0..self.notebook.cells().len()).map(|i| self.notebook.cell_text(i).to_string()).collect();
        let file = self.notebook.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        Request::Load { generation: self.generation, file, code: self.notebook.read.code.clone(), cells, package: self.package.clone() }
    }

    /// The file changed under the notebook: what to send the worker.
    pub fn reloaded(&mut self) -> Request {
        let n = self.notebook.cells().len();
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

    /// What the worker said.
    pub fn reply(&mut self, reply: Reply) {
        match reply {
            Reply::Loaded { generation, problems, errors, tokens } if generation == self.generation => {
                self.tokens = tokens;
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
            Reply::Answered { entry, said, declares } => self.answer = Some((entry, said, declares)),
            // about text since replaced
            _ => {}
        }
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
        Some(self.load())
    }

    /// The notebook's text changed here: it is saved in a moment.
    fn changed(&mut self) {
        self.dirty = Some(Instant::now());
        self.follow = true;
    }

    /// Edit the chosen cell.
    fn edit(&mut self, mode: Mode, at_end: bool) {
        if self.selected >= self.notebook.cells().len() {
            return;
        }
        let e = CellEditor::new(self.selected, self.notebook.cell_text(self.selected), mode);
        self.editor = Some(if at_end { e.at_end() } else { e });
        self.focus = Focus::Edit;
        self.follow = true;
    }

    /// A new cell after the chosen one, edited at once.
    fn new_cell(&mut self, kind: Kind, body: &str) {
        let after = (self.selected < self.notebook.cells().len()).then_some(self.selected);
        self.selected = self.notebook.insert_cell(after, kind, body);
        self.tokens.clear();
        self.changed();
        self.edit(Mode::Insert, true);
    }

    /// A cell's text, as `$EDITOR` left it.
    pub fn edited_outside(&mut self, cell: usize, body: &str) {
        if cell < self.notebook.cells().len() && self.notebook.cell_text(cell) != body {
            let body = if body.is_empty() || body.ends_with('\n') { body.to_string() } else { format!("{body}\n") };
            if let Some(i) = self.notebook.set_body(cell, &body) {
                self.selected = i;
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
            }
            Edit::Changed => {
                let (cell, body) = (editor.cell, editor.body());
                match self.notebook.set_body(cell, &body) {
                    Some(i) => {
                        if let Some(e) = self.editor.as_mut() {
                            e.cell = i;
                        }
                        self.selected = i;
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

    pub fn key(&mut self, key: KeyEvent) -> Step {
        let mut step = Step::default();
        self.message.clear();
        match self.focus {
            Focus::Cells => self.cells_key(key, &mut step),
            Focus::Edit => self.edit_key(key),
            Focus::Prompt => self.prompt_key(key, &mut step),
        }
        step
    }

    fn cells_key(&mut self, key: KeyEvent, step: &mut Step) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let n = self.notebook.cells().len();
        match self.space.take() {
            Some('c') => {
                match key.code {
                    KeyCode::Char('c') => self.new_cell(Kind::Code, ""),
                    KeyCode::Char('e') => self.new_cell(Kind::Run, ""),
                    KeyCode::Char('s') => self.new_cell(Kind::Sketch, ""),
                    KeyCode::Char('k') => match self.answer.clone() {
                        Some((entry, _, declares)) if !entry.starts_with(':') => {
                            self.new_cell(if declares { Kind::Code } else { Kind::Run }, &entry);
                            self.editor = None;
                            self.focus = Focus::Cells;
                        }
                        _ => self.message = "nothing typed at the prompt to keep yet".into(),
                    },
                    KeyCode::Char('o') if n > 0 => step.external = Some(self.selected),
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
                    self.prompt = ":".into();
                    self.cursor = 1;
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
                KeyCode::Char('r') => match self.notebook.cells().get(self.selected).map(|c| c.kind) {
                    Some(Kind::Run) => step.requests.extend(self.run(&[self.selected])),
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
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let chars = self.prompt.chars().count();
        match key.code {
            KeyCode::Esc => self.focus = Focus::Cells,
            KeyCode::Char('c') if ctrl => {
                if self.prompt.is_empty() {
                    self.focus = Focus::Cells;
                }
                self.set_prompt(String::new());
            }
            KeyCode::Char('a') if ctrl => self.cursor = 0,
            KeyCode::Char('e') if ctrl => self.cursor = chars,
            KeyCode::Char('u') if ctrl => self.set_prompt(String::new()),
            KeyCode::Enter => {
                let entry = std::mem::take(&mut self.prompt).trim().to_string();
                self.cursor = 0;
                self.recalled = None;
                if entry.is_empty() {
                    return;
                }
                if self.history.last() != Some(&entry) {
                    self.history.push(entry.clone());
                }
                match entry.as_str() {
                    ":q" | ":quit" => step.quit = true,
                    _ if entry.starts_with(':') && !entry.starts_with(":t ") => {
                        self.message = format!("{entry}: the notebook's prompt takes code and :t for now; :q leaves");
                    }
                    _ => step.requests.push(Request::Prompt { entry }),
                }
            }
            KeyCode::Up if !self.history.is_empty() => {
                let at = self.recalled.map_or(self.history.len() - 1, |i| i.saturating_sub(1));
                self.recalled = Some(at);
                self.set_prompt(self.history[at].clone());
            }
            KeyCode::Down => match self.recalled {
                Some(i) if i + 1 < self.history.len() => {
                    self.recalled = Some(i + 1);
                    self.set_prompt(self.history[i + 1].clone());
                }
                _ => {
                    self.recalled = None;
                    self.set_prompt(String::new());
                }
            },
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(chars),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = chars,
            KeyCode::Backspace if self.cursor > 0 => {
                let at = self.byte(self.cursor - 1);
                self.prompt.remove(at);
                self.cursor -= 1;
            }
            KeyCode::Delete if self.cursor < chars => {
                let at = self.byte(self.cursor);
                self.prompt.remove(at);
            }
            KeyCode::Char(c) if !ctrl => {
                let at = self.byte(self.cursor);
                self.prompt.insert(at, c);
                self.cursor += 1;
            }
            _ => {}
        }
    }

    fn set_prompt(&mut self, text: String) {
        self.cursor = text.chars().count();
        self.prompt = text;
    }

    /// The byte the `n`th character of the prompt starts at.
    fn byte(&self, n: usize) -> usize {
        self.prompt.char_indices().nth(n).map_or(self.prompt.len(), |(i, _)| i)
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
        self.draw_body(frame, body);
        frame.render_widget(Paragraph::new(below), answer);
        self.draw_prompt(frame, prompt);
        self.draw_hints(frame, hints);
    }

    fn draw_header(&self, frame: &mut Frame, area: Rect) {
        let name = self.notebook.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let left = Line::from(vec![
            Span::styled(format!(" {} ", self.notebook.title()), self.style(Style::new().bold())),
            Span::styled(format!("· {name}"), self.dim()),
        ]);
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
        for (piece, h, lines) in &laid {
            let rect = Rect::new(0, y as u16, width, (*h as u16).saturating_sub(1));
            match piece {
                Piece::Prose(_) => Paragraph::new(lines.clone()).render(rect, &mut page),
                Piece::Cell(i) => {
                    if *i == self.selected {
                        chosen = Some((y, *h - 1));
                    }
                    self.draw_cell(*i, lines.clone(), rect, &mut page);
                }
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
        for piece in self.notebook.pieces() {
            match piece {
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

    fn draw_cell(&self, cell: usize, code: Vec<Line<'static>>, rect: Rect, buf: &mut Buffer) {
        let c = &self.notebook.cells()[cell];
        let chosen = cell == self.selected;
        let editing = self.editor.as_ref().filter(|e| e.cell == cell && self.focus == Focus::Edit);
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
        let (label, text) = match &self.answer {
            Some((entry, said, _)) => (format!("> {entry}"), said.as_str()),
            None if self.errors > 0 => ("what is wrong with the code".to_string(), self.problems.as_str()),
            None => return out,
        };
        out.push(rule(&label));
        let lines: Vec<&str> = text.trim_end().lines().collect();
        for l in lines.iter().take(most - 1) {
            out.push(Line::raw(format!(" {l}")));
        }
        if lines.len() > most - 1 {
            out.push(Line::styled(format!(" … {} more lines", lines.len() - (most - 1)), self.dim()));
        }
        out
    }

    fn draw_prompt(&self, frame: &mut Frame, area: Rect) {
        let on = self.focus == Focus::Prompt;
        let mark = Span::styled("> ", if on { self.accent().bold() } else { self.dim() });
        let text = if self.prompt.is_empty() && !on {
            Span::styled("Tab or : to type at the prompt", self.dim())
        } else {
            Span::raw(self.prompt.clone())
        };
        frame.render_widget(Paragraph::new(Line::from(vec![mark, text])), area);
        if on {
            frame.set_cursor_position((area.x + 2 + self.cursor as u16, area.y));
        }
    }

    fn draw_hints(&self, frame: &mut Frame, area: Rect) {
        let hints = if !self.message.is_empty() {
            self.message.clone()
        } else if self.space == Some('c') {
            "Space c…  c code cell · e eval cell · s sketch · k keep the last prompt entry · o open in $EDITOR".into()
        } else if self.space.is_some() {
            "Space…  r run this cell · R run every eval cell · c cells… · Esc nothing".into()
        } else if let Some(e) = self.editor.as_ref().filter(|_| self.focus == Focus::Edit) {
            match e.mode {
                Mode::Insert => "INSERT  type · Enter a new line · Tab two spaces · Esc normal mode".into(),
                Mode::Normal => "NORMAL  hjkl w b e move · x line · d c change · y p · u undo · i a o insert · Esc leave".into(),
            }
        } else if self.focus == Focus::Prompt {
            "Enter run · ↑↓ earlier entries · :t E its type · Esc back to the cells".into()
        } else {
            "j/k cell · Enter edit · o new cell · Space r run · Space R run all · Space c cells · Tab prompt · q quit".into()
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
        assert_eq!(v.selected(), 0);
        let step = v.key(key(' '));
        assert!(step.requests.is_empty());
        let step = v.key(key('r'));
        assert!(step.requests.is_empty(), "a code cell is not run");
        v.key(key('j'));
        assert_eq!(v.selected(), 1);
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
        v.key(key('j'));
        v.key(key('j'));
        assert_eq!(v.selected(), 2, "the last cell stays chosen");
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
        v.reply(Reply::Loaded { generation, problems: String::new(), errors: 0, tokens: Vec::new() });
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
        v.reply(Reply::Loaded { generation, problems: "old".into(), errors: 3, tokens: Vec::new() });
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
    fn space_c_e_adds_an_eval_cell_after_the_chosen_one() {
        let mut v = view();
        press(&mut v, " ce1 + 1⎋⎋");
        assert_eq!(v.notebook.cells().len(), 4);
        assert_eq!(v.selected(), 1);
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
}
