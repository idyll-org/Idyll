//! **The tour** in the notebook: the line REPL's tour ([`crate::tour`]),
//! a notebook a section. Each step is a `##` heading, its text as prose,
//! and its examples as cells: one that declares something a code cell, an
//! expression an `eval` cell, and one the checker turns down an `eval`
//! cell after a line saying what it is turned down with, so that running
//! it shows the error.
//!
//! A section's notebook is written into `Tour` in the notebooks folder the
//! first time it is opened, as a lesson is into `Learn`, and is the
//! reader's from then on.

use crate::finder::truncate;
use crate::tour::{Example, Section, Step, STEPS};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};
use ratatui::Frame;
use std::path::{Path, PathBuf};

/// The file a section's notebook is written to: its number and its title,
/// `1-basics.lidl`.
pub fn file(section: Section) -> String {
    let n = Section::ALL.iter().position(|&s| s == section).unwrap_or(0) + 1;
    format!("{n}-{}.lidl", section.title().trim_start_matches("the ").replace(' ', "-"))
}

/// The steps of a section, with where each is in the tour.
fn steps_of(section: Section) -> impl Iterator<Item = (usize, &'static Step)> {
    STEPS.iter().enumerate().filter(move |(_, s)| s.section == section)
}

/// A section's notebook: a heading, how to take the tour, and each step.
pub fn text(section: Section) -> String {
    let title = format!("The tour: {}", section.title());
    let mut out = format!("+++\ntitle = \"{title}\"\n+++\n# {title}\n\n");
    out.push_str(INTRO);
    for (_, step) in steps_of(section) {
        out.push_str(&format!("\n## {}\n\n", step.title));
        let words = IN_THE_NOTEBOOK.iter().find(|(title, _)| *title == step.title).map_or(step.text, |(_, words)| *words);
        for line in words {
            out.push_str(line);
            out.push('\n');
        }
        for ex in step.examples {
            out.push('\n');
            match ex.rejected_with {
                Some(headline) => out.push_str(&format!("The checker turns this down (`{headline}`):\n\n```idyll eval\n{}\n```\n", ex.source)),
                None if is_run(ex) => out.push_str(&format!("```idyll eval\n{}\n```\n", ex.source)),
                None => out.push_str(&format!("```idyll\n{}\n```\n", ex.source)),
            }
        }
    }
    out
}

/// What a step whose words are about the line REPL says in the notebook
/// instead, by its title: the same, the notebook's way.
const IN_THE_NOTEBOOK: &[(&str, &[&str])] = &[
    (
        "Expressions",
        &[
            "An `eval` cell is run with `Space r`, and what it comes to is written under it, as `value : type`.",
            "",
            "The try box at the bottom (`Tab`) does the same with what you type in it, on `Enter`, and says the type as you type.",
        ],
    ),
    (
        "Asking the REPL",
        &[
            "`:t E`, at the prompt (`:`), checks an entry without running it; the try box says the type of what is in it as you type. `Space F` (or `Ctrl-f`) looks for a declaration by name, or by a type as Hoogle does: `Int -> String` finds `showInt`. `?` and a type there looks for a term of it, showing only what the checker accepts: `? {a : Type} -> a -> a` finds `\\x -> x`.",
            "",
            "`Space i` shows the cell the cursor is in at every stage of the compiler, from tokens to Cut, which Idyll's runtimes run, and `:ir E` at the prompt shows `E`. Run one of these, then try `Space i` on it.",
        ],
    ),
    (
        "Functions",
        &[
            "A function is written `\\x -> body`, with the parameter's type in parentheses. Application is juxtaposition: `f x`, no brackets.",
            "",
            "A function has no value worth printing, so its output is just its type.",
        ],
    ),
    (
        "Definitions",
        &[
            "At the top level, a definition is an equation with no keyword, as in Haskell, and its signature goes on a line of its own. A notebook's code cells are one module: a definition in one is in scope in every cell, those above it too, and at the prompt and in the try box.",
        ],
    ),
    (
        "Let and layout",
        &["`let` binds local names. Layout is significant, as in Haskell: the bindings of a `let` line up in a column, and `in` ends them."],
    ),
    (
        "Packages",
        &[
            "A package is a directory with `src/`: `src/Main.idl` is its root, and `src/Math.idl` is the module `Math`, which another module reaches with `use App.Math (double)`, `use Math as M` (then `M.double`), or `App.Math.double` written in full. A name is private to its module until it says `@pub(pkg)`, or `@pub` for other packages too. A notebook is one module, and sees the package it is in; `idyll run dir` builds and runs a package. Here, the prelude's own `List`, in full:",
        ],
    ),
    (
        "The standard library",
        &[
            "Every package has `Std`, the standard library, and needs no line in `Idyll.toml` for it; nothing of it is in scope until a `use` brings it. `Std.Collections` has lists, `Vec`s whose length is in their type, arrays, mutable arrays, an RRB `Vector`, and maps and sets, in order (`Map`, `Set`) or hashed (`HashMap`); `Std.Num` has integers, naturals with proofs about them, and `Fin` indices; and there are equality, `Maybe`, `Result`, `Either`, pairs and dependent pairs, sorting, strings, files, and effects for exceptions, state and generators. `Space F` and `Std.` lists it all.",
        ],
    ),
];

/// Whether an example is an `eval` cell, rather than a code cell: an
/// expression, one the checker turns down, or declarations that start
/// with `@linear`, which makes `1` the default of the entry it starts
/// (and would of the whole notebook, in its code).
fn is_run(ex: &Example) -> bool {
    ex.rejected_with.is_some() || !declares(ex.source) || ex.source.starts_with("@linear")
}

/// What `Space T t` can put in the try box at step `n`: the step's
/// examples of one line that its `eval` cells hold (one that declares
/// something is in a code cell already, and entered again would declare it
/// over), but those that use a name only an `eval` cell declares, as a
/// declaration that starts with `@linear` is, which the try box does not
/// see; or why there are none to put there.
pub fn offered(n: usize) -> Result<Vec<&'static str>, String> {
    let step = STEPS.get(n).ok_or("there is no such step")?;
    let seen: Vec<&Example> = steps_of(step.section).take_while(|(k, _)| *k <= n).flat_map(|(_, s)| s.examples).collect();
    offered_of(step.examples, &seen)
}

/// The same, of a step with `examples`, `seen` being those of its section
/// up to it, its own among them.
fn offered_of(examples: &[Example], seen: &[&Example]) -> Result<Vec<&'static str>, String> {
    let short: Vec<&Example> = examples.iter().filter(|ex| !ex.source.contains('\n') && is_run(ex)).collect();
    if short.is_empty() {
        return Err("this step's examples are in its cells: Space r runs the eval cell the cursor is in".into());
    }
    let unseen: Vec<&str> = seen.iter().filter(|ex| ex.rejected_with.is_none() && is_run(ex) && declares(ex.source)).flat_map(|ex| named(ex.source)).collect();
    let uses = |source: &str| unseen.iter().copied().find(|name| source.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '\'')).any(|w| w == *name));
    let offered: Vec<&str> = short.iter().map(|ex| ex.source).filter(|s| uses(s).is_none()).collect();
    match short.iter().find_map(|ex| uses(ex.source)) {
        Some(name) if offered.is_empty() => Err(format!("this step's examples use `{name}`, which an eval cell declares and the try box does not see: Space r runs them in their cells")),
        _ => Ok(offered),
    }
}

/// The names a declaration's signatures give, `app` of `app : ...`.
fn named(source: &str) -> impl Iterator<Item = &str> {
    source.lines().filter(|l| !l.starts_with(['@', ' '])).filter_map(|l| l.split_once(" : ")).map(|(name, _)| name.trim()).filter(|name| !name.is_empty() && !name.contains(' '))
}

/// What each section's notebook says first, of how to take the tour.
const INTRO: &str = "Each step is a heading, with code to read and run: `Space T n` goes on \
to the next step, and `Space T p` back. `Space r` runs the `eval` cell the cursor \
is in, and `Space R` every one. `Tab` goes to the try box at the bottom: type \
anything there, and `Enter` runs it (`Space T t` puts the step's next example \
in it).\n";

/// Where the tour's notebooks are written: `Tour` in the notebooks folder.
pub fn folder() -> Option<PathBuf> {
    crate::user_dirs::notebooks_dir().map(|d| d.join("Tour"))
}

/// A section's notebook, written into `folder` the first time.
pub fn open_in(folder: &Path, section: Section) -> std::io::Result<PathBuf> {
    let path = folder.join(file(section));
    if !super::doc::taken(&path) {
        std::fs::create_dir_all(folder)?;
        super::doc::make(&path, &text(section))?;
    }
    Ok(path)
}

/// Which section the notebook at `path` is, if it is one: a section's
/// file, in the tour's folder ([`folder`]).
pub fn section_at(path: &Path) -> Option<Section> {
    section_in(path, folder().as_deref())
}

/// The same, with the tour's folder `folder`: a folder elsewhere that is
/// also called `Tour` is not it.
pub fn section_in(path: &Path, folder: Option<&Path>) -> Option<Section> {
    let name = path.file_name()?.to_str()?;
    let (parent, folder) = (path.parent()?, folder?);
    let same = parent == folder || parent.canonicalize().is_ok_and(|p| folder.canonicalize().is_ok_and(|f| p == f));
    Section::ALL.into_iter().find(|&s| same && file(s) == name)
}

/// Where step `n`'s heading is in `text`, a section's notebook, if it is
/// there.
pub fn heading_in(text: &str, n: usize) -> Option<usize> {
    let heading = format!("## {}", STEPS.get(n)?.title);
    lines(text).find(|(_, line)| *line == heading).map(|(at, _)| at)
}

/// Which step byte `at` of `text`, `section`'s notebook, is in: the one
/// whose heading is the last before it, or the section's first.
pub fn step_at(text: &str, section: Section, at: usize) -> Option<usize> {
    let first = steps_of(section).next()?.0;
    let titled = |line: &str| steps_of(section).find(|(_, s)| line.strip_prefix("## ") == Some(s.title)).map(|(n, _)| n);
    Some(lines(text).take_while(|(start, _)| *start <= at).filter_map(|(_, line)| titled(line)).last().unwrap_or(first))
}

/// Each line of `text`, with where it starts.
fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split_inclusive('\n').scan(0, |at, line| {
        let start = *at;
        *at += line.len();
        Some((start, line.trim_end_matches(['\n', '\r'])))
    })
}

/// What a key in the sections' pane came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Picked {
    Nothing,
    Close,
    /// go to this step, the first of the section chosen
    Step(usize),
}

/// The tour's sections (`Space T c`), in a pane over the notebook, to go to
/// one of them.
pub struct Sections {
    /// each section, with its first step and its last
    sections: Vec<(Section, usize, usize)>,
    chosen: usize,
}

impl Sections {
    /// The pane, on `here`, the section the reader is in.
    pub fn new(here: Section) -> Sections {
        let range = |s: Section| Some((s, s.first()?, steps_of(s).last()?.0));
        let sections: Vec<_> = Section::ALL.into_iter().filter_map(range).collect();
        let chosen = sections.iter().position(|&(s, ..)| s == here).unwrap_or(0);
        Sections { sections, chosen }
    }

    pub fn key(&mut self, key: KeyEvent) -> Picked {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let last = self.sections.len().saturating_sub(1);
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => return Picked::Close,
            KeyCode::Char('c') if ctrl => return Picked::Close,
            KeyCode::Enter => return self.sections.get(self.chosen).map_or(Picked::Close, |&(_, first, _)| Picked::Step(first)),
            KeyCode::Down | KeyCode::Char('j') => self.chosen = (self.chosen + 1).min(last),
            KeyCode::Up | KeyCode::Char('k') => self.chosen = self.chosen.saturating_sub(1),
            KeyCode::Home | KeyCode::Char('g') => self.chosen = 0,
            KeyCode::End | KeyCode::Char('G') => self.chosen = last,
            _ => {}
        }
        Picked::Nothing
    }

    /// The pane, over all of `area`, scrolled so that the section chosen
    /// shows.
    pub fn draw(&self, frame: &mut Frame, area: Rect, plain: bool) {
        let style = |s: Style| if plain { Style::default() } else { s };
        let accent = style(Style::new().fg(Color::Cyan));
        let block = Block::bordered().border_type(BorderType::Rounded).border_style(accent).title(Line::styled(" The tour's sections ", style(Style::new().bold())));
        let inner = block.inner(area);
        frame.render_widget(Clear, area);
        frame.render_widget(block, area);
        let rows = inner.height as usize;
        let name_w = self.sections.iter().map(|(s, ..)| s.title().chars().count()).max().unwrap_or(0);
        let w = (inner.width as usize).saturating_sub(2);
        // room for `1. `, the title, and `   steps 66 to 70`
        let roomy = w >= name_w + 20;
        let top = (self.chosen + 1).saturating_sub(rows);
        let lines: Vec<Line> = self
            .sections
            .iter()
            .enumerate()
            .skip(top)
            .take(rows)
            .map(|(k, (section, first, last))| {
                let steps = if roomy { format!("  steps {} to {}", first + 1, last + 1) } else { format!("{}-{}", first + 1, last + 1) };
                let row = truncate(&format!("{}. {:<name_w$} {steps}", k + 1, section.title()), w);
                if k == self.chosen { Line::styled(format!("▸ {row}"), accent.bold().add_modifier(Modifier::REVERSED)) } else { Line::raw(format!("  {row}")) }
            })
            .collect();
        frame.render_widget(Paragraph::new(lines), inner);
        // (else it would be left where the document under the pane has it)
        if !inner.is_empty() {
            frame.set_cursor_position((inner.x, inner.y + (self.chosen - top) as u16));
        }
    }
}

/// Whether an example declares something, rather than being an expression
/// to run: by what is written. Past its attributes (`@hint`), it starts
/// with a word that declares (`data`, `use`), or it is a signature or an
/// equation: a name, or an operator in brackets, then `:`, or the name and
/// its parameters, then `=`.
pub fn declares(source: &str) -> bool {
    let first = source.lines().find(|l| !l.starts_with('@')).unwrap_or("");
    let word = first.split_whitespace().next().unwrap_or("");
    if matches!(word, "data" | "codata" | "record" | "trait" | "instance" | "effect" | "use" | "infixl" | "infixr" | "infix") {
        return true;
    }
    let is_name = |w: &str| w.starts_with(|c: char| c.is_lowercase() || c == '_') && w.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '\'') && !matches!(w, "let" | "if" | "case" | "handle" | "in" | "of");
    let is_operator = |w: &str| w.len() > 2 && w.starts_with('(') && w.ends_with(')') && !w[1..w.len() - 1].chars().any(|c| c.is_alphanumeric() || c == ' ');
    if let Some((left, _)) = first.split_once(" : ") {
        let left = left.trim();
        if is_name(left) || is_operator(left) {
            return true;
        }
    }
    // (an `=` in brackets is a record's field, not an equation's)
    let mut depth = 0i32;
    let bytes = first.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' => depth -= 1,
            b'=' if depth == 0 && first[..i].ends_with(' ') && first[i + 1..].starts_with(' ') => return first[..i].split_whitespace().next().is_some_and(is_name),
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use idyllic::pipeline::{Evaluation, Mode, Options, Session};
    use idyllic_diagnostics::OutputStyle;

    #[test]
    fn a_section_is_a_notebook_with_a_heading_a_step_and_its_examples_as_cells() {
        let text = text(Section::Basics);
        assert!(text.starts_with("+++\ntitle = \"The tour: the basics\"\n+++\n# The tour: the basics\n"), "{text}");
        assert!(text.contains("\n## Expressions\n"), "{text}");
        assert!(text.contains("```idyll eval\n1 + 2 * 3\n```\n"), "an expression is an eval cell: {text}");
        assert!(text.contains("```idyll\ninc : Int -> Int\ninc n = n + 1\n```\n"), "a declaration is a code cell: {text}");
        assert!(!text.contains("## Grades"), "a section holds only its own steps");
        assert_eq!(file(Section::Basics), "1-basics.lidl");
        assert_eq!(file(Section::Dependent), "3-dependent-types.lidl");
    }

    #[test]
    fn an_example_the_checker_turns_down_is_an_eval_cell_after_a_line_saying_so() {
        let text = text(Section::Grades);
        assert!(text.contains("The checker turns this down (`usage mismatch`):\n\n```idyll eval\n\\(x : [1] Int) -> x + x\n```\n"), "{text}");
    }

    #[test]
    fn a_section_is_written_into_the_folder_once_and_known_by_where_it_is() {
        let folder = std::env::temp_dir().join(format!("idyll-tour-{}", std::process::id())).join("Tour");
        let _ = std::fs::remove_dir_all(&folder);
        let path = open_in(&folder, Section::Grades).expect("written");
        assert_eq!(path, folder.join("2-grades.lidl"));
        assert_eq!(std::fs::read_to_string(&path).expect("read"), text(Section::Grades));
        // the reader's from then on
        std::fs::write(&path, "# mine\n").expect("written");
        open_in(&folder, Section::Grades).expect("opened");
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "# mine\n");
        assert_eq!(section_in(&path, Some(&folder)), Some(Section::Grades));
        assert_eq!(section_in(Path::new("/elsewhere/2-grades.lidl"), Some(&folder)), None, "only in the tour's folder");
        assert_eq!(section_in(Path::new("/elsewhere/Tour/2-grades.lidl"), Some(&folder)), None, "not another folder called Tour");
        assert_eq!(section_in(&folder.join("Notes.lidl"), Some(&folder)), None);
        assert_eq!(section_in(&path, None), None, "with no folder for notebooks, none");
        let _ = std::fs::remove_dir_all(folder.parent().expect("a parent"));
    }

    #[test]
    fn the_step_is_the_heading_the_cursor_is_under() {
        let text = text(Section::Grades);
        let first = STEPS.iter().position(|s| s.section == Section::Grades).expect("grades has steps");
        let at = heading_in(&text, first + 1).expect("the second step's heading");
        assert!(text[at..].starts_with("## Ranges\n"), "{}", &text[at..at + 20]);
        assert_eq!(step_at(&text, Section::Grades, at), Some(first + 1));
        assert_eq!(step_at(&text, Section::Grades, at + 12), Some(first + 1));
        assert_eq!(step_at(&text, Section::Grades, at - 1), Some(first), "the line before it is the step before");
        assert_eq!(step_at(&text, Section::Grades, 0), Some(first), "the section's opening words are its first step's");
        assert_eq!(heading_in(&text, 0), None, "a step of another section is not in it");
    }

    /// Each step is found by its heading, so no two of a section share a
    /// title.
    #[test]
    fn every_step_has_a_heading_of_its_own() {
        for section in Section::ALL {
            let text = text(section);
            for (n, step) in steps_of(section) {
                let at = heading_in(&text, n).unwrap_or_else(|| panic!("no heading for {}", step.title));
                assert_eq!(step_at(&text, section, at), Some(n), "{}", step.title);
            }
        }
    }

    /// A step whose words are about the line REPL says it the notebook's
    /// way in the notebook, and each of those is still a step.
    #[test]
    fn what_is_said_of_the_line_repl_is_said_the_notebooks_way() {
        for (title, _) in IN_THE_NOTEBOOK {
            assert!(STEPS.iter().any(|s| s.title == *title), "no step is called {title:?}");
        }
        let all: String = Section::ALL.into_iter().map(text).collect();
        for repl in ["empty line submits", ":reset", "continuation line", ":find", ":prove", "The REPL is one module", "Ctrl-F"] {
            assert!(!all.contains(repl), "the notebook's tour says {repl:?}");
        }
        assert!(all.contains("try box"), "it says what the try box does");
    }

    /// What is written says whether an example declares something, as the
    /// session would: each one that runs is held to it.
    #[test]
    fn an_example_declares_something_when_the_session_keeps_it() {
        let opts = Options { debug: false, style: OutputStyle::PLAIN, live: false };
        for section in Section::ALL {
            let mut session = Session::default();
            for ex in STEPS.iter().filter(|s| s.section == section).flat_map(|s| s.examples).filter(|ex| ex.rejected_with.is_none()) {
                let out = session.enter_in(ex.source, &opts, Mode::Lower).output;
                assert_eq!(declares(ex.source), out.body_type.is_none(), "`{}`", ex.source);
            }
        }
    }

    /// Every one-line example that `Space T t` can put in the try box does
    /// what the tour says when it is run there: as the try box runs it, in
    /// the prompt's session, after the section's code cells and what was
    /// tried before it.
    #[test]
    fn every_example_the_try_box_is_offered_does_what_the_tour_says() {
        let opts = Options { debug: false, style: OutputStyle::PLAIN, live: false };
        for section in Section::ALL {
            let text = text(section);
            let read = idyllic::literate::read(&text);
            let mut session = Session::default();
            session.enter_in(&read.code, &opts, Mode::Lower);
            for (n, step) in steps_of(section) {
                let short = step.examples.iter().filter(|ex| !ex.source.contains('\n') && is_run(ex)).count();
                let offered = match offered(n) {
                    Ok(offered) => offered,
                    Err(why) => {
                        assert_eq!(short, 0, "{}: {why}", step.title);
                        continue;
                    }
                };
                for source in offered {
                    let ex = step.examples.iter().find(|ex| ex.source == source).expect("one of the step's examples");
                    let out = session.enter_in(source, &opts, Mode::Run).output;
                    let errors: Vec<&str> = out.diagnostics.iter().filter(|d| d.is_error()).map(|d| d.message.as_str()).collect();
                    match ex.rejected_with {
                        None => {
                            assert!(errors.is_empty(), "{}: `{source}` in the try box has errors: {errors:?}", step.title);
                            assert!(!matches!(out.evaluation, Some(Evaluation::Failed(_))), "{}: `{source}` failed: {:?}", step.title, out.evaluation);
                        }
                        Some(headline) => assert_eq!(errors, [headline], "{}: `{source}` in the try box", step.title),
                    }
                }
            }
        }
    }

    /// An example that uses a name only an `eval` cell declares, as an
    /// `@linear` declaration is, is not offered, since the try box does not
    /// see it; where a step has no other, it says why instead.
    #[test]
    fn an_example_of_a_name_only_an_eval_cell_declares_is_not_offered() {
        let example = |source| Example { source, rejected_with: None };
        let step = [example("@linear\nonce : Int -> Int\nonce n = n"), example("once 4")];
        let seen: Vec<&Example> = step.iter().collect();
        let why = offered_of(&step, &seen).expect_err("its one short example uses `once`");
        assert!(why.contains("`once`") && why.contains("Space r"), "{why}");
        let step = [example("@linear\nonce : Int -> Int\nonce n = n"), example("once 4"), example("1 + 2")];
        let seen: Vec<&Example> = step.iter().collect();
        assert_eq!(offered_of(&step, &seen), Ok(vec!["1 + 2"]));
    }

    /// Every section's notebook, as the notebook takes it: its code cells
    /// are a module, which checks, and its `eval` cells, run after it in
    /// order, do what the tour says, each one that the checker turns down
    /// turned down with what its line says.
    #[test]
    fn every_steps_code_checks_in_the_notebook() {
        let opts = Options { debug: false, style: OutputStyle::PLAIN, live: false };
        for section in Section::ALL {
            let text = text(section);
            let read = idyllic::literate::read(&text);
            assert!(read.problems.is_empty(), "{}: {:?}", section.title(), read.problems);
            let mut session = Session::default();
            let entered = session.enter_in(&read.code, &opts, Mode::Lower);
            assert!(!entered.output.has_errors(), "the code of {} does not check:\n{}", section.title(), entered.output.display("<tour>", &entered.source, OutputStyle::PLAIN));
            let runs: Vec<&str> = read.runs().map(|c| read.text(&text, &c.body)).collect();
            let wanted: Vec<&Example> = STEPS.iter().filter(|s| s.section == section).flat_map(|s| s.examples).filter(|ex| is_run(ex)).collect();
            assert_eq!(runs.len(), wanted.len(), "{}: an eval cell for each expression", section.title());
            for (run, ex) in runs.iter().zip(wanted) {
                assert_eq!(run.trim_end(), ex.source);
                let out = session.enter_in(run, &opts, Mode::Run).output;
                let errors: Vec<&str> = out.diagnostics.iter().filter(|d| d.is_error()).map(|d| d.message.as_str()).collect();
                match ex.rejected_with {
                    None => {
                        assert!(errors.is_empty(), "{}: `{run}` has errors: {errors:?}", section.title());
                        assert!(!matches!(out.evaluation, Some(Evaluation::Failed(_))), "{}: `{run}` failed: {:?}", section.title(), out.evaluation);
                    }
                    Some(headline) => assert_eq!(errors, [headline], "{}: `{run}`", section.title()),
                }
            }
        }
    }
}
