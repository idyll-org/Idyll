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
        let mut step = StartStep::default();
        self.message.clear();
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let empty = self.prompt.text().is_empty();
        let n = self.items.len();
        match key.code {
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
                Span::styled(if self.contents { "· learn: dependent types, a lesson at a time" } else { "· notebooks" }, self.dim()),
            ])),
            header,
        );
        self.draw_list(frame, list);
        frame.render_widget(Paragraph::new(below), answer);
        self.prompt.draw(frame, prompt, true, "", self.style(Style::new().fg(Color::Cyan).bold()), self.dim());
        let hint = if self.message.is_empty() {
            if self.contents {
                "↑↓ choose · Enter open the lesson · Esc back · Ctrl-c leave".to_string()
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
                    "Learn".to_string(),
                    format!("dependent types, {} lessons, each a notebook", course.lessons.len()),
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

    #[test]
    fn colon_tour_goes_to_the_tour() {
        let mut s = Start::new(None, Vec::new());
        for c in ":tour".chars() {
            s.key(key(KeyCode::Char(c)));
        }
        assert_eq!(s.key(key(KeyCode::Enter)).chosen, Some(Item::Tour));
    }
}
