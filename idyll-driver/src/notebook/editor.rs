//! The cell editor: a cell's text on a rope, edited in place, as the
//! design's built-in modal editor, with vim's keys (the default, in
//! [`vim`]) or Helix's (`keys = "helix"` in `config.toml`), which this
//! module has. It is small on purpose: `Space c o` hands a cell to
//! `$EDITOR` for anything heavier.
//!
//! Helix's keys:
//!
//! Two modes, as Helix has them. In **normal** mode keys move and act:
//! `h` `j` `k` `l` (and the arrows), `w` `b` `e` by words, `gh` `gl` to
//! the line's ends, `gg` `ge` to the cell's, `gn` `gp` to the next or the last
//! notebook open, `gd` to the definition of the name at the cursor and `K` says what it is (the view asks the language
//! server); `x` selects the line (again,
//! the next too), `d` deletes what is selected, or the character under the
//! cursor, `c` does that and inserts, `y` copies and `p` `P` paste after
//! or before, `u` `U` undo and redo; `i` `a` `I` `A` `o` `O` insert, and
//! `Esc` leaves the cell. `v` is Helix's select mode: from there each move
//! (`h` `j` `k` `l`, `w` `b` `e`, `gh` `gl` `gg` `ge`) takes the selection
//! along, `y` `d` `c` act on it and go back to normal mode, and `v` or
//! `Esc` go back too (`Esc` dropping the selection).
//! In **insert** mode keys type, `Enter` starts a line indented as the one before it, `Tab` after a name, a `.` or a
//! `|>` (and `Ctrl-n` `Ctrl-p` anywhere) asks for completion and is two spaces elsewhere, and `Esc` goes
//! back to normal mode. `j` or `k` (or `Down` or `Up`, in either mode)
//! past the last or first line moves nothing and says so, for the view to
//! go on into the piece below or above.
//!
//! Positions are in characters, as the rope's are.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ropey::Rope;

mod vim;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Insert,
    /// `v`: Helix's select mode, where a move takes the selection with it
    Select,
}

/// Whose keys the editor has: `keys = "vim"` (the default) or
/// `keys = "helix"` in `config.toml`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Keys {
    #[default]
    Vim,
    Helix,
}

impl Keys {
    /// The keys `keys = "..."` in the user's `config.toml` names: vim's,
    /// unless it says `"helix"`.
    pub fn from_config() -> Keys {
        Keys::named(crate::user_dirs::config_setting("keys").as_deref())
    }

    /// The keys a setting names: `"helix"` is Helix's, anything else
    /// vim's.
    pub fn named(setting: Option<&str>) -> Keys {
        match setting.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
            Some("helix") | Some("hx") => Keys::Helix,
            _ => Keys::Vim,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Keys::Vim => "vim",
            Keys::Helix => "helix",
        }
    }
}

/// What a key did to the cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    /// nothing to the text
    Moved,
    /// the text changed
    Changed,
    /// `Esc` with nothing selected, or `Ctrl-c`: the cell would be left
    /// (the notebook's cursor stays in it)
    Leave,
    /// `K`: what the name at the cursor is (hover)
    Hover,
    /// `g d`: go to the definition of the name at the cursor
    Definition,
    /// `Tab` after a name, a `.` or a `|>`, or `Ctrl-n` `Ctrl-p`, in insert
    /// mode: what may be written here is asked for; nothing changed
    Complete,
    /// `g n`, `g p`: the next or the last notebook open (buffer)
    NextBuffer,
    PreviousBuffer,
    /// `k` or `Up` on the first line: the cursor would go above the text,
    /// at `column`, the column `j` and `k` keep to; it has not moved
    Above { column: usize },
    /// `j` or `Down` on the last line: the cursor would go below the text,
    /// at `column`; it has not moved
    Below { column: usize },
}

pub struct CellEditor {
    /// the cell edited, by its index in the notebook
    pub cell: usize,
    text: Rope,
    cursor: usize,
    /// where the selection started, if there is one: it is from here to
    /// the cursor, both ends included, as Helix's is
    anchor: Option<usize>,
    pub mode: Mode,
    /// `g` (or, with vim's keys, `r`), waiting for the key after it
    pending: Option<char>,
    /// whose keys: vim's or Helix's
    keys: Keys,
    /// what vim's keys are in the middle of
    vim: vim::State,
    /// the column `j` and `k` keep to across shorter lines
    column: Option<usize>,
    undo: Vec<(String, usize)>,
    redo: Vec<(String, usize)>,
    /// what `y` and `d` copied, and `p` pastes
    register: String,
    /// whether the text is prose, not code: `Enter` then keeps the line's
    /// indent and adds none after a keyword
    prose: bool,
}

impl CellEditor {
    /// An editor on `text`, a cell's body: its last line break is not part
    /// of what is edited.
    pub fn new(cell: usize, text: &str, mode: Mode) -> CellEditor {
        let text = text.strip_suffix('\n').unwrap_or(text);
        CellEditor {
            cell,
            text: Rope::from_str(text),
            cursor: 0,
            anchor: None,
            mode,
            pending: None,
            keys: Keys::default(),
            vim: vim::State::default(),
            column: None,
            undo: Vec::new(),
            redo: Vec::new(),
            register: String::new(),
            prose: false,
        }
    }

    /// The editor on prose, not code: `Enter` keeps the line's indent and
    /// adds none.
    pub fn prose(mut self) -> Self {
        self.prose = true;
        self
    }

    /// The editor with `register` as what `p` pastes, carried over from
    /// the editor before it.
    pub fn with_register(mut self, register: String) -> Self {
        self.register = register;
        self
    }

    /// Take `register` as what `p` pastes, in place of what it was.
    pub fn set_register(&mut self, register: String) {
        self.register = register;
    }

    /// What `y` and `d` copied, taken out of the editor to hand on to the
    /// next one.
    pub fn take_register(&mut self) -> String {
        std::mem::take(&mut self.register)
    }

    /// Everything selected, as `%` does in Helix.
    pub fn select_all(&mut self) {
        let n = self.text.len_chars();
        if n > 0 {
            self.anchor = Some(0);
            self.cursor = n - 1;
        }
    }

    /// The characters from `lo` to `hi`, `hi` left out, selected.
    pub fn select(&mut self, lo: usize, hi: usize) {
        let n = self.text.len_chars();
        if lo < hi && hi <= n {
            self.anchor = Some(lo);
            self.cursor = hi - 1;
        }
    }

    /// The cursor at the end of the text.
    pub fn at_end(mut self) -> Self {
        self.cursor = self.text.len_chars();
        self
    }

    /// The cell's body as it is now: the text, and a line break after it
    /// if there is any.
    pub fn body(&self) -> String {
        let s = self.text.to_string();
        if s.is_empty() { s } else { format!("{s}\n") }
    }

    /// The cursor's line and column.
    pub fn position(&self) -> (usize, usize) {
        let line = self.text.char_to_line(self.cursor);
        (line, self.cursor - self.text.line_to_char(line))
    }

    /// The cursor, as a character of the text.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// The cursor put at character `at` (or the end, if the text is
    /// shorter), nothing selected.
    pub fn put_cursor(&mut self, at: usize) {
        self.cursor = at.min(self.text.len_chars());
        self.anchor = None;
        self.column = None;
    }

    /// The cursor put on `line` (or the last, if there are fewer) at
    /// `column` (or the line's end, if it is shorter), nothing selected;
    /// `j` and `k` keep to `column` from here.
    pub fn put_line_col(&mut self, line: usize, column: usize) {
        let line = line.min(self.lines() - 1);
        self.cursor = (self.line_start(line) + column).min(self.line_end(line));
        self.anchor = None;
        self.column = Some(column);
    }

    /// The cursor's line.
    pub fn line(&self) -> usize {
        self.position().0
    }

    /// Whether the last key began a pair (`g` and the key after it) or,
    /// with vim's keys, a command not yet whole (a count, an operator
    /// waiting for its motion), so that the next key is the editor's
    /// whatever it is.
    pub fn waiting(&self) -> bool {
        self.pending.is_some() || self.vim.waiting()
    }

    /// What is selected, as a range of characters, end excluded: with
    /// vim's `V`, the whole lines.
    pub fn selection(&self) -> Option<(usize, usize)> {
        let a = self.anchor?;
        let (lo, hi) = (a.min(self.cursor), a.max(self.cursor));
        if self.vim.lines {
            let last = self.text.char_to_line(hi);
            return Some((self.line_start(self.text.char_to_line(lo)), (self.line_end(last) + 1).min(self.text.len_chars())));
        }
        Some((lo, (hi + 1).min(self.text.len_chars())))
    }

    /// The editor with `keys` as its keys.
    pub fn with_keys(mut self, keys: Keys) -> Self {
        self.set_keys(keys);
        self
    }

    /// Take `keys` as the editor's keys, from the next key on.
    pub fn set_keys(&mut self, keys: Keys) {
        if keys != self.keys {
            self.keys = keys;
            self.vim = vim::State::default();
            self.pending = None;
            // (vim's cursor is on a character, not past a line's last)
            if keys == Keys::Vim && self.mode == Mode::Normal {
                self.clamp();
            }
        }
    }

    /// Whose keys the editor has.
    pub fn keymap(&self) -> Keys {
        self.keys
    }

    /// Whether what is selected is whole lines, as vim's `V` selects.
    pub fn line_visual(&self) -> bool {
        self.vim.lines
    }

    /// A character position's line and column.
    pub fn line_col(&self, at: usize) -> (usize, usize) {
        let line = self.text.char_to_line(at);
        (line, at - self.text.line_to_char(line))
    }

    pub fn key(&mut self, key: KeyEvent) -> Edit {
        if self.keys == Keys::Vim {
            return self.vim_key(key);
        }
        match self.mode {
            Mode::Insert => self.insert_key(key),
            Mode::Normal | Mode::Select => self.normal_key(key),
        }
    }

    /// Put `text` in place of the `chars` characters before the cursor, the
    /// cursor after it: a completion chosen, in place of what was written of
    /// the name.
    pub fn replace_back(&mut self, chars: usize, text: &str) {
        let from = self.cursor.saturating_sub(chars);
        self.text.remove(from..self.cursor);
        self.cursor = from;
        self.insert(text);
    }

    /// Whether what is before the cursor on its line can be completed: it
    /// ends in a name, a `.`, or a `|>` (and spaces after it).
    fn completable(&self) -> bool {
        if self.prose {
            return false;
        }
        let (line, _) = self.position();
        let before: String = self.text.slice(self.line_start(line)..self.cursor).chars().collect();
        // (a name starts with a letter or `_`: after a number there is
        // nothing to complete)
        let word: String = before.chars().rev().take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '\'')).collect();
        match word.chars().next_back() {
            Some(first) => first.is_alphabetic() || first == '_',
            None => before.ends_with('.') || before.trim_end().ends_with("|>"),
        }
    }

    fn snapshot(&mut self) {
        self.undo.push((self.text.to_string(), self.cursor));
        self.redo.clear();
    }

    fn line_start(&self, line: usize) -> usize {
        self.text.line_to_char(line)
    }

    /// Where a line ends: before its line break.
    fn line_end(&self, line: usize) -> usize {
        let start = self.line_start(line);
        let l = self.text.line(line);
        let n = l.len_chars();
        let breaks = if n > 0 && l.char(n - 1) == '\n' { 1 } else { 0 };
        start + n - breaks
    }

    fn lines(&self) -> usize {
        self.text.len_lines()
    }

    fn indent_of(&self, line: usize) -> String {
        self.text.line(line).chars().take_while(|c| *c == ' ').collect()
    }

    fn insert(&mut self, s: &str) {
        self.text.insert(self.cursor, s);
        self.cursor += s.chars().count();
    }

    /// Enter at the cursor: a new line, indented as the one it leaves, and
    /// in code two more after a line that ends with `=` or with the word
    /// `where`, `of` or `let`.
    fn newline(&mut self) {
        let (line, _) = self.position();
        let mut indent = self.indent_of(line);
        let before: String = self.text.slice(self.line_start(line)..self.cursor).chars().collect();
        let t = before.trim_end();
        let ends_with_word = |w: &str| t.strip_suffix(w).is_some_and(|rest| rest.chars().next_back().is_none_or(|c| Self::class(c) != 1));
        if !self.prose && (t.ends_with('=') || ["where", "of", "let"].into_iter().any(ends_with_word)) {
            indent.push_str("  ");
        }
        self.insert(&format!("\n{indent}"));
    }

    fn insert_key(&mut self, key: KeyEvent) -> Edit {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        // Alt and a key is `Esc` and the key, come together (the terminal
        // reads them as one): normal mode, and the key there
        if key.modifiers.contains(KeyModifiers::ALT) && matches!(key.code, KeyCode::Char(_)) {
            self.mode = Mode::Normal;
            return self.normal_key(KeyEvent::new(key.code, key.modifiers - KeyModifiers::ALT));
        }
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                Edit::Moved
            }
            KeyCode::Enter => {
                self.newline();
                Edit::Changed
            }
            KeyCode::Tab if self.completable() => Edit::Complete,
            KeyCode::Tab => {
                self.insert("  ");
                Edit::Changed
            }
            KeyCode::Char('n' | 'p') if ctrl => Edit::Complete,
            KeyCode::Backspace if self.cursor > 0 => {
                self.text.remove(self.cursor - 1..self.cursor);
                self.cursor -= 1;
                Edit::Changed
            }
            KeyCode::Delete if self.cursor < self.text.len_chars() => {
                self.text.remove(self.cursor..self.cursor + 1);
                Edit::Changed
            }
            KeyCode::Char(c) if !ctrl => {
                self.insert(&c.to_string());
                Edit::Changed
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down | KeyCode::Home | KeyCode::End => self.motion(key.code).unwrap_or(Edit::Moved),
            _ => Edit::Moved,
        }
    }

    /// A move of the cursor by an arrow or `h` `j` `k` `l`: `Moved`, or
    /// `Above` or `Below` where `k` or `j` would leave the text, and
    /// nothing if the key is no move.
    fn motion(&mut self, code: KeyCode) -> Option<Edit> {
        let (line, col) = self.position();
        match code {
            KeyCode::Left | KeyCode::Char('h') => {
                self.cursor = self.cursor.saturating_sub(1);
                self.column = None;
            }
            KeyCode::Right | KeyCode::Char('l') => {
                self.cursor = (self.cursor + 1).min(self.text.len_chars());
                self.column = None;
            }
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Up | KeyCode::Char('k') => {
                let down = matches!(code, KeyCode::Down | KeyCode::Char('j'));
                let to = if down { line + 1 } else { line.wrapping_sub(1) };
                let want = self.column.unwrap_or(col);
                if to >= self.lines() {
                    return Some(if down { Edit::Below { column: want } } else { Edit::Above { column: want } });
                }
                self.column = Some(want);
                self.cursor = (self.line_start(to) + want).min(self.line_end(to));
            }
            KeyCode::Home => self.cursor = self.line_start(line),
            KeyCode::End => self.cursor = self.line_end(line),
            _ => return None,
        }
        Some(Edit::Moved)
    }

    fn class(c: char) -> u8 {
        if c.is_whitespace() {
            0
        } else if c.is_alphanumeric() || c == '_' || c == '\'' {
            1
        } else {
            2
        }
    }

    fn char_at(&self, at: usize) -> Option<char> {
        (at < self.text.len_chars()).then(|| self.text.char(at))
    }

    /// The start of the next word after `at`.
    fn next_word(&self, mut at: usize) -> usize {
        let n = self.text.len_chars();
        let Some(c) = self.char_at(at) else { return n };
        let k = Self::class(c);
        while self.char_at(at).is_some_and(|c| Self::class(c) == k && k != 0) {
            at += 1;
        }
        while self.char_at(at).is_some_and(char::is_whitespace) {
            at += 1;
        }
        at.min(n)
    }

    /// The start of the word `at` is in, or of the last one.
    fn last_word(&self, mut at: usize) -> usize {
        while at > 0 && self.char_at(at - 1).is_some_and(char::is_whitespace) {
            at -= 1;
        }
        if at == 0 {
            return 0;
        }
        let k = Self::class(self.text.char(at - 1));
        while at > 0 && Self::class(self.text.char(at - 1)) == k {
            at -= 1;
        }
        at
    }

    /// The end of the word after `from`.
    fn word_end(&self, from: usize) -> usize {
        let n = self.text.len_chars();
        let mut at = (from + 1).min(n);
        while self.char_at(at).is_some_and(char::is_whitespace) {
            at += 1;
        }
        let Some(c) = self.char_at(at) else { return n.saturating_sub(1) };
        let k = Self::class(c);
        while self.char_at(at + 1).is_some_and(|c| Self::class(c) == k) {
            at += 1;
        }
        at
    }

    /// Take what is selected out, or the character under the cursor, into
    /// the register.
    fn delete(&mut self) -> bool {
        let (lo, hi) = self.selection().unwrap_or((self.cursor, (self.cursor + 1).min(self.text.len_chars())));
        self.anchor = None;
        if lo >= hi {
            return false;
        }
        self.snapshot();
        self.register = self.text.slice(lo..hi).to_string();
        self.text.remove(lo..hi);
        self.cursor = lo.min(self.text.len_chars());
        true
    }

    fn normal_key(&mut self, key: KeyEvent) -> Edit {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        // (in select mode the selection starts where the cursor is, and a
        // move takes its other end along)
        if self.mode == Mode::Select && self.anchor.is_none() {
            self.anchor = Some(self.cursor);
        }
        if self.pending.take() == Some('g') {
            let (line, _) = self.position();
            match key.code {
                KeyCode::Char('g') => self.cursor = 0,
                KeyCode::Char('e') => self.cursor = self.line_start(self.lines() - 1),
                KeyCode::Char('h') => self.cursor = self.line_start(line),
                KeyCode::Char('l') => self.cursor = self.line_end(line),
                KeyCode::Char('d') => return Edit::Definition,
                KeyCode::Char('n') => return Edit::NextBuffer,
                KeyCode::Char('p') => return Edit::PreviousBuffer,
                _ => {}
            }
            if self.mode != Mode::Select {
                self.anchor = None;
            }
            return Edit::Moved;
        }
        let (line, _) = self.position();
        let selecting = self.mode == Mode::Select;
        match key.code {
            KeyCode::Esc if selecting => {
                self.mode = Mode::Normal;
                self.anchor = None;
            }
            KeyCode::Char('v') if selecting => self.mode = Mode::Normal,
            KeyCode::Char('v') => {
                self.mode = Mode::Select;
                self.anchor = Some(self.anchor.unwrap_or(self.cursor));
            }
            KeyCode::Esc if self.anchor.is_some() => self.anchor = None,
            KeyCode::Esc => return Edit::Leave,
            KeyCode::Char('c') if ctrl => return Edit::Leave,
            KeyCode::Char('g') => self.pending = Some('g'),
            KeyCode::Char('K') => return Edit::Hover,
            KeyCode::Char('%') => self.select_all(),
            // a word moved over is selected, as Helix has it, so that `d`
            // and `c` act on it
            KeyCode::Char('w') if selecting => self.cursor = self.next_word((self.cursor + 1).min(self.text.len_chars())).saturating_sub(1).max(self.cursor),
            KeyCode::Char('b') if selecting => self.cursor = self.last_word(self.cursor),
            KeyCode::Char('e') if selecting => self.cursor = self.word_end((self.cursor + 1).min(self.text.len_chars().saturating_sub(1))),
            KeyCode::Char('w') => {
                let from = if self.anchor.is_some() { (self.cursor + 1).min(self.text.len_chars()) } else { self.cursor };
                let to = self.next_word(from);
                self.anchor = Some(from);
                self.cursor = to.saturating_sub(1).max(from);
            }
            KeyCode::Char('b') => {
                let start = self.last_word(self.cursor);
                self.anchor = Some(self.word_end(start.saturating_sub(1)).max(start).min(self.cursor.max(start)));
                self.cursor = start;
            }
            KeyCode::Char('e') => {
                let end = self.word_end(self.cursor);
                let from = if self.anchor.is_some() { (self.cursor + 1).min(end) } else { self.cursor };
                self.anchor = Some(from);
                self.cursor = end;
            }
            KeyCode::Char('x') => {
                // the line, or, with it already selected, the next as well
                let whole = self.selection().is_some_and(|(lo, _)| lo == self.line_start(self.line_col(lo).0));
                let start = match (whole, self.anchor) {
                    (true, Some(a)) => a.min(self.cursor),
                    _ => self.line_start(line),
                };
                let last = if whole && self.cursor + 1 < self.text.len_chars() { self.text.char_to_line(self.cursor + 1) } else { line };
                self.anchor = Some(start);
                // through the line break, where there is one
                let end = self.line_end(last);
                self.cursor = if end < self.text.len_chars() { end } else { end.saturating_sub(1).max(start) };
            }
            KeyCode::Char('d') => {
                self.mode = Mode::Normal;
                return if self.delete() { Edit::Changed } else { Edit::Moved };
            }
            KeyCode::Char('c') => {
                let changed = self.delete();
                self.mode = Mode::Insert;
                return if changed { Edit::Changed } else { Edit::Moved };
            }
            KeyCode::Char('y') => {
                let (lo, hi) = self.selection().unwrap_or((self.cursor, (self.cursor + 1).min(self.text.len_chars())));
                self.register = self.text.slice(lo..hi).to_string();
                // (what is selected stays so, as in Helix, until `Esc`)
                self.mode = Mode::Normal;
            }
            KeyCode::Char(p @ ('p' | 'P')) if !self.register.is_empty() => return self.paste(p == 'p'),
            KeyCode::Char('u') => return self.travel(true),
            KeyCode::Char('U') => return self.travel(false),
            KeyCode::Char('i') => self.start_insert(None),
            KeyCode::Char('a') => self.start_insert(Some((self.cursor + 1).min(self.text.len_chars()))),
            KeyCode::Char('I') => {
                let first = self.line_start(line) + self.indent_of(line).chars().count();
                self.start_insert(Some(first));
            }
            KeyCode::Char('A') => self.start_insert(Some(self.line_end(line))),
            KeyCode::Char('o') => {
                self.start_insert(Some(self.line_end(line)));
                self.newline();
                return Edit::Changed;
            }
            KeyCode::Char('O') => {
                self.start_insert(Some(self.line_start(line)));
                let indent = self.indent_of(line);
                self.insert(&format!("{indent}\n"));
                self.cursor -= 1;
                return Edit::Changed;
            }
            // a move in select mode takes the selection along, and stays in
            // the cell
            code if selecting => {
                self.motion(code);
            }
            code => {
                if let Some(edit) = self.motion(code) {
                    self.anchor = None;
                    if edit != Edit::Moved {
                        return edit;
                    }
                }
            }
        }
        Edit::Moved
    }

    /// `p` (`after`) or `P`: what was copied put after or before the
    /// cursor, or, if it is lines, below or above the cursor's line.
    fn paste(&mut self, after: bool) -> Edit {
        if self.register.is_empty() {
            return Edit::Moved;
        }
        let line = self.line();
        self.snapshot();
        let lines = self.register.ends_with('\n');
        let at = match (after, lines) {
            (true, true) => (self.line_end(line) + 1).min(self.text.len_chars()),
            (false, true) => self.line_start(line),
            (true, false) => (self.cursor + 1).min(self.text.len_chars()),
            (false, false) => self.cursor,
        };
        let mut text = self.register.clone();
        // a line pasted after the last line, which has no break
        if lines && after && at == self.text.len_chars() && !self.text.to_string().ends_with('\n') {
            text = format!("\n{}", text.trim_end_matches('\n'));
        }
        self.text.insert(at, &text);
        // (on the pasted line, where a break went before it)
        self.cursor = if lines && text.starts_with('\n') { at + 1 } else { at };
        self.anchor = None;
        self.mode = Mode::Normal;
        Edit::Changed
    }

    /// Into insert mode, at `at` (or where the cursor is), the text as it
    /// is now kept for undo: an insert is undone whole.
    fn start_insert(&mut self, at: Option<usize>) {
        if let Some(at) = at {
            self.cursor = at;
        }
        self.anchor = None;
        self.snapshot();
        self.mode = Mode::Insert;
    }

    fn travel(&mut self, back: bool) -> Edit {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let Some((text, cursor)) = from.pop() else { return Edit::Moved };
        to.push((self.text.to_string(), self.cursor));
        self.text = Rope::from_str(&text);
        self.cursor = cursor.min(self.text.len_chars());
        self.anchor = None;
        self.mode = Mode::Normal;
        Edit::Changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(e: &mut CellEditor, s: &str) {
        for c in s.chars() {
            let code = match c {
                '⎋' => KeyCode::Esc,
                '⏎' => KeyCode::Enter,
                '⌫' => KeyCode::Backspace,
                c => KeyCode::Char(c),
            };
            e.key(KeyEvent::new(code, KeyModifiers::NONE));
        }
    }

    fn press(e: &mut CellEditor, code: KeyCode, modifiers: KeyModifiers) -> Edit {
        e.key(KeyEvent::new(code, modifiers))
    }

    #[test]
    fn tab_after_a_name_a_dot_or_a_pipe_asks_for_completion() {
        for typed in ["x = sho", "use Std.", "demo = xs |> ", "demo = xs |>"] {
            let mut e = CellEditor::new(0, "", Mode::Insert);
            keys(&mut e, typed);
            assert_eq!(press(&mut e, KeyCode::Tab, KeyModifiers::NONE), Edit::Complete, "{typed:?}");
            assert_eq!(e.body(), format!("{typed}\n"), "nothing typed for {typed:?}");
        }
    }

    #[test]
    fn tab_with_nothing_to_complete_is_two_spaces() {
        for typed in ["", "x = 1 ", "f (", "  ", "x = 12"] {
            let mut e = CellEditor::new(0, "", Mode::Insert);
            keys(&mut e, typed);
            assert_eq!(press(&mut e, KeyCode::Tab, KeyModifiers::NONE), Edit::Changed, "{typed:?}");
            assert_eq!(e.body(), format!("{typed}  \n"), "{typed:?}");
        }
    }

    #[test]
    fn ctrl_n_and_ctrl_p_in_insert_mode_ask_for_completion() {
        let mut e = CellEditor::new(0, "", Mode::Insert);
        keys(&mut e, "x = ");
        assert_eq!(press(&mut e, KeyCode::Char('n'), KeyModifiers::CONTROL), Edit::Complete);
        assert_eq!(press(&mut e, KeyCode::Char('p'), KeyModifiers::CONTROL), Edit::Complete);
        assert_eq!(e.body(), "x = \n");
    }

    #[test]
    fn a_completion_replaces_what_is_written_of_the_name() {
        let mut e = CellEditor::new(0, "ab\nx = sho y", Mode::Normal);
        e.put_line_col(1, 7);
        e.mode = Mode::Insert;
        e.replace_back(3, "showInt");
        assert_eq!(e.body(), "ab\nx = showInt y\n");
        assert_eq!(e.position(), (1, 11), "the cursor after it");
    }

    #[test]
    fn typing_in_insert_mode_and_back_to_normal() {
        let mut e = CellEditor::new(0, "", Mode::Insert).with_keys(Keys::Helix);
        keys(&mut e, "steps : Int -> Int⏎steps n =⏎n⎋");
        assert_eq!(e.body(), "steps : Int -> Int\nsteps n =\n  n\n");
        assert_eq!(e.mode, Mode::Normal);
    }

    #[test]
    fn enter_indents_after_a_keyword_only_as_a_whole_word() {
        let mut e = CellEditor::new(0, "", Mode::Insert).with_keys(Keys::Helix);
        keys(&mut e, "go = proof⏎x⏎case n of⏎y");
        assert_eq!(e.body(), "go = proof\nx\ncase n of\n  y\n");
        let mut e = CellEditor::new(0, "", Mode::Insert).with_keys(Keys::Helix);
        keys(&mut e, "outlet⏎a⏎  where⏎b⏎(let⏎c");
        assert_eq!(e.body(), "outlet\na\n  where\n    b\n    (let\n      c\n");
    }

    #[test]
    fn alt_and_a_key_in_insert_mode_is_esc_and_the_key() {
        let mut e = CellEditor::new(0, "ab\ncd", Mode::Insert).with_keys(Keys::Helix);
        keys(&mut e, "x");
        assert_eq!(e.key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::ALT)), Edit::Moved);
        assert_eq!(e.mode, Mode::Normal);
        assert_eq!(e.body(), "xab\ncd\n", "nothing typed");
        assert_eq!(e.position(), (1, 1), "j moved down");
    }

    #[test]
    fn enter_in_prose_keeps_only_the_indent() {
        let mut e = CellEditor::new(0, "", Mode::Insert).with_keys(Keys::Helix).prose();
        keys(&mut e, "Here is the proof of⏎next⏎  x =⏎y");
        assert_eq!(e.body(), "Here is the proof of\nnext\n  x =\n  y\n");
    }

    #[test]
    fn v_selects_as_the_cursor_moves_and_y_copies_the_lines_moved_over() {
        let mut e = CellEditor::new(0, "one\ntwo\nthree\nfour\n", Mode::Normal).with_keys(Keys::Helix);
        keys(&mut e, "v");
        assert_eq!(e.mode, Mode::Select);
        // two lines down: from where v was pressed to the cursor
        keys(&mut e, "jj");
        assert_eq!(e.selection(), Some((0, 9)));
        // and to the end of that line, through its break
        assert_eq!(e.key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE)), Edit::Moved);
        keys(&mut e, "l");
        assert_eq!(e.selection(), Some((0, 14)));
        // j past the last line stays in the cell, selecting
        assert_eq!(e.key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE)), Edit::Moved);
        keys(&mut e, "jjj");
        assert_eq!(e.mode, Mode::Select);
        keys(&mut e, "kgl");
        keys(&mut e, "y");
        assert_eq!(e.mode, Mode::Normal, "y goes back to normal mode");
        assert_eq!(e.register, "one\ntwo\nthree\n");
        assert!(e.selection().is_some(), "and what is selected stays so, as in Helix");
        keys(&mut e, "⎋");
        assert_eq!(e.selection(), None);
    }

    #[test]
    fn v_then_d_deletes_what_was_moved_over_and_esc_leaves_select_mode_with_nothing_selected() {
        let mut e = CellEditor::new(0, "steps n = 1 + steps n\n", Mode::Normal).with_keys(Keys::Helix);
        keys(&mut e, "vww");
        keys(&mut e, "d");
        assert_eq!(e.mode, Mode::Normal);
        assert_eq!(e.body(), "= 1 + steps n\n");
        keys(&mut e, "u");
        assert_eq!(e.body(), "steps n = 1 + steps n\n");
        e.put_cursor(0);
        keys(&mut e, "vl⎋");
        assert_eq!((e.mode, e.selection()), (Mode::Normal, None));
        // v again goes back to normal mode, keeping what is selected
        e.put_cursor(0);
        keys(&mut e, "vlv");
        assert_eq!(e.mode, Mode::Normal);
        assert_eq!(e.selection(), Some((0, 2)));
        // and c changes it, in insert mode
        keys(&mut e, "c");
        assert_eq!(e.mode, Mode::Insert);
        assert_eq!(e.body(), "eps n = 1 + steps n\n");
    }

    #[test]
    fn x_selects_lines_and_d_deletes_them_and_u_brings_them_back() {
        let mut e = CellEditor::new(0, "one\ntwo\nthree\n", Mode::Normal).with_keys(Keys::Helix);
        keys(&mut e, "xd");
        assert_eq!(e.body(), "two\nthree\n");
        keys(&mut e, "xxd");
        assert_eq!(e.body(), "");
        keys(&mut e, "u");
        assert_eq!(e.body(), "two\nthree\n");
        keys(&mut e, "u");
        assert_eq!(e.body(), "one\ntwo\nthree\n");
        keys(&mut e, "U");
        assert_eq!(e.body(), "two\nthree\n");
    }

    #[test]
    fn words_and_line_ends_move_the_cursor() {
        let mut e = CellEditor::new(0, "steps n = 1 + steps (n / 2)", Mode::Normal).with_keys(Keys::Helix);
        keys(&mut e, "w");
        assert_eq!(e.position(), (0, 5));
        assert_eq!(e.selection(), Some((0, 6)), "the word and the space after it");
        keys(&mut e, "ww");
        assert_eq!(e.position(), (0, 9));
        keys(&mut e, "b");
        assert_eq!(e.position(), (0, 8));
        keys(&mut e, "gl");
        assert_eq!(e.position(), (0, 27));
        keys(&mut e, "gh");
        assert_eq!(e.position(), (0, 0));
        keys(&mut e, "e");
        assert_eq!(e.position(), (0, 4));
    }

    #[test]
    fn a_word_moved_over_is_changed_by_c() {
        let mut e = CellEditor::new(0, "steps 9", Mode::Normal).with_keys(Keys::Helix);
        keys(&mut e, "glbc31⎋");
        assert_eq!(e.body(), "steps 31\n");
        let mut e = CellEditor::new(0, "steps 9", Mode::Normal).with_keys(Keys::Helix);
        keys(&mut e, "ecwalk⎋");
        assert_eq!(e.body(), "walk 9\n");
    }

    #[test]
    fn o_opens_a_line_and_a_change_is_undone_whole() {
        let mut e = CellEditor::new(0, "f x =\n  x", Mode::Normal).with_keys(Keys::Helix);
        keys(&mut e, "jo+ 1⎋");
        assert_eq!(e.body(), "f x =\n  x\n  + 1\n");
        keys(&mut e, "u");
        assert_eq!(e.body(), "f x =\n  x\n");
    }

    #[test]
    fn a_yanked_line_is_pasted_below() {
        let mut e = CellEditor::new(0, "a\nb", Mode::Normal).with_keys(Keys::Helix);
        keys(&mut e, "xyjp");
        assert_eq!(e.body(), "a\nb\na\n");
    }

    #[test]
    fn esc_leaves_the_cell_once_nothing_is_selected() {
        let mut e = CellEditor::new(0, "a", Mode::Normal).with_keys(Keys::Helix);
        keys(&mut e, "x");
        assert_eq!(e.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)), Edit::Moved);
        assert_eq!(e.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)), Edit::Leave);
    }

    #[test]
    fn j_on_the_last_line_says_below() {
        let mut e = CellEditor::new(0, "one\nthree", Mode::Normal).with_keys(Keys::Helix);
        e.put_line_col(1, 3);
        assert_eq!(e.key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE)), Edit::Below { column: 3 });
        assert_eq!(e.position(), (1, 3), "the cursor does not move");
    }

    #[test]
    fn k_on_the_first_line_says_above() {
        let mut e = CellEditor::new(0, "one\nthree", Mode::Normal).with_keys(Keys::Helix);
        e.put_line_col(0, 2);
        assert_eq!(e.key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE)), Edit::Above { column: 2 });
        assert_eq!(e.position(), (0, 2), "the cursor does not move");
        assert_eq!(e.key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)), Edit::Above { column: 2 });
    }

    #[test]
    fn down_in_insert_mode_on_the_last_line_says_below() {
        let mut e = CellEditor::new(0, "one\nthree", Mode::Insert).with_keys(Keys::Helix);
        e.put_line_col(1, 4);
        assert_eq!(e.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)), Edit::Below { column: 4 });
        assert_eq!(e.position(), (1, 4), "the cursor does not move");
        assert_eq!(e.mode, Mode::Insert);
    }

    #[test]
    fn the_column_kept_across_a_short_line_is_the_one_reported() {
        let mut e = CellEditor::new(0, "three\na\nfour", Mode::Normal).with_keys(Keys::Helix);
        e.put_line_col(0, 4);
        keys(&mut e, "jj");
        assert_eq!(e.position(), (2, 4));
        assert_eq!(e.key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE)), Edit::Below { column: 4 });
    }

    #[test]
    fn up_in_insert_mode_on_the_first_line_says_above() {
        let mut e = CellEditor::new(0, "one\nthree", Mode::Insert).with_keys(Keys::Helix);
        e.put_line_col(0, 2);
        assert_eq!(e.key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)), Edit::Above { column: 2 });
        assert_eq!(e.position(), (0, 2), "the cursor does not move");
        assert_eq!(e.mode, Mode::Insert);
    }

    #[test]
    fn a_press_at_the_edge_keeps_no_column() {
        let mut e = CellEditor::new(0, "one two\nab", Mode::Insert).with_keys(Keys::Helix);
        e.put_cursor(e.body().len() - 1);
        assert_eq!(e.position(), (1, 2));
        assert_eq!(e.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)), Edit::Below { column: 2 });
        keys(&mut e, "cdef");
        assert_eq!(e.key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)), Edit::Moved);
        assert_eq!(e.position(), (0, 6), "the column typed to, not the one before the press");
    }

    #[test]
    fn put_line_col_clamps() {
        let mut e = CellEditor::new(0, "ab\ncde", Mode::Normal).with_keys(Keys::Helix);
        e.put_line_col(9, 99);
        assert_eq!(e.line(), 1);
        assert_eq!(e.position(), (1, 3));
    }

    #[test]
    fn helix_d_deletes_at_once_the_selection_or_the_character() {
        let mut e = CellEditor::new(0, "steps n\nx", Mode::Normal).with_keys(Keys::Helix);
        keys(&mut e, "d");
        assert!(!e.waiting());
        assert_eq!(e.body(), "teps n\nx\n");
        keys(&mut e, "xd");
        assert_eq!(e.body(), "x\n");
    }

    #[test]
    fn a_keys_setting_names_vim_or_helix() {
        assert_eq!(Keys::named(None), Keys::Vim, "vim's by default");
        assert_eq!(Keys::named(Some("helix")), Keys::Helix);
        assert_eq!(Keys::named(Some(" Helix ")), Keys::Helix);
        assert_eq!(Keys::named(Some("vim")), Keys::Vim);
        assert_eq!(Keys::named(Some("emacs")), Keys::Vim);
    }
}
