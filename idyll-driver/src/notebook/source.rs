//! **A source buffer**: a file of Idyll code opened beside the notebooks to
//! be read, as go to definition opens one (`g d` in a cell, `Ctrl-g` in the
//! finder). Std's modules, the prelude and a package's own modules are
//! opened this way, read-only: the cursor moves with the editor's keys
//! (Helix's, as in a cell), `g d` goes on to the definition of the name at
//! it and `K` says what that name is, but nothing is typed or deleted.
//!
//! Like the notebook's [`super::view::View`] it takes keys and draws into a
//! frame and knows nothing of a terminal.

use super::editor::{CellEditor, Edit, Keys, Mode};
use super::paint;
use super::worker::Token;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;
use std::path::{Path, PathBuf};

/// What a key did in a source buffer, for the view to act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKey {
    /// the cursor moved, or nothing happened
    Moved,
    /// `K`: what the name at this byte is
    Hover(usize),
    /// `g d`: go to the definition of the name at this byte
    Definition(usize),
    /// `g n`, `g p`: the next or the last buffer open
    NextBuffer,
    PreviousBuffer,
    /// a key that would change the text, which is not changed here
    ReadOnly,
}

pub struct Source {
    pub path: PathBuf,
    pub text: String,
    /// the cursor, on an editor that is never let change the text
    editor: CellEditor,
    /// each token's place in the text and its type, for colouring
    tokens: Vec<Token>,
    /// where each line starts, as a byte
    starts: Vec<usize>,
    /// the first line on the screen, and the first column
    scroll: usize,
    hscroll: usize,
    /// how many rows the last frame had
    height: usize,
    /// whether the cursor's line is to be brought to the middle of the
    /// screen at the next frame (a line gone to)
    centre: bool,
    /// the line gone to, marked in the margin (zero-based)
    mark: Option<usize>,
    plain: bool,
}

impl Source {
    /// `text`, the file at `path`, the cursor at the start of `line`
    /// (one-based, or the first line without one), which is marked.
    pub fn new(path: &Path, text: String, line: Option<usize>) -> Source {
        let tokens = crate::lsp::colours::classified(&text, &Default::default(), &|_| None).into_iter().map(|(span, ty, _)| (span, ty)).collect();
        let starts = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect();
        let mut source = Source {
            path: path.to_path_buf(),
            editor: CellEditor::new(0, &text, Mode::Normal),
            text,
            tokens,
            starts,
            scroll: 0,
            hscroll: 0,
            height: 20,
            centre: false,
            mark: None,
            plain: std::env::var_os("NO_COLOR").is_some(),
        };
        if let Some(line) = line {
            source.go_to_line(line);
        }
        source
    }

    /// Without colour, whatever the environment says.
    pub fn plain(mut self) -> Self {
        self.plain = true;
        self
    }

    /// The file's text read again from disk, if it changed, the cursor
    /// kept on its line: whether it changed.
    pub fn reload(&mut self) -> bool {
        match std::fs::read_to_string(&self.path) {
            Ok(text) if text != self.text => {
                let (line, col) = self.editor.position();
                let mark = self.mark;
                *self = Source::new(&self.path, text, None).plain_if(self.plain);
                self.editor.put_line_col(line, col);
                self.mark = mark;
                true
            }
            _ => false,
        }
    }

    fn plain_if(mut self, plain: bool) -> Self {
        self.plain = plain;
        self
    }

    /// The cursor on the first non-blank character of `line` (one-based),
    /// the line marked and brought to the middle of the screen.
    pub fn go_to_line(&mut self, line: usize) {
        let i = line.saturating_sub(1).min(self.starts.len().saturating_sub(1));
        let text = self.line_text(i);
        let indent = text.chars().take_while(|c| c.is_whitespace()).count();
        self.editor.put_line_col(i, indent);
        self.mark = Some(i);
        self.centre = true;
    }

    /// The cursor on byte `at`, its line marked, as [`Source::go_to_line`].
    pub fn go_to_byte(&mut self, at: usize) {
        let at = at.min(self.text.len());
        let line = self.starts.partition_point(|&s| s <= at).saturating_sub(1);
        let col = self.text[self.starts[line]..at].chars().count();
        self.editor.put_line_col(line, col);
        self.mark = Some(line);
        self.centre = true;
    }

    /// The cursor's line and column, both one-based.
    pub fn position(&self) -> (usize, usize) {
        let (line, col) = self.editor.position();
        (line + 1, col + 1)
    }

    /// The cursor, as a byte of the text.
    pub fn cursor_byte(&self) -> usize {
        let (line, col) = self.editor.position();
        let start = self.starts.get(line).copied().unwrap_or(0);
        let rest = &self.text[start..];
        start + rest.char_indices().nth(col).map_or(rest.len(), |(b, _)| b)
    }

    /// The cursor's mode: normal, or select after `v`.
    pub fn mode(&self) -> Mode {
        self.editor.mode
    }

    /// What `y` copied here, to go on to a notebook's `p`.
    pub fn take_register(&mut self) -> String {
        self.editor.take_register()
    }

    pub fn set_register(&mut self, register: String) {
        self.editor.set_register(register);
    }

    fn line_text(&self, i: usize) -> &str {
        let start = self.starts.get(i).copied().unwrap_or(self.text.len());
        let end = self.starts.get(i + 1).map_or(self.text.len(), |&e| e - 1);
        self.text[start..end.max(start)].trim_end_matches('\r')
    }

    /// Scroll by `by` rows, the cursor going with the screen.
    pub fn scroll_by(&mut self, by: isize) {
        let last = self.starts.len().saturating_sub(1);
        let (line, col) = self.editor.position();
        let to = (line as isize + by).clamp(0, last as isize) as usize;
        self.scroll = (self.scroll as isize + by).clamp(0, last as isize) as usize;
        self.editor.put_line_col(to, col);
    }

    /// Take `keys` as the cursor's keys: vim's or Helix's.
    pub fn set_keys(&mut self, keys: Keys) {
        self.editor.set_keys(keys);
    }

    /// The source with `keys` as the cursor's keys.
    pub fn with_keys(mut self, keys: Keys) -> Self {
        self.set_keys(keys);
        self
    }

    /// A key: moves go to the editor, and what would change the text is
    /// refused, the text kept as it was.
    pub fn key(&mut self, key: KeyEvent) -> SourceKey {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let waiting = self.editor.waiting();
        // what types or deletes, in normal and select mode alike
        if !waiting && !ctrl && matches!(key.code, KeyCode::Char('i' | 'a' | 'I' | 'A' | 'o' | 'O' | 'c' | 'd' | 'p' | 'P' | 'u' | 'U' | 'r' | 'R' | '>' | '<' | '~')) {
            return SourceKey::ReadOnly;
        }
        if matches!(key.code, KeyCode::Backspace | KeyCode::Delete | KeyCode::Enter | KeyCode::Insert) {
            return SourceKey::ReadOnly;
        }
        let edit = self.editor.key(key);
        if self.editor.mode == Mode::Insert || edit == Edit::Changed {
            // (never: but were it so, the text is put back as it was)
            let (line, col) = self.editor.position();
            let register = self.editor.take_register();
            self.editor = CellEditor::new(0, &self.text, Mode::Normal).with_keys(self.editor.keymap()).with_register(register);
            self.editor.put_line_col(line, col);
            return SourceKey::ReadOnly;
        }
        match edit {
            Edit::Hover => SourceKey::Hover(self.cursor_byte()),
            Edit::Definition => SourceKey::Definition(self.cursor_byte()),
            Edit::NextBuffer => SourceKey::NextBuffer,
            Edit::PreviousBuffer => SourceKey::PreviousBuffer,
            _ => SourceKey::Moved,
        }
    }

    fn style(&self, s: Style) -> Style {
        if self.plain { Style::default() } else { s }
    }

    /// The text in `area`, a line number beside each line and the line
    /// gone to marked: where the cursor is on the screen, if it is on it.
    pub fn draw(&mut self, frame: &mut Frame, area: Rect, focused: bool) -> Option<(u16, u16)> {
        self.height = area.height.max(1) as usize;
        let lines = self.starts.len();
        let gutter = lines.to_string().len() + 2;
        let width = (area.width as usize).saturating_sub(gutter).max(1);
        let (line, col) = self.editor.position();
        if std::mem::take(&mut self.centre) {
            self.scroll = line.saturating_sub(self.height / 3);
        }
        if line < self.scroll {
            self.scroll = line;
        } else if line >= self.scroll + self.height {
            self.scroll = line + 1 - self.height;
        }
        // the cursor's column on the screen, as the characters before it
        // are wide
        let col_w: usize = self.line_text(line).chars().take(col).map(|c| width_of(c)).sum();
        if col_w < self.hscroll {
            self.hscroll = col_w;
        } else if col_w >= self.hscroll + width {
            self.hscroll = col_w + 1 - width;
        }
        let selection = self.editor.selection();
        let dim = self.style(Style::new().fg(Color::DarkGray));
        let accent = self.style(Style::new().fg(Color::Cyan));
        let mut out = Vec::new();
        for i in self.scroll..(self.scroll + self.height).min(lines) {
            let start = self.starts[i];
            let text = self.line_text(i);
            let end = start + text.len();
            let mark = if self.mark == Some(i) { Span::styled("▎", accent) } else { Span::raw(" ") };
            let number = Span::styled(format!("{:>w$} ", i + 1, w = gutter - 2), if i == line { self.style(Style::new().fg(Color::Gray)) } else { dim });
            let tokens: Vec<Token> = self
                .tokens
                .iter()
                .filter(|((s, e), _)| *s < end && *e > start)
                .map(|&((s, e), ty)| ((s.max(start) - start, e.min(end) - start), ty))
                .collect();
            let spans = if self.plain { vec![Span::raw(text.to_string())] } else { paint::coloured(text, &tokens) };
            let mut spans = cut(spans, self.hscroll, width);
            // what `v` selected, reversed
            if let Some((lo, hi)) = selection {
                let line_lo = self.text[..start].chars().count();
                let n = text.chars().count();
                let (a, b) = (lo.max(line_lo), hi.min(line_lo + n));
                if a < b {
                    spans = reversed(spans, (a - line_lo).saturating_sub(self.hscroll), (b - line_lo).saturating_sub(self.hscroll));
                }
            }
            let mut row = vec![mark, number];
            row.extend(spans);
            out.push(Line::from(row));
        }
        frame.render_widget(Paragraph::new(out), area);
        let y = line.checked_sub(self.scroll)?;
        (focused && y < self.height).then(|| (area.x + (gutter + col_w - self.hscroll) as u16, area.y + y as u16))
    }
}

/// How many columns `c` takes on the screen.
fn width_of(c: char) -> usize {
    let mut b = [0; 4];
    Span::raw(&*c.encode_utf8(&mut b)).width()
}

/// `spans` from column `from`, at most `width` columns of them.
fn cut(spans: Vec<Span<'static>>, from: usize, width: usize) -> Vec<Span<'static>> {
    let mut out = Vec::new();
    let mut at = 0;
    for s in spans {
        let mut kept = String::new();
        for c in s.content.chars() {
            let w = width_of(c);
            if at >= from && at + w <= from + width {
                kept.push(c);
            }
            at += w;
        }
        if !kept.is_empty() {
            out.push(Span::styled(kept, s.style));
        }
    }
    out
}

/// `spans` with the characters from `a` to `b` (`b` left out) reversed.
fn reversed(spans: Vec<Span<'static>>, a: usize, b: usize) -> Vec<Span<'static>> {
    let mut out = Vec::new();
    let mut at = 0;
    for s in spans {
        let mut run = String::new();
        let mut run_in = None;
        for c in s.content.chars() {
            let inside = at >= a && at < b;
            if run_in.is_some_and(|r| r != inside) {
                let style = if run_in == Some(true) { s.style.add_modifier(Modifier::REVERSED) } else { s.style };
                out.push(Span::styled(std::mem::take(&mut run), style));
            }
            run_in = Some(inside);
            run.push(c);
            at += 1;
        }
        if !run.is_empty() {
            let style = if run_in == Some(true) { s.style.add_modifier(Modifier::REVERSED) } else { s.style };
            out.push(Span::styled(run, style));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn text() -> String {
        (1..=60).map(|i| if i == 30 { "  length : List a -> Int\n".to_string() } else { format!("-- line {i}\n") }).collect()
    }

    fn key(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    fn drawn(s: &mut Source, w: u16, h: u16) -> (Vec<String>, Option<(u16, u16)>) {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).expect("a terminal");
        let mut at = None;
        terminal.draw(|f| at = s.draw(f, f.area(), true)).expect("drawn");
        let buf = terminal.backend().buffer().clone();
        ((0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect()).collect(), at)
    }

    #[test]
    fn a_source_opens_on_the_line_gone_to_marked_with_its_number() {
        let mut s = Source::new(Path::new("List.idl"), text(), Some(30)).plain();
        assert_eq!(s.position(), (30, 3), "on the line's first word");
        let (rows, at) = drawn(&mut s, 50, 10);
        let row = rows.iter().position(|r| r.contains("length : List a -> Int")).expect("the line is on the screen");
        assert!(rows[row].starts_with("▎30 "), "{rows:?}");
        assert!(rows.iter().filter(|r| r.contains('▎')).count() == 1, "only the line gone to is marked");
        assert_eq!(at, Some((6, row as u16)), "the cursor on `length`");
    }

    #[test]
    fn nothing_typed_or_deleted_changes_the_text() {
        let mut s = Source::new(Path::new("List.idl"), text(), Some(30)).plain().with_keys(Keys::Helix);
        for c in ['i', 'a', 'o', 'd', 'c', 'p', 'u'] {
            assert_eq!(s.key(key(c)), SourceKey::ReadOnly, "{c}");
        }
        // a selection, then d: still read-only
        s.key(key('x'));
        assert_eq!(s.key(key('d')), SourceKey::ReadOnly);
        assert_eq!(s.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)), SourceKey::ReadOnly);
        assert_eq!(s.text, text());
        assert_eq!(s.editor.body(), text());
        // y copies, for a notebook's p
        s.key(key('y'));
        assert!(s.take_register().contains("length"));
    }

    #[test]
    fn moves_are_the_editors_and_g_d_and_k_ask_about_the_cursors_byte() {
        let mut s = Source::new(Path::new("List.idl"), text(), Some(30)).plain().with_keys(Keys::Helix);
        s.key(key('w'));
        s.key(key('w'));
        let (line, col) = s.position();
        assert_eq!(line, 30);
        assert!(col > 3, "w moved on: {col}");
        s.key(key('j'));
        assert_eq!(s.position().0, 31);
        s.key(key('k'));
        let at = s.cursor_byte();
        assert_eq!(s.key(key('g')), SourceKey::Moved);
        assert_eq!(s.key(key('d')), SourceKey::Definition(at), "g d is a move, not a delete");
        assert_eq!(s.key(key('K')), SourceKey::Hover(at));
        s.key(key('g'));
        assert_eq!(s.key(key('n')), SourceKey::NextBuffer);
        s.key(key('g'));
        assert_eq!(s.key(key('e')), SourceKey::Moved);
        assert_eq!(s.position().0, 60, "g e goes to the last line");
    }

    #[test]
    fn with_vims_keys_moves_are_vims_and_changes_are_refused() {
        let mut s = Source::new(Path::new("List.idl"), text(), Some(30)).plain().with_keys(Keys::Vim);
        s.key(key('G'));
        assert_eq!(s.position().0, 60, "G goes to the last line");
        s.key(key('g'));
        s.key(key('g'));
        assert_eq!(s.position().0, 1, "g g to the first (lines count from 1 here)");
        // (on a line with text on it, for each of these to have something to
        // change)
        s.key(key('3'));
        s.key(key('0'));
        s.key(key('G'));
        s.key(key('w'));
        for c in ['D', 'x', 'X', 's', 'J'] {
            assert_eq!(s.key(key(c)), SourceKey::ReadOnly, "{c}");
        }
        assert_eq!(s.text, text());
        assert_eq!(s.editor.body(), text());
    }

    #[test]
    fn a_byte_gone_to_puts_the_cursor_on_it_and_marks_its_line() {
        let t = text();
        let at = t.find("List a").expect("there");
        let mut s = Source::new(Path::new("List.idl"), t, None).plain();
        assert_eq!(s.position(), (1, 1));
        s.go_to_byte(at);
        assert_eq!(s.cursor_byte(), at);
        assert_eq!(s.mark, Some(29));
    }
}
