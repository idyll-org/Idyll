//! The line at the bottom of the notebook and of the start screen: the
//! REPL's prompt, one line at a time, with the entries typed before it.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

#[derive(Default)]
pub struct Prompt {
    text: String,
    /// where in the text, in characters
    cursor: usize,
    history: Vec<String>,
    /// which entry of the history is on the prompt, while going through it
    recalled: Option<usize>,
}

/// What a key at the prompt came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Said {
    Nothing,
    /// an entry, entered
    Entry(String),
    /// the prompt is left
    Leave,
}

impl Prompt {
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Where the cursor is in the text, in characters.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn set(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.cursor = self.text.chars().count();
    }

    /// Put `text` in at the cursor, the cursor after it: a name chosen in
    /// the finder.
    pub fn insert(&mut self, text: &str) {
        let at = self.byte(self.cursor);
        self.text.insert_str(at, text);
        self.cursor += text.chars().count();
    }

    /// The byte the `n`th character starts at.
    fn byte(&self, n: usize) -> usize {
        self.text.char_indices().nth(n).map_or(self.text.len(), |(i, _)| i)
    }

    pub fn key(&mut self, key: KeyEvent) -> Said {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let chars = self.text.chars().count();
        match key.code {
            KeyCode::Esc => return Said::Leave,
            KeyCode::Char('c') if ctrl => {
                if self.text.is_empty() {
                    return Said::Leave;
                }
                self.set(String::new());
            }
            KeyCode::Char('a') if ctrl => self.cursor = 0,
            KeyCode::Char('e') if ctrl => self.cursor = chars,
            KeyCode::Char('u') if ctrl => self.set(String::new()),
            KeyCode::Enter => {
                let entry = std::mem::take(&mut self.text).trim().to_string();
                self.cursor = 0;
                self.recalled = None;
                if entry.is_empty() {
                    return Said::Nothing;
                }
                if self.history.last() != Some(&entry) {
                    self.history.push(entry.clone());
                }
                return Said::Entry(entry);
            }
            KeyCode::Up if !self.history.is_empty() => {
                let at = self.recalled.map_or(self.history.len() - 1, |i| i.saturating_sub(1));
                self.recalled = Some(at);
                self.set(self.history[at].clone());
            }
            KeyCode::Down => match self.recalled {
                Some(i) if i + 1 < self.history.len() => {
                    self.recalled = Some(i + 1);
                    self.set(self.history[i + 1].clone());
                }
                _ => {
                    self.recalled = None;
                    self.set(String::new());
                }
            },
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(chars),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = chars,
            KeyCode::Backspace if self.cursor > 0 => {
                let at = self.byte(self.cursor - 1);
                self.text.remove(at);
                self.cursor -= 1;
            }
            KeyCode::Delete if self.cursor < chars => {
                let at = self.byte(self.cursor);
                self.text.remove(at);
            }
            KeyCode::Char(c) if !ctrl => {
                let at = self.byte(self.cursor);
                self.text.insert(at, c);
                self.cursor += 1;
            }
            _ => {}
        }
        Said::Nothing
    }

    /// The prompt in `area`: what is typed, with the cursor where it is
    /// when the prompt has the keys, and `placeholder` when it is empty
    /// and does not.
    pub fn draw(&self, frame: &mut Frame, area: Rect, on: bool, placeholder: &str, mark: Style, dim: Style) {
        let text = if self.text.is_empty() && !on { Span::styled(placeholder.to_string(), dim) } else { Span::raw(self.text.clone()) };
        frame.render_widget(Paragraph::new(Line::from(vec![Span::styled("> ", mark), text])), area);
        if on {
            frame.set_cursor_position((area.x + 2 + self.cursor as u16, area.y));
        }
    }
}
