# Competitive Programming Practice Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A **Competitive Programming** box on the notebook start screen that opens a ladder of problems, easy to hard, each solved by passing all its tests, with hints, and an explained "best" solution that links to short concept lessons (hash maps, dynamic programming, sliding window, recursion, ...).

**Architecture:** The practice set is a second course for the machinery `:learn` already has (`idyll-driver/src/notebook/learn.rs`): notebooks shipped in the binary, a JSON file with each problem's type, tests, hints and model solution, checked by the worker's `CheckStep`s. `learn.rs` learns to hold more than one course (`Which`), a lesson can name a walkthrough notebook and the concept lessons it uses, and prose links (`[hash maps](../hash-maps.lidl)`) open with `g d`.

**Tech Stack:** Rust (ratatui TUI, serde_json), Idyll (`.lidl` literate notebooks).

**Spec:** Chris's request (2027-01-02): "a section [on] the live env home screen for competitive programming practice. It should have increasingly difficult CP problems with hints and solutions. To get the right answer you just need to pass all the tests. But an example "best" solution should be given. The solution should have an explanation of the process involved in making it and have links to subject lessons for the relevant concepts (hashmaps, dynamic programming, sliding window, recursion, etc)".

## Global Constraints

- Idyll code follows docs/STYLE.md and is run through `idyll fmt` and `idyll lint --deny warnings` (point-free for small pipes, guards over `if`, one `let` block, `use` for a path written twice).
- Nothing is published or tagged.
- The dependent-types course keeps working exactly as before (its tests, `:learn`, `Learn/` folder, `learn` progress file).
- UI checked on a headless virtual terminal, never a real screen.

## Review Focus

- A problem notebook edited by the learner, then `Space L s`: the walkthrough opens as its own notebook and the learner's code is kept.
- A link whose target was never written (first time a concept is opened from a walkthrough): it is written from what ships, then opened.
- A link to a file that is neither there nor shipped: a message, nothing opened.
- The start screen at 60 columns and 20 rows with five boxes: nothing overlaps (places.rs tests).
- A failing test among several: the note says which test (k of n) and what it gave.

---

### Task 1: More than one course in `learn.rs`

**Files:** Modify `idyll-driver/src/notebook/learn.rs`, `view.rs`, `start.rs`, `mod.rs`, `tests/learn.rs`, `tests/tactic.rs`.

**Interfaces (produces):**
- `pub enum Which { Types, Practice }` (Copy, Eq), `Which::course(self) -> &'static Course`, `Which::ALL`.
- `Course { which, name, command, folder_name, noun, parts, lessons }` with methods `text_of(&self, file)`, `folder()`, `open_in(folder, n)`, `progress_file()`, `done()`, `mark_done_in`.
- `Lesson` gains `which: Which`, `walkthrough: String` (a file under `Solutions/`, or empty), `concepts: Vec<String>` (ids of lessons in the same course).
- `lesson_at(path) -> Option<(Which, usize)>`; `shipped(path) -> Option<&'static str>` (the text a course ships for a file in its folder or its `Solutions/`).
- `Item::Course(Which)`, `Item::Lesson(Which, usize)`; `Start::contents(which, done)`; `Step::contents: Option<Which>`.

- [ ] Existing tests still pass (`cargo test -p idyll --lib notebook`), plus `practice_is_a_course_of_its_own` (folder `Practice`, progress file `practice`).
- [ ] Commit.

### Task 2: The start screen's fifth box, `:practice`

- [ ] `places.rs`: `BOXES = 5`, rows rounded up; its layout tests hold for 5 boxes.
- [ ] `start.rs`: box "Competitive Programming", "N problems, easy to hard"; `:practice`, `:practice N`; contents titled "Competitive Programming, a problem at a time".
- [ ] Tests: `the_practice_box_opens_its_contents`, `practice_n_opens_problem_n`.
- [ ] Commit.

### Task 3: Walkthroughs and links

- [ ] `learn.rs`: `open_walkthrough(folder, n) -> PathBuf` writes `Solutions/<file>` the first time.
- [ ] `view.rs`: `Space L s` in a lesson with a walkthrough opens it; `g d` on a prose link opens its target (written from `shipped` when missing); links drawn underlined.
- [ ] `link.rs`: `links(line) -> Vec<(Range<usize>, String)>` with tests for nested brackets, two links on a line, a link cut by the end of the line.
- [ ] A passed practice check says "all N tests pass"; a failed one "test k of N: ...".
- [ ] Commit.

### Task 4: The problems and concept lessons

- [ ] `idyll-driver/src/notebook/practice/`: `practice.json`, one notebook a problem and a concept, `Solutions/` one walkthrough a problem.
- [ ] `tests/learn.rs` replays every course: each solution passes, each wrong one fails, no exercise passes as it starts; each walkthrough's code checks and its cells' tests agree; each walkthrough link points to a shipped file; each concept id names a lesson.
- [ ] `idyll fmt --check` and `idyll lint --deny warnings` on the notebooks.
- [ ] docs/NOTEBOOK.md: a "Practice" section.
- [ ] Commit, PR, screenshots from a headless terminal.
