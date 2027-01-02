//! The file tree on the left of the notebook (`Space e`), and the picker
//! that floats over it (`Space f`): the project's folders and files, and
//! the one to open next. Like [`super::view`] they take keys and draw into
//! a frame and know nothing of a terminal, so they are tested with
//! ratatui's `TestBackend`.
//!
//! The project is the package the notebook is in, or the notebook's own
//! folder when it is in none. Neither the tree nor the picker shows
//! `target/`, or a file or folder whose name starts with a dot (`.git/`
//! among them). Folders come before files, and each is sorted by name.

use crate::finder::truncate;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};
use ratatui::Frame;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The most files the picker lists, so that a project with a huge folder
/// in it still opens the picker at once.
const MOST_FILES: usize = 20_000;

/// Whether an entry of a folder is left out of the tree and the picker.
fn hidden(name: &str, folder: bool) -> bool {
    name.starts_with('.') || (folder && name == "target")
}

fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// The entries of `dir` that are shown, each with whether it is a folder:
/// folders first, then files, each sorted by name.
pub fn entries(dir: &Path) -> Vec<(PathBuf, bool)> {
    let Ok(read) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<(PathBuf, bool)> = read
        .filter_map(Result::ok)
        .filter_map(|e| {
            let path = e.path();
            let folder = path.is_dir();
            (!hidden(&e.file_name().to_string_lossy(), folder)).then_some((path, folder))
        })
        .collect();
    let key = |p: &Path| {
        let n = name_of(p);
        (n.to_lowercase(), n)
    };
    found.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| key(&a.0).cmp(&key(&b.0))));
    found
}

/// Whether `path` is a notebook, by its name.
fn is_notebook(path: &Path) -> bool {
    idyllic::literate::is_literate(path)
}

/// A path as one, canonical where it can be, so that two spellings of a
/// file are one.
/// The folder whose files are around `file`, for a file tree beside it,
/// and what to call it if not by its name: Std's sources written out (called
/// `Std`), else the package `file` is in, else its own folder.
pub fn surroundings(file: &Path) -> (PathBuf, Option<String>) {
    if let Some(root) = crate::std_copy::root(file) {
        return (root, Some(idyllic::stdlib::NAME.to_string()));
    }
    let dir = match file.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    (crate::live::find_root(&dir).unwrap_or(dir), None)
}

fn same(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// A row of the tree: a folder or a file, `depth` folders under the root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: PathBuf,
    pub depth: usize,
    pub folder: bool,
}

/// What a key in the tree came to.
#[derive(Debug, PartialEq, Eq)]
pub enum TreeStep {
    /// the key was the tree's, and nothing more is asked
    Moved,
    /// a file was chosen
    File(PathBuf),
}

pub struct Tree {
    /// the project's folder
    pub root: PathBuf,
    /// the folders opened
    open: BTreeSet<PathBuf>,
    /// what is shown, a row each, as the folders opened make it
    rows: Vec<Row>,
    selected: usize,
    /// the first row on screen
    scroll: usize,
    /// how many rows the last frame had
    height: usize,
    /// what the tree is called, when not by its root's name (Std's sources,
    /// whose folder is named for their digest)
    label: Option<String>,
}

impl Tree {
    /// The tree of `root`, its folders closed.
    pub fn new(root: &Path) -> Tree {
        let mut tree = Tree { root: same(root), open: BTreeSet::new(), rows: Vec::new(), selected: 0, scroll: 0, height: 20, label: None };
        tree.refresh();
        tree
    }

    /// The tree called `label` rather than by its root's name, if given.
    pub fn labelled(mut self, label: Option<String>) -> Self {
        self.label = label;
        self
    }

    /// Whether `path` is under the tree's root.
    pub fn holds(&self, path: &Path) -> bool {
        same(path).starts_with(&self.root)
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The row chosen, if the tree has any.
    pub fn selected(&self) -> Option<&Row> {
        self.rows.get(self.selected)
    }

    /// Read the folders shown again, keeping the row chosen where it is
    /// still there.
    pub fn refresh(&mut self) {
        let at = self.selected().map(|r| r.path.clone());
        self.open.retain(|p| p.is_dir());
        let mut rows = Vec::new();
        self.add(&self.root, 0, &mut rows);
        self.rows = rows;
        let last = self.rows.len().saturating_sub(1);
        self.selected = at.and_then(|p| self.rows.iter().position(|r| r.path == p)).unwrap_or(self.selected.min(last));
    }

    fn add(&self, dir: &Path, depth: usize, rows: &mut Vec<Row>) {
        for (path, folder) in entries(dir) {
            let open = folder && self.open.contains(&path);
            rows.push(Row { path: path.clone(), depth, folder });
            if open {
                self.add(&path, depth + 1, rows);
            }
        }
    }

    /// Open the folders `path` is in and choose it, if it is under the
    /// root.
    pub fn reveal(&mut self, path: &Path) {
        let path = same(path);
        let Ok(rest) = path.strip_prefix(&self.root) else { return };
        let mut dir = self.root.clone();
        let parts: Vec<_> = rest.components().collect();
        for part in parts.iter().take(parts.len().saturating_sub(1)) {
            dir.push(part);
            self.open.insert(dir.clone());
        }
        self.refresh();
        if let Some(i) = self.rows.iter().position(|r| r.path == path) {
            self.selected = i;
        }
    }

    fn choose(&mut self, i: usize) {
        self.selected = i.min(self.rows.len().saturating_sub(1));
    }

    /// The row of the folder the chosen row is in, if that is not the root.
    fn parent_row(&self) -> Option<usize> {
        let row = self.selected()?;
        let parent = row.path.parent()?;
        self.rows[..self.selected].iter().rposition(|r| r.path == parent)
    }

    fn set_open(&mut self, folder: &Path, open: bool) {
        if open {
            self.open.insert(folder.to_path_buf());
        } else {
            self.open.remove(folder);
        }
        self.refresh();
    }

    /// What a key does in the tree: `None` if it is not one of the tree's.
    pub fn key(&mut self, key: KeyEvent) -> Option<TreeStep> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let n = self.rows.len();
        let page = (self.height / 2).max(1);
        let row = self.selected().cloned();
        let is_open = |r: &Row| r.folder && self.open.contains(&r.path);
        match key.code {
            KeyCode::Char('d') if ctrl => self.choose(self.selected + page),
            KeyCode::Char('u') if ctrl => self.choose(self.selected.saturating_sub(page)),
            _ if ctrl => return None,
            KeyCode::Down | KeyCode::Char('j') if n > 0 => self.choose(self.selected + 1),
            KeyCode::Up | KeyCode::Char('k') => self.choose(self.selected.saturating_sub(1)),
            KeyCode::PageDown => self.choose(self.selected + page),
            KeyCode::PageUp => self.choose(self.selected.saturating_sub(page)),
            KeyCode::Home | KeyCode::Char('g') => self.choose(0),
            KeyCode::End | KeyCode::Char('G') => self.choose(n.saturating_sub(1)),
            KeyCode::Enter | KeyCode::Char('l') | KeyCode::Right => match row {
                // Enter on an open folder closes it; l goes into it
                Some(r) if is_open(&r) && key.code == KeyCode::Enter => self.set_open(&r.path, false),
                Some(r) if is_open(&r) => {
                    if self.rows.get(self.selected + 1).is_some_and(|next| next.depth > r.depth) {
                        self.selected += 1;
                    }
                }
                Some(r) if r.folder => self.set_open(&r.path, true),
                Some(r) => return Some(TreeStep::File(r.path)),
                None => {}
            },
            KeyCode::Char('h') | KeyCode::Left => match row {
                Some(r) if is_open(&r) => self.set_open(&r.path, false),
                Some(_) => {
                    if let Some(i) = self.parent_row() {
                        self.selected = i;
                    }
                }
                None => {}
            },
            _ => return None,
        }
        Some(TreeStep::Moved)
    }

    /// The tree, in `area`: the chosen row marked, and `current` (the
    /// notebook open) in bold.
    pub fn draw(&mut self, frame: &mut Frame, area: Rect, focused: bool, current: &Path, plain: bool) {
        let style = |s: Style| if plain { Style::default() } else { s };
        let accent = style(Style::new().fg(Color::Cyan));
        let dim = style(Style::new().fg(Color::DarkGray));
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(if focused { accent } else { dim })
            .title(Line::styled(format!(" {} ", self.label.clone().unwrap_or_else(|| name_of(&self.root))), style(Style::new().bold())));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        self.height = inner.height as usize;
        let rows = self.height.max(1);
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + rows {
            self.scroll = self.selected + 1 - rows;
        }
        let current = same(current);
        let width = inner.width as usize;
        let mut lines = Vec::new();
        if self.rows.is_empty() {
            lines.push(Line::styled(" (nothing here)", dim));
        }
        for (i, row) in self.rows.iter().enumerate().skip(self.scroll).take(rows) {
            let chosen = i == self.selected;
            let mark = if row.folder {
                if self.open.contains(&row.path) { "▾ " } else { "▸ " }
            } else {
                "  "
            };
            let name = if row.folder { format!("{}/", name_of(&row.path)) } else { name_of(&row.path) };
            let lead = format!("{}{}{mark}", if chosen { "›" } else { " " }, "  ".repeat(row.depth));
            let room = width.saturating_sub(lead.chars().count());
            let mut name_style = if row.folder { accent } else { Style::default() };
            if row.path == current {
                name_style = name_style.add_modifier(Modifier::BOLD);
            }
            if chosen && focused {
                name_style = style(name_style.add_modifier(Modifier::REVERSED));
            }
            lines.push(Line::from(vec![Span::styled(lead, if chosen { accent.bold() } else { dim }), Span::styled(truncate(&name, room), name_style)]));
        }
        frame.render_widget(Paragraph::new(lines), inner);
    }
}

/// Every file under `root` that the tree would show, from `root`, with `/`
/// between folders, as the tree has them in order; at most
/// [`MOST_FILES`], and whether there were more. A folder that is a link
/// is not gone into, so that a link back up does not go round for ever.
pub fn files(root: &Path) -> (Vec<String>, bool) {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let mut folders = Vec::new();
        for (path, folder) in entries(&dir) {
            if folder {
                if !path.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
                    folders.push(path);
                }
            } else if let Ok(rest) = path.strip_prefix(root) {
                if out.len() == MOST_FILES {
                    return (out, true);
                }
                out.push(rest.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"));
            }
        }
        // (the first folder is gone into first)
        stack.extend(folders.into_iter().rev());
    }
    (out, false)
}

/// How well `query` matches `path`, lower being better, or `None` if it
/// does not. Each of its words (split at spaces) has to match, case
/// apart: found whole in the file's name is best, whole in the path
/// next, and its letters in order, as close together as they can be,
/// last.
pub fn score(query: &str, path: &str) -> Option<(u8, usize)> {
    let path = path.to_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path).to_string();
    let mut worst = 0;
    let mut gaps = 0;
    for word in query.to_lowercase().split_whitespace() {
        let (rank, gap) = if name.contains(word) {
            (0, 0)
        } else if path.contains(word) {
            (1, 0)
        } else {
            (2, spread(word, &path)?)
        };
        worst = worst.max(rank);
        gaps += gap;
    }
    Some((worst, gaps))
}

/// The fewest letters of `text` between those of `word`, found in it in
/// order, or `None` if they are not all there.
fn spread(word: &str, text: &str) -> Option<usize> {
    let word: Vec<char> = word.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let first = *word.first()?;
    let mut best: Option<usize> = None;
    for start in (0..text.len()).filter(|&i| text[i] == first) {
        let mut at = start;
        let mut found = 1;
        for (i, &c) in text.iter().enumerate().skip(start + 1) {
            if found == word.len() {
                break;
            }
            if c == word[found] {
                found += 1;
                at = i;
            }
        }
        if found == word.len() {
            let gap = at - start + 1 - word.len();
            best = Some(best.map_or(gap, |b| b.min(gap)));
        }
    }
    best
}

/// What a key in the picker came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Picked {
    Nothing,
    Close,
    Open(PathBuf),
}

/// The file picker (`Space f`): every file in the project, narrowed by
/// what is typed.
pub struct Picker {
    root: PathBuf,
    /// what the box is titled with: `Open a file`
    title: &'static str,
    /// every file, from the root
    files: Vec<String>,
    /// whether there were more files than [`MOST_FILES`]
    cut: bool,
    query: String,
    /// the files that match, the best first, by their index in `files`
    hits: Vec<usize>,
    selected: usize,
    scroll: usize,
}

impl Picker {
    pub fn new(root: &Path) -> Picker {
        let root = same(root);
        let (files, cut) = files(&root);
        let mut picker = Picker { root, title: "Open a file", files, cut, query: String::new(), hits: Vec::new(), selected: 0, scroll: 0 };
        picker.refresh();
        picker
    }

    /// A picker of `files` alone (each under `root`), titled `title`: the
    /// notebooks open (`Space b`).
    pub fn of(root: &Path, files: Vec<String>, title: &'static str) -> Picker {
        let mut picker = Picker { root: root.to_path_buf(), title, files, cut: false, query: String::new(), hits: Vec::new(), selected: 0, scroll: 0 };
        picker.refresh();
        picker
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// The files listed, the best match first.
    pub fn listed(&self) -> impl Iterator<Item = &str> + '_ {
        self.hits.iter().map(|&i| self.files[i].as_str())
    }

    fn refresh(&mut self) {
        let mut scored: Vec<((u8, usize), bool, usize)> = self
            .files
            .iter()
            .enumerate()
            .filter_map(|(i, f)| Some((score(&self.query, f)?, !is_notebook(Path::new(f)), i)))
            .collect();
        // a tie goes to a notebook, then, once something is typed, to the
        // shorter path
        let files = &self.files;
        let typed = !self.query.trim().is_empty();
        let length = |i: usize| if typed { files[i].len() } else { 0 };
        scored.sort_by(|a, b| (a.0, a.1, length(a.2)).cmp(&(b.0, b.1, length(b.2))).then_with(|| files[a.2].cmp(&files[b.2])));
        self.hits = scored.into_iter().map(|(_, _, i)| i).collect();
        self.selected = 0;
        self.scroll = 0;
    }

    pub fn key(&mut self, key: KeyEvent) -> Picked {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let n = self.hits.len();
        match key.code {
            KeyCode::Esc => return Picked::Close,
            KeyCode::Char('c') if ctrl => return Picked::Close,
            KeyCode::Enter => {
                return match self.hits.get(self.selected) {
                    Some(&i) => Picked::Open(self.root.join(&self.files[i])),
                    None => Picked::Nothing,
                };
            }
            KeyCode::Down | KeyCode::Tab if n > 0 => self.selected = (self.selected + 1) % n,
            KeyCode::Char('n' | 'j') if ctrl && n > 0 => self.selected = (self.selected + 1) % n,
            KeyCode::Up | KeyCode::BackTab if n > 0 => self.selected = (self.selected + n - 1) % n,
            KeyCode::Char('p' | 'k') if ctrl && n > 0 => self.selected = (self.selected + n - 1) % n,
            KeyCode::Char('u') if ctrl => {
                self.query.clear();
                self.refresh();
            }
            KeyCode::Backspace => {
                if self.query.pop().is_some() {
                    self.refresh();
                }
            }
            KeyCode::Char(c) if !ctrl => {
                self.query.push(c);
                self.refresh();
            }
            _ => {}
        }
        Picked::Nothing
    }

    /// The picker, floating over the middle of `over`.
    pub fn draw(&mut self, frame: &mut Frame, over: Rect, plain: bool) {
        let style = |s: Style| if plain { Style::default() } else { s };
        let accent = style(Style::new().fg(Color::Cyan));
        let dim = style(Style::new().fg(Color::DarkGray));
        let width = if over.width < 40 { over.width } else { over.width.min(80) };
        let height = if over.height < 10 { over.height } else { (over.height * 7 / 10).max(10) };
        let rect = Rect { x: over.x + (over.width - width) / 2, y: over.y + (over.height - height) / 2, width, height };
        let more = if self.cut { "+" } else { "" };
        let title = format!(" {} · {} of {}{more} ", self.title, self.hits.len(), self.files.len());
        let block = Block::bordered().border_type(BorderType::Rounded).border_style(accent).title(Line::styled(title, style(Style::new().bold())));
        let inner = block.inner(rect);
        frame.render_widget(Clear, rect);
        frame.render_widget(block, rect);
        if inner.height < 3 {
            return;
        }
        let w = inner.width as usize;
        let rows = inner.height as usize - 2;
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + rows {
            self.scroll = self.selected + 1 - rows;
        }
        let mut lines = vec![
            Line::from(vec![Span::styled("> ", accent.bold()), Span::raw(self.query.clone()), Span::styled("▏", accent)]),
            Line::styled("─".repeat(w), dim),
        ];
        if self.hits.is_empty() {
            lines.push(Line::styled(if self.files.is_empty() { " no files here" } else { " no file matches" }, dim));
        }
        for (k, &i) in self.hits.iter().enumerate().skip(self.scroll).take(rows) {
            let chosen = k == self.selected;
            let file = &self.files[i];
            let (folder, name) = match file.rsplit_once('/') {
                Some((d, n)) => (format!("{d}/"), n.to_string()),
                None => (String::new(), file.clone()),
            };
            let mark = if chosen { Span::styled("› ", accent.bold()) } else { Span::raw("  ") };
            let shown = truncate(&format!("{folder}{name}"), w.saturating_sub(2));
            // the folder dim, the name plain, when the whole path fits
            let spans = if shown.ends_with('…') {
                vec![mark, Span::raw(shown)]
            } else {
                let name_style = if chosen { style(Style::new().bold()) } else { Style::default() };
                vec![mark, Span::styled(folder, dim), Span::styled(name, name_style)]
            };
            lines.push(Line::from(spans));
        }
        frame.render_widget(Paragraph::new(lines), inner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    /// A project in a scratch folder: a package with notebooks, sources,
    /// and what the tree leaves out.
    fn project(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("idyll-notebook-tree-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for f in ["Idyll.toml", "README.md", "notebooks/Collatz.lidl", "notebooks/Primes.lidl", "src/Main.idl", "src/Util/List.idl", "target/debug/junk", ".git/HEAD", ".hidden"] {
            let path = dir.join(f);
            std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder made");
            std::fs::write(&path, "").expect("written");
        }
        dir
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn press(tree: &mut Tree, keys: &str) -> Option<TreeStep> {
        let mut last = None;
        for c in keys.chars() {
            last = tree.key(key(if c == '⏎' { KeyCode::Enter } else { KeyCode::Char(c) }));
        }
        last
    }

    fn names(tree: &Tree) -> Vec<String> {
        tree.rows().iter().map(|r| format!("{}{}{}", "  ".repeat(r.depth), name_of(&r.path), if r.folder { "/" } else { "" })).collect()
    }

    #[test]
    fn the_tree_lists_folders_first_and_leaves_out_target_and_dotfiles() {
        let dir = project("list");
        let tree = Tree::new(&dir);
        assert_eq!(names(&tree), ["notebooks/", "src/", "Idyll.toml", "README.md"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folders_open_and_close_and_a_file_is_chosen() {
        let dir = project("keys");
        let mut tree = Tree::new(&dir);
        // into src/, and its folder Util/
        assert_eq!(press(&mut tree, "jl"), Some(TreeStep::Moved));
        assert_eq!(names(&tree), ["notebooks/", "src/", "  Util/", "  Main.idl", "Idyll.toml", "README.md"]);
        press(&mut tree, "ll");
        assert_eq!(tree.selected().map(|r| name_of(&r.path)), Some("Util".into()));
        press(&mut tree, "l");
        assert_eq!(names(&tree)[3], "    List.idl");
        assert_eq!(press(&mut tree, "⏎"), Some(TreeStep::File(same(&dir).join("src/Util/List.idl"))));
        // h goes up to the folder, and again closes it
        press(&mut tree, "h");
        assert_eq!(tree.selected().map(|r| name_of(&r.path)), Some("Util".into()));
        press(&mut tree, "h");
        assert_eq!(names(&tree), ["notebooks/", "src/", "  Util/", "  Main.idl", "Idyll.toml", "README.md"]);
        // Enter on an open folder closes it
        press(&mut tree, "k⏎");
        assert_eq!(names(&tree), ["notebooks/", "src/", "Idyll.toml", "README.md"]);
        assert_eq!(tree.key(key(KeyCode::Char('x'))), None, "not the tree's");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_notebook_open_is_revealed_and_drawn_in_the_tree() {
        let dir = project("draw");
        let mut tree = Tree::new(&dir);
        let current = dir.join("notebooks/Primes.lidl");
        tree.reveal(&current);
        assert_eq!(tree.selected().map(|r| r.path.clone()), Some(same(&current)));
        let mut t = Terminal::new(TestBackend::new(24, 10)).expect("a test terminal");
        t.draw(|f| tree.draw(f, f.area(), true, &current, true)).expect("drawn");
        let buf = t.backend().buffer().clone();
        let rows: Vec<String> = (0..10).map(|y| (0..24).map(|x| buf.cell((x, y)).map_or(" ", |c| c.symbol())).collect::<String>().trim_end().to_string()).collect();
        let all = rows.join("\n");
        assert!(rows[0].starts_with("╭ idyll-notebook-tree"), "{all}");
        assert!(rows.iter().any(|r| r.starts_with("│ ▾ notebooks/") && r.ends_with(" │")), "{all}");
        assert!(rows.iter().any(|r| r.starts_with("│     Collatz.lidl") && r.ends_with(" │")), "{all}");
        assert!(rows.iter().any(|r| r.starts_with("│›    Primes.lidl") && r.ends_with(" │")), "{all}");
        assert!(rows.iter().any(|r| r.starts_with("│ ▸ src/") && r.ends_with(" │")), "{all}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_query_is_matched_by_name_then_path_then_letters_in_order() {
        assert_eq!(score("coll", "notebooks/Collatz.lidl"), Some((0, 0)));
        assert_eq!(score("note", "notebooks/Collatz.lidl"), Some((1, 0)));
        assert_eq!(score("ncz", "notebooks/Collatz.lidl").map(|s| s.0), Some(2));
        assert_eq!(score("util list", "src/Util/List.idl"), Some((1, 0)));
        assert_eq!(score("zz", "src/Main.idl"), None);
        assert_eq!(score("", "src/Main.idl"), Some((0, 0)));
    }

    #[test]
    fn the_picker_narrows_as_you_type_and_opens_the_one_chosen() {
        let dir = project("picker");
        let mut p = Picker::new(&dir);
        let all: Vec<&str> = p.listed().collect();
        assert_eq!(all, ["notebooks/Collatz.lidl", "notebooks/Primes.lidl", "Idyll.toml", "README.md", "src/Main.idl", "src/Util/List.idl"], "notebooks first");
        for c in "lst".chars() {
            p.key(key(KeyCode::Char(c)));
        }
        assert_eq!(p.listed().collect::<Vec<_>>(), ["src/Util/List.idl"]);
        p.key(key(KeyCode::Backspace));
        p.key(key(KeyCode::Backspace));
        assert_eq!(p.query(), "l");
        p.key(key(KeyCode::Down));
        let chosen = p.listed().nth(1).map(str::to_string).expect("two or more");
        assert_eq!(p.key(key(KeyCode::Enter)), Picked::Open(same(&dir).join(chosen)));
        let mut t = Terminal::new(TestBackend::new(60, 16)).expect("a test terminal");
        t.draw(|f| p.draw(f, f.area(), true)).expect("drawn");
        let buf = t.backend().buffer().clone();
        let rows: Vec<String> = (0..16).map(|y| (0..60).map(|x| buf.cell((x, y)).map_or(" ", |c| c.symbol())).collect()).collect();
        assert!(rows.iter().any(|r| r.contains("Open a file")), "{}", rows.join("\n"));
        assert!(rows.iter().any(|r| r.contains("> l")), "{}", rows.join("\n"));
        assert!(rows.iter().any(|r| r.contains("› ")), "{}", rows.join("\n"));
        assert_eq!(p.key(key(KeyCode::Esc)), Picked::Close);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
