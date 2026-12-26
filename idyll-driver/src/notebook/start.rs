//! The start screen: what bare `idyll` opens on a terminal. A new
//! notebook, the ones opened lately and the ones in the notebooks folder,
//! the tour and the line REPL, to choose from; and the prompt, ready
//! at once, so that typing an expression first works as it always has.

use super::prompt::{Prompt, Said};
use super::worker::{Reply, Request};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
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

pub struct Start {
    /// where new notebooks go
    pub folder: Option<PathBuf>,
    items: Vec<Item>,
    selected: usize,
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
        let mut items = vec![Item::New, Item::Learn];
        let mut seen: Vec<PathBuf> = Vec::new();
        let in_folder = folder.as_deref().map(super::library::in_folder).unwrap_or_default();
        for p in recent.into_iter().chain(in_folder) {
            let key = p.canonicalize().unwrap_or_else(|_| p.clone());
            if !seen.contains(&key) {
                seen.push(key);
                items.push(Item::Open(p));
            }
        }
        items.push(Item::Tour);
        items.push(Item::LineRepl);
        Start {
            folder,
            items,
            selected: 0,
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

    pub fn plain(mut self) -> Self {
        self.plain = true;
        self
    }

    pub fn items(&self) -> &[Item] {
        &self.items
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
        let n = self.items.len();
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
            // with nothing typed, the arrows and Enter are the list's
            KeyCode::Down | KeyCode::Tab if empty => self.selected = (self.selected + 1) % n,
            KeyCode::Up | KeyCode::BackTab if empty => self.selected = (self.selected + n - 1) % n,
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
                self.selected = self.selected.min(self.items.len() - 1);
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

    pub fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        let below: Vec<Line<'static>> = match &self.answer {
            Some((entry, said)) => {
                let mut out = vec![Line::styled(format!("─ > {entry} {}", "─".repeat((area.width as usize).saturating_sub(entry.len() + 5))), self.dim())];
                out.extend(said.trim_end().lines().take(7).map(|l| Line::raw(format!(" {l}"))));
                out
            }
            None => Vec::new(),
        };
        let [header, list, answer, prompt, hints] = Layout::vertical([
            Constraint::Length(2),
            Constraint::Min(4),
            Constraint::Length(below.len() as u16),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(area);
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(" Idyll ", self.style(Style::new().bold().fg(Color::Cyan))),
                Span::styled(if self.contents { format!("· {}, a lesson at a time", super::learn::NAME) } else { "· notebooks".to_string() }, self.dim()),
            ])),
            header,
        );
        self.draw_list(frame, list);
        frame.render_widget(Paragraph::new(below), answer);
        self.prompt.draw(frame, prompt, true, "", self.style(Style::new().fg(Color::Cyan).bold()), self.dim());
        let hint = if let Some(path) = &self.deleting {
            format!("Delete {}? y/n", Self::file_name(path))
        } else if self.message.is_empty() {
            if self.contents {
                "↑↓ choose · Enter open the lesson · Esc back · Ctrl-c leave".to_string()
            } else if matches!(&self.items[self.selected], Item::Open(path) if Self::deletable(path)) {
                "↑↓ choose · Enter open · ⌫ delete · or type an entry at the prompt · Ctrl-c leave".to_string()
            } else {
                "↑↓ choose · Enter open · or type an entry at the prompt · :tour the tour · Ctrl-c leave".to_string()
            }
        } else {
            self.message.clone()
        };
        frame.render_widget(Paragraph::new(Line::styled(format!(" {hint}"), self.dim())), hints);
    }

    fn draw_list(&self, frame: &mut Frame, area: Rect) {
        let title = if self.contents { " Lessons " } else { " Notebooks " };
        let block = Block::bordered().border_type(BorderType::Rounded).border_style(self.dim()).title(Line::styled(title, self.style(Style::new().bold())));
        let course = super::learn::course();
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let rows = inner.height as usize;
        let first = self.selected.saturating_sub(rows.saturating_sub(1));
        let mut lines = Vec::new();
        for (i, item) in self.items.iter().enumerate().skip(first).take(rows) {
            let chosen = i == self.selected;
            let mark = if chosen { Span::styled("› ", self.style(Style::new().fg(Color::Cyan).bold())) } else { Span::raw("  ") };
            let name_style = if chosen { self.style(Style::new().bold()) } else { Style::default() };
            let (name, about) = match item {
                Item::New => (
                    "New notebook".to_string(),
                    self.folder.as_deref().map_or_else(String::new, |f| format!("in {}", Self::shown(f))),
                ),
                Item::Open(p) => (
                    p.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned()),
                    p.parent().map_or_else(String::new, Self::shown),
                ),
                Item::Learn => (
                    super::learn::NAME.to_string(),
                    format!("{} lessons, each a notebook", course.lessons.len()),
                ),
                Item::Lesson(n) => {
                    let l = &course.lessons[*n];
                    let done = if self.done.contains(&l.id) { "done ✓ · " } else { "" };
                    (format!("{:>2}. {}", n + 1, l.title), format!("{done}{}", course.parts.get(l.part).map_or("", String::as_str)))
                }
                Item::Back => ("Back".to_string(), "to the start screen".to_string()),
                Item::Tour => ("The tour".to_string(), "Idyll a step at a time, in notebooks: read it, run it, try it".to_string()),
                Item::LineRepl => ("The line REPL".to_string(), "the prompt alone, as `idyll --plain` opens it".to_string()),
            };
            let width = if self.contents { 44 } else { 28 };
            lines.push(Line::from(vec![mark, Span::styled(format!("{name:<width$}"), name_style), Span::styled(about, self.dim())]));
        }
        frame.render_widget(Paragraph::new(lines), Rect { x: inner.x + 1, width: inner.width.saturating_sub(1), ..inner });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn the_list_is_new_then_recent_then_the_line_repl_and_typing_goes_to_the_prompt() {
        let mut s = Start::new(None, vec![PathBuf::from("/nowhere/Collatz.lidl")]).plain();
        assert_eq!(s.items(), [Item::New, Item::Learn, Item::Open(PathBuf::from("/nowhere/Collatz.lidl")), Item::Tour, Item::LineRepl]);
        s.key(key(KeyCode::Down));
        s.key(key(KeyCode::Down));
        assert_eq!(s.key(key(KeyCode::Enter)).chosen, Some(Item::Open(PathBuf::from("/nowhere/Collatz.lidl"))));
        for c in "1 + 1".chars() {
            s.key(key(KeyCode::Char(c)));
        }
        let step = s.key(key(KeyCode::Enter));
        assert!(step.chosen.is_none());
        assert!(matches!(step.requests.as_slice(), [Request::Prompt { entry }] if entry == "1 + 1"));
        s.reply(Reply::Answered { entry: "1 + 1".into(), said: "2 : Int".into(), declares: false });
        let mut t = Terminal::new(TestBackend::new(70, 16)).expect("a test terminal");
        t.draw(|f| s.draw(f)).expect("drawn");
        let buf = t.backend().buffer().clone();
        let rows: Vec<String> = (0..16).map(|y| (0..70).map(|x| buf.cell((x, y)).map_or(" ", |c| c.symbol())).collect()).collect();
        assert!(rows.iter().any(|r| r.contains("New notebook")), "{}", rows.join("\n"));
        assert!(rows.iter().any(|r| r.contains("Collatz") && r.contains("/nowhere")));
        assert!(rows.iter().any(|r| r.starts_with(" 2 : Int")));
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
        let mut t = Terminal::new(TestBackend::new(90, 16)).expect("a test terminal");
        t.draw(|f| s.draw(f)).expect("drawn");
        let buf = t.backend().buffer().clone();
        (0..16).map(|y| (0..90).map(|x| buf.cell((x, y)).map_or(" ", |c| c.symbol())).collect()).collect()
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
        s.key(key(KeyCode::Down));
        s.key(key(KeyCode::Down));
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
        assert_eq!(s.items()[s.selected], Item::Tour, "the next item is chosen");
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
        for _ in 0..s.items().len() {
            s.key(key(KeyCode::Down));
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
        s.key(key(KeyCode::Down));
        s.key(key(KeyCode::Down));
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
        let lessons = crate::notebook::learn::course().lessons.len();
        let start = row(&mut Start::new(None, Vec::new()).plain());
        assert!(start.contains(&format!("Learn Dependent Types       {lessons} lessons, each a notebook")), "{start}");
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
