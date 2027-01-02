//! **The course**: `:learn`, a course on dependent types, as a collection
//! of notebooks. Each lesson is a literate notebook (`course/*.lidl`): the
//! explanation in its prose, what it uses in its code cells, and the
//! exercise in the cell called `exercise`. What checks the exercise, and
//! the hints and the model solution, are kept apart from the notebook
//! (`course/course.json`), so that the page gives nothing away.
//!
//! The lessons came from front/'s REPL (`IdyllBoot/port/front/src/Course.mw`),
//! where `:learn` was before front/ was removed. A lesson asks one thing:
//!
//! - **define**: write a declaration, `name : want`. It is checked by the
//!   checker itself, as a hidden `check' : want` with `check' = name` after
//!   the notebook's code, and then each test, an expression, must say what
//!   the lesson wants, as the prompt says it; and nothing it rests on may be
//!   a goal still to fill, or a definition marked `@terminating`;
//! - **fix**: the same, from a definition the checker refuses;
//! - **predict**: say what the checker will do, in the answer box at the
//!   bottom of the lesson (or with `:answer` at the prompt), by a type
//!   (compared by the checker: each must be accepted where the other is
//!   wanted) or by a word. The box is checked as it is typed: see
//!   [`live_typed_checks`] and [`heard`].
//!
//! A lesson's notebook is written into `Learn` in the notebooks folder the
//! first time it is opened, and is the learner's from then on; the lessons
//! done are kept in the user data folder (`learn`), an id a line.
//!
//! The same machinery holds a second course, **Competitive Programming**
//! (`:practice`, `practice/`): problems that get harder, each solved when
//! its tests all pass, with hints, and a walkthrough of a model solution
//! (a notebook of its own, in `Solutions/`) that links to the short lessons
//! on the ideas it uses. Which course a lesson is in is a [`Which`].

use super::doc;
use super::worker::{CheckStep, Verdict};
use crate::user_dirs;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// What the course on dependent types is called wherever it is shown. (Its
/// command is `:learn`, and its notebooks' folder `Learn`.)
pub const NAME: &str = "Learn Dependent Types";

/// What the practice set is called wherever it is shown. (Its command is
/// `:practice`, and its notebooks' folder `Practice`.)
pub const PRACTICE: &str = "Competitive Programming";

/// Each lesson's notebook, by its file's name.
const FILES: &[(&str, &str)] = &[
    ("01-types-are-values.lidl", include_str!("course/01-types-are-values.lidl")),
    ("02-types-as-arguments.lidl", include_str!("course/02-types-as-arguments.lidl")),
    ("03-implicit-arguments.lidl", include_str!("course/03-implicit-arguments.lidl")),
    ("04-vectors.lidl", include_str!("course/04-vectors.lidl")),
    ("05-matching.lidl", include_str!("course/05-matching.lidl")),
    ("06-computing-in-types.lidl", include_str!("course/06-computing-in-types.lidl")),
    ("07-replicate.lidl", include_str!("course/07-replicate.lidl")),
    ("08-zip.lidl", include_str!("course/08-zip.lidl")),
    ("09-fin.lidl", include_str!("course/09-fin.lidl")),
    ("10-erasure.lidl", include_str!("course/10-erasure.lidl")),
    ("11-equality.lidl", include_str!("course/11-equality.lidl")),
    ("12-symmetry.lidl", include_str!("course/12-symmetry.lidl")),
    ("13-induction.lidl", include_str!("course/13-induction.lidl")),
    ("14-transport.lidl", include_str!("course/14-transport.lidl")),
    ("15-tactics.lidl", include_str!("course/15-tactics.lidl")),
    ("16-impossible.lidl", include_str!("course/16-impossible.lidl")),
    ("17-sigma.lidl", include_str!("course/17-sigma.lidl")),
    ("18-decidable.lidl", include_str!("course/18-decidable.lidl")),
    ("19-erased-proofs.lidl", include_str!("course/19-erased-proofs.lidl")),
    ("20-typed-language.lidl", include_str!("course/20-typed-language.lidl")),
    ("21-why-dependent-types.lidl", include_str!("course/21-why-dependent-types.lidl")),
];

const COURSE: &str = include_str!("course/course.json");

/// The practice set's notebooks: each problem's and each concept lesson's,
/// and each walkthrough's, under `Solutions/`. (`tests/learn.rs` checks that
/// every file `practice.json` names is here, and every file here is named.)
pub const PRACTICE_FILES: &[(&str, &str)] = &include!("practice/files.rs");

const PRACTICE_JSON: &str = include_str!("practice/practice.json");

/// Which course: the one on dependent types, or the practice set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Which {
    Types,
    Practice,
}

impl Which {
    pub const ALL: [Which; 2] = [Which::Types, Which::Practice];

    pub fn course(self) -> &'static Course {
        match self {
            Which::Types => course(),
            Which::Practice => practice(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Define,
    Fix,
    Predict,
}

/// How a prediction is answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// by a type, the same as this one
    Typed(String),
    /// by one of the first words, whatever is around it, and none of the
    /// second
    Said(Vec<String>, Vec<String>),
}

#[derive(Clone, Debug)]
pub struct Lesson {
    pub which: Which,
    pub id: String,
    pub file: String,
    pub title: String,
    pub part: usize,
    pub kind: Kind,
    /// the declaration asked for, and its type
    pub name: String,
    pub want: String,
    /// each an expression, and what the prompt says of it
    pub tests: Vec<(String, String)>,
    pub answer: Option<Answer>,
    pub hints: Vec<String>,
    /// the exercise cell's body that passes, or the answer that does
    pub solution: String,
    /// a plausible wrong one, which the check turns down
    pub wrong: String,
    pub why: String,
    /// the walkthrough of a model solution, a notebook of its own under
    /// `Solutions/` (empty: the solution is shown in a note)
    pub walkthrough: String,
    /// the ids of the course's lessons on the ideas the solution uses
    pub concepts: Vec<String>,
}

pub struct Course {
    pub which: Which,
    /// what it is called wherever it is shown
    pub name: &'static str,
    /// its command at a prompt, `:learn` or `:practice`
    pub command: &'static str,
    /// what one of its lessons is called in the header (`lesson 3 of 21`)
    pub noun: &'static str,
    /// its notebooks' folder, in the notebooks folder
    pub folder_name: &'static str,
    /// where the lessons done are kept, in the user data folder
    progress_name: &'static str,
    files: &'static [(&'static str, &'static str)],
    pub parts: Vec<String>,
    pub lessons: Vec<Lesson>,
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

fn string(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

/// The course on dependent types, read once.
pub fn course() -> &'static Course {
    static COURSE_READ: OnceLock<Course> = OnceLock::new();
    COURSE_READ.get_or_init(|| read(Which::Types, COURSE))
}

/// The practice set, read once.
pub fn practice() -> &'static Course {
    static PRACTICE_READ: OnceLock<Course> = OnceLock::new();
    PRACTICE_READ.get_or_init(|| read(Which::Practice, PRACTICE_JSON))
}

fn read(which: Which, json: &str) -> Course {
    let (name, command, noun, folder_name, progress_name, files) = match which {
        Which::Types => (NAME, "learn", "lesson", "Learn", "learn", FILES),
        Which::Practice => (PRACTICE, "practice", "problem", "Practice", "practice", PRACTICE_FILES),
    };
    let v: Value = serde_json::from_str(json).expect("a course is JSON");
    let text_of = |file: &str| files.iter().find(|(f, _)| *f == file).map(|(_, t)| *t);
    let lessons = v["lessons"]
        .as_array()
        .map(|ls| {
            ls.iter()
                .map(|l| {
                    let file = string(l, "file");
                    let text = text_of(&file).unwrap_or("");
                    let title = idyllic::literate::read(text)
                        .front
                        .and_then(|f| text[f.body].lines().find_map(|line| line.trim().strip_prefix("title").map(|r| r.trim_start().trim_start_matches('=').trim().trim_matches('"').to_string())))
                        .unwrap_or_else(|| string(l, "id"));
                    let answer = match l.get("answer") {
                        Some(a) if a.get("typed").is_some() => Some(Answer::Typed(string(a, "typed"))),
                        Some(a) => Some(Answer::Said(strings(&a["said"]), strings(&a["not"]))),
                        None => None,
                    };
                    Lesson {
                        which,
                        id: string(l, "id"),
                        file,
                        title,
                        part: l["part"].as_u64().unwrap_or(0) as usize,
                        kind: match l["kind"].as_str() {
                            Some("fix") => Kind::Fix,
                            Some("predict") => Kind::Predict,
                            _ => Kind::Define,
                        },
                        name: string(l, "name"),
                        want: string(l, "want"),
                        tests: l["tests"]
                            .as_array()
                            .map(|ts| ts.iter().filter_map(|t| Some((t.get(0)?.as_str()?.to_string(), t.get(1)?.as_str()?.to_string()))).collect())
                            .unwrap_or_default(),
                        answer,
                        hints: strings(&l["hints"]),
                        solution: string(l, "solution"),
                        wrong: string(l, "wrong"),
                        why: string(l, "why"),
                        walkthrough: string(l, "walkthrough"),
                        concepts: strings(&l["concepts"]),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    Course { which, name, command, noun, folder_name, progress_name, files, parts: strings(&v["parts"]), lessons }
}

impl Course {
    /// A notebook of this course's, as it ships: a lesson's, by its file's
    /// name, or a walkthrough's (`Solutions/...`).
    pub fn text_of(&self, file: &str) -> Option<&'static str> {
        self.files.iter().find(|(f, _)| *f == file).map(|(_, t)| *t)
    }

    /// Every notebook the course ships, by its file's name.
    pub fn files(&self) -> &'static [(&'static str, &'static str)] {
        self.files
    }

    /// Where its notebooks are written: its folder in the notebooks folder.
    pub fn folder(&self) -> Option<PathBuf> {
        user_dirs::notebooks_dir().map(|d| d.join(self.folder_name))
    }

    /// Lesson `n`'s notebook, written into `folder` the first time.
    pub fn open_in(&self, folder: &Path, n: usize) -> std::io::Result<PathBuf> {
        let lesson = self.lessons.get(n).ok_or_else(|| std::io::Error::other("the course has no such lesson"))?;
        self.write_in(folder, &lesson.file)
    }

    /// Lesson `n`'s walkthrough, written into `folder` the first time.
    pub fn walkthrough_in(&self, folder: &Path, n: usize) -> std::io::Result<PathBuf> {
        let lesson = self.lessons.get(n).ok_or_else(|| std::io::Error::other("the course has no such lesson"))?;
        if lesson.walkthrough.is_empty() {
            return Err(std::io::Error::other("this lesson has no walkthrough"));
        }
        self.write_in(folder, &lesson.walkthrough)
    }

    /// The course's notebook `file` in `folder`, written from what ships
    /// if it is not there yet.
    fn write_in(&self, folder: &Path, file: &str) -> std::io::Result<PathBuf> {
        let path = folder.join(file);
        if !doc::taken(&path) {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            doc::make(&path, self.text_of(file).unwrap_or(""))?;
        }
        Ok(path)
    }

    /// Where the lessons done are kept, in the user data folder.
    pub fn progress_file(&self) -> Option<PathBuf> {
        user_dirs::data_dir().map(|d| d.join(self.progress_name))
    }

    /// The ids of the lessons done.
    pub fn done(&self) -> Vec<String> {
        self.progress_file().map(|f| done_in(&f)).unwrap_or_default()
    }

    /// The lesson with id `id`, and where it is in the course.
    pub fn lesson(&self, id: &str) -> Option<(usize, &Lesson)> {
        self.lessons.iter().enumerate().find(|(_, l)| l.id == id)
    }
}

/// A lesson's notebook, as the course on dependent types has it.
pub fn text_of(file: &str) -> Option<&'static str> {
    course().text_of(file)
}

/// Where a course's notebooks are written: [`Course::folder`], or, in a
/// test, a folder of its own.
pub type FolderOf = fn(&Course) -> Option<PathBuf>;

/// Which lesson the notebook at `path` is, if it is one: a lesson's file,
/// in its course's folder (see [`lesson_in`]).
pub fn lesson_at(path: &Path) -> Option<(Which, usize)> {
    lesson_in(path, Course::folder)
}

/// Which lesson the notebook at `path` is, if it is one: a lesson's file,
/// in a folder named for its course (`Learn`, `Practice`). The practice
/// set's notebooks have names anyone's might (`recursion.lidl`), so one of
/// its is only in the practice set's own folder, `folder_of` it, when there
/// is one: a folder of the learner's that happens to be called `Practice`
/// is theirs.
pub fn lesson_in(path: &Path, folder_of: FolderOf) -> Option<(Which, usize)> {
    let name = path.file_name()?.to_str()?;
    let folder = path.parent()?;
    Which::ALL.into_iter().find_map(|w| {
        let c = w.course();
        let n = c.lessons.iter().position(|l| l.file == name)?;
        in_course_folder(c, folder, folder_of).then_some((w, n))
    })
}

/// Which problem's worked solution the notebook at `path` is, if it is
/// one: its file, in `Solutions/` in its course's folder.
pub fn walkthrough_at(path: &Path, folder_of: FolderOf) -> Option<(Which, usize)> {
    let name = path.file_name()?.to_str()?;
    let solutions = path.parent()?;
    if solutions.file_name()? != "Solutions" {
        return None;
    }
    let file = format!("Solutions/{name}");
    Which::ALL.into_iter().find_map(|w| {
        let c = w.course();
        let n = c.lessons.iter().position(|l| l.walkthrough == file)?;
        in_course_folder(c, solutions.parent()?, folder_of).then_some((w, n))
    })
}

/// Whether `folder` is `c`'s folder: named for it, and, for the practice
/// set, the folder itself, when there is one to compare with.
fn in_course_folder(c: &Course, folder: &Path, folder_of: FolderOf) -> bool {
    if folder.file_name().is_none_or(|f| f != c.folder_name) {
        return false;
    }
    match (c.which, folder_of(c)) {
        (Which::Practice, Some(own)) => same_place(folder, &own),
        _ => true,
    }
}

/// Whether two paths name one folder.
pub fn same_place(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y)
}

/// What a course ships for the notebook at `path`, a file of its in its
/// folder (`Practice/two-sum.lidl`, `Practice/Solutions/two-sum.lidl`): so
/// that a link to one not opened yet opens it as it ships.
pub fn shipped(path: &Path) -> Option<(&'static Course, &'static str)> {
    let parts: Vec<&str> = path.components().rev().take(3).filter_map(|c| c.as_os_str().to_str()).collect();
    Which::ALL.into_iter().map(Which::course).find_map(|c| {
        let file = match parts.as_slice() {
            [f, "Solutions", folder, ..] if *folder == c.folder_name => format!("Solutions/{f}"),
            [f, folder, ..] if *folder == c.folder_name => f.to_string(),
            _ => return None,
        };
        c.text_of(&file).map(|t| (c, t))
    })
}

/// The ids of the lessons kept as done in `file`.
pub fn done_in(file: &Path) -> Vec<String> {
    std::fs::read_to_string(file).map(|t| t.lines().map(str::to_string).collect()).unwrap_or_default()
}

/// Keep lesson `id` as done in `file`. The file is read again first, so
/// that two notebooks open at once keep each other's lessons.
pub fn mark_done_in(file: &Path, id: &str) -> std::io::Result<()> {
    let mut ids = done_in(file);
    if !ids.iter().any(|i| i == id) {
        ids.push(id.to_string());
    }
    if let Some(dir) = file.parent() {
        user_dirs::ensure(dir)?;
    }
    std::fs::write(file, ids.iter().map(|i| format!("{i}\n")).collect::<String>())
}

/// What checks a define or fix lesson's exercise, after the notebook's
/// code: the declaration against its type, the goals left, and the tests.
pub fn checks(lesson: &Lesson) -> Vec<CheckStep> {
    let mut steps = vec![CheckStep::NoGoals];
    if !lesson.name.is_empty() {
        steps.push(CheckStep::Declares {
            code: format!("check' : {}\ncheck' = {}", lesson.want, lesson.name),
            fails: format!("`{}` is not a `{}` yet", lesson.name, lesson.want),
        });
    }
    for (expr, said) in &lesson.tests {
        steps.push(CheckStep::Says { expr: expr.clone(), want: said.clone() });
    }
    steps
}

/// What a practice problem's check says, in a line or two: every test
/// passing, as one line, or which test failed first, by its number, and
/// what the code gave for it.
pub fn tests_said(lesson: &Lesson, passed: bool, said: Vec<String>) -> Vec<String> {
    let n = lesson.tests.len();
    if passed {
        return vec![if n == 1 { "its test passes".to_string() } else { format!("all {n} tests pass") }];
    }
    said.into_iter()
        .map(|line| {
            let failed = lesson.tests.iter().position(|(expr, _)| line.starts_with(&format!("`{expr}` says ")));
            match failed {
                Some(k) => {
                    let (expr, want) = &lesson.tests[k];
                    let got = line[expr.len() + 8..].split(", and the lesson wants ").next().unwrap_or("");
                    format!("test {} of {n} fails: `{}` gives {got}, and should give {}", k + 1, shorten(expr), want.trim())
                }
                None => line,
            }
        })
        .collect()
}

/// `text` cut to a line's length, with `…` for the rest.
fn shorten(text: &str) -> String {
    const MOST: usize = 72;
    if text.chars().count() <= MOST {
        return text.to_string();
    }
    let cut: String = text.chars().take(MOST - 1).collect();
    format!("{cut}…")
}

/// What checks a typed answer: that it and the type wanted are each taken
/// where the other is wanted.
pub fn typed_checks(answer: &str, want: &str) -> Vec<CheckStep> {
    vec![CheckStep::Declares {
        code: format!("check1 : ({want}) -> ({answer})\ncheck1 x = x\n\ncheck2 : ({answer}) -> ({want})\ncheck2 x = x"),
        fails: format!("`{answer}` is not the type wanted"),
    }]
}

/// What checks a typed answer as it is typed in the answer box: first that
/// it is a type at all (not half typed, nor naming what is not in scope
/// yet, nor short of an argument), and then as [`typed_checks`] does.
pub fn live_typed_checks(answer: &str, want: &str) -> Vec<CheckStep> {
    let mut steps = vec![CheckStep::Complete { answer: answer.to_string(), code: format!("check0 : ({answer}) -> ({answer})\ncheck0 x = x") }];
    steps.extend(typed_checks(answer, want));
    steps
}

/// What the answer box says of `said`, for a prediction made of words: not
/// an answer yet until a word or phrase of either list, or a number, is in
/// it, and then whether [`says`] takes it.
pub fn heard(said: &str, yes: &[String], no: &[String]) -> Verdict {
    let number = said.split(|c: char| !c.is_alphanumeric()).any(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_digit()));
    let either = says(said, yes, &[]) || says(said, no, &[]);
    if !number && !either {
        Verdict::Unfinished(String::new())
    } else if says(said, yes, no) {
        Verdict::Right(Vec::new())
    } else {
        Verdict::Wrong(format!("not \"{}\"", said.trim()))
    }
}

/// Whether `said` answers a prediction made of words: one of `yes` is in
/// it, as a word, and none of `no`.
pub fn says(said: &str, yes: &[String], no: &[String]) -> bool {
    let words: Vec<String> = said.split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-').filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    let has = |phrase: &String| {
        let want: Vec<String> = phrase.split_whitespace().map(str::to_lowercase).collect();
        !want.is_empty() && words.windows(want.len()).any(|w| w == want.as_slice())
    };
    yes.iter().any(has) && !no.iter().any(has)
}

/// Whether the exercise, as written, leans on what a proof may not:
/// `@terminating`, which takes a definition's end on trust.
pub fn trusted(exercise: &str) -> Option<String> {
    exercise.contains("@terminating").then(|| "the exercise is marked `@terminating`, which takes its end on trust: a proof has to end for the checker".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_lesson_has_its_notebook_and_an_exercise_cell() {
        for c in Which::ALL.map(Which::course) {
            assert!(!c.lessons.is_empty());
            for l in &c.lessons {
                let text = c.text_of(&l.file).unwrap_or_else(|| panic!("{} has no notebook", l.id));
                let read = idyllic::literate::read(text);
                assert!(read.problems.is_empty(), "{}: {:?}", l.id, read.problems);
                if l.kind != Kind::Predict {
                    assert!(read.cells.iter().any(|c| c.id.as_deref() == Some("exercise")), "{} has no exercise cell", l.id);
                } else {
                    assert!(l.answer.is_some(), "{} has no answer", l.id);
                }
                assert!(!l.hints.is_empty() && !l.solution.is_empty() && !l.wrong.is_empty(), "{}", l.id);
                assert!(l.part < c.parts.len(), "{}", l.id);
            }
        }
    }

    #[test]
    fn practice_is_a_course_of_its_own() {
        let p = practice();
        assert_eq!((p.which, p.command, p.folder_name, p.progress_name), (Which::Practice, "practice", "Practice", "practice"));
        assert!(p.lessons.iter().all(|l| l.which == Which::Practice));
        // a lesson's notebook is known by its folder
        let first = &p.lessons[0];
        let here: FolderOf = |_| Some(PathBuf::from("/n/Practice"));
        assert_eq!(lesson_in(Path::new(&format!("/n/Practice/{}", first.file)), here), Some((Which::Practice, 0)));
        assert_eq!(lesson_in(Path::new(&format!("/n/Learn/{}", course().lessons[0].file)), here), Some((Which::Types, 0)));
        assert_eq!(lesson_in(Path::new(&format!("/n/Elsewhere/{}", first.file)), here), None);
        // a folder of the learner's own that is called Practice too is theirs
        assert_eq!(lesson_in(Path::new(&format!("/code/Practice/{}", first.file)), here), None);
        // a worked solution knows its problem
        assert_eq!(walkthrough_at(Path::new(&format!("/n/Practice/{}", first.walkthrough)), here), Some((Which::Practice, 0)));
        assert_eq!(walkthrough_at(Path::new(&format!("/code/Practice/{}", first.walkthrough)), here), None);
        assert_eq!(walkthrough_at(Path::new(&format!("/n/Practice/{}", first.file)), here), None);
        // and what it ships, a walkthrough too, by its place in that folder
        assert!(shipped(Path::new(&format!("/n/Practice/{}", first.walkthrough))).is_some());
        assert!(shipped(Path::new(&format!("/n/Practice/{}", first.file))).is_some());
        assert!(shipped(Path::new("/n/Practice/nothing.lidl")).is_none());
        assert!(shipped(Path::new(&format!("/n/Other/{}", first.file))).is_none());
    }

    #[test]
    fn a_practice_check_says_how_many_tests_passed_or_which_failed() {
        let lesson = practice().lessons.iter().find(|l| l.tests.len() > 2).expect("a problem with tests");
        let n = lesson.tests.len();
        assert_eq!(tests_said(lesson, true, vec!["`x` is 1".into()]), vec![format!("all {n} tests pass")]);
        let (expr, want) = &lesson.tests[1];
        let said = tests_said(lesson, false, vec![format!("`{expr}` says 7 : Int, and the lesson wants {want}")]);
        assert_eq!(said.len(), 1);
        assert!(said[0].starts_with(&format!("test 2 of {n} fails: `")), "{said:?}");
        assert!(said[0].contains("gives 7 : Int, and should give"), "{said:?}");
        // anything else is said as it was
        assert_eq!(tests_said(lesson, false, vec!["a goal is still to fill".into()]), vec!["a goal is still to fill".to_string()]);
    }

    #[test]
    fn a_lesson_asking_for_a_prediction_points_to_the_answer_box() {
        for l in &course().lessons {
            let text = text_of(&l.file).unwrap_or_default();
            assert!(!text.contains(":answer"), "{} still says :answer", l.id);
            if l.kind == Kind::Predict {
                assert!(text.contains("answer box"), "{} does not say where to answer", l.id);
            }
        }
    }

    #[test]
    fn a_word_answer_is_found_whatever_is_around_it() {
        let yes = vec!["two equations".to_string(), "2".to_string()];
        let no = vec!["three".to_string()];
        assert!(says("It needs 2!", &yes, &no));
        assert!(says("two equations, I think", &yes, &no));
        assert!(!says("2 or three", &yes, &no));
        assert!(!says("twenty", &yes, &no));
    }

    #[test]
    fn a_word_answer_is_unfinished_until_a_word_either_way_or_a_number_is_in_it() {
        let yes = vec!["2".to_string(), "two".to_string()];
        let no = vec!["three".to_string(), "not".to_string()];
        assert!(matches!(heard("", &yes, &no), Verdict::Unfinished(_)));
        assert!(matches!(heard("tw", &yes, &no), Verdict::Unfinished(_)));
        assert!(matches!(heard("I think", &yes, &no), Verdict::Unfinished(_)));
        assert!(matches!(heard("two", &yes, &no), Verdict::Right(_)));
        assert!(matches!(heard("I think 2", &yes, &no), Verdict::Right(_)));
        assert!(matches!(heard("three", &yes, &no), Verdict::Wrong(_)));
        assert!(matches!(heard("not two", &yes, &no), Verdict::Wrong(_)));
        // a number neither list has is still an answer, and wrong
        assert!(matches!(heard("4", &yes, &no), Verdict::Wrong(_)));
    }

    #[test]
    fn no_lesson_answered_in_words_turns_red_on_the_way_to_its_answer() {
        for l in &course().lessons {
            let Some(Answer::Said(yes, no)) = &l.answer else { continue };
            assert!(matches!(heard(&l.solution, yes, no), Verdict::Right(_)), "{}: its solution", l.id);
            assert!(matches!(heard(&l.wrong, yes, no), Verdict::Wrong(_)), "{}: its wrong answer", l.id);
            for cut in (1..l.solution.len()).filter(|&n| l.solution.is_char_boundary(n)) {
                let part = &l.solution[..cut];
                assert!(!matches!(heard(part, yes, no), Verdict::Wrong(_)), "{}: `{part}` on the way is wrong", l.id);
            }
        }
    }

    #[test]
    fn a_typed_answer_is_first_checked_to_be_a_type_at_all() {
        let steps = live_typed_checks("Vec (S Z)", "Vec (S Z) Bool");
        assert!(matches!(steps.first(), Some(CheckStep::Complete { code, .. }) if code.contains("check0 : (Vec (S Z)) -> (Vec (S Z))")));
        // and then as `:answer` checks it
        assert_eq!(steps.len(), 1 + typed_checks("Vec (S Z)", "Vec (S Z) Bool").len());
    }

    #[test]
    fn a_walkthrough_is_written_the_first_time_and_kept_after() {
        let dir = std::env::temp_dir().join(format!("idyll-walkthrough-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p = practice();
        let path = p.walkthrough_in(&dir, 0).expect("written");
        assert_eq!(path, dir.join(&p.lessons[0].walkthrough));
        assert_eq!(std::fs::read_to_string(&path).ok().as_deref(), p.text_of(&p.lessons[0].walkthrough));
        std::fs::write(&path, "mine").expect("written");
        p.walkthrough_in(&dir, 0).expect("there");
        assert_eq!(std::fs::read_to_string(&path).ok().as_deref(), Some("mine"));
        // a concept lesson has none
        let concept = p.lessons.iter().position(|l| l.walkthrough.is_empty()).expect("a concept lesson");
        assert!(p.walkthrough_in(&dir, concept).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
