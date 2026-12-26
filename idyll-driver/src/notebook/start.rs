//! The start screen: what bare `idyll` opens on a terminal. A box each for
//! a new notebook, the line REPL, the tour and the course, and beside them
//! the notebooks opened lately and the ones in the notebooks folder, to
//! choose from with the keyboard or the mouse; and the prompt, ready at
//! once, so that typing an expression first works as it always has.

use super::places::{Look, Places, BOXES};
use super::prompt::{Prompt, Said};
use super::worker::{Reply, Request};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph};
use ratatui::Frame;
use std::path::{Path, PathBuf};

/// The generation of the start screen's own load: one a notebook's never
/// reaches, so that the answer to it is never taken for a notebook's.
pub const GENERATION: u64 = u64::MAX;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    New,
    /// the course's contents
    Learn,
    /// a lesson of the course, by its index
    Lesson(usize),
    /// back from the course's contents to the start screen
    Back,
    Open(PathBuf),
    /// the tour, in notebooks (see [`super::tour`])
    Tour,
    LineRepl,
}

/// What is chosen on the start screen.
pub type Chosen = Item;

#[derive(Default)]
pub struct StartStep {
    pub requests: Vec<Request>,
    pub quit: bool,
    pub chosen: Option<Chosen>,
}

/// A way the arrows go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Up,
    Down,
    Left,
    Right,
}

pub struct Start {
    /// where new notebooks go
    pub folder: Option<PathBuf>,
    /// the main options, one a box, and after them the notebooks; or the
    /// course's contents
    items: Vec<Item>,
    selected: usize,
    /// the box last chosen, and the notebook, to go back to from the other
    was: (usize, usize),
    /// where everything was drawn last
    places: Places,
    /// the rows of the list, as drawn last, and the first item on them
    rows: Rect,
    top: usize,
    /// whether letters are typed at the prompt; if not (after Esc), `h`
    /// `j` `k` `l` choose, as the arrows do
    typing: bool,
    /// whether a click opened this screen and the mouse has not moved since,
    /// so that the second of a double click opens nothing on it
    just_clicked: bool,
    prompt: Prompt,
    answer: Option<(String, String)>,
    message: String,
    plain: bool,
    /// whether this is the course's contents, not the start screen
    contents: bool,
    /// the ids of the lessons done, for the contents
    done: Vec<String>,
    /// how a notebook is deleted: [`super::library::discard`], and in tests
    /// the same with no system trash, so that a test never fills the real one
    discard: fn(&Path, Option<&Path>) -> std::io::Result<super::library::Gone>,
    /// the file of the notebooks opened lately, which a deleted notebook
    /// leaves: none in tests, so that a test never changes the real one
    recent: Option<PathBuf>,
    /// the notebook asked about deleting, until the answer
    deleting: Option<PathBuf>,
    /// whether a Backspace with nothing typed asks about deleting: not just
    /// after a Backspace, or a key that edited the prompt, so that one that
    /// empties the prompt, or is held down, never does
    backspace_asks: bool,
}

impl Start {
    /// The start screen, with `recent` notebooks and what is in `folder`.
    pub fn new(folder: Option<PathBuf>, recent: Vec<PathBuf>) -> Start {
        let mut items = vec![Item::New, Item::LineRepl, Item::Tour, Item::Learn];
        let mut seen: Vec<PathBuf> = Vec::new();
        let in_folder = folder.as_deref().map(super::library::in_folder).unwrap_or_default();
        for p in recent.into_iter().chain(in_folder) {
            let key = p.canonicalize().unwrap_or_else(|_| p.clone());
            if !seen.contains(&key) {
                seen.push(key);
                items.push(Item::Open(p));
            }
        }
        Start {
            folder,
            items,
            selected: 0,
            was: (0, BOXES),
            places: Places::new(Rect::new(0, 0, 80, 20), 0),
            rows: Rect::default(),
            top: 0,
            typing: true,
            just_clicked: false,
            prompt: Prompt::default(),
            answer: None,
            message: String::new(),
            plain: std::env::var_os("NO_COLOR").is_some(),
            contents: false,
            done: Vec::new(),
            discard: if cfg!(test) { |path, library| super::library::discard_with(path, library, |_| false) } else { super::library::discard },
            recent: if cfg!(test) { None } else { super::library::recent_file() },
            deleting: None,
            backspace_asks: true,
        }
    }

    /// The course's contents: each lesson, by part, the first not done
    /// chosen.
    pub fn contents(done: Vec<String>) -> Start {
        let lessons = &super::learn::course().lessons;
        let mut start = Start::new(None, Vec::new());
        start.items = (0..lessons.len()).map(Item::Lesson).collect();
        start.items.push(Item::Back);
        start.selected = lessons.iter().position(|l| !done.contains(&l.id)).unwrap_or(0);
        start.contents = true;
        start.done = done;
        start
    }

    /// The notebooks opened lately are kept in `file`.
    #[cfg(test)]
    pub fn recent_in(mut self, file: PathBuf) -> Self {
        self.recent = Some(file);
        self
    }

    /// Opened from another start screen, by a click it may be: the next one,
    /// if the mouse has not moved, only chooses.
    pub fn after_click(mut self) -> Self {
        self.just_clicked = true;
        self
    }

    pub fn plain(mut self) -> Self {
        self.plain = true;
        self
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// The first item of the list, after those with a box.
    fn first(&self) -> usize {
        if self.contents { 0 } else { BOXES }
    }

    /// Choose item `i`.
    fn choose(&mut self, i: usize) {
        self.selected = i.min(self.items.len() - 1);
        if self.selected < self.first() {
            self.was.0 = self.selected;
        } else {
            self.was.1 = self.selected;
        }
    }

    /// Go from the boxes to the list, if it has any notebook, or back.
    fn cross(&mut self) {
        if self.selected >= BOXES {
            self.choose(self.was.0);
        } else if self.items.len() > BOXES {
            self.choose(self.was.1.max(BOXES));
        }
    }

    /// Go `way` from what is chosen, as things are on the screen: round from
    /// the end of the boxes or of the list to its start, or, where the list
    /// is under the boxes, on into the other.
    fn go(&mut self, way: Way) {
        let n = self.items.len();
        let at = self.selected;
        let Places { columns, beside, .. } = self.places;
        if self.contents {
            match way {
                Way::Up => self.choose((at + n - 1) % n),
                Way::Down => self.choose((at + 1) % n),
                Way::Left | Way::Right => {}
            }
        } else if at < BOXES {
            let under = !beside && n > BOXES;
            match way {
                Way::Up if at >= columns => self.choose(at - columns),
                Way::Up if under => self.choose(n - 1),
                Way::Up => self.choose(at + BOXES - columns),
                Way::Down if at + columns < BOXES => self.choose(at + columns),
                Way::Down if under => self.choose(BOXES),
                Way::Down => self.choose(at % columns),
                Way::Left if at % columns > 0 => self.choose(at - 1),
                Way::Right if at % columns + 1 < columns => self.choose(at + 1),
                Way::Right if beside => self.cross(),
                Way::Left | Way::Right => {}
            }
        } else {
            match way {
                Way::Up if at > BOXES => self.choose(at - 1),
                Way::Up if beside => self.choose(n - 1),
                Way::Up => self.choose(BOXES - columns),
                Way::Down if at + 1 < n => self.choose(at + 1),
                Way::Down if beside => self.choose(BOXES),
                Way::Down => self.choose(0),
                Way::Left if beside => self.cross(),
                Way::Left | Way::Right => {}
            }
        }
    }

    /// The item drawn at `at`, if any.
    fn item_at(&self, at: Position) -> Option<usize> {
        if self.rows.contains(at) {
            let i = self.top + usize::from(at.y - self.rows.y);
            return (i < self.items.len()).then_some(i);
        }
        self.places.boxes.iter().position(|b| b.contains(at)).filter(|_| !self.contents)
    }

    /// What the mouse does: what it is over is chosen, a click opens it, and
    /// the wheel moves the list under it.
    pub fn mouse(&mut self, mouse: MouseEvent) -> StartStep {
        let mut step = StartStep::default();
        let at = Position::new(mouse.column, mouse.row);
        let click = mouse.kind == MouseEventKind::Down(MouseButton::Left);
        if let Some(path) = &self.deleting {
            // (a click is an answer, and not `y`)
            if click {
                self.message = format!("kept {}", Self::file_name(path));
                self.deleting = None;
                self.backspace_asks = true;
            }
            return step;
        }
        let second = std::mem::take(&mut self.just_clicked) && click;
        let last = self.items.len().saturating_sub(usize::from(self.rows.height)).max(self.first());
        match mouse.kind {
            MouseEventKind::ScrollDown if self.rows.contains(at) => self.top = (self.top + 1).min(last),
            MouseEventKind::ScrollUp if self.rows.contains(at) => self.top = self.top.saturating_sub(1).max(self.first()),
            MouseEventKind::Moved => {}
            _ if click => self.message.clear(),
            _ => return step,
        }
        if let Some(i) = self.item_at(at) {
            self.choose(i);
            // (a Backspace now is about what the mouse chose, not the prompt)
            self.backspace_asks = true;
            if click && !second {
                step.chosen = Some(self.items[i].clone());
            }
        }
        step
    }

    /// What the worker needs for the prompt: a session over no code.
    pub fn load(&self) -> Request {
        Request::Load { generation: GENERATION, file: String::new(), code: String::new(), cells: Vec::new(), package: None }
    }

    pub fn reply(&mut self, reply: Reply) {
        if let Reply::Answered { entry, said, .. } = reply {
            self.answer = Some((entry, said));
        }
    }

    pub fn say(&mut self, message: impl Into<String>) {
        self.message = message.into();
    }

    pub fn key(&mut self, key: KeyEvent) -> StartStep {
        let before = self.prompt.text().to_string();
        let step = self.take(key);
        self.backspace_asks = key.code != KeyCode::Backspace && self.prompt.text() == before;
        step
    }

    /// What `key` does, apart from noting whether the next Backspace may
    /// ask about deleting (see [`Start::key`]).
    fn take(&mut self, key: KeyEvent) -> StartStep {
        let mut step = StartStep::default();
        self.message.clear();
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let empty = self.prompt.text().is_empty();
        if let Some(path) = self.deleting.take() {
            // only `y` deletes, and anything else keeps it; `n`, Esc, Enter
            // and the keys that type nothing are only the answer, and any
            // other key that types is typed at the prompt as well, so that
            // nothing typed is lost
            let typing = key.modifiers.difference(KeyModifiers::SHIFT).is_empty();
            match key.code {
                KeyCode::Char('y') if typing => {
                    self.delete(&path);
                    return step;
                }
                KeyCode::Char(c) if typing && c != 'n' => self.message = format!("kept {}", Self::file_name(&path)),
                _ => {
                    self.message = format!("kept {}", Self::file_name(&path));
                    return step;
                }
            }
        }
        if let KeyCode::Char(c) = key.code
            && !self.typing
            && !ctrl
        {
            match c {
                'h' => self.go(Way::Left),
                'j' => self.go(Way::Down),
                'k' => self.go(Way::Up),
                'l' => self.go(Way::Right),
                _ => self.typing = true,
            }
            if matches!(c, 'h' | 'i' | 'j' | 'k' | 'l') {
                return step;
            }
        }
        match key.code {
            // with nothing typed, Delete (or Backspace, the Mac's delete
            // key, but not one held down or emptying the prompt) asks to
            // delete the notebook chosen
            KeyCode::Delete | KeyCode::Backspace if empty => match &self.items[self.selected] {
                Item::Open(path) if Self::deletable(path) => {
                    if key.code == KeyCode::Delete || self.backspace_asks {
                        self.deleting = Some(path.clone());
                    }
                }
                // (Backspace says nothing, held down as it may be to empty the prompt)
                _ if key.code == KeyCode::Delete => self.message = "only a notebook file can be deleted".into(),
                _ => {}
            },
            KeyCode::Esc if self.contents && empty => step.chosen = Some(Item::Back),
            KeyCode::Esc if empty => self.typing = false,
            // with nothing typed, the arrows, Tab and Enter choose
            KeyCode::Tab | KeyCode::BackTab if empty && !self.contents => self.cross(),
            KeyCode::Down | KeyCode::Tab if empty => self.go(Way::Down),
            KeyCode::Up | KeyCode::BackTab if empty => self.go(Way::Up),
            KeyCode::Left if empty => self.go(Way::Left),
            KeyCode::Right if empty => self.go(Way::Right),
            KeyCode::Enter if empty => step.chosen = Some(self.items[self.selected].clone()),
            KeyCode::Char('c' | 'd') if ctrl && empty => step.quit = true,
            _ => match self.prompt.key(key) {
                Said::Nothing | Said::Leave => {}
                Said::Entry(entry) => match entry.as_str() {
                    ":q" | ":quit" => step.quit = true,
                    ":tour" => step.chosen = Some(Item::Tour),
                    ":repl" => step.chosen = Some(Item::LineRepl),
                    ":new" => step.chosen = Some(Item::New),
                    ":learn" | ":learn contents" => step.chosen = Some(Item::Learn),
                    _ if entry.starts_with(":learn ") => match entry[7..].trim().parse::<usize>() {
                        Ok(n) if n >= 1 && n <= super::learn::course().lessons.len() => step.chosen = Some(Item::Lesson(n - 1)),
                        _ => self.message = format!(":learn N opens lesson N, from 1 to {}", super::learn::course().lessons.len()),
                    },
                    _ if entry.starts_with(":o ") || entry.starts_with(":open ") => {
                        let path = entry.split_once(' ').map_or("", |(_, p)| p).trim();
                        step.chosen = Some(Item::Open(PathBuf::from(path)));
                    }
                    _ if entry.starts_with(':') && !entry.starts_with(":t ") => {
                        self.message = format!("{entry}: here the prompt takes code, :t E, :new, :open PATH, :tour and :q");
                    }
                    _ => step.requests.push(Request::Prompt { entry }),
                },
            },
        }
        step
    }

    /// Delete the notebook at `path`: move it to the trash, take it off the
    /// list (and the notebooks opened lately), and say where it went.
    fn delete(&mut self, path: &Path) {
        let name = Self::file_name(path);
        let key = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        match (self.discard)(path, self.folder.as_deref()) {
            Ok(gone) => {
                if let Some(file) = &self.recent {
                    super::library::forget_in(file, &key);
                }
                self.items.retain(|i| *i != Item::Open(path.to_path_buf()));
                self.choose(self.selected);
                self.message = match gone {
                    super::library::Gone::Trash => format!("moved {name} to the trash"),
                    super::library::Gone::Folder(dir) => format!("moved {name} to {}", Self::shown(&dir)),
                };
            }
            Err(e) => self.message = format!("could not delete {name}: {e}"),
        }
    }

    /// Whether the start screen offers to delete `path`: only a literate
    /// notebook, as one is opened, so that a recent list edited by hand
    /// cannot offer to delete another kind of file.
    fn deletable(path: &Path) -> bool {
        idyllic::literate::is_literate(path)
    }

    /// A notebook's file name, as the question about deleting it says it.
    fn file_name(path: &Path) -> String {
        path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
    }

    fn style(&self, s: Style) -> Style {
        if self.plain { Style::default() } else { s }
    }

    fn dim(&self) -> Style {
        self.style(Style::new().fg(Color::DarkGray))
    }

    /// How a path is shown: from `~`, where it is under the home folder.
    fn shown(path: &Path) -> String {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        match home.as_deref().and_then(|h| path.strip_prefix(h).ok()) {
            Some(rest) => format!("~/{}", rest.display()),
            None => path.display().to_string(),
        }
    }

    fn accent(&self) -> Style {
        self.style(Style::new().fg(Color::Cyan).bold())
    }

    pub fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        // (an answer leaves room for what is chosen from)
        let room = usize::from(area.height).saturating_sub(14).clamp(1, 7);
        let below: Vec<Line<'static>> = match &self.answer {
            Some((entry, said)) => {
                let mut out = vec![Line::styled(format!("─ > {entry} {}", "─".repeat((area.width as usize).saturating_sub(entry.len() + 5))), self.dim())];
                out.extend(said.trim_end().lines().take(room).map(|l| Line::raw(format!(" {l}"))));
                out
            }
            None => Vec::new(),
        };
        let [header, body, answer, prompt, hints] = Layout::vertical([
            Constraint::Length(if area.height < 14 { 1 } else { 2 }),
            Constraint::Min(4),
            Constraint::Length(below.len() as u16),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(area);
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(" Idyll ", self.accent()),
                Span::styled(if self.contents { format!("· {}, a lesson at a time", super::learn::NAME) } else { "· notebooks".to_string() }, self.dim()),
            ])),
            header,
        );
        if self.contents {
            self.draw_lessons(frame, body);
        } else {
            self.places = Places::new(body, self.items.len() - BOXES);
            if self.selected >= BOXES && self.places.list.height < 3 {
                // no room for both: only the list, while a notebook is chosen
                self.places.boxes = [Rect::default(); BOXES];
                self.places.list = body;
            }
            for i in 0..BOXES {
                self.draw_box(frame, i);
            }
            self.draw_notebooks(frame, self.places.list);
        }
        frame.render_widget(Paragraph::new(below), answer);
        let mark = if self.typing { self.accent() } else { self.dim() };
        self.prompt.draw(frame, prompt, self.typing, "i to type at the prompt", mark, self.dim());
        let width = usize::from(area.width).saturating_sub(1);
        let hint = if let Some(path) = &self.deleting {
            let (ask, answer) = ("Delete ", "? y/n");
            format!("{ask}{}{answer}", cut(&Self::file_name(path), width.saturating_sub(ask.len() + answer.len())))
        } else if self.message.is_empty() {
            self.hints(width)
        } else {
            self.message.clone()
        };
        frame.render_widget(Paragraph::new(Line::styled(format!(" {hint}"), self.dim())), hints);
    }

    /// The keys, the ones wanted most first: as many as fit in `width`.
    fn hints(&self, width: usize) -> String {
        let deletes = matches!(&self.items[self.selected], Item::Open(path) if Self::deletable(path));
        let keys: Vec<&str> = if self.contents {
            vec!["↑↓ choose", "Enter open the lesson", "Esc back", "Ctrl-c leave"]
        } else {
            let mut keys = vec![if self.typing { "arrows choose" } else { "h j k l choose" }, "Enter open"];
            if self.selected >= BOXES {
                keys.push("Tab options");
            } else if self.items.len() > BOXES {
                keys.push("Tab notebooks");
            }
            if deletes {
                keys.push("⌫ delete");
            }
            keys.push(if self.typing { "or type code to run" } else { "i type" });
            keys.push("Ctrl-c leave");
            if self.typing {
                keys.push("Esc then h j k l");
            }
            keys
        };
        let mut out = String::new();
        for key in keys {
            let next = if out.is_empty() { key.to_string() } else { format!("{out} · {key}") };
            if wide(&next) > width {
                break;
            }
            out = next;
        }
        out
    }

    /// The name of a main option, and what it opens.
    fn main(&self, item: &Item) -> (&'static str, String) {
        match item {
            Item::New => ("New Notebook", self.folder.as_deref().map_or_else(String::new, |f| format!("in {}", Self::shown(f)))),
            Item::LineRepl => ("REPL", "the prompt on its own".into()),
            Item::Tour => ("Tour", "Idyll, a step at a time".into()),
            _ => (super::learn::NAME, format!("{} lessons in notebooks", super::learn::course().lessons.len())),
        }
    }

    /// The mark before an item, chosen or not.
    fn mark(&self, chosen: bool) -> Span<'static> {
        if chosen { Span::styled(" › ", self.accent()) } else { Span::raw("   ") }
    }

    /// Main option `i` in its box.
    fn draw_box(&self, frame: &mut Frame, i: usize) {
        let Places { boxes, look, .. } = self.places;
        let chosen = i == self.selected;
        let (name, about) = self.main(&self.items[i]);
        let title = if chosen { self.accent() } else { self.style(Style::new().bold()) };
        let mut inner = boxes[i];
        if look != Look::Row {
            let block = Block::bordered().border_type(BorderType::Rounded).border_style(if chosen { self.accent() } else { self.dim() });
            inner = block.inner(boxes[i]);
            frame.render_widget(block, boxes[i]);
        }
        // (what it opens leaves a column before the right border)
        let room = usize::from(inner.width).saturating_sub(4);
        let mut lines = vec![Line::from(vec![self.mark(chosen), Span::styled(cut(name, room + 1), title)])];
        match look {
            Look::Full if about.starts_with("in ") => {
                lines.push(Line::styled(format!("   in {}", cut_path(&about[3..], room.saturating_sub(3))), self.dim()));
            }
            Look::Full => lines.push(Line::styled(format!("   {}", cut(&about, room)), self.dim())),
            Look::Name | Look::Row => {}
        }
        frame.render_widget(Paragraph::new(lines), inner);
    }

    /// The notebooks in `area`, those opened last first.
    fn draw_notebooks(&mut self, frame: &mut Frame, area: Rect) {
        let border = if self.selected >= BOXES { self.accent() } else { self.dim() };
        let n = self.items.len() - BOXES;
        let mut block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(border)
            .title(Line::styled(" Recent notebooks ", self.style(Style::new().bold())));
        let inner = block.inner(area);
        self.scroll_to(inner);
        let visible = usize::from(inner.height).min(n);
        if visible < n && visible > 0 {
            let from = self.top - BOXES + 1;
            block = block.title_bottom(Line::styled(format!(" {from}–{} of {n} ", from + visible - 1), self.dim()).right_aligned());
        }
        frame.render_widget(block, area);
        let room = usize::from(inner.width).saturating_sub(4);
        if n == 0 {
            let lines = ["No notebooks yet.", "New Notebook makes one."].map(|l| Line::styled(format!("   {}", cut(l, room)), self.dim()));
            frame.render_widget(Paragraph::new(lines.to_vec()), inner);
            return;
        }
        let notebooks: Vec<(String, String)> = self.items[BOXES..]
            .iter()
            .filter_map(|i| if let Item::Open(p) = i { Some(p) } else { None })
            .map(|p| (p.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned()), p.parent().map_or_else(String::new, Self::shown)))
            .collect();
        // the folders in a column of their own, where there is room for one
        let longest = notebooks.iter().map(|(name, _)| wide(name)).max().unwrap_or(0);
        let folders = room >= 30;
        let names = if folders { longest.min(room * 3 / 5) } else { room };
        let mut lines = Vec::new();
        for (i, (name, folder)) in notebooks.iter().enumerate().skip(self.top - BOXES).take(visible) {
            let chosen = i + BOXES == self.selected;
            let name = cut(name, names);
            let gap = " ".repeat(names - wide(&name) + 2);
            let mut line = vec![self.mark(chosen), Span::styled(name, if chosen { self.accent() } else { Style::default() })];
            if folders {
                line.push(Span::styled(format!("{gap}{}", cut_path(folder, room - names - 2)), self.dim()));
            }
            lines.push(Line::from(line));
        }
        frame.render_widget(Paragraph::new(lines), inner);
    }

    /// The list is on `rows`: what is chosen in it is on one of them, and no
    /// row is left empty while there are items above.
    fn scroll_to(&mut self, rows: Rect) {
        self.rows = rows;
        let (first, height) = (self.first(), usize::from(rows.height).max(1));
        self.top = self.top.min(self.items.len().saturating_sub(height)).max(first);
        if self.selected >= first {
            self.top = self.top.clamp((self.selected + 1).saturating_sub(height).max(first), self.selected);
        }
    }

    /// The course's contents, a lesson a row.
    fn draw_lessons(&mut self, frame: &mut Frame, area: Rect) {
        let title = Line::styled(" Lessons ", self.style(Style::new().bold()));
        let block = Block::bordered().border_type(BorderType::Rounded).border_style(self.dim()).title(title);
        let inner = block.inner(area);
        frame.render_widget(block, area);
        self.scroll_to(inner);
        let course = super::learn::course();
        let mut lines = Vec::new();
        for (i, item) in self.items.iter().enumerate().skip(self.top).take(usize::from(inner.height)) {
            let chosen = i == self.selected;
            let (name, about) = match item {
                Item::Lesson(n) => {
                    let l = &course.lessons[*n];
                    let done = if self.done.contains(&l.id) { "done ✓ · " } else { "" };
                    (format!("{:>2}. {}", n + 1, l.title), format!("{done}{}", course.parts.get(l.part).map_or("", String::as_str)))
                }
                _ => ("Back".to_string(), "to the start screen".to_string()),
            };
            let name_style = if chosen { self.style(Style::new().bold()) } else { Style::default() };
            lines.push(Line::from(vec![self.mark(chosen), Span::styled(format!("{name:<44}"), name_style), Span::styled(about, self.dim())]));
        }
        frame.render_widget(Paragraph::new(lines), inner);
    }
}

/// How many columns `text` takes.
fn wide(text: &str) -> usize {
    Span::raw(text).width()
}

/// `text` in at most `width` columns, its end cut for a `…` if it has more.
fn cut(text: &str, width: usize) -> String {
    if wide(text) <= width {
        return text.to_string();
    }
    let mut out = text.to_string();
    while !out.is_empty() && wide(&out) + 1 > width {
        out.pop();
    }
    if width > 0 {
        out.push('…');
    }
    out
}

/// The folder `path` in at most `width` columns: its last folders whole, as
/// many as fit, after a `…` for the others (`…/Idyll/Learn`).
fn cut_path(path: &str, width: usize) -> String {
    if wide(path) <= width {
        return path.to_string();
    }
    let separator = |c: char| c == '/' || c == std::path::MAIN_SEPARATOR;
    let ends = path.match_indices(separator).map(|(i, _)| &path[i..]);
    ends.clone().find(|end| wide(end) < width).map_or_else(|| cut(path.rsplit(separator).next().unwrap_or(path), width), |end| format!("…{end}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    /// The start screen over `n` notebooks, `Book1` opened last.
    fn over(n: usize) -> Start {
        Start::new(None, (1..=n).map(|i| PathBuf::from(format!("/nowhere/books/Book{i}.lidl"))).collect()).plain()
    }

    /// The screen as drawn at `width` by `height`, a row a string.
    fn at(s: &mut Start, width: u16, height: u16) -> Vec<String> {
        let mut t = Terminal::new(TestBackend::new(width, height)).expect("a test terminal");
        t.draw(|f| s.draw(f)).expect("drawn");
        let buf = t.backend().buffer().clone();
        (0..height).map(|y| (0..width).map(|x| buf.cell((x, y)).map_or(" ", |c| c.symbol())).collect()).collect()
    }

    /// What is chosen, by the name it is shown by.
    fn chosen(s: &Start) -> String {
        match &s.items[s.selected] {
            Item::Open(p) => p.file_stem().expect("a name").to_string_lossy().into_owned(),
            other => s.main(other).0.to_string(),
        }
    }

    /// What is chosen after each of `codes`.
    fn after(s: &mut Start, codes: &[KeyCode]) -> Vec<String> {
        codes
            .iter()
            .map(|&c| {
                s.key(key(c));
                chosen(s)
            })
            .collect()
    }

    /// The mouse doing `kind` where `text` is on the screen, `width` by `height`.
    fn mouse_on(s: &mut Start, (width, height): (u16, u16), text: &str, kind: MouseEventKind) -> StartStep {
        let rows = at(s, width, height);
        let (row, line) = rows.iter().enumerate().find(|(_, r)| r.contains(text)).unwrap_or_else(|| panic!("no {text:?} in\n{}", rows.join("\n")));
        let column = line[..line.find(text).expect("there")].chars().count() as u16;
        s.mouse(MouseEvent { kind, column, row: row as u16, modifiers: KeyModifiers::NONE })
    }

    const CLICK: MouseEventKind = MouseEventKind::Down(MouseButton::Left);

    #[test]
    fn a_box_for_each_main_option_and_the_recent_notebooks_beside_them() {
        let mut s = over(3);
        let rows = at(&mut s, 100, 26);
        let all = rows.join("\n");
        let row = |text: &str| rows.iter().position(|r| r.contains(text)).unwrap_or_else(|| panic!("no {text:?} in\n{all}"));
        let names = ["New Notebook", "REPL", "Tour", "Learn Dependent Types"].map(row);
        for pair in names.windows(2) {
            assert_eq!(pair[1] - pair[0], 5, "even boxes, in order:\n{all}");
        }
        for name in names {
            let edges = |r: &str| r.chars().take(42).filter(|&c| c != ' ' && c != '─').collect::<String>();
            assert_eq!(edges(&rows[name - 1]), "╭╮".to_string() + if name == names[0] { "╭" } else { "│" }, "{all}");
            assert!(edges(&rows[name + 2]).starts_with("╰╯"), "{all}");
        }
        // the list, its top and bottom in line with the boxes', latest first
        assert!(rows[names[0] - 1].contains("╭ Recent notebooks ─"), "{all}");
        assert!(rows[names[3] + 2].contains("╰╯") || rows[names[3] + 2].matches('╰').count() == 2, "{all}");
        assert_eq!([row("Book1"), row("Book2"), row("Book3")], [names[0], names[0] + 1, names[0] + 2], "{all}");
        assert!(rows[row("Book1")].contains("Book1  /nowhere/books"), "{all}");
    }

    #[test]
    fn typing_goes_to_the_prompt_whatever_it_begins_with() {
        for entry in ["1 + 1", "length [1]", "h", "k 2", "join a"] {
            let mut s = over(1);
            for c in entry.chars() {
                s.key(key(KeyCode::Char(c)));
            }
            assert_eq!(chosen(&s), "New Notebook", "nothing else is chosen");
            let step = s.key(key(KeyCode::Enter));
            assert!(step.chosen.is_none());
            assert!(matches!(step.requests.as_slice(), [Request::Prompt { entry: e }] if e == entry));
        }
        let mut s = over(1);
        s.reply(Reply::Answered { entry: "1 + 1".into(), said: "2 : Int".into(), declares: false });
        let rows = at(&mut s, 70, 16);
        assert!(rows.iter().any(|r| r.starts_with(" 2 : Int")), "{}", rows.join("\n"));
        assert!(rows.iter().any(|r| r.contains("New Notebook")) && rows.iter().any(|r| r.contains("Book1")), "{}", rows.join("\n"));
    }

    #[test]
    fn enter_opens_what_is_chosen() {
        let mut s = over(2);
        at(&mut s, 100, 26);
        for item in [Item::New, Item::LineRepl, Item::Tour, Item::Learn] {
            assert_eq!(s.key(key(KeyCode::Enter)).chosen, Some(item));
            s.key(key(KeyCode::Down));
        }
        s.key(key(KeyCode::Tab));
        assert_eq!(s.key(key(KeyCode::Enter)).chosen, Some(Item::Open(PathBuf::from("/nowhere/books/Book1.lidl"))));
    }

    #[test]
    fn the_arrows_and_tab_move_in_the_boxes_and_the_list_and_between_them() {
        use KeyCode::{BackTab, Down, Left, Right, Tab, Up};
        let mut s = over(3);
        at(&mut s, 100, 26);
        assert_eq!(after(&mut s, &[Down, Down, Down, Down, Up, Left]), ["REPL", "Tour", "Learn Dependent Types", "New Notebook", "Learn Dependent Types", "Learn Dependent Types"]);
        assert_eq!(after(&mut s, &[Right, Down, Down, Down, Up, Right]), ["Book1", "Book2", "Book3", "Book1", "Book3", "Book3"]);
        // each side is come back to where it was left
        assert_eq!(after(&mut s, &[Left, Up, Right, Tab, BackTab]), ["Learn Dependent Types", "Tour", "Book3", "Tour", "Book3"]);
    }

    #[test]
    fn with_the_list_under_the_boxes_down_goes_on_into_it() {
        use KeyCode::{Down, Left, Right, Tab, Up};
        let mut s = over(2);
        at(&mut s, 60, 26);
        assert_eq!(after(&mut s, &[Right, Down, Left, Down, Down, Down]), ["REPL", "Learn Dependent Types", "Tour", "Book1", "Book2", "New Notebook"]);
        assert_eq!(after(&mut s, &[Up, Up, Up, Left, Tab]), ["Book2", "Book1", "Tour", "Tour", "Book1"]);
    }

    #[test]
    fn after_esc_h_j_k_l_choose_until_something_else_is_typed() {
        let mut s = over(2);
        at(&mut s, 100, 26);
        s.key(key(KeyCode::Esc));
        assert!(at(&mut s, 100, 26).iter().any(|r| r.starts_with("> i to type at the prompt")));
        assert_eq!(after(&mut s, &"jjlkjh".chars().map(KeyCode::Char).collect::<Vec<_>>()), ["REPL", "Tour", "Book1", "Book2", "Book1", "Tour"]);
        assert!(s.prompt.text().is_empty());
        s.key(key(KeyCode::Char('i')));
        assert!(s.prompt.text().is_empty(), "i only goes to the prompt");
        s.key(key(KeyCode::Char('j')));
        assert_eq!(s.prompt.text(), "j");
        s.key(key(KeyCode::Backspace));
        s.key(key(KeyCode::Esc));
        s.key(key(KeyCode::Char('1')));
        s.key(key(KeyCode::Char('j')));
        assert_eq!(s.prompt.text(), "1j", "anything else is typed at once");
    }

    #[test]
    fn with_no_notebooks_the_list_says_so_and_is_not_gone_to() {
        let mut s = over(0);
        for (width, height) in [(100, 26), (60, 26), (40, 26)] {
            let rows = at(&mut s, width, height);
            assert!(rows.iter().any(|r| r.contains("No notebooks yet.")), "{}", rows.join("\n"));
            assert!(!rows.iter().any(|r| r.contains("Tab")), "{}", rows.join("\n"));
            for code in [KeyCode::Tab, KeyCode::Right, KeyCode::Down, KeyCode::Down, KeyCode::Down, KeyCode::Down, KeyCode::Up] {
                s.key(key(code));
                assert!(s.selected < BOXES);
            }
        }
    }

    #[test]
    fn a_long_list_scrolls_to_what_is_chosen_and_says_where_it_is() {
        let mut s = over(40);
        let rows = at(&mut s, 100, 26);
        assert!(rows.iter().any(|r| r.contains(" of 40 ")), "{}", rows.join("\n"));
        assert!(rows.iter().any(|r| r.contains("Book1 ")) && !rows.iter().any(|r| r.contains("Book40")));
        s.key(key(KeyCode::Tab));
        s.key(key(KeyCode::Up));
        assert_eq!(chosen(&s), "Book40");
        let rows = at(&mut s, 100, 26);
        assert!(rows.iter().any(|r| r.contains("› Book40")) && !rows.iter().any(|r| r.contains("Book1 ")), "{}", rows.join("\n"));
        assert!(rows.iter().any(|r| r.contains("–40 of 40 ")), "{}", rows.join("\n"));
        // back at the boxes, it stays where it was
        s.key(key(KeyCode::Left));
        assert!(at(&mut s, 100, 26).iter().any(|r| r.contains("Book40")));
        // and a taller window shows more, none of them past the end
        assert!(at(&mut s, 100, 60).iter().any(|r| r.contains("Book1 ")));
    }

    #[test]
    fn at_every_size_what_is_chosen_shows() {
        for (width, height) in [(30, 12), (40, 14), (60, 12), (60, 40), (72, 8), (80, 10), (80, 24), (100, 14), (200, 60)] {
            let mut s = over(30);
            at(&mut s, width, height);
            for _ in 0..BOXES {
                let name = chosen(&s);
                let rows = at(&mut s, width, height);
                assert!(rows.iter().any(|r| r.contains(&format!("› {name}"))), "{width}x{height}: {name}\n{}", rows.join("\n"));
                s.choose(s.selected + 1);
            }
            for i in [BOXES, BOXES + 15, BOXES + 29] {
                s.choose(i);
                let rows = at(&mut s, width, height);
                assert!(rows.iter().any(|r| r.contains(&format!("› {}", chosen(&s)))), "{width}x{height}: {}\n{}", chosen(&s), rows.join("\n"));
            }
        }
        // and at any size at all it draws
        for (width, height) in (1..50).flat_map(|w| (1..30).map(move |h| (w, h))) {
            at(&mut over(5), width, height);
            at(&mut Start::contents(Vec::new()), width, height);
        }
    }

    #[test]
    fn a_long_folder_or_name_is_cut_cleanly() {
        assert_eq!(cut_path("~/Documents/Idyll/Learn", 30), "~/Documents/Idyll/Learn");
        assert_eq!(cut_path("~/Documents/Idyll/Learn", 22), "…/Idyll/Learn");
        assert_eq!(cut_path("~/Documents/Idyll/Learn", 12), "…/Learn");
        assert_eq!(cut_path("~/Documents/Idyll/Learn", 4), "Lea…");
        assert_eq!(cut("06-computing-in-types", 21), "06-computing-in-types");
        assert_eq!(cut("06-computing-in-types", 10), "06-comput…");
        assert_eq!(cut("数学ノート", 6), "数学…", "by the columns taken, not the letters");
        let long = "a-very-long-name-for-a-notebook-that-goes-on-and-on";
        let mut s = Start::new(None, vec![PathBuf::from(format!("/some/quite/deep/folder/of/notebooks/{long}.lidl")), PathBuf::from("/b/Short.lidl")]).plain();
        for (width, height) in [(100, 26), (80, 24), (60, 24), (40, 24)] {
            let rows = at(&mut s, width, height);
            let row = rows.iter().find(|r| r.contains("a-very-long")).expect("listed");
            assert!(row.ends_with(" │") || row.trim_end().ends_with(" │"), "a column left before the border: {row}");
        }
    }

    #[test]
    fn the_mouse_chooses_what_it_is_over_and_a_click_opens_it() {
        for size in [(100, 26), (60, 26), (40, 26), (80, 10)] {
            let mut s = over(3);
            assert!(mouse_on(&mut s, size, "Tour", MouseEventKind::Moved).chosen.is_none());
            assert_eq!(chosen(&s), "Tour", "{size:?}");
            assert_eq!(mouse_on(&mut s, size, "Learn Dependent Types", CLICK).chosen, Some(Item::Learn), "{size:?}");
            assert_eq!(mouse_on(&mut s, size, "Book2", CLICK).chosen, Some(Item::Open(PathBuf::from("/nowhere/books/Book2.lidl"))), "{size:?}");
            // the title is on nothing
            assert!(mouse_on(&mut s, size, "Recent notebooks", CLICK).chosen.is_none());
            assert_eq!(chosen(&s), "Book2");
        }
        let mut c = Start::contents(Vec::new()).plain();
        let second = &crate::notebook::learn::course().lessons[1].title;
        assert_eq!(mouse_on(&mut c, (100, 30), second, CLICK).chosen, Some(Item::Lesson(1)));
    }

    #[test]
    fn the_second_of_a_double_click_opens_nothing_on_the_screen_the_first_opened() {
        let second = &crate::notebook::learn::course().lessons[1].title;
        let opened = || Start::contents(Vec::new()).plain().after_click();
        let mut c = opened();
        assert!(mouse_on(&mut c, (100, 30), second, CLICK).chosen.is_none());
        assert_eq!(mouse_on(&mut c, (100, 30), second, CLICK).chosen, Some(Item::Lesson(1)), "only the first");
        let mut c = opened();
        mouse_on(&mut c, (100, 30), second, MouseEventKind::Moved);
        assert_eq!(mouse_on(&mut c, (100, 30), second, CLICK).chosen, Some(Item::Lesson(1)), "and not once it moves");
    }

    #[test]
    fn backspace_asks_about_a_notebook_the_mouse_chose_after_typing() {
        let mut s = over(2);
        s.key(key(KeyCode::Char('x')));
        s.key(key(KeyCode::Backspace));
        mouse_on(&mut s, (100, 26), "Book2", MouseEventKind::Moved);
        s.key(key(KeyCode::Backspace));
        assert!(asked(&mut s));
        mouse_on(&mut s, (100, 26), "Tour", CLICK);
        assert!(!asked(&mut s));
        s.key(key(KeyCode::Backspace));
        assert!(asked(&mut s), "and again, the click having been the answer");
    }

    #[test]
    fn an_answer_leaves_the_notebook_chosen_on_the_screen() {
        for (width, height) in [(60, 16), (40, 14), (60, 10), (80, 12), (50, 8)] {
            let mut s = over(9);
            s.reply(Reply::Answered { entry: "xs".into(), said: "a\n".repeat(20), declares: false });
            at(&mut s, width, height);
            s.key(key(KeyCode::Tab));
            for _ in 0..9 {
                let rows = at(&mut s, width, height);
                assert!(rows.iter().any(|r| r.contains(&format!("› {}", chosen(&s)))), "{width}x{height}:\n{}", rows.join("\n"));
                s.key(key(KeyCode::Down));
            }
            assert!(s.selected < BOXES || s.places.beside, "on to the boxes again");
        }
    }

    #[test]
    fn the_wheel_scrolls_the_list_it_is_over() {
        let mut s = over(40);
        for _ in 0..3 {
            mouse_on(&mut s, (100, 26), "nowhere", MouseEventKind::ScrollDown);
        }
        let rows = at(&mut s, 100, 26);
        assert!(rows.iter().any(|r| r.contains("› Book4 ")) && !rows.iter().any(|r| r.contains("Book3 ")), "{}", rows.join("\n"));
        for _ in 0..100 {
            mouse_on(&mut s, (100, 26), "nowhere", MouseEventKind::ScrollDown);
        }
        assert!(at(&mut s, 100, 26).iter().any(|r| r.contains("–40 of 40 ")));
        for _ in 0..100 {
            mouse_on(&mut s, (100, 26), "nowhere", MouseEventKind::ScrollUp);
        }
        assert!(at(&mut s, 100, 26).iter().any(|r| r.contains("› Book1 ")));
        let before = s.top;
        mouse_on(&mut s, (100, 26), "Tour", MouseEventKind::ScrollDown);
        assert_eq!(s.top, before, "not from over the boxes");
    }

    #[test]
    fn a_click_while_asked_about_deleting_only_keeps_the_notebook() {
        let (dir, notes, mut s) = scratch("click");
        s.key(key(KeyCode::Delete));
        mouse_on(&mut s, (90, 16), "Tour", MouseEventKind::Moved);
        assert!(asked(&mut s), "moving the mouse is no answer");
        assert!(mouse_on(&mut s, (90, 16), "Tour", CLICK).chosen.is_none());
        assert!(!asked(&mut s));
        assert!(notes.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_question_about_deleting_a_long_name_still_shows_its_answers() {
        let mut s = Start::new(None, vec![PathBuf::from(format!("/b/{}.lidl", "long".repeat(20)))]).plain();
        s.key(key(KeyCode::Tab));
        s.key(key(KeyCode::Delete));
        let rows = at(&mut s, 40, 20);
        assert!(rows.last().is_some_and(|r| r.starts_with(" Delete longlong") && r.trim_end().ends_with("…? y/n")), "{}", rows.join("\n"));
    }

    #[test]
    fn colon_learn_goes_to_the_course_and_its_name_is_on_its_box() {
        let mut s = over(0);
        for c in ":learn".chars() {
            s.key(key(KeyCode::Char(c)));
        }
        assert_eq!(s.key(key(KeyCode::Enter)).chosen, Some(Item::Learn));
        let lessons = crate::notebook::learn::course().lessons.len();
        assert!(at(&mut s, 100, 26).iter().any(|r| r.contains(&format!("{lessons} lessons in notebooks"))));
    }

    #[test]
    fn the_contents_list_every_lesson_and_choose_the_first_not_done() {
        let lessons = &crate::notebook::learn::course().lessons;
        let s = Start::contents(vec![lessons[0].id.clone()]);
        assert_eq!(s.items().len(), lessons.len() + 1);
        assert_eq!(s.items()[s.selected], Item::Lesson(1));
    }

    /// The screen as drawn, a row a string.
    fn drawn(s: &mut Start) -> Vec<String> {
        at(s, 90, 16)
    }

    /// A scratch folder with `notes.lidl` in it, and the start screen over
    /// it as the notebooks folder, its notebooks opened lately in `recent`
    /// there, with the notebook chosen.
    fn scratch(name: &str) -> (PathBuf, PathBuf, Start) {
        let dir = std::env::temp_dir().join(format!("idyll-start-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        let notes = dir.join("notes.lidl");
        std::fs::write(&notes, "# Notes\n").expect("written");
        let mut s = Start::new(Some(dir.clone()), vec![notes.clone()]).plain().recent_in(dir.join("recent"));
        s.key(key(KeyCode::Tab));
        assert_eq!(s.items()[s.selected], Item::Open(notes.clone()));
        (dir, notes, s)
    }

    /// Whether the question about deleting shows.
    fn asked(s: &mut Start) -> bool {
        drawn(s).iter().any(|r| r.contains("y/n"))
    }

    #[test]
    fn delete_asks_first_naming_the_notebook() {
        let (dir, notes, mut s) = scratch("asks");
        let step = s.key(key(KeyCode::Delete));
        assert!(step.chosen.is_none() && step.requests.is_empty());
        assert!(notes.is_file(), "not deleted before the answer");
        let rows = drawn(&mut s);
        assert!(rows.iter().any(|r| r.contains("Delete notes.lidl? y/n")), "{}", rows.join("\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn n_esc_and_enter_keep_the_notebook_and_only_answer() {
        let (dir, notes, mut s) = scratch("keeps");
        for answer in [KeyCode::Char('n'), KeyCode::Esc, KeyCode::Enter, KeyCode::Backspace, KeyCode::Delete] {
            s.key(key(KeyCode::Delete));
            let step = s.key(key(answer));
            assert!(step.chosen.is_none() && !step.quit, "{answer:?} only answers the question");
            assert!(notes.is_file(), "{answer:?} keeps it");
            assert!(s.items().contains(&Item::Open(notes.clone())));
            assert!(s.prompt.text().is_empty(), "{answer:?} is not typed at the prompt");
            let rows = drawn(&mut s);
            assert!(!rows.iter().any(|r| r.contains("y/n")), "the question is gone: {}", rows.join("\n"));
            assert!(rows.iter().any(|r| r.contains(" kept notes.lidl") && !r.contains("kept notes.lidl.")), "{}", rows.join("\n"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_key_typed_while_asked_keeps_the_notebook_and_is_typed_at_the_prompt() {
        let (dir, notes, mut s) = scratch("typed");
        s.key(key(KeyCode::Delete));
        s.key(key(KeyCode::Char('Y')));
        assert!(notes.is_file(), "Y keeps it");
        assert_eq!(s.prompt.text(), "Y");
        assert!(drawn(&mut s).iter().any(|r| r.contains(" kept notes.lidl")));
        s.key(key(KeyCode::Backspace));
        s.key(key(KeyCode::Up));
        s.key(key(KeyCode::Down));
        s.key(key(KeyCode::Delete));
        s.key(key(KeyCode::Char('1')));
        s.key(key(KeyCode::Char('+')));
        assert!(notes.is_file(), "1 keeps it");
        assert_eq!(s.prompt.text(), "1+", "nothing typed is lost");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_backspace_that_empties_the_prompt_or_is_held_does_not_ask() {
        let (dir, notes, mut s) = scratch("held");
        for c in "ab".chars() {
            s.key(key(KeyCode::Char(c)));
        }
        // one Backspace more than the prompt needs, and a few more, held
        for _ in 0..5 {
            s.key(key(KeyCode::Backspace));
            assert!(!asked(&mut s), "a Backspace after one that edited the prompt does not ask");
        }
        s.key(key(KeyCode::Char('y')));
        assert!(notes.is_file(), "the y after it is typed, not an answer");
        assert_eq!(s.prompt.text(), "y");
        s.key(key(KeyCode::Backspace));
        // held down on an empty prompt: the first asks, the next keeps, and the rest do nothing
        s.key(key(KeyCode::Up));
        s.key(key(KeyCode::Down));
        s.key(key(KeyCode::Backspace));
        assert!(asked(&mut s), "a Backspace after a key that left the prompt alone asks");
        for _ in 0..5 {
            s.key(key(KeyCode::Backspace));
            assert!(!asked(&mut s), "held down, it asks only once");
        }
        s.key(key(KeyCode::Char('y')));
        assert!(notes.is_file());
        assert_eq!(s.prompt.text(), "y");
        // Delete asks whatever came before
        s.key(key(KeyCode::Backspace));
        s.key(key(KeyCode::Backspace));
        s.key(key(KeyCode::Delete));
        assert!(asked(&mut s), "Delete asks after an edit too");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn y_moves_the_notebook_to_the_trash_and_off_the_list_and_the_recent_ones() {
        let (dir, notes, mut s) = scratch("moves");
        let key_of = |p: &Path| p.canonicalize().expect("there").display().to_string();
        std::fs::write(dir.join("recent"), format!("/else/other.lidl\n{}\n", key_of(&notes))).expect("written");
        // the Mac's delete key is Backspace, and asks too
        s.key(key(KeyCode::Backspace));
        s.key(key(KeyCode::Char('y')));
        assert!(!notes.exists(), "moved out");
        // with no system trash (as in tests), into `.trash` in the notebooks folder
        assert!(dir.join(".trash/notes.lidl").is_file(), "into the trash");
        assert!(!s.items().contains(&Item::Open(notes.clone())));
        assert_eq!(s.items()[s.selected], Item::Learn, "a box, there being no other notebook");
        assert_eq!(std::fs::read_to_string(dir.join("recent")).ok().as_deref(), Some("/else/other.lidl\n"));
        let rows = drawn(&mut s);
        let said = format!(" moved notes.lidl to {}", Start::shown(&dir.join(".trash")));
        assert!(rows.iter().any(|r| r.trim_end() == said), "{}", rows.join("\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_notebook_that_cannot_be_deleted_says_so() {
        let (dir, notes, mut s) = scratch("fails");
        s.discard = |_, _| Err(std::io::Error::other("no room"));
        s.key(key(KeyCode::Delete));
        s.key(key(KeyCode::Char('y')));
        assert!(notes.is_file());
        assert!(drawn(&mut s).iter().any(|r| r.trim_end() == " could not delete notes.lidl: no room"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_a_notebook_can_be_deleted() {
        let (dir, notes, mut s) = scratch("only");
        for i in 0..s.items().len() {
            s.choose(i);
            if matches!(s.items()[s.selected], Item::Open(_)) {
                continue;
            }
            s.key(key(KeyCode::Delete));
            assert!(!asked(&mut s), "{:?} is not asked about", s.items()[s.selected]);
            s.key(key(KeyCode::Char('y')));
            s.key(key(KeyCode::Backspace));
        }
        assert_eq!(s.items().len(), 5, "nothing went");
        assert!(notes.is_file());
        let mut c = Start::contents(Vec::new());
        c.folder = Some(dir.clone());
        for _ in 0..c.items().len() {
            c.key(key(KeyCode::Delete));
            assert!(!asked(&mut c), "a lesson is not asked about");
            c.key(key(KeyCode::Char('y')));
            c.key(key(KeyCode::Backspace));
            c.key(key(KeyCode::Down));
        }
        assert_eq!(c.items().len(), crate::notebook::learn::course().lessons.len() + 1);
        assert!(!dir.join(".trash").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_a_literate_notebook_is_asked_about() {
        let dir = std::env::temp_dir().join(format!("idyll-start-literate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        let other = dir.join("notes.txt");
        std::fs::write(&other, "notes").expect("written");
        // a recent list edited by hand may name any file
        let mut s = Start::new(None, vec![other.clone()]).plain();
        s.key(key(KeyCode::Tab));
        assert_eq!(s.items()[s.selected], Item::Open(other.clone()));
        assert!(!drawn(&mut s).iter().any(|r| r.contains("delete")), "no ⌫ delete in the hint");
        s.key(key(KeyCode::Delete));
        assert!(!asked(&mut s));
        assert!(drawn(&mut s).iter().any(|r| r.contains("only a notebook file can be deleted")));
        s.key(key(KeyCode::Char('y')));
        assert!(other.is_file());
        assert!(!dir.join(".trash").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_course_is_called_learn_dependent_types() {
        let row = |s: &mut Start| drawn(s).into_iter().find(|r| r.contains("Learn Dependent Types")).expect("the course, by its name");
        let start = row(&mut Start::new(None, Vec::new()).plain());
        assert!(start.contains("  Learn Dependent Types  "), "{start}");
        // and over its contents
        assert!(row(&mut Start::contents(Vec::new()).plain()).starts_with(" Idyll · Learn Dependent Types"));
        // the command is what it was
        let mut s = Start::new(None, Vec::new());
        for c in ":learn".chars() {
            s.key(key(KeyCode::Char(c)));
        }
        assert_eq!(s.key(key(KeyCode::Enter)).chosen, Some(Item::Learn));
    }

    #[test]
    fn colon_tour_goes_to_the_tour() {
        let mut s = Start::new(None, Vec::new());
        for c in ":tour".chars() {
            s.key(key(KeyCode::Char(c)));
        }
        assert_eq!(s.key(key(KeyCode::Enter)).chosen, Some(Item::Tour));
    }
}
