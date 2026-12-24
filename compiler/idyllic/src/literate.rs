//! **Literate Idyll**: a module written as a Markdown document, `Name.lidl`
//! beside `Name.idl`, with its code in fenced blocks.
//!
//! A fence whose info string starts with the word `idyll` is a *cell*:
//!
//! - ```` ```idyll ```` is code, part of the module's text;
//! - ```` ```idyll eval ```` is a run cell, an entry run against the module
//!   (as one typed at `idyll repl` is), whose result is kept in the
//!   ```` ```output ```` block that follows it; it is not part of the module;
//! - ```` ```idyll skip ```` is a sketch: shown as Idyll, never compiled.
//!
//! After the kind a cell may carry `key=value` attributes: `id=name`, a name
//! for it that stays put, and `timeout=60s`, how long a run of it may take.
//! Everything else in the file is prose, fences in other languages too, and
//! a file may open with TOML front matter between two `+++` lines.
//!
//! How it compiles: [`read`] gives the file's text with every byte that is
//! not in a code cell made a space (line breaks kept), so a byte offset, a
//! line and a column are the same in the module as in the file, and what is
//! left is ordinary Idyll, read by the passes as any other module is. That is
//! also why a cell has to start at column 0: inside a Markdown list its
//! lines would be indented, and the module would be too. The compiler reads
//! every `.lidl` file so ([`code`]), keeping the file's own text for its
//! messages; a tool that reads a module's text itself does the same.
//!
//! The design is the notebook IDE's: a notebook is a literate module.

use std::borrow::Cow;
use std::ops::Range;
use std::path::Path;

/// The extension of a literate module's file.
pub const EXTENSION: &str = "lidl";

/// Whether `path` names a literate module's file.
pub fn is_literate(path: impl AsRef<Path>) -> bool {
    path.as_ref().extension().is_some_and(|e| e == EXTENSION)
}

/// Whether `path` names a module's file: `.idl`, or literate `.lidl`.
pub fn is_module_file(path: impl AsRef<Path>) -> bool {
    path.as_ref().extension().is_some_and(|e| e == "idl" || e == EXTENSION)
}

/// The Idyll in `text`, the text of the file named `file`: the text itself
/// for a `.idl` file, and its code cells, blanked around ([`read`]), for a
/// literate one. Offsets in the one are offsets in the other.
pub fn code<'t>(file: &str, text: &'t str) -> Cow<'t, str> {
    if is_literate(file) { Cow::Owned(read(text).code) } else { Cow::Borrowed(text) }
}

/// What a cell is, from the word after `idyll` in its info string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// ```` ```idyll ````: part of the module.
    Code,
    /// ```` ```idyll eval ````: run against the module, its result kept.
    Run,
    /// ```` ```idyll skip ````: never compiled.
    Sketch,
}

/// One cell of a literate file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub kind: Kind,
    /// `id=name`
    pub id: Option<String>,
    /// `timeout=60s`, in milliseconds
    pub timeout: Option<u64>,
    /// its opening fence's line, without the line break
    pub fence: Range<usize>,
    /// what is between its fences, from the start of the line after the
    /// opening one to the start of the closing one's (or the end of the file,
    /// for a cell that is never closed)
    pub body: Range<usize>,
    /// for a run cell, the output block after it, if it has one
    pub output: Option<OutputBlock>,
}

/// The ```` ```output ```` block that follows a run cell: its result, as the
/// last run wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputBlock {
    /// the word after `output`: a short hash of the cell and what it
    /// depended on, so that a result left stale can be shown as stale
    pub hash: Option<String>,
    /// the whole block, fences included
    pub block: Range<usize>,
    /// what is between its fences
    pub body: Range<usize>,
}

/// The front matter: TOML between `+++` lines, opening the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontMatter {
    /// the whole of it, both `+++` lines included
    pub block: Range<usize>,
    /// what is between the `+++` lines
    pub body: Range<usize>,
    /// a `[dependencies]` table's header, if it has one: a notebook's own
    /// dependencies, which a module of a package may not have
    pub dependencies: Option<Range<usize>>,
}

/// Something wrong with a literate file's Markdown, rather than its Idyll.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub message: String,
    /// where: what the label is under
    pub span: Range<usize>,
    pub label: String,
    /// an error, or only a warning
    pub error: bool,
}

/// A literate file, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Literate {
    /// the module's text: the file's, with everything outside a code cell
    /// made spaces
    pub code: String,
    /// every cell, in order: code, run cells and sketches
    pub cells: Vec<Cell>,
    pub front: Option<FrontMatter>,
    pub problems: Vec<Problem>,
}

impl Literate {
    /// The text of what is between a cell's fences (or an output block's).
    pub fn text<'t>(&self, file: &'t str, body: &Range<usize>) -> &'t str {
        &file[body.clone()]
    }

    /// The run cells, in order.
    pub fn runs(&self) -> impl Iterator<Item = &Cell> {
        self.cells.iter().filter(|c| c.kind == Kind::Run)
    }
}

/// A fence that opens a block: its character, how many, and its info string.
struct Fence<'t> {
    char: u8,
    count: usize,
    indent: usize,
    info: &'t str,
}

/// The fence `line` opens, if it opens one: up to three spaces, and three or
/// more backticks or tildes (a backtick fence's info string has no backtick
/// in it), as CommonMark has it. `any_indent` takes any number of spaces, to
/// tell a cell written in the wrong place from prose.
fn opening(line: &str, any_indent: bool) -> Option<Fence<'_>> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 && !any_indent {
        return None;
    }
    let rest = &line[indent..];
    let char = *rest.as_bytes().first()?;
    if char != b'`' && char != b'~' {
        return None;
    }
    let count = rest.bytes().take_while(|&b| b == char).count();
    if count < 3 {
        return None;
    }
    let info = rest[count..].trim();
    if char == b'`' && info.contains('`') {
        return None;
    }
    Some(Fence { char, count, indent, info })
}

/// Whether `line` closes a block `open` opened: the same character, at least
/// as many, and nothing after but spaces.
fn closes(line: &str, open: &Fence<'_>) -> bool {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return false;
    }
    let rest = &line[indent..];
    let count = rest.bytes().take_while(|&b| b == open.char).count();
    count >= open.count && rest[count..].trim().is_empty()
}

/// The lines of `text`: each one's start, its end before its line break (and
/// any `\r`), and where the next starts.
fn lines(text: &str) -> Vec<(usize, usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let next = text[start..].find('\n').map_or(text.len(), |i| start + i + 1);
        let end = if text[..next].ends_with('\n') { next - 1 } else { next };
        let end = if text[start..end].ends_with('\r') { end - 1 } else { end };
        out.push((start, end, next));
        start = next;
    }
    out
}

/// What the words after `idyll` say a cell is: its kind and attributes.
struct Info {
    kind: Kind,
    id: Option<String>,
    timeout: Option<u64>,
}

/// Read an info string's words after `idyll`, `words` starting at `at` in
/// the file. What is wrong is said, and left out.
fn info(words: &str, at: usize, problems: &mut Vec<Problem>) -> Info {
    let mut info = Info { kind: Kind::Code, id: None, timeout: None };
    let mut first = true;
    let mut offset = 0;
    for word in words.split_whitespace() {
        let start = at + offset + words[offset..].find(word).unwrap_or(0);
        offset = start - at + word.len();
        let span = start..start + word.len();
        let mut problem = |message: String, label: &str| {
            problems.push(Problem { message, span: span.clone(), label: label.to_string(), error: true })
        };
        let kind_here = std::mem::replace(&mut first, false);
        match word.split_once('=') {
            None if kind_here => match word {
                "eval" => info.kind = Kind::Run,
                "skip" => info.kind = Kind::Sketch,
                _ => {
                    // (and compiled as nothing, rather than read for what it
                    // may not be)
                    info.kind = Kind::Sketch;
                    problem(
                        format!("`{word}` is not a kind of cell: a cell is ```idyll (code), ```idyll eval (run) or ```idyll skip (a sketch)"),
                        "not a kind of cell",
                    )
                }
            },
            None => problem(format!("`{word}` is not an attribute: a cell's attributes are written `key=value`, after its kind"), "not `key=value`"),
            Some(("id", name)) if is_id(name) => info.id = Some(name.to_string()),
            Some(("id", _)) => problem(
                "a cell's `id` is a name: letters, digits, `-` and `_`, starting with a letter".to_string(),
                "not a name",
            ),
            Some(("timeout", time)) => match millis(time) {
                Some(ms) => info.timeout = Some(ms),
                None => problem(format!("`{time}` is not a length of time: write it as `60s`, `500ms` or `2m`"), "not a length of time"),
            },
            Some((key, _)) => problem(format!("a cell has no attribute `{key}`: its attributes are `id` and `timeout`"), "no such attribute"),
        }
    }
    info
}

/// A cell's name: a letter, then letters, digits, `-` and `_`.
fn is_id(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// `500ms`, `60s` or `2m`, in milliseconds.
fn millis(time: &str) -> Option<u64> {
    let (digits, scale) = if let Some(d) = time.strip_suffix("ms") {
        (d, 1)
    } else if let Some(d) = time.strip_suffix('s') {
        (d, 1000)
    } else if let Some(d) = time.strip_suffix('m') {
        (d, 60_000)
    } else {
        return None;
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u64>().ok()?.checked_mul(scale)
}

/// The front matter, if the file opens with a `+++` line: through the next
/// `+++` line, or to the end of the file if there is none (which is said).
fn front_matter(text: &str, lines: &[(usize, usize, usize)], problems: &mut Vec<Problem>) -> Option<(FrontMatter, usize)> {
    let is_fence = |&(s, e, _): &(usize, usize, usize)| text[s..e].trim_start_matches('\u{feff}').trim_end() == "+++";
    let first = lines.first().filter(|l| is_fence(l))?;
    let close = lines.iter().skip(1).position(is_fence).map(|i| i + 1);
    let (body_end, end, used) = match close {
        Some(i) => (lines[i].0, lines[i].2, i + 1),
        None => {
            problems.push(Problem {
                message: "the front matter is never closed: it ends at a line of `+++`, as it starts".to_string(),
                span: first.0..first.1,
                label: "opened here".to_string(),
                error: true,
            });
            (text.len(), text.len(), lines.len())
        }
    };
    let body = first.2.min(body_end)..body_end;
    let mut dependencies = None;
    for &(s, e, _) in &lines[1..used.min(lines.len())] {
        if s >= body.end {
            break;
        }
        let line = text[s..e].trim();
        if line == "[dependencies]" {
            dependencies = Some(s..e);
        } else if let Some((key, _)) = line.split_once('=').filter(|_| !line.starts_with('#') && !line.starts_with('[')) {
            let key = key.trim();
            let in_table = text[body.start..s].lines().any(|l| l.trim().starts_with('['));
            if !in_table && key != "title" && key != "defer" {
                problems.push(Problem {
                    message: format!("the front matter has no `{key}`: it holds `title`, `defer` and a notebook's `[dependencies]`"),
                    span: s..s + text[s..e].find(key).unwrap_or(0) + key.len(),
                    label: "not known".to_string(),
                    error: false,
                });
            }
        }
    }
    Some((FrontMatter { block: first.0..end, body, dependencies }, used))
}

/// Read a literate file: its cells, its front matter, what is wrong with its
/// Markdown, and its code, which is `text` with every byte outside a code
/// cell's body made a space, line breaks kept.
pub fn read(text: &str) -> Literate {
    let lines = lines(text);
    let mut problems = Vec::new();
    let (front, mut i) = match front_matter(text, &lines, &mut problems) {
        Some((front, used)) => (Some(front), used),
        None => (None, 0),
    };
    let mut cells: Vec<Cell> = Vec::new();
    // the end of the last run cell, while nothing but blank lines follows it:
    // where an output block may start and still be its
    let mut after_run: Option<usize> = None;
    while i < lines.len() {
        let (start, end, _) = lines[i];
        let line = &text[start..end];
        let Some(fence) = opening(line, true) else {
            if !line.trim().is_empty() {
                after_run = None;
            }
            i += 1;
            continue;
        };
        let word = fence.info.split_whitespace().next().unwrap_or("");
        let cell = word == "idyll";
        if fence.indent > 3 && !cell {
            // an indented line, and so prose (or an indented code block)
            after_run = None;
            i += 1;
            continue;
        }
        // the block: to its closing fence, or the end of the file
        let close = (i + 1..lines.len()).find(|&j| closes(&text[lines[j].0..lines[j].1], &fence));
        let body = lines[i].2..close.map_or(text.len(), |j| lines[j].0);
        let block_end = close.map_or(text.len(), |j| lines[j].2);
        let next = close.map_or(lines.len(), |j| j + 1);
        if cell && fence.indent > 0 {
            problems.push(Problem {
                message: "a cell starts at column 0, not indented or inside a list, so that its columns are the module's".to_string(),
                span: start..end,
                label: "indented".to_string(),
                error: true,
            });
            after_run = None;
        } else if cell {
            let words_at = start + fence.indent + fence.count + line[fence.indent + fence.count..].find("idyll").unwrap_or(0) + "idyll".len();
            let read = info(&text[words_at..end], words_at, &mut problems);
            if close.is_none() {
                problems.push(Problem {
                    message: "this cell is never closed, so the rest of the file is in it".to_string(),
                    span: start..end,
                    label: "opened here".to_string(),
                    error: false,
                });
            }
            after_run = (read.kind == Kind::Run).then_some(cells.len());
            cells.push(Cell { kind: read.kind, id: read.id, timeout: read.timeout, fence: start..end, body, output: None });
        } else if word == "output" && fence.indent == 0 {
            if let Some(run) = after_run.take() {
                let hash = fence.info.split_whitespace().nth(1).map(str::to_string);
                cells[run].output = Some(OutputBlock { hash, block: start..block_end, body });
            }
        } else {
            after_run = None;
        }
        i = next;
    }
    // the same id twice is two cells a link or a tool cannot tell apart
    for (n, cell) in cells.iter().enumerate() {
        let Some(id) = &cell.id else { continue };
        if cells[..n].iter().any(|c| c.id.as_ref() == Some(id)) {
            problems.push(Problem {
                message: format!("two cells are called `{id}`: a cell's id names one cell"),
                span: cell.fence.clone(),
                label: "a second cell of that id".to_string(),
                error: true,
            });
        }
    }
    let mut code = text.as_bytes().to_vec();
    let mut keep = cells.iter().filter(|c| c.kind == Kind::Code).map(|c| c.body.clone()).peekable();
    let mut at = 0;
    while at < code.len() {
        if keep.peek().is_some_and(|body| at >= body.start) {
            at = keep.next().map_or(at, |body| body.end.max(at));
            continue;
        }
        let stop = keep.peek().map_or(code.len(), |b| b.start);
        for b in &mut code[at..stop] {
            if *b != b'\n' && *b != b'\r' {
                *b = b' ';
            }
        }
        at = stop;
    }
    let code = String::from_utf8(code).expect("only whole characters are blanked, each to spaces");
    Literate { code, cells, front, problems }
}

/// `text`, a literate file's, with each code cell's body made what `f`
/// makes of it, and the rest of the file as it is: how `idyll fmt` sets a
/// literate module out, its prose, run cells and sketches left alone. What
/// `f` says is wrong with a cell is moved to where the cell is in the file.
pub fn map_code(
    text: &str,
    mut f: impl FnMut(&str) -> Result<String, Vec<idyllic_diagnostics::Diagnostic>>,
) -> Result<String, Vec<idyllic_diagnostics::Diagnostic>> {
    let mut out = String::with_capacity(text.len());
    let mut problems = Vec::new();
    let mut at = 0;
    for cell in read(text).cells.iter().filter(|c| c.kind == Kind::Code) {
        out.push_str(&text[at..cell.body.start]);
        let body = &text[cell.body.clone()];
        match f(body) {
            // (a cell's body ends at the start of its closing fence's line)
            Ok(made) if !made.is_empty() && !made.ends_with('\n') && cell.body.end < text.len() => {
                out.push_str(&made);
                out.push('\n');
            }
            Ok(made) => out.push_str(&made),
            Err(said) => {
                problems.extend(said.into_iter().map(|d| d.shifted(cell.body.start)));
                out.push_str(body);
            }
        }
        at = cell.body.end;
    }
    out.push_str(&text[at..]);
    if problems.is_empty() { Ok(out) } else { Err(problems) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = "+++\ntitle = \"Collatz\"\n+++\n# Steps\n\nHow many steps:\n\n```idyll\nsteps : Int -> Int\nsteps n = n\n```\n\n27 is the famous slow one.\n\n```idyll eval id=slow\nsteps 27\n```\n\n```output 9c1e\n27 : Int\n```\n\n```idyll skip\nnot total yet\n```\n";

    #[test]
    fn blanks_all_but_code_keeping_offsets() {
        let lit = read(EXAMPLE);
        assert_eq!(lit.code.len(), EXAMPLE.len());
        assert_eq!(lit.code.lines().count(), EXAMPLE.lines().count());
        let kept: Vec<&str> = lit.code.lines().map(str::trim_end).filter(|l| !l.is_empty()).collect();
        assert_eq!(kept, ["steps : Int -> Int", "steps n = n"]);
        let at = EXAMPLE.find("steps n").unwrap();
        assert_eq!(&lit.code[at..at + 7], "steps n");
        assert!(lit.problems.is_empty(), "{:?}", lit.problems);
    }

    #[test]
    fn reads_cells_and_their_outputs() {
        let lit = read(EXAMPLE);
        let kinds: Vec<Kind> = lit.cells.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, [Kind::Code, Kind::Run, Kind::Sketch]);
        let run = &lit.cells[1];
        assert_eq!(run.id.as_deref(), Some("slow"));
        assert_eq!(lit.text(EXAMPLE, &run.body), "steps 27\n");
        let out = run.output.as_ref().expect("an output block");
        assert_eq!(out.hash.as_deref(), Some("9c1e"));
        assert_eq!(&EXAMPLE[out.body.clone()], "27 : Int\n");
        assert!(lit.front.as_ref().is_some_and(|f| &EXAMPLE[f.body.clone()] == "title = \"Collatz\"\n"));
    }

    #[test]
    fn other_fences_are_prose_and_hide_what_looks_like_a_cell() {
        let text = "````markdown\n```idyll\nx = 1\n```\n````\n~~~ idyll\ny = 2\n~~~\n";
        let lit = read(text);
        assert_eq!(lit.cells.len(), 1);
        assert_eq!(lit.code.trim(), "y = 2");
        assert!(lit.problems.is_empty());
    }

    #[test]
    fn a_closing_fence_is_as_long_as_its_opening() {
        let text = "````idyll\nx = \"```\"\n```\ny = 1\n````\n";
        let lit = read(text);
        assert_eq!(lit.code.split_whitespace().collect::<Vec<_>>(), ["x", "=", "\"```\"", "```", "y", "=", "1"]);
    }

    #[test]
    fn says_what_is_wrong() {
        let text = "- a list\n  ```idyll\n  x = 1\n  ```\n```idyll run id=1x size=3\n```\n```idyll id=a\n```\n```idyll id=a\n```\n```idyll eval timeout=soon\n";
        let lit = read(text);
        let messages: Vec<&str> = lit.problems.iter().map(|p| p.label.as_str()).collect();
        assert_eq!(
            messages,
            ["indented", "not a kind of cell", "not a name", "no such attribute", "not a length of time", "opened here", "a second cell of that id"]
        );
        assert!(!lit.code.contains("x = 1"), "an indented cell is not code");
        let span = &lit.problems[1].span;
        assert_eq!(&text[span.clone()], "run");
    }

    #[test]
    fn an_output_block_is_a_run_cells_only_when_it_follows_one() {
        let text = "```idyll eval\n1\n```\nprose\n```output 1\n1 : Int\n```\n";
        assert_eq!(read(text).cells[0].output, None);
    }

    #[test]
    fn front_matter_with_dependencies_and_unknown_keys() {
        let text = "+++\ntitle = \"x\"\ncolour = \"red\"\n[dependencies]\nFoo = \"1\"\n+++\n```idyll\nx = 1\n```\n";
        let lit = read(text);
        let front = lit.front.expect("front matter");
        assert_eq!(&text[front.dependencies.expect("a table")], "[dependencies]");
        assert_eq!(lit.problems.len(), 1);
        assert!(!lit.problems[0].error);
        assert_eq!(&text[lit.problems[0].span.clone()], "colour");
        assert!(read("+++\ntitle = \"x\"\n").problems[0].error, "an unclosed front matter is wrong");
    }

    #[test]
    fn blanks_whole_characters_and_keeps_line_breaks() {
        let text = "é\r\n```idyll\r\nx = 1\r\n```\r\n—\n";
        let lit = read(text);
        assert_eq!(lit.code.len(), text.len());
        assert_eq!(lit.code, "  \r\n        \r\nx = 1\r\n   \r\n   \n");
    }

    #[test]
    fn maps_only_code_cells() {
        let text = "Prose x=1\n```idyll\nx=1\n```\n```idyll eval\nx=1\n```\n";
        let out = map_code(text, |c| Ok(c.replace('=', " = ")));
        assert_eq!(out, Ok("Prose x=1\n```idyll\nx = 1\n```\n```idyll eval\nx=1\n```\n".to_string()));
        let failed = map_code(text, |_| Err(vec![idyllic_diagnostics::Diagnostic::error("no").label(idyllic_span::Span::new(0, 1), "here")]));
        assert_eq!(failed.unwrap_err()[0].primary_span(), idyllic_span::Span::new(19, 20));
    }

    #[test]
    fn times() {
        assert_eq!(millis("60s"), Some(60_000));
        assert_eq!(millis("500ms"), Some(500));
        assert_eq!(millis("2m"), Some(120_000));
        assert_eq!(millis("s"), None);
        assert_eq!(millis("1.5s"), None);
    }
}
