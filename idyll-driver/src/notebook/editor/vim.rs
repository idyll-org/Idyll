//! Vim's keys for the cell editor, when `config.toml` says `keys = "vim"`
//! (as it does unless it says `"helix"`).
//!
//! **Normal** mode: `h` `j` `k` `l` (and the arrows), `w` `b` `e` by words,
//! `0` `^` `$` to the line's start, first character and last, `gg` `G` (and
//! `5G`) to lines, `%` to the matching bracket; a count before any of them
//! moves that many times. The operators `d` `c` `y` `>` `<` take a motion
//! (`dw`, `c$`, `yj`, `dG`), a text object (`iw` `aw`, `i(` `a(` and the
//! other brackets, `i"` `a"` and the other quotes), or themselves for whole
//! lines (`dd`, `cc`, `yy`, `>>`, `<<`, with a count for more). `x` `X`
//! delete the character under or before the cursor, `s` `S` change it or
//! the line, `D` `C` delete or change to the line's end, `Y` copies the
//! line, `p` `P` paste, `r` replaces the character, `J` joins the next line
//! on, `u` and `Ctrl-r` undo and redo, `.` does the last change again, and
//! `i` `a` `I` `A` `o` `O` insert. `K` and `gd` ask the language server
//! about the name at the cursor, `gn` `gp` go to the next or the last
//! notebook open, and `Esc` leaves the cell (dropping a count or an
//! operator first).
//!
//! **Visual** mode (`v`, or `V` for whole lines; the editor's
//! [`Mode::Select`]): moves take the selection along, `o` goes to its other
//! end, `d` `x` `c` `s` `y` `>` `<` `J` act on it, and `v` `V` `Esc` go
//! back to normal mode.
//!
//! In **insert** mode keys type as they do with Helix's keys, and `Esc`
//! goes back to normal mode with the cursor on the character before it, as
//! vim does.

use super::{CellEditor, Edit, Mode};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// What vim's keys are in the middle of.
#[derive(Default)]
pub(super) struct State {
    /// the digits typed before a command
    count: Option<usize>,
    /// an operator (`d` `c` `y` `>` `<`) waiting for its motion, with the
    /// count typed before it
    op: Option<(char, usize)>,
    /// `i` (true) or `a` after an operator: a text object's kind is next
    object: Option<bool>,
    /// `V`: what is selected is whole lines
    pub(super) lines: bool,
    /// the keys of the change under way, for `.`
    recording: Vec<KeyEvent>,
    /// whether the command under way changed the text
    changed: bool,
    /// the keys of the last change, which `.` does again
    last_change: Vec<KeyEvent>,
    /// whether `.` is feeding the keys of the last change in again
    replaying: bool,
}

impl State {
    /// Whether a command is not yet whole.
    pub(super) fn waiting(&self) -> bool {
        self.count.is_some() || self.op.is_some() || self.object.is_some()
    }
}

/// How a motion's range is taken by an operator.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// up to the motion's end, the end left out (`w`, `b`, `h`, `0`)
    Exclusive,
    /// up to and with the motion's end (`e`, `$`, `%`)
    Inclusive,
    /// the whole lines from the cursor's to the end's (`j`, `k`, `G`)
    Lines,
}

/// What an operator acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Span {
    /// characters, the end left out
    Chars(usize, usize),
    /// lines, first and last
    Lines(usize, usize),
}

const BRACKETS: &str = "()[]{}";

impl CellEditor {
    /// A key, as vim has it.
    pub(super) fn vim_key(&mut self, key: KeyEvent) -> Edit {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let start = self.mode == Mode::Normal && !self.waiting();
        if !self.vim.replaying {
            if start {
                self.vim.recording.clear();
            }
            self.vim.recording.push(key);
        }
        // (undo, redo and `.` change the text, but are not a change for `.`
        // to do again)
        let not_a_change = start && matches!(key.code, KeyCode::Char('u' | '.')) || start && ctrl && key.code == KeyCode::Char('r');
        let edit = match self.mode {
            Mode::Insert => self.vim_insert(key),
            Mode::Select => self.vim_visual(key),
            Mode::Normal => self.vim_normal(key),
        };
        if !not_a_change && (edit == Edit::Changed || self.mode == Mode::Insert) {
            self.vim.changed = true;
        }
        if self.mode == Mode::Normal && !self.waiting() {
            if self.vim.changed && !self.vim.replaying {
                self.vim.last_change = std::mem::take(&mut self.vim.recording);
            }
            self.vim.changed = false;
            self.clamp();
        }
        edit
    }

    /// In normal mode the cursor is on a character, not past the line's
    /// last.
    pub(super) fn clamp(&mut self) {
        let line = self.line();
        let (start, end) = (self.line_start(line), self.line_end(line));
        if end > start && self.cursor >= end {
            self.cursor = end - 1;
        }
    }

    fn first_nonblank(&self, line: usize) -> usize {
        (self.line_start(line) + self.indent_of(line).chars().count()).min(self.line_end(line))
    }

    /// The line's last character, or its start if it has none.
    fn last_char(&self, line: usize) -> usize {
        let (start, end) = (self.line_start(line), self.line_end(line));
        if end > start { end - 1 } else { start }
    }

    fn last_line(&self) -> usize {
        self.lines() - 1
    }

    fn leave_insert(&mut self) {
        self.mode = Mode::Normal;
        if self.cursor > self.line_start(self.line()) {
            self.cursor -= 1;
        }
    }

    fn vim_insert(&mut self, key: KeyEvent) -> Edit {
        // Alt and a key is `Esc` and the key, come together
        if key.modifiers.contains(KeyModifiers::ALT) && matches!(key.code, KeyCode::Char(_)) {
            self.leave_insert();
            return self.vim_normal(KeyEvent::new(key.code, key.modifiers - KeyModifiers::ALT));
        }
        if key.code == KeyCode::Esc {
            self.leave_insert();
            return Edit::Moved;
        }
        self.insert_key(key)
    }

    /// A digit of a count, if `code` is one here (`0` is a motion unless a
    /// count is under way).
    fn count_digit(&mut self, code: KeyCode, ctrl: bool) -> bool {
        match code {
            KeyCode::Char(c @ '0'..='9') if !ctrl && (c != '0' || self.vim.count.is_some()) => {
                let digit = c as usize - '0' as usize;
                self.vim.count = Some(self.vim.count.unwrap_or(0).saturating_mul(10).saturating_add(digit).min(100_000));
                true
            }
            _ => false,
        }
    }

    fn vim_normal(&mut self, key: KeyEvent) -> Edit {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let code = key.code;
        if self.pending == Some('r') {
            self.pending = None;
            let n = self.vim.count.take().unwrap_or(1);
            return match code {
                KeyCode::Char(c) if !ctrl => self.replace_chars(c, n),
                _ => Edit::Moved,
            };
        }
        if let Some(inner) = self.vim.object.take() {
            let op = self.vim.op.take().map(|(op, _)| op);
            self.vim.count = None;
            return match (op, self.object(inner, code)) {
                (Some(op), Some((lo, hi))) => self.apply(op, Span::Chars(lo, hi)),
                _ => Edit::Moved,
            };
        }
        if self.pending == Some('g') {
            self.pending = None;
            let count = self.vim.count.take();
            let op = self.vim.op.take();
            return match code {
                KeyCode::Char('g') => {
                    let line = count.map_or(0, |n| n.saturating_sub(1)).min(self.last_line());
                    match op {
                        Some((op, _)) => {
                            let here = self.line();
                            self.apply(op, Span::Lines(here.min(line), here.max(line)))
                        }
                        None => {
                            self.cursor = self.first_nonblank(line);
                            self.column = None;
                            Edit::Moved
                        }
                    }
                }
                KeyCode::Char('d') if op.is_none() => Edit::Definition,
                KeyCode::Char('n') if op.is_none() => Edit::NextBuffer,
                KeyCode::Char('p') if op.is_none() => Edit::PreviousBuffer,
                _ => Edit::Moved,
            };
        }
        if self.count_digit(code, ctrl) {
            return Edit::Moved;
        }
        let explicit = self.vim.count.take();
        let n = explicit.unwrap_or(1);
        if let Some((op, times)) = self.vim.op {
            let n = n * times;
            return match code {
                KeyCode::Char(c) if c == op => {
                    self.vim.op = None;
                    let line = self.line();
                    self.apply(op, Span::Lines(line, (line + n - 1).min(self.last_line())))
                }
                KeyCode::Char(c @ ('i' | 'a')) => {
                    self.vim.object = Some(c == 'i');
                    Edit::Moved
                }
                KeyCode::Char('g') => {
                    self.pending = Some('g');
                    self.vim.count = explicit;
                    Edit::Moved
                }
                _ => {
                    self.vim.op = None;
                    match self.op_span(op, code, n, explicit) {
                        Some(span) => self.apply(op, span),
                        None => Edit::Moved,
                    }
                }
            };
        }
        let line = self.line();
        let end = self.line_end(line);
        match code {
            KeyCode::Esc if explicit.is_some() => Edit::Moved,
            KeyCode::Esc => Edit::Leave,
            KeyCode::Char('c') if ctrl => Edit::Leave,
            KeyCode::Char('r') if ctrl => {
                let mut edit = Edit::Moved;
                for _ in 0..n {
                    edit = self.travel(false);
                }
                edit
            }
            _ if ctrl => Edit::Moved,
            KeyCode::Char(op @ ('d' | 'c' | 'y' | '>' | '<')) => {
                self.vim.op = Some((op, n));
                Edit::Moved
            }
            KeyCode::Char(c @ ('g' | 'r')) => {
                self.pending = Some(c);
                self.vim.count = explicit;
                Edit::Moved
            }
            KeyCode::Char('x') => self.apply('d', Span::Chars(self.cursor, (self.cursor + n).min(end))),
            KeyCode::Char('X') => self.apply('d', Span::Chars(self.cursor.saturating_sub(n).max(self.line_start(line)), self.cursor)),
            KeyCode::Char('s') => self.apply('c', Span::Chars(self.cursor, (self.cursor + n).min(end))),
            KeyCode::Char('S') => self.apply('c', Span::Lines(line, (line + n - 1).min(self.last_line()))),
            KeyCode::Char(c @ ('D' | 'C')) => {
                let to = self.line_end((line + n - 1).min(self.last_line()));
                self.apply(if c == 'D' { 'd' } else { 'c' }, Span::Chars(self.cursor, to))
            }
            KeyCode::Char('Y') => self.apply('y', Span::Lines(line, (line + n - 1).min(self.last_line()))),
            KeyCode::Char(p @ ('p' | 'P')) => self.paste(p == 'p'),
            KeyCode::Char('J') => self.join(n.max(2) - 1),
            KeyCode::Char('u') => {
                let mut edit = Edit::Moved;
                for _ in 0..n {
                    edit = self.travel(true);
                }
                edit
            }
            KeyCode::Char('.') => self.repeat(n),
            KeyCode::Char('i') => {
                self.start_insert(None);
                Edit::Moved
            }
            KeyCode::Char('a') => {
                self.start_insert(Some((self.cursor + 1).min(end)));
                Edit::Moved
            }
            KeyCode::Char('I') => {
                self.start_insert(Some(self.first_nonblank(line)));
                Edit::Moved
            }
            KeyCode::Char('A') => {
                self.start_insert(Some(end));
                Edit::Moved
            }
            KeyCode::Char('o') => {
                self.start_insert(Some(end));
                self.newline();
                Edit::Changed
            }
            KeyCode::Char('O') => {
                self.start_insert(Some(self.line_start(line)));
                let indent = self.indent_of(line);
                self.insert(&format!("{indent}\n"));
                self.cursor -= 1;
                Edit::Changed
            }
            KeyCode::Char(v @ ('v' | 'V')) => {
                self.mode = Mode::Select;
                self.anchor = Some(self.cursor);
                self.vim.lines = v == 'V';
                Edit::Moved
            }
            KeyCode::Char('K') => Edit::Hover,
            code => self.vim_move(code, n, explicit),
        }
    }

    /// A motion, in normal or visual mode: `Above` or `Below` where `k` or
    /// `j` would leave the text in normal mode.
    fn vim_move(&mut self, code: KeyCode, n: usize, explicit: Option<usize>) -> Edit {
        match code {
            KeyCode::Char('j') | KeyCode::Down | KeyCode::Char('k') | KeyCode::Up => {
                let code = if matches!(code, KeyCode::Char('j') | KeyCode::Down) { KeyCode::Down } else { KeyCode::Up };
                for i in 0..n {
                    match self.motion(code) {
                        Some(Edit::Moved) => {}
                        Some(edge) if i == 0 && self.mode == Mode::Normal => return edge,
                        _ => break,
                    }
                }
                Edit::Moved
            }
            code => {
                if let Some((to, _)) = self.target(code, n, explicit, false) {
                    self.cursor = to;
                    self.column = None;
                }
                Edit::Moved
            }
        }
    }

    /// Where a motion goes, and how an operator takes it; `for_op` when an
    /// operator waits for it (`l` and `$` may then reach past the line's
    /// last character).
    fn target(&self, code: KeyCode, n: usize, explicit: Option<usize>, for_op: bool) -> Option<(usize, Kind)> {
        let line = self.line();
        let len = self.text.len_chars();
        Some(match code {
            KeyCode::Char('h') | KeyCode::Left | KeyCode::Backspace => (self.cursor.saturating_sub(n).max(self.line_start(line)), Kind::Exclusive),
            KeyCode::Char('l') | KeyCode::Right | KeyCode::Char(' ') => {
                let most = if for_op { self.line_end(line) } else { self.last_char(line) };
                ((self.cursor + n).min(most), Kind::Exclusive)
            }
            KeyCode::Char('j') | KeyCode::Down if line + n <= self.last_line() => (self.line_start(line + n), Kind::Lines),
            KeyCode::Char('k') | KeyCode::Up if line >= n => (self.line_start(line - n), Kind::Lines),
            KeyCode::Char('w') => {
                let mut at = self.cursor;
                for _ in 0..n {
                    at = self.next_word(at);
                }
                (at, Kind::Exclusive)
            }
            KeyCode::Char('b') => {
                let mut at = self.cursor;
                for _ in 0..n {
                    at = self.last_word(at);
                }
                (at, Kind::Exclusive)
            }
            KeyCode::Char('e') => {
                let mut at = self.cursor;
                for _ in 0..n {
                    at = self.word_end(at);
                }
                (at.min(len.saturating_sub(1)), Kind::Inclusive)
            }
            KeyCode::Char('0') | KeyCode::Home => (self.line_start(line), Kind::Exclusive),
            KeyCode::Char('^') => (self.first_nonblank(line), Kind::Exclusive),
            KeyCode::Char('$') | KeyCode::End => {
                let last = (line + n - 1).min(self.last_line());
                if for_op { (self.line_end(last), Kind::Exclusive) } else { (self.last_char(last), Kind::Inclusive) }
            }
            KeyCode::Char('G') => {
                let to = explicit.map_or(self.last_line(), |n| n.saturating_sub(1)).min(self.last_line());
                (self.first_nonblank(to), Kind::Lines)
            }
            KeyCode::Char('%') => (self.matching_bracket()?, Kind::Inclusive),
            _ => return None,
        })
    }

    /// What operator `op` acts on with the motion `code`.
    fn op_span(&self, op: char, code: KeyCode, n: usize, explicit: Option<usize>) -> Option<Span> {
        let line = self.line();
        // `cw` on a word changes to its end, as `ce` would, and no further
        if op == 'c' && code == KeyCode::Char('w') && self.char_at(self.cursor).is_some_and(|c| !c.is_whitespace()) {
            let k = Self::class(self.text.char(self.cursor));
            let mut end = self.cursor;
            while self.char_at(end + 1).is_some_and(|c| Self::class(c) == k) {
                end += 1;
            }
            for _ in 1..n {
                end = self.word_end(end);
            }
            return Some(Span::Chars(self.cursor, (end + 1).min(self.text.len_chars())));
        }
        let (mut to, kind) = self.target(code, n, explicit, true)?;
        // `dw` at a line's last word stops at its end
        let end = self.line_end(line);
        if code == KeyCode::Char('w') && to > end && self.cursor < end {
            to = end;
        }
        let (lo, hi) = (self.cursor.min(to), self.cursor.max(to));
        Some(match kind {
            Kind::Lines => Span::Lines(self.text.char_to_line(lo), self.text.char_to_line(hi)),
            Kind::Exclusive => Span::Chars(lo, hi),
            Kind::Inclusive => Span::Chars(lo, (hi + 1).min(self.text.len_chars())),
        })
    }

    /// Operator `op` on `span`.
    fn apply(&mut self, op: char, span: Span) -> Edit {
        let len = self.text.len_chars();
        match (op, span) {
            ('>' | '<', Span::Chars(lo, hi)) => {
                let last = self.text.char_to_line(hi.saturating_sub(1).max(lo));
                self.apply(op, Span::Lines(self.text.char_to_line(lo), last))
            }
            ('>' | '<', Span::Lines(a, b)) => {
                self.snapshot();
                for l in a..=b {
                    let start = self.line_start(l);
                    if op == '>' {
                        if self.line_end(l) > start {
                            self.text.insert(start, "  ");
                        }
                    } else {
                        let spaces = self.indent_of(l).chars().count().min(2);
                        self.text.remove(start..start + spaces);
                    }
                }
                self.cursor = self.first_nonblank(a);
                Edit::Changed
            }
            ('y', Span::Chars(lo, hi)) => {
                self.register = self.text.slice(lo..hi).to_string();
                self.cursor = lo;
                Edit::Moved
            }
            ('y', Span::Lines(a, b)) => {
                let (start, end) = (self.line_start(a), self.line_end(b));
                self.register = format!("{}\n", self.text.slice(start..end));
                if self.line() != a {
                    self.cursor = self.first_nonblank(a);
                }
                Edit::Moved
            }
            ('c', Span::Chars(lo, hi)) => {
                self.snapshot();
                if lo < hi {
                    self.register = self.text.slice(lo..hi).to_string();
                    self.text.remove(lo..hi);
                }
                self.cursor = lo;
                self.mode = Mode::Insert;
                Edit::Changed
            }
            ('c', Span::Lines(a, b)) => {
                self.snapshot();
                let (start, end) = (self.line_start(a), self.line_end(b));
                self.register = format!("{}\n", self.text.slice(start..end));
                let indent = self.indent_of(a);
                self.text.remove(start..end);
                self.text.insert(start, &indent);
                self.cursor = start + indent.chars().count();
                self.mode = Mode::Insert;
                Edit::Changed
            }
            (_, Span::Chars(lo, hi)) => {
                if lo >= hi {
                    return Edit::Moved;
                }
                self.snapshot();
                self.register = self.text.slice(lo..hi).to_string();
                self.text.remove(lo..hi);
                self.cursor = lo.min(self.text.len_chars());
                Edit::Changed
            }
            (_, Span::Lines(a, b)) => {
                if len == 0 {
                    return Edit::Moved;
                }
                self.snapshot();
                let (start, end) = (self.line_start(a), self.line_end(b));
                self.register = format!("{}\n", self.text.slice(start..end));
                // the break after the last line, or before the first if
                // the last is the text's
                let (lo, hi) = if end < len { (start, end + 1) } else { (start.saturating_sub(1), end) };
                self.text.remove(lo..hi);
                self.column = None;
                self.cursor = self.first_nonblank(a.min(self.last_line()));
                Edit::Changed
            }
        }
    }

    /// `r`: the `n` characters from the cursor each replaced by `c`, if the
    /// line has that many.
    fn replace_chars(&mut self, c: char, n: usize) -> Edit {
        if self.cursor + n > self.line_end(self.line()) {
            return Edit::Moved;
        }
        self.snapshot();
        self.text.remove(self.cursor..self.cursor + n);
        self.text.insert(self.cursor, &c.to_string().repeat(n));
        self.cursor += n - 1;
        Edit::Changed
    }

    /// `J`: the next line joined on `times` times, with one space between,
    /// its indent dropped.
    fn join(&mut self, times: usize) -> Edit {
        let mut changed = false;
        for _ in 0..times {
            let line = self.line();
            let end = self.line_end(line);
            if end >= self.text.len_chars() {
                break;
            }
            if !changed {
                self.snapshot();
                changed = true;
            }
            let spaces = self.indent_of(line + 1).chars().count();
            self.text.remove(end..end + 1 + spaces);
            let next_empty = self.char_at(end).is_none_or(|c| c == '\n');
            let this_empty = end == self.line_start(line) || self.char_at(end - 1) == Some(' ');
            if !next_empty && !this_empty {
                self.text.insert(end, " ");
            }
            self.cursor = end;
        }
        if changed { Edit::Changed } else { Edit::Moved }
    }

    /// `.`: the last change done again, `n` times.
    fn repeat(&mut self, n: usize) -> Edit {
        let change = self.vim.last_change.clone();
        if change.is_empty() {
            return Edit::Moved;
        }
        self.vim.replaying = true;
        let mut edit = Edit::Moved;
        for _ in 0..n {
            for &key in &change {
                if self.vim_key(key) == Edit::Changed {
                    edit = Edit::Changed;
                }
            }
        }
        self.vim.replaying = false;
        edit
    }

    /// `%`: the bracket matching the one under the cursor, or the first on
    /// the line after it.
    fn matching_bracket(&self) -> Option<usize> {
        let end = self.line_end(self.line());
        let mut at = self.cursor;
        while at < end && !self.char_at(at).is_some_and(|c| BRACKETS.contains(c)) {
            at += 1;
        }
        let c = self.char_at(at).filter(|c| BRACKETS.contains(*c))?;
        let i = BRACKETS.find(c)?;
        let (open, close) = (BRACKETS[i & !1..].chars().next()?, BRACKETS[(i | 1)..].chars().next()?);
        if c == open { self.close_of(open, close, at + 1) } else { self.open_of(open, close, at) }
    }

    /// The `close` that matches an `open` just before `from`.
    fn close_of(&self, open: char, close: char, from: usize) -> Option<usize> {
        let mut depth = 0;
        let mut at = from;
        loop {
            let c = self.char_at(at)?;
            if c == open {
                depth += 1;
            } else if c == close {
                if depth == 0 {
                    return Some(at);
                }
                depth -= 1;
            }
            at += 1;
        }
    }

    /// The `open` before `before` that no `close` after it matches.
    fn open_of(&self, open: char, close: char, before: usize) -> Option<usize> {
        let mut depth = 0;
        let mut at = before;
        while at > 0 {
            at -= 1;
            let c = self.text.char(at);
            if c == close {
                depth += 1;
            } else if c == open {
                if depth == 0 {
                    return Some(at);
                }
                depth -= 1;
            }
        }
        None
    }

    /// A text object, as a range of characters: `inner` for `i`, else `a`.
    fn object(&self, inner: bool, code: KeyCode) -> Option<(usize, usize)> {
        let KeyCode::Char(c) = code else { return None };
        let pair = |open: char, close: char| {
            let o = if self.char_at(self.cursor) == Some(open) { self.cursor } else { self.open_of(open, close, self.cursor)? };
            let c = self.close_of(open, close, o + 1)?;
            Some(if inner { (o + 1, c) } else { (o, c + 1) })
        };
        match c {
            'w' | 'W' => self.word_object(inner, c == 'W'),
            '(' | ')' | 'b' => pair('(', ')'),
            '[' | ']' => pair('[', ']'),
            '{' | '}' | 'B' => pair('{', '}'),
            '<' | '>' => pair('<', '>'),
            '"' | '\'' | '`' => self.quote_object(c, inner),
            _ => None,
        }
    }

    /// `iw` `aw` (`iW` `aW` with words between spaces only): the word
    /// under the cursor, and for `a` the spaces after it (or before it, if
    /// there are none after).
    fn word_object(&self, inner: bool, big: bool) -> Option<(usize, usize)> {
        let class = |c: char| match c {
            '\n' => 3,
            c if big => u8::from(!c.is_whitespace()),
            c => Self::class(c),
        };
        let k = class(self.char_at(self.cursor)?);
        if k == 3 {
            return None;
        }
        let mut lo = self.cursor;
        while lo > 0 && class(self.text.char(lo - 1)) == k {
            lo -= 1;
        }
        let mut hi = self.cursor + 1;
        while self.char_at(hi).is_some_and(|c| class(c) == k) {
            hi += 1;
        }
        if inner || k == 0 {
            return Some((lo, hi));
        }
        let blank = |c: char| c == ' ' || c == '\t';
        let mut after = hi;
        while self.char_at(after).is_some_and(blank) {
            after += 1;
        }
        if after > hi {
            return Some((lo, after));
        }
        let mut before = lo;
        while before > 0 && blank(self.text.char(before - 1)) {
            before -= 1;
        }
        Some((before, hi))
    }

    /// `i"` `a"` (and `'`, `` ` ``): inside the quotes around the cursor on
    /// its line, or the next pair after it.
    fn quote_object(&self, q: char, inner: bool) -> Option<(usize, usize)> {
        let line = self.line();
        let quotes: Vec<usize> = (self.line_start(line)..self.line_end(line)).filter(|&i| self.text.char(i) == q).collect();
        let (o, c) = quotes.chunks_exact(2).map(|p| (p[0], p[1])).find(|&(o, c)| o <= self.cursor && self.cursor <= c || o > self.cursor)?;
        Some(if inner { (o + 1, c) } else { (o, c + 1) })
    }

    fn vim_visual(&mut self, key: KeyEvent) -> Edit {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let code = key.code;
        if self.pending.take() == Some('g') {
            let count = self.vim.count.take();
            if code == KeyCode::Char('g') {
                self.cursor = self.first_nonblank(count.map_or(0, |n| n.saturating_sub(1)).min(self.last_line()));
            }
            return Edit::Moved;
        }
        if self.count_digit(code, ctrl) {
            return Edit::Moved;
        }
        let explicit = self.vim.count.take();
        let n = explicit.unwrap_or(1);
        let anchor = self.anchor.unwrap_or(self.cursor);
        let (lo, hi) = (anchor.min(self.cursor), anchor.max(self.cursor));
        let span = if self.vim.lines {
            Span::Lines(self.text.char_to_line(lo), self.text.char_to_line(hi))
        } else {
            Span::Chars(lo, (hi + 1).min(self.text.len_chars()))
        };
        let act = |e: &mut CellEditor, op: char| {
            e.leave_visual();
            e.apply(op, span)
        };
        match code {
            KeyCode::Esc => self.leave_visual(),
            KeyCode::Char('c') if ctrl => self.leave_visual(),
            KeyCode::Char('v') if self.vim.lines => self.vim.lines = false,
            KeyCode::Char('V') if !self.vim.lines => self.vim.lines = true,
            KeyCode::Char('v' | 'V') => self.leave_visual(),
            KeyCode::Char('o') => {
                self.anchor = Some(self.cursor);
                self.cursor = anchor;
            }
            KeyCode::Char('d' | 'x') => return act(self, 'd'),
            KeyCode::Char('c' | 's') => return act(self, 'c'),
            KeyCode::Char('y') => return act(self, 'y'),
            KeyCode::Char(op @ ('>' | '<')) => return act(self, op),
            KeyCode::Char('J') => {
                let (a, b) = (self.text.char_to_line(lo), self.text.char_to_line(hi));
                self.leave_visual();
                self.cursor = self.line_start(a);
                return self.join((b - a).max(1));
            }
            KeyCode::Char('g') => {
                self.pending = Some('g');
                self.vim.count = explicit;
            }
            _ if ctrl => {}
            code => {
                self.vim_move(code, n, explicit);
            }
        }
        Edit::Moved
    }

    fn leave_visual(&mut self) {
        self.mode = Mode::Normal;
        self.anchor = None;
        self.vim.lines = false;
    }
}

#[cfg(test)]
#[path = "vim_tests.rs"]
mod tests;
