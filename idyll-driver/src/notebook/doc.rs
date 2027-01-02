//! A notebook as a file: its text, read as literate Idyll, cut into what
//! the screen shows (prose, and cells), and the results of its run cells
//! written back into it as `output` blocks.
//!
//! Nothing here knows of a terminal or a session: see [`super::view`] for
//! what is drawn and [`super::worker`] for what is run.

use idyllic::literate::{self, Cell, Kind, Literate};
use std::io::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};

/// A notebook: the file, and what it holds as read.
pub struct Notebook {
    pub path: PathBuf,
    pub text: String,
    pub read: Literate,
    /// stands in for a file that is not a notebook (a source buffer's): it
    /// is never written to that file, nor read from it
    read_only: bool,
}

/// What the screen shows, in order: a stretch of prose, or a cell (by its
/// index in [`Literate::cells`]), whose output block, if it has one, is
/// shown with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Prose(Range<usize>),
    Cell(usize),
}

/// What a new notebook holds: a heading from its file's name, and an empty
/// code cell to start in. The heading is one line, whatever the name holds
/// (a file's name may hold any character but `/`, a line break too).
pub fn starter(path: &Path) -> String {
    let words = path.file_stem().map(|s| s.to_string_lossy().split(char::is_control).map(str::trim).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    let name = words.filter(|n| !n.is_empty()).unwrap_or_else(|| "Notebook".to_string());
    format!("# {name}\n\n```idyll\n```\n")
}

/// Refuse a notebook in a package that is only reached through a folder
/// linked out of it: its package's `notebooks/` must not be a way to read,
/// or make, a file somewhere else.
fn inside_its_package(path: &Path) -> std::io::Result<()> {
    let Ok(path) = std::path::absolute(path) else { return Ok(()) };
    let (Some(root), Some(dir)) = (crate::package::enclosing_root(&path), path.parent()) else {
        return Ok(());
    };
    let (Ok(root), Ok(dir)) = (root.canonicalize(), dir.canonicalize()) else { return Ok(()) };
    if dir.starts_with(&root) {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("it is outside its package {}: a folder on the way to it is a link to {}", root.display(), dir.display())))
    }
}

/// What the notebook's file at `path` says, read only as a file of its own,
/// never through a link.
fn own_text(path: &Path) -> std::io::Result<String> {
    // (on Windows a junction is a symlink to Rust, and a file kept in OneDrive,
    // which is a reparse point too, is not)
    if std::fs::symlink_metadata(path)?.is_symlink() {
        return Err(std::io::Error::other("it is a link, and a notebook is opened only as a file of its own"));
    }
    std::fs::read_to_string(path)
}

/// Whether anything has the name `path`: a link to nothing has it too, and
/// is neither written through nor replaced.
pub fn taken(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// Make the file `path`, holding `text`: a new one, never one a link there
/// leads to, nor over a file that is there.
pub fn make(path: &Path, text: &str) -> std::io::Result<()> {
    std::fs::OpenOptions::new().write(true).create_new(true).open(path)?.write_all(text.as_bytes())
}

impl Notebook {
    pub fn new(path: &Path, text: String) -> Notebook {
        let read = literate::read(&text);
        Notebook { path: path.to_path_buf(), text, read, read_only: false }
    }

    /// An empty notebook standing in for the file at `path`, which is not
    /// a notebook: nothing is ever saved over it, or read from it.
    pub fn stand_in(path: &Path) -> Notebook {
        Notebook { read_only: true, ..Notebook::new(path, String::new()) }
    }

    /// The notebook in the file at `path`, which is made, with
    /// [`starter`]'s text, when there is none. A notebook is a file of its
    /// own: a link is refused, a link to nothing included, and so is a
    /// notebook a link takes out of its package -- a package cloned from
    /// someone else may hold either, to have a file written, or saved over,
    /// somewhere else.
    pub fn open(path: &Path) -> std::io::Result<Notebook> {
        inside_its_package(path)?;
        let text = match own_text(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let text = starter(path);
                make(path, &text)?;
                text
            }
            read => read?,
        };
        Ok(Notebook::new(path, text))
    }

    /// Take `text` as the notebook's, as the file now has it.
    pub fn replace(&mut self, text: String) {
        self.read = literate::read(&text);
        self.text = text;
    }

    /// Read the file again, if it no longer says what the notebook does:
    /// whether it changed. (A link put in its place is not read: saving the
    /// notebook replaces it.)
    pub fn reload(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        match own_text(&self.path) {
            Ok(text) if text != self.text => {
                self.replace(text);
                true
            }
            _ => false,
        }
    }

    /// Write the notebook to its file, whole: written beside it and renamed
    /// over it, so that whatever is at its path, a link put there since it
    /// was opened included, is replaced and never written through.
    pub fn save(&self) -> std::io::Result<()> {
        if self.read_only {
            return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "it is open here to be read, not written"));
        }
        crate::lock::write_replacing(&self.path, &self.text)
    }

    /// The title: the front matter's `title`, or the first `#` heading, or
    /// the file's name.
    pub fn title(&self) -> String {
        if let Some(front) = &self.read.front {
            for line in self.text[front.body.clone()].lines() {
                if let Some(v) = line.trim().strip_prefix("title").map(str::trim_start).and_then(|r| r.strip_prefix('=')) {
                    return v.trim().trim_matches('"').to_string();
                }
            }
        }
        let after_front = self.read.front.as_ref().map_or(0, |f| f.block.end);
        for (start, piece) in self.pieces().iter().filter_map(|p| if let Piece::Prose(r) = p { Some((r.start, r)) } else { None }) {
            if start < after_front {
                continue;
            }
            if let Some(h) = self.text[piece.clone()].lines().find_map(|l| l.strip_prefix("# ")) {
                return h.trim().to_string();
            }
        }
        self.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
    }

    /// The first `#` heading, if it has one.
    pub fn heading(&self) -> String {
        self.pieces()
            .iter()
            .filter_map(|p| if let Piece::Prose(r) = p { Some(r.clone()) } else { None })
            .find_map(|r| self.text[r].lines().find_map(|l| l.strip_prefix("# ")).map(|h| h.trim().to_string()))
            .unwrap_or_default()
    }

    pub fn cells(&self) -> &[Cell] {
        &self.read.cells
    }

    /// What is between a cell's fences.
    pub fn cell_text(&self, cell: usize) -> &str {
        &self.text[self.read.cells[cell].body.clone()]
    }

    /// What its output block holds, if it has one.
    pub fn output_text(&self, cell: usize) -> Option<&str> {
        self.read.cells[cell].output.as_ref().map(|o| &self.text[o.body.clone()])
    }

    /// Where a cell ends: after its closing fence's line, or its output
    /// block, if it has one.
    pub fn cell_end(&self, cell: usize) -> usize {
        let c = &self.read.cells[cell];
        match &c.output {
            Some(o) => o.block.end,
            None => self.closing_end(cell),
        }
    }

    /// The end of a cell's closing fence's line, its line break included.
    fn closing_end(&self, cell: usize) -> usize {
        let body_end = self.read.cells[cell].body.end;
        self.text[body_end..].find('\n').map_or(self.text.len(), |i| body_end + i + 1)
    }

    /// What the screen shows, in order: the front matter is left out, and
    /// so are the blank lines around each stretch of prose.
    pub fn pieces(&self) -> Vec<Piece> {
        let mut out = Vec::new();
        let mut at = self.read.front.as_ref().map_or(0, |f| f.block.end);
        let prose = |from: usize, to: usize, out: &mut Vec<Piece>| {
            if let Some(r) = trimmed(&self.text, from, to) {
                out.push(Piece::Prose(r));
            }
        };
        for (i, cell) in self.read.cells.iter().enumerate() {
            prose(at, cell.fence.start, &mut out);
            out.push(Piece::Cell(i));
            at = self.cell_end(i);
        }
        prose(at, self.text.len(), &mut out);
        out
    }

    /// The run cells, by index, in order.
    pub fn runs(&self) -> Vec<usize> {
        (0..self.read.cells.len()).filter(|&i| self.read.cells[i].kind == Kind::Run).collect()
    }

    /// A short hash of a run cell and what it depends on: the code cells,
    /// the run cells before it, and itself. An output block written with
    /// another is stale.
    pub fn hash(&self, cell: usize) -> String {
        let mut h = Fnv::default();
        for (i, c) in self.read.cells.iter().enumerate() {
            let counts = c.kind == Kind::Code || (c.kind == Kind::Run && i <= cell);
            if counts {
                h.write(self.cell_text(i).trim_end().as_bytes());
                h.write(&[0]);
            }
        }
        format!("{:04x}", (h.0 >> 48) as u16)
    }

    /// Whether a run cell's output was written for what the cell and the
    /// code are now: a cell with no output is not stale, only never run.
    pub fn stale(&self, cell: usize) -> bool {
        match &self.read.cells[cell].output {
            Some(o) => o.hash.as_deref() != Some(self.hash(cell).as_str()),
            None => false,
        }
    }

    /// Make a cell's body `body`: the cell, by its index, as the text read
    /// again has it, if it is still a cell there (a fence typed into it can
    /// end it, or start another).
    pub fn set_body(&mut self, cell: usize, body: &str) -> Option<usize> {
        let c = self.read.cells.get(cell)?;
        let start = c.body.start;
        let mut text = self.text.clone();
        text.replace_range(c.body.clone(), body);
        self.replace(text);
        self.read.cells.iter().position(|c| c.body.start == start)
    }

    /// A new, empty cell of `kind` after `after` (and its output), or at
    /// the end of a notebook with no cell chosen: its index.
    pub fn insert_cell(&mut self, after: Option<usize>, kind: Kind, body: &str) -> usize {
        let at = match after {
            Some(i) if i < self.read.cells.len() => self.cell_end(i),
            _ => self.text.len(),
        };
        self.insert_cell_at(at, kind, body)
    }

    /// A new cell of `kind` at `at`, the end of a line: its index. It is
    /// set apart by a blank line from the text before it, and from the text
    /// after it too when that does not start a line of its own (as when a
    /// paragraph is split).
    pub fn insert_cell_at(&mut self, at: usize, kind: Kind, body: &str) -> usize {
        let info = match kind {
            Kind::Code => "idyll",
            Kind::Run => "idyll eval",
            Kind::Sketch => "idyll skip",
        };
        let body = if body.is_empty() || body.ends_with('\n') { body.to_string() } else { format!("{body}\n") };
        let lead = if at == 0 || self.text[..at].ends_with("\n\n") {
            ""
        } else if self.text[..at].ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        };
        let trail = if at == self.text.len() || self.text[at..].starts_with('\n') { "" } else { "\n" };
        let cell = format!("{lead}```{info}\n{body}```\n{trail}");
        let fence_at = at + lead.len();
        let mut text = self.text.clone();
        text.insert_str(at, &cell);
        self.replace(text);
        self.read.cells.iter().position(|c| c.fence.start == fence_at).unwrap_or(0)
    }

    /// Take cell `cell` out, its output block with it, and a blank line
    /// that set it apart: where it was, and the text taken out, which
    /// [`Notebook::put_back`] puts back.
    pub fn remove_cell(&mut self, cell: usize) -> (usize, String) {
        let start = self.read.cells[cell].fence.start;
        let mut end = self.cell_end(cell);
        // (one blank line of the two around it goes with it)
        if self.text[end..].starts_with('\n') && (start == 0 || self.text[..start].ends_with("\n\n")) {
            end += 1;
        }
        let mut text = self.text.clone();
        let removed: String = text.drain(start..end).collect();
        self.replace(text);
        (start, removed)
    }

    /// Put `removed` back at `at`, as [`Notebook::remove_cell`] took it out
    /// (at the start of the line `at` is on, if the text has changed since):
    /// the index of the cell put back.
    pub fn put_back(&mut self, at: usize, removed: &str) -> usize {
        let mut at = at.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        let at = self.text[..at].rfind('\n').map_or(0, |n| n + 1);
        let mut text = self.text.clone();
        text.insert_str(at, removed);
        self.replace(text);
        self.read.cells.iter().position(|c| c.fence.start >= at).unwrap_or(0)
    }

    /// New prose, `with`, at `at` (the end of a line, or of the file), set
    /// apart by blank lines: where it starts.
    pub fn insert_prose_at(&mut self, at: usize, with: &str) -> usize {
        let lead = if at == 0 || self.text[..at].ends_with("\n\n") {
            ""
        } else if self.text[..at].ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        };
        let trail = if self.text[at..].starts_with('\n') || at == self.text.len() { "\n" } else { "\n\n" };
        let mut text = self.text.clone();
        text.insert_str(at, &format!("{lead}{with}{trail}"));
        self.replace(text);
        at + lead.len()
    }

    /// Write `results` (a run cell, the hash it was run at, and what it
    /// came to) into the text as each cell's output block, replacing the
    /// one it had or adding one after it. A cell never closed gets none.
    /// Whether anything changed.
    pub fn set_outputs(&mut self, results: &[(usize, String, String)]) -> bool {
        let mut edits: Vec<(Range<usize>, String)> = Vec::new();
        for (cell, hash, said) in results {
            let Some(c) = self.read.cells.get(*cell) else { continue };
            if c.kind != Kind::Run || c.body.end >= self.text.len() {
                continue;
            }
            let block = output_block(hash, said);
            match &c.output {
                Some(o) => edits.push((o.block.clone(), block)),
                None => {
                    let at = self.closing_end(*cell);
                    // (after a line break, if the file ended at the fence)
                    let lead = if self.text[..at].ends_with('\n') { "\n" } else { "\n\n" };
                    edits.push((at..at, format!("{lead}{block}")));
                }
            }
        }
        if edits.is_empty() {
            return false;
        }
        edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
        let mut text = self.text.clone();
        for (range, with) in edits {
            text.replace_range(range, &with);
        }
        let changed = text != self.text;
        self.replace(text);
        changed
    }
}

/// An output block: its fences long enough that nothing in it closes it,
/// and its line break after.
fn output_block(hash: &str, said: &str) -> String {
    let longest = said.lines().map(|l| l.trim_start().bytes().take_while(|&b| b == b'`').count()).max().unwrap_or(0);
    let fence = "`".repeat((longest + 1).max(3));
    let said = said.trim_end_matches('\n');
    if said.is_empty() { format!("{fence}output {hash}\n{fence}\n") } else { format!("{fence}output {hash}\n{said}\n{fence}\n") }
}

/// `from..to` of `text` without the blank lines at either end, if anything
/// is left.
fn trimmed(text: &str, from: usize, to: usize) -> Option<Range<usize>> {
    let s = &text[from..to];
    let lead = s.len() - s.trim_start_matches(['\n', '\r', ' ', '\t']).len();
    // back to the start of the first line that is not blank
    let start = from + s[..lead].rfind('\n').map_or(0, |i| i + 1);
    let end = from + s.trim_end().len();
    (end > start).then_some(start..end)
}

/// FNV-1a, 64 bits: stable from one build to the next, as the hash an
/// output block is written with has to be.
struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Fnv {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
}

impl Fnv {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stand_in_is_never_saved_over_its_file_nor_read_from_it() {
        let file = std::env::temp_dir().join(format!("idyll-stand-in-{}.idl", std::process::id()));
        std::fs::write(&file, "x = 1\n").expect("written");
        let mut n = Notebook::stand_in(&file);
        n.replace("# Not this\n".to_string());
        assert!(n.save().is_err());
        assert!(!n.reload());
        assert_eq!(std::fs::read_to_string(&file).expect("there"), "x = 1\n");
        let _ = std::fs::remove_file(&file);
    }

    const COLLATZ: &str = "+++\ntitle = \"Collatz\"\n+++\n# Steps\n\nHow many steps:\n\n```idyll\nsteps : Int -> Int\nsteps n = n\n```\n\n27 is slow.\n\n```idyll eval id=slow\nsteps 27\n```\n\n```output 0000\n27 : Int\n```\n\nThe end.\n";

    fn book(text: &str) -> Notebook {
        Notebook::new(Path::new("Collatz.lidl"), text.to_string())
    }

    #[test]
    fn prose_and_cells_are_cut_apart_with_the_output_kept_with_its_cell() {
        let nb = book(COLLATZ);
        let pieces = nb.pieces();
        let shown: Vec<String> = pieces
            .iter()
            .map(|p| match p {
                Piece::Prose(r) => format!("prose {:?}", &nb.text[r.clone()]),
                Piece::Cell(i) => format!("cell {:?}", nb.cell_text(*i)),
            })
            .collect();
        assert_eq!(
            shown,
            [
                "prose \"# Steps\\n\\nHow many steps:\"",
                "cell \"steps : Int -> Int\\nsteps n = n\\n\"",
                "prose \"27 is slow.\"",
                "cell \"steps 27\\n\"",
                "prose \"The end.\"",
            ]
        );
        assert_eq!(nb.title(), "Collatz");
        assert_eq!(nb.output_text(1), Some("27 : Int\n"));
    }

    #[test]
    fn an_output_is_replaced_where_there_is_one_and_added_where_there_is_none() {
        let mut nb = book(COLLATZ);
        let hash = nb.hash(1);
        assert!(nb.stale(1), "written at another hash");
        assert!(nb.set_outputs(&[(1, hash.clone(), "27 : Int".into())]));
        assert!(nb.text.contains(&format!("```output {hash}\n27 : Int\n```\n\nThe end.")), "{}", nb.text);
        assert!(!nb.stale(1));

        let mut fresh = book("# A\n\n```idyll eval\n1 + 1\n```\n");
        let hash = fresh.hash(0);
        assert!(!fresh.stale(0), "never run is not stale");
        fresh.set_outputs(&[(0, hash.clone(), "2 : Int\n".into())]);
        assert_eq!(fresh.text, format!("# A\n\n```idyll eval\n1 + 1\n```\n\n```output {hash}\n2 : Int\n```\n"));
        assert_eq!(fresh.output_text(0), Some("2 : Int\n"));
    }

    #[test]
    fn a_change_to_the_code_makes_an_output_stale_and_one_to_prose_does_not() {
        let mut nb = book(COLLATZ);
        let hash = nb.hash(1);
        nb.set_outputs(&[(1, hash, "27 : Int".into())]);
        let prose = nb.text.replace("27 is slow.", "27 is very slow.");
        nb.replace(prose);
        assert!(!nb.stale(1));
        let code = nb.text.replace("steps n = n", "steps n = n + 0");
        nb.replace(code);
        assert!(nb.stale(1));
    }

    #[test]
    fn an_output_with_a_fence_in_it_gets_a_longer_one() {
        assert_eq!(output_block("ab12", "```\nx\n"), "````output ab12\n```\nx\n````\n");
    }

    #[test]
    fn a_cell_is_added_after_the_chosen_one_and_its_output() {
        let mut nb = book(COLLATZ);
        let i = nb.insert_cell(Some(1), Kind::Code, "x = 1");
        assert_eq!(i, 2);
        assert_eq!(nb.cell_text(2), "x = 1\n");
        assert!(nb.text.contains("```output 0000\n27 : Int\n```\n\n```idyll\nx = 1\n```\n\nThe end."), "{}", nb.text);
        let mut empty = book("");
        assert_eq!(empty.insert_cell(None, Kind::Run, ""), 0);
        assert_eq!(empty.text, "```idyll eval\n```\n");
    }

    #[test]
    fn a_cell_inserted_mid_paragraph_is_set_apart() {
        // at the end of `One.`, before its line break or after it
        for at in [4, 5] {
            let mut nb = book("One.\nTwo.\n");
            assert_eq!(nb.insert_cell_at(at, Kind::Code, ""), 0);
            assert_eq!(nb.text, "One.\n\n```idyll\n```\n\nTwo.\n", "at {at}");
        }
    }

    #[test]
    fn a_body_set_keeps_the_cell() {
        let mut nb = book(COLLATZ);
        assert_eq!(nb.set_body(1, "steps 9\n"), Some(1));
        assert_eq!(nb.cell_text(1), "steps 9\n");
        assert_eq!(nb.output_text(1), Some("27 : Int\n"));
    }

    #[test]
    fn a_new_notebook_is_named_from_its_file() {
        let nb = book(&starter(Path::new("dir/Collatz.lidl")));
        assert_eq!(nb.title(), "Collatz");
        assert_eq!(nb.cells().len(), 1);
    }
}
