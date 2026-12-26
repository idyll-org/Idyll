# The notebook as one document: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** One cursor moves line by line through the notebook's text and code, text is drawn unboxed with only the cursor's line raw, and `Space c c/e/s` puts a new cell at the cursor.

**Architecture:** Keep one `CellEditor` per piece (a prose stretch or a cell), as today, but always have one open: the editor reports when `j`/`k` (or the arrows) move past its first or last line, and the view opens the neighbouring piece's editor at the same column. The "choose a piece" layer (`Focus::Cells` for the notebook) goes; `Focus::Edit` is the notebook's focus. Prose being edited is drawn in place like other prose, its cursor line raw.

**Tech Stack:** Rust, ratatui 0.30 + crossterm, ropey; tests with ratatui's `TestBackend` and the worker on Glade.

**Spec:** `docs/superpowers/specs/2026-12-24-notebook-one-document-design.md`

## Global Constraints

- No change to the `.lidl` format, the worker, runs, outputs, the course's checks, tactic mode, the tree, the panes or the prompt.
- `--plain` and the line REPL are untouched; `tests/repl_*.rs` pass unchanged.
- Follow docs/STYLE.md; the driver's Rust house style (long single lines fine, doc comments in plain full sentences, no rustfmt).
- The cursor never lands on a fence line or in an output block.
- `Esc` only leaves insert mode (or clears a selection); it never leaves the document.
- Raw Markdown shows only on the cursor's line (Chris, "Raw on my line").
- `Space c c` / `Space c e` / `Space c s` put the new cell after the cursor's line, splitting a paragraph there, cursor inside in insert mode. `o` is the editor's "open a line below" everywhere.

## Review Focus

- A notebook with no prose and no cells (a new empty file): the cursor is in an empty prose editor and typing makes text (test in Task 2).
- Deleting all of a paragraph's text: the piece disappears; the cursor moves to the nearest piece instead of being lost (test in Task 2).
- Typing a fence (```` ``` ````) in prose, which turns part of it into a cell: the view re-reads and puts the cursor in the piece holding the cursor's byte (test in Task 2).
- The file changing under the notebook while the cursor is in a piece: after the reload the cursor is in the piece at the same byte, or the nearest one (test in Task 2).
- A long prose line that wraps: `j` on it moves to the next source line, and the cursor is drawn on the right screen row (test in Task 3).

---

### Task 1: The editor reports moving past its edges

**Files:**
- Modify: `idyll-driver/src/notebook/editor.rs`

**Interfaces:**
- Produces: `Edit::Above { column: usize }` and `Edit::Below { column: usize }` (new variants of `Edit`), returned by `CellEditor::key` when `k`/`Up` is pressed on the first line or `j`/`Down` on the last line, in normal mode, and `Up`/`Down` in insert mode. `column` is the kept column (`self.column` or the current column). The cursor does not move.
- Produces: `CellEditor::put_line_col(&mut self, line: usize, column: usize)`: puts the cursor on `line` (clamped to the last line) at `column` (clamped to the line's end) and keeps `column` for later `j`/`k`.
- Produces: `CellEditor::line(&self) -> usize`: the cursor's line.

- [ ] **Step 1: Write the failing tests** in editor.rs's tests: `j_on_the_last_line_says_below` (a two-line text, cursor on line 1 col 3, `j` → `Edit::Below { column: 3 }`, cursor unchanged), `k_on_the_first_line_says_above`, `down_in_insert_mode_on_the_last_line_says_below`, `put_line_col_clamps` (`put_line_col(9, 99)` on `"ab\ncde"` → `line()` 1, `position()` (1, 3)).
- [ ] **Step 2: Run them; they fail.** `cargo test --lib notebook::editor`
- [ ] **Step 3: Implement** in the `j`/`k`/arrow branch of `CellEditor` (where `to < self.lines()` is checked today) and add the two methods. Callers in view.rs that match `Edit` exhaustively get `Edit::Above { .. } | Edit::Below { .. } => {}` for now.
- [ ] **Step 4: Run** `cargo test --lib notebook` — all pass.
- [ ] **Step 5: Commit** "The cell editor says when j and k move past its edges".

### Task 2: One cursor: the document is always being edited

**Files:**
- Modify: `idyll-driver/src/notebook/view.rs`, `idyll-driver/src/notebook/mod.rs` (only if it assumes `Focus::Cells` at start)

**Interfaces:**
- Consumes: Task 1's `Edit::Above/Below`, `put_line_col`, `line`.
- Produces: `View::open_piece(&mut self, k: usize, at: Where)` where `enum Where { First(usize), Last(usize), Byte(usize) }` (column for first/last line; a file byte otherwise): opens a normal-mode editor on piece `k` (`self.selected = k`) with the cursor placed. Every place that today sets `self.editor = None; self.focus = Focus::Cells` for the notebook instead calls `open_piece` on the nearest piece.
- Produces: `View::cursor_byte(&self) -> Option<usize>`: the editor's cursor as a byte of `notebook.text`, for prose and cells alike (generalises today's `cursor_in_file`, which keeps working for cells).

Behaviour:
- `View::new` and every load/reload end with an editor open: on the piece holding the previous `cursor_byte` if there was one, else the first piece at its first line. An empty notebook opens an editor on empty prose at the end of the file (a new blank piece, as `pieces()` already makes for prose being edited).
- `Edit::Below { column }` opens the next piece at `First(column)`; `Edit::Above { column }` the previous at `Last(column)`; at the first/last piece nothing happens.
- `Edit::Leave` (`Esc` in normal mode, `Ctrl-c`) does nothing in the document.
- In normal mode the view handles, before the editor: `Space` (the full Space menu, as `cells_space` has it today, with `l` language too), `Tab` and `:` (the prompt), `Ctrl-w` (panes), `Ctrl-f` (finder), `Ctrl-d`/`Ctrl-u`/`PgDn`/`PgUp` (scroll and move the cursor's piece with the screen, as `scroll_by` does), `K` stays the editor's `Edit::Hover`. Bare `q` no longer quits; `:q` and `Ctrl-c` at the prompt do. (`Ctrl-c` in the document is the editor's.)
- Coming back from the prompt, the tree or a pane (`Esc`, `Ctrl-w l`) returns to `Focus::Edit` with the editor as it was.
- `Focus::Cells` stays only where the tree/panes need a "notebook" value; the notebook itself never shows a chosen-but-closed piece.

- [ ] **Step 1: Write failing view tests** (TestBackend, the existing `view()` notebook): `the_cursor_starts_in_the_document` (`v.focus == Focus::Edit`, editor open on piece 0), `j_crosses_from_text_into_the_next_cell_and_back` (press `j` until the editor's `cell` is the first cell's index with `line() == 0`; then `k` returns to the prose's last line), `the_column_is_kept_across_pieces`, `esc_does_not_leave_the_document`, `an_empty_notebook_takes_typing` (`Notebook::new` with `""`, `i`, type "Hi", `Esc`: text contains "Hi"), `deleting_a_paragraph_keeps_the_cursor` (select-all and `d` in a prose piece: editor still open on a remaining piece), `a_fence_typed_in_text_keeps_the_cursor` (type ```` ```idyll\nx = 1\n``` ```` into prose in insert mode: editor open, no panic), `a_reload_keeps_the_cursor_where_it_was` (cursor in the second cell; change the first prose externally via `notebook.replace` + `reloaded()` + a `Loaded` reply: the editor's piece is still the second cell). Update existing tests that assume `Focus::Cells` at start or `Enter` to open (keep their intent: they now start in the editor).
- [ ] **Step 2: Run** `cargo test --lib notebook::view` — the new ones fail.
- [ ] **Step 3: Implement** `open_piece`, `cursor_byte`, the start/reload placement and the key routing above in view.rs; remove the notebook's `Enter`/`i`/`a` "open the chosen piece" handling (they are the editor's own keys now).
- [ ] **Step 4: Run** `cd idyll-driver && PATH=$HOME/.idyll/bin:$PATH cargo test --locked --no-fail-fast` (≈10 min; run in the background and wait) — all pass, including `tests/tactic.rs`, `tests/learn.rs`, `tests/notebook.rs` and `tests/repl_*.rs`.
- [ ] **Step 5: Commit** "One cursor through the notebook: j and k cross between text and cells".

### Task 3: Text unboxed, raw only on the cursor's line; mode in the status line and the cursor's shape

**Files:**
- Modify: `idyll-driver/src/notebook/view.rs`, `idyll-driver/src/notebook/mod.rs`

**Interfaces:**
- Consumes: Task 2's always-open editor.
- Produces: `View::cursor_style(&self) -> Option<Mode>`: the editor's mode while the notebook has the keys, for mod.rs to set the terminal cursor's shape.

Behaviour:
- `draw_prose_edit`'s box goes. Prose being edited is laid out like other prose (`View::prose`), except the cursor's source line, drawn as written (`# Test`) and wrapped at the same width. Selections are drawn reversed as today. The cursor's screen position accounts for wrapping on the raw line.
- The cell holding the cursor has today's bright "chosen" border; others dim. No box title shows a mode.
- The hints line starts with `NORMAL` or `INSERT` while the notebook has the keys (as the TACTIC/GOALS hints start with their name), followed by the keys that matter there: `j/k move · i insert · Space menu · Space r run · Tab prompt` in normal mode, `Esc normal mode` in insert mode.
- mod.rs, after each draw: `SetCursorStyle::SteadyBlock` for `Some(Mode::Normal)`, `SteadyBar` for `Some(Mode::Insert)`, and `DefaultUserShape` when the screen is left.

- [ ] **Step 1: Write failing view tests**: `text_being_edited_has_no_box` (screen has no `text · normal` and no `╭` on the prose's rows), `only_the_cursors_line_is_raw` (a prose piece `# Title\nBody.\n` with the cursor on line 1: the screen shows `Title` without `#` and `Body.`; cursor moved to line 0: the screen shows `# Title`), `the_mode_is_on_the_status_line` (`NORMAL` on the last row; after `i`, `INSERT`), `a_wrapped_line_puts_the_cursor_on_the_right_row` (a prose line longer than the width, cursor at its end: the frame's cursor row is the second wrapped row), `cursor_style_follows_the_mode`.
- [ ] **Step 2: Run** `cargo test --lib notebook::view` — they fail.
- [ ] **Step 3: Implement** in `lay_out`/`draw_body` (prose branch), `draw_hints`, `cursor_style`, and mod.rs's draw loop.
- [ ] **Step 4: Run** the whole driver suite as in Task 2 — all pass.
- [ ] **Step 5: Commit** "Text in the notebook is unboxed, raw only on the cursor's line".

### Task 4: A new cell at the cursor

**Files:**
- Modify: `idyll-driver/src/notebook/view.rs`, `idyll-driver/src/notebook/doc.rs`

**Interfaces:**
- Consumes: Task 2's `cursor_byte`, `open_piece`.
- Produces: `Notebook::insert_cell_at` also adds a blank line after the closing fence when the text after `at` is not already a line break or the end of the file (so a split paragraph stays apart from the cell).
- Produces: `View::new_cell_here(&mut self, kind: Kind)`: inserts the cell at the end of the cursor's line (in prose: that line's end, splitting the paragraph; in a cell: after the cell, as `after_chosen` does today) and opens it in insert mode at its first line.

- [ ] **Step 1: Write failing tests**: in doc.rs `a_cell_inserted_mid_paragraph_is_set_apart` (`"One.\nTwo.\n"`, insert at the end of `One.`: text is `"One.\n\n```idyll\n```\n\nTwo.\n"`); in view.rs `space_c_c_splits_the_paragraph_at_the_cursor` (cursor on line 0 of a two-line paragraph, `Space c c`: pieces are prose, the new cell, prose; the editor is on the new cell in insert mode; typing `x = 1` lands in it), `space_c_e_makes_an_eval_cell_here`, `o_opens_a_line_in_text` (normal mode `o` in prose adds a line below and is in insert mode; no new cell).
- [ ] **Step 2: Run** `cargo test --lib notebook` — they fail.
- [ ] **Step 3: Implement** `new_cell_here`, wire `Space c c/e/s` to it, drop the notebook's `o` → new cell binding, and the `insert_cell_at` trailing blank line.
- [ ] **Step 4: Run** the whole driver suite — all pass.
- [ ] **Step 5: Commit** "Space c c puts a new cell at the cursor, splitting a paragraph".

### Task 5: Docs, the course's wording, and a look in the terminal

**Files:**
- Modify: `docs/NOTEBOOK.md`, `TUTORIAL.md`, `idyll-driver/src/notebook/course/*.lidl` (only lines that tell the reader to choose a cell or press `Enter` to edit), `idyll-driver/src/notebook/start.rs` or hints if they say "Enter edit"

- [ ] **Step 1:** Update docs/NOTEBOOK.md's "What is on the screen", "Keys" and "Editing" to the one-cursor model (no choosing layer; `j`/`k` cross; `Esc` only leaves insert mode; raw Markdown on the cursor's line; `Space c c/e/s` at the cursor; `o` opens a line; `:q` quits). Same for TUTORIAL.md where it describes the notebook's keys. Reword lesson lines such as "Edit the cell below (`Enter`)" to "Move into the cell below and press `i`". `tests/learn.rs` must still pass.
- [ ] **Step 2:** `grep -rn "Enter edit\|Enter\` to edit\|(Enter)" idyll-driver/src/notebook docs TUTORIAL.md` — nothing stale left.
- [ ] **Step 3:** Run the whole driver suite and `../target/debug/idyll fmt --check ..` (after `cargo build`) — all pass, exit 0.
- [ ] **Step 4:** In tmux (110×40, `COLORTERM=truecolor`), open a copy of `idyll-driver/src/notebook/course/01-types-are-values.lidl`, move with `j` from the heading through the text into the exercise cell, capture the pane (`tmux capture-pane -e -p`), and render it with `/tmp/tools/ansi2png.py` to `/mnt/project-files/notebook-repl/one-document.png`. Check by eye: no box around text, the cursor's line raw, the cell bright.
- [ ] **Step 5: Commit** "The notebook's docs and the course for one cursor".
