# The notebook

`idyll notebook File.lidl` opens a literate module (docs/LITERATE.md) as a
notebook, full-screen in the terminal, and `idyll` alone, on a terminal,
opens the start screen. It is the first stage of the
notebook IDE's design ("Idyll REPL as a notebook IDE"); this file says what
is built.

The code is in `idyll-driver/src/notebook/`.

## The start screen

Bare `idyll`, when both its input and output are a terminal, opens a list
to choose from: a new notebook, the notebooks opened lately, those in the
notebooks folder, the tour and the line REPL. The prompt at the bottom is
ready at once, so an expression typed first runs as it did at the REPL;
with nothing typed, `↑` `↓` choose and `Enter` opens. At the prompt
`:new`, `:open PATH`, `:tour`, `:repl` and `:q` do the same.
`idyll --plain`, or `idyll` with no terminal (a script, a pipe), is the
line REPL as before.

New notebooks go to `~/Documents/Idyll` (on Linux, `Idyll` in the XDG
documents folder), or the folder `notebooks = "..."` names in `config.toml`
in the user config folder (`~/.config/idyll`, `~/Library/Application
Support/idyll` on macOS, `%APPDATA%\idyll` on Windows). A new one is
`Untitled1.lidl` until it has a `#` heading, and then takes the heading's
name in module form (`# Collatz steps` is `CollatzSteps.lidl`) the next
time it is saved. `:w PATH` at the notebook's prompt moves it, and
`Space n` starts another.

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
| `j` `k`, `↓` `↑` | The next or the last cell, or stretch of text between cells. |
| `g` `G`, `Home` `End` | The first or the last of them. |
| `Ctrl-d` `Ctrl-u`, `PgDn` `PgUp` | Scroll half a screen. |
| `Enter` | Edit the chosen cell or text, in normal mode. |
| `i`, `a` | Edit it, typing at its start or its end. |
| `o` | A new code cell after the chosen one. |
| `Space c c`, `Space c e`, `Space c s` | A new code cell, `eval` cell or sketch after the chosen one. |
| `Space c t` | New text after the chosen cell, its placeholder selected for `c` to change. |
| `Space c k` | Keep the last entry at the prompt as a cell: code if it declared something, `eval` if not. |
| `Space c o` | Edit the chosen cell in `$VISUAL` or `$EDITOR`. |
| `Space n` | A new notebook, in the notebooks folder. |
| `Space r` | Run the chosen `eval` cell. |
| `Space R` | Run every `eval` cell, in order. |
| `Tab`, `:` | Type at the prompt; `Esc` goes back to the cells. |
| `q`, `Ctrl-c` | Leave. |

At the prompt, `Enter` runs the entry, `↑` `↓` go through earlier entries,
`:t E` gives the type of `E`, `:w PATH` moves the notebook, and `:q`
leaves.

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

A cell is edited in place, with Helix's keys, in its own box (titled
`insert` or `normal` while it is). So is the text between cells: the
chosen stretch has a bar beside it, and while it is edited it is shown as
written, in a box titled `text`. In normal mode `h` `j` `k` `l` and the
arrows move, `w` `b` `e` move by words and select the word moved over,
`gh` `gl` go to the line's ends and `gg` `ge` to the cell's; `x` selects
the line (again, the next too), `d` deletes what is selected, `c` does that
and inserts, `y` copies, `p` `P` paste after and before, `u` `U` undo and
redo, `i` `a` `I` `A` `o` `O` insert, and `Esc` leaves the cell. In insert
mode keys type, `Enter` starts a line indented as the last one (two more
after `=`, `where`, `of` or `let`), `Tab` is two spaces, and `Esc` goes back
to normal mode.

The notebook is saved half a second after each change, and its code is
checked again then. It also watches its file and reads it again when
another editor changes it, so it can sit beside VS Code or Helix; changes
made in both at once keep the notebook's. `Space c o` hands the chosen
cell to `$VISUAL` or `$EDITOR` in a file of its own, named as Idyll so the
editor colours it, and takes it back when the editor ends.

## Not built yet

In the design's order: the file tree, the Space menu and the finder and `:ir` as
panes; language features, the goals pane and goal mode; then MCP, the
debugger, packaging and the GUI. A run's `timeout=` is not used yet (every
run has the REPL's 20 seconds), a run cannot be stopped from the notebook,
and the prompt takes one line at a time.
