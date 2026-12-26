# The notebook as one document with one cursor

Approved by Chris on 2026-12-24 ("Raw on my line"), after trying the merged
notebook: the text should float free and feel like writing a document, and
moving between text and code was confusing.

## Why

Today the notebook has two layers. `j`/`k` choose a block (a stretch of text
between cells, or a cell); `Enter` opens it in an editor; a text block then
turns into a yellow box showing its raw Markdown. Inside a block `j`/`k` stop
at its edges, so going from a paragraph into the next cell takes `Esc`, `Esc`,
`j`, `Enter`. Writing prose feels like filling in form fields, not writing.

## Goals

- One cursor through the whole notebook. There is no step that chooses a
  block: the notebook opens with the cursor in it, in normal mode.
- `j`/`k` (and the arrows, and insert mode's arrows) move a line at a time
  through text and code alike, crossing from a paragraph into the next cell's
  first line and back, keeping the column where they can.
- Text is never boxed. It is drawn styled (headings bold and coloured, the
  `#` hidden, backticked code coloured) everywhere but on the cursor's own
  line, which shows its Markdown as written (`# Test`), as Obsidian and Typora
  do.
- Code cells keep their boxes. The cell holding the cursor has the bright
  border; the others are dim.
- The mode shows in the status line (`NORMAL`, `INSERT`) and in the cursor's
  shape (a block in normal mode, a bar in insert mode), not in a box title.
- `Esc` only leaves insert mode (and clears a selection). `Tab` and `:` still
  go to the prompt; `Esc` there comes back to the document.
- Every action that works on "the chosen cell" today (`Space r`, `Space c o`,
  `Space i`, `Space g t`, `Space l …`, `K`, `gd`) works on the cell the cursor
  is in; those that make something new (`Space c c/e/s/t`, `o`) put it after
  the cursor's cell or paragraph.

- A new code block without typing a fence (Chris, 2026-12-24 22:28):
  `Space c c` (and `Space c e` for an eval cell, `Space c s` for a sketch)
  puts the new cell right after the cursor's line. In the middle of a
  paragraph it splits the paragraph there, the text above staying above the
  cell and the rest going below it. The cursor lands inside the new cell in
  insert mode, ready to type. `o` becomes Helix's "open a line below" in text
  and code alike, rather than a new code cell as today.

## Non-goals

- No change to the `.lidl` format, the worker, runs, outputs, the course,
  tactic mode, the tree, the panes or the prompt.
- Not a general Markdown editor: lists, tables and links are shown as written
  (styled only as today's prose is).

## Anti-goals

- Editing must never write into a fence line or an output block by accident:
  a fence typed by hand still behaves as today (the cell's fences changed, the
  notebook is read again), but the cursor never lands on a fence line or in an
  output.

## Constraints

- The file is the truth; the notebook still saves a moment after each change
  and is read again when another editor changes it.
- Follow docs/STYLE.md for Idyll code and the driver's Rust house style.
- `--plain` and the line REPL are untouched; their tests pass unchanged.

## Approaches

1. **One editor over the whole file**, with fence lines and outputs as
   read-only regions the cursor skips. Truest to "one document", but every
   edit must re-cut the file into cells as you type, and the editor learns
   about fences: a large rewrite of editor.rs and view.rs.
2. **Keep an editor per block, and hop between them** (picked). The editor
   still edits one block's text; when the cursor moves past a block's first
   or last line, the view hands the cursor to the neighbouring block's editor
   at the same column. There is always an open editor, so there is no
   choosing layer. Text is drawn in place, unboxed, with only the cursor's
   line raw. It gives the same feel with far less risk: the file handling,
   fences, autosave and outputs stay as they are.
3. **Only drop the box around text.** Cheapest, but leaves the confusing two
   layers; it does not answer what Chris asked.

## Left to the builder

- Where a new paragraph goes when the cursor is in a cell and the user wants
  text after it (`Space c t` already exists; `o` on a cell's last line could
  open a line of text after the cell).
- How an empty notebook or a notebook that starts with a cell places the
  cursor (on the first line of the first block).
- Scrolling keeps the cursor's line on screen.
