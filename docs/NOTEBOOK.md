# The notebook

`idyll notebook File.lidl` opens a literate module (docs/LITERATE.md) as a
notebook, full-screen in the terminal. It is the first stage of the
notebook IDE's design ("Idyll REPL as a notebook IDE"); this file says what
is built.

The code is in `idyll-driver/src/notebook/`.

## What is on the screen

- The notebook's title and file at the top, and whether its code checks.
- Its prose, as text, wrapped to the window: a heading in bold, code
  between backticks coloured.
- Each cell in a box of its own, set apart from the prose that describes
  it, its code coloured as the REPL's prompt colours it:
  - a code cell (```` ```idyll ````) titled `idyll`;
  - a run cell (```` ```idyll eval ````) titled `eval`, with its `id` if it
    has one, and its output under a rule in the same box; `stale` at the
    top right when the code or the cell changed since it was run;
  - a sketch (```` ```idyll skip ````) in a dashed box.
  The chosen cell's box is drawn in colour.
- Above the prompt, what the last entry came to, or what is wrong with the
  code.
- The REPL's prompt, and a line of the keys that work now.

## Keys

| Keys | What they do |
|---|---|
| `j` `k`, `↓` `↑` | The next or the last cell. |
| `g` `G`, `Home` `End` | The first or the last cell. |
| `Ctrl-d` `Ctrl-u`, `PgDn` `PgUp` | Scroll half a screen. |
| `Space r` | Run the chosen `eval` cell. |
| `Space R` | Run every `eval` cell, in order. |
| `Tab`, `:` | Type at the prompt; `Esc` goes back to the cells. |
| `q`, `Ctrl-c` | Leave. |

At the prompt, `Enter` runs the entry, `↑` `↓` go through earlier entries,
`:t E` gives the type of `E`, and `:q` leaves.

## Running

A notebook has no hidden state: what is in the file is what a run sees.
Each run starts a fresh session, enters the module's code (every code cell,
where it is in the file), then the `eval` cells in order, so an `eval` cell
sees the code and the `eval` cells before it, and nothing typed at the
prompt. What each came to, as the REPL prints it, is written into the file
as the cell's ```` ```output HASH ```` block, `HASH` a short hash of the
code cells, the `eval` cells before it and the cell itself.

The prompt has a session of its own over the same code, which keeps what is
entered as `idyll repl` does.

The checker and the runs are on a thread of their own, so the screen never
waits on them. A notebook in a package's directory sees the package, as
`idyll repl` there does, and its code is entered after.

## Editing

Cells are edited in any editor for now: the notebook watches its file and
reads it again when it changes, so it can sit beside VS Code or Helix.
Editing inside the notebook is the next stage.

## Not built yet

In the design's order: editing cells in the notebook (Helix keys, new
cells, autosave, `$EDITOR`); the start screen of bare `idyll` and the
default folder; the file tree, the Space menu and the finder and `:ir` as
panes; language features, the goals pane and goal mode; then MCP, the
debugger, packaging and the GUI. A run's `timeout=` is not used yet (every
run has the REPL's 20 seconds), a run cannot be stopped from the notebook,
and the prompt takes one line at a time.
