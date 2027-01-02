# The notebook

`idyll notebook File.lidl` opens a literate module (docs/LITERATE.md) as a
notebook, full-screen in the terminal, `idyll` alone, on a terminal,
opens the start screen, and `idyll repl`, on a terminal, opens a package as
a project, with the file tree beside the notebook. It is the first stage of the
notebook IDE's design ("Idyll REPL as a notebook IDE"); this file says what
is built.

The code is in `idyll-driver/src/notebook/`.

## The start screen

Bare `idyll`, when both its input and output are a terminal, opens the start
screen: a box each for **New Notebook**, **REPL** (the line REPL), **Tour**
(below, under The tour), **Learn Dependent Types** (the course) and
**Competitive Programming** (the practice set, under Practice), and beside
them the recent notebooks, those opened lately and then the others in the
notebooks folder, the latest first. The prompt at the bottom is ready at once,
so an expression typed first runs as it did at the REPL. At the prompt `:new`,
`:open PATH`, `:tour`, `:learn`, `:practice`, `:repl` and `:q` do what the
screen does.

| Keys, with nothing typed | What they do |
|---|---|
| `↑` `↓` `←` `→` | Choose a box or a notebook; `←` and `→` go between the boxes and the list beside them. |
| `Tab` | From the boxes to the list, or back, each where it was left. |
| `Enter` | Open what is chosen. |
| `Esc` | Then `h` `j` `k` `l` choose too, as in a notebook, until `i`, or anything else typed, goes back to the prompt. |
| `Delete`, `Backspace` | Delete the notebook chosen (below). |
| `Ctrl-c`, `Ctrl-d` | Leave. |

What the mouse is over is chosen, a click opens it, and the wheel scrolls the
list. (So on this screen the terminal selects text only with `Shift`, or
`Option` on a Mac, held down.) On a screen under 72 columns the list is under
the boxes, which are two by two (the fifth alone under the first), or one by
one in a narrower one; on a short
one the boxes keep only their names. The code for that is `places.rs`.

With nothing typed, `Delete` or `Backspace` (the Mac's delete key) on a
notebook asks `Delete notes.lidl? y/n` on the line at the bottom. `y`
deletes it; `n`, `Esc` and `Enter` keep it, and any other key that types
keeps it and is typed at the prompt, so nothing typed is lost. A
`Backspace` that empties the prompt, or one held down after it, does not
ask; one held on an empty prompt asks once. A
deleted notebook goes to the system's trash, or, on a system with no trash,
to the `.trash` folder in the notebooks folder; the line says which
(`moved notes.lidl to the trash`), and the notebook leaves the list and the
notebooks opened lately. On macOS it goes to the Trash, and is brought back
by dragging it out (the Finder's "Put Back" isn't offered for it). Only a
notebook (a `.lidl` file) can be deleted: not a main option or one of the
course's lessons. (A lesson opened before is
listed as its notebook in the `Learn` folder, and deleting that puts the
work done in it in the trash; the lesson opens again as it ships.)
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

A notebook is opened, made and saved only as a file of its own: one that is
a link is refused, and so is one in a package that is only reached through
a folder linked out of it, as a package from someone else could use either
to have a file written somewhere else.

`keys = "vim"` (the default) or `keys = "helix"` in the same `config.toml`
says whose keys the editor has (see Editing). `:config` at the notebook's
prompt opens `config.toml` in `$VISUAL` or `$EDITOR` (`vi` without
either), made with each setting explained if it is not there yet. A
setting applies as soon as `config.toml` is saved, from that editor or any
other: the editor open takes the new keys at once, the start screen lists
the new notebooks folder, and the line REPL takes the new keys from its
next line.

## A package as a project

`idyll repl [path]`, when both its input and output are a terminal, opens
the package `path` is in (the current directory's, without one) as a
project: the file tree on the left, rooted at the package's root, and
beside it the notebook `path` names, or else the first in the package's
`notebooks/` folder, by name. A package with neither opens the start
screen, and the notebook chosen there has the tree too; its **REPL**
is the REPL inside the package. The notebook sees the package as
any notebook in its directory does (below, under Running).

`idyll repl --plain`, `idyll repl` with no terminal, and `idyll repl` in no
package or in a workspace are the line REPL inside the package, as before.

## The file tree

`Space e` shows the file tree on the left of the notebook, and goes to it;
`Space e` again hides it. It is rooted at the package the notebook is in,
or the notebook's own folder when it is in none, and lists folders first,
then files, each sorted by name, leaving out `target/` and anything whose
name starts with a dot (`.git/` among them). The notebook open is chosen in
it, its folders opened.

| Keys, in the tree | What they do |
|---|---|
| `j` `k`, `↓` `↑` | The next or the last row. |
| `g` `G`, `Home` `End`; `Ctrl-d` `Ctrl-u` | The first or the last row; half a screen. |
| `Enter`, `l` | Open a folder, or the file; `Enter` on an open folder closes it, `l` goes into it. |
| `h` | Close the folder, or go up to the one the row is in. |
| `o` | Edit the file, as it is, in `$VISUAL` or `$EDITOR`. |
| `Delete`, `Backspace` | Delete the notebook chosen, once `y` answers `Delete notes.lidl? y/n`; any other key keeps it. |
| `Esc`, `Ctrl-w l` | Back to the notebook. |
| `Space`, `Tab`, `:` | As in the notebook. |
| `q`, `Ctrl-c` | Leave. |

`Ctrl-w h` goes to the tree (showing it, if it is hidden), `Ctrl-w l` to
the notebook, and `Ctrl-w w` (or `Ctrl-w Ctrl-w`) to the other of the two,
as Helix's window keys do.

`Space f` floats a picker over the notebook, as Helix's does, of every file
the tree would show: typing narrows it (a word found in a file's name
first, then in its path, then its letters in order), `↑` `↓` (or `Ctrl-n`
`Ctrl-p`) choose, `Enter` opens, and `Esc` closes it. Notebooks come first
when nothing is typed.

A notebook opened from the tree or the picker opens beside the ones open,
as a buffer, the one open saved first. A module of Idyll code (an `.idl`
file) opens beside them too, to be read (below, under Source buffers).
Anything else is said so on the status line, and `o` in the tree hands it
to `$EDITOR`.

The tree follows the buffer on the screen: while it shows a file that is
not under the tree's root (Std's source, gone to from a name in the finder,
say), the tree is of the files around it, its folders opened to it: Std's
modules, in a tree called `Std`, or the package the file is in, or else its
folder. Going back to a notebook of the project brings the project's tree
back as it was left, and going again to that file brings its tree back.

A notebook deleted from the tree goes where one deleted from the start
screen does: the system's trash, or the notebooks folder's `.trash` where
there is none. Only a notebook can be deleted, not a folder or another file.
Deleting the notebook open says so in the question (`Delete notes.lidl, the
notebook open? y/n`); it is saved first, so that the trash has all of it,
and the start screen takes its place. If it cannot be saved, or the trash
will not take it, it is kept, and the status line says why.

## What is on the screen

- The file tree on the left, when it is shown.
- The notebook's title and file at the top, and whether its code checks.
- Its prose, as text with no box around it, wrapped to the window: a
  heading in bold and coloured, its `#` hidden, code between backticks
  coloured, an indented line kept indented. Only the line the cursor is on
  shows its Markdown as written (`# Collatz steps`), as Obsidian and Typora
  do.
- Each cell in a box of its own, set apart from the prose that describes
  it, its code coloured as the REPL's prompt colours it:
  - a code cell (```` ```idyll ````) titled `idyll`;
  - a run cell (```` ```idyll eval ````) titled `eval`, with its `id` if it
    has one, and its output under a rule in the same box; `stale` at the
    top right when the code or the cell changed since it was run;
  - a sketch (```` ```idyll skip ````) in a dashed box.
  The box of the cell the cursor is in is drawn bright, the others dim.
  What the checker says of a code cell is in its box too: each place
  underlined (red for an error, yellow for a warning, magenta for a goal),
  and each message under the code, below a rule that counts them (below,
  under Language features).
- The side pane on the right, when it is open: what code is at each stage
  of the compiler (below, under The finder and the IR pane), or the goals
  pane.
- Above the prompt, what the last entry came to, or where each error in
  the code is (the whole of what is wrong, when an error is in no cell).
- While the prompt has the keys, a bar beside the text the cursor was in.
- The REPL's prompt, and a line of the keys that work now. In the
  document it starts with the mode, `NORMAL` or `INSERT`, which the
  terminal's cursor shows too: a block in normal mode, a bar in insert
  mode; in a lesson, normal mode's line has `Space L k check` too (or, in
  a lesson answered in its box, `Tab the answer box` and `: prompt`).
- In a lesson, its answer box, right above the prompt (below, under The
  course); in the tour, its try box (below, under The tour).

## Keys

The notebook is one document with one cursor in it, which opens in normal
mode on its first line. `j` and `k` (or the arrows, in either mode) move a
line at a time through the text and the cells alike, from a paragraph's
last line into the next cell's first and back, keeping the column where
they can; the cursor never lands on a cell's fence or in its output. `i`,
`a` and the rest type where the cursor is, and `Esc` goes back to normal
mode (below, under Editing). What acts on a cell acts on the one the cursor
is in.

`Space` opens a menu that floats over the notebook, as Helix's does, with
what each next key does; `Space c`, `Space g`, `Space l`, `Space L` and
`Space T` open the cells', goals', language, lesson's and tour's menus the
same way. These keys
are the notebook's in normal mode; the editor's own are under Editing.

| Keys | What they do |
|---|---|
| `j` `k`, `↓` `↑` | The next or the last line, in text or a cell. A cell gone into is shown whole, when it fits on the screen; past the last line, the notebook is scrolled to its end. |
| `Ctrl-d` `Ctrl-u`, `PgDn` `PgUp` | Scroll half a screen, the cursor going with it. |
| `i`, `a`, `o` | Type before or after the cursor, or on a new line below it, in text or a cell. |
| `Esc` | Back to normal mode; in normal mode, drop what is selected. |
| `K` | What the name at the cursor is, in a card, in a cell. |
| `Space c c`, `Space c e`, `Space c s` | A new code cell, `eval` cell or sketch after the cursor's line, typing in it at once: in text the paragraph is split there, and in a cell it goes after the cell and its output. |
| `Space c t` | New text after the cursor's paragraph or cell, its placeholder selected for `c` to change. |
| `Space c k` | Keep the last entry at the prompt as a cell after the cursor's paragraph or cell: code if it declared something, `eval` if not. |
| `Space c o` | Edit the cursor's cell in `$VISUAL` or `$EDITOR`. |
| `Space c d`, `Space c u` | Delete the cursor's cell, its output with it; bring back the cell deleted last. |
| `Space n` | A new notebook, in the notebooks folder. |
| `Space e` | Show the file tree, and go to it, or hide it. |
| `Space f` | Open a file by name, from a picker that floats over the notebook: beside the notebooks open already, as a buffer, as Helix opens one. |
| `g n` `g p`, `:bn` `:bp` | The next or the last notebook open, each as it was left; the header says which of how many open it is. What `y` copied goes with you, for `p` there. |
| `Space b` | Choose among the notebooks open, from a picker. |
| `:bc` | Close this notebook (saved already), and show the next open. |
| `Space F`, `Ctrl-f` | Find a declaration, by name or type, and put it on the prompt; in the finder, `Ctrl-g` (or `Alt-Enter`) opens its source instead. |
| `Space i` | The cursor's cell at each stage of the compiler, in the side pane. |
| `Ctrl-w h`, `Ctrl-w l`, `Ctrl-w w` | The pane to the left or the right (the file tree, the notebook, the side pane), or the next. |
| `Space r` | Run the cursor's `eval` cell (elsewhere it says why nothing ran). |
| `Space R` | Run every `eval` cell, in order. |
| `Space g g` | The goals pane, beside the notebook, with the keys. |
| `Space g p` | Proof search on the goal chosen in the goals pane (or the first in the cursor's cell), the terms the checker takes offered in a picker. |
| `Space g t` | Tactic mode, on that goal. |
| `Space l h`, `Space l d`, `Space l f` | Hover, as `K`; go to the definition, as `gd`; set out the cursor's code cell with `idyll fmt`. |
| `Space L` | The lesson's menu, in a lesson (below, under The course). |
| `Space T` | The tour's menu, in the tour (below, under The tour). |
| `Tab`, `:` | Type at the prompt; `Esc` goes back to the document. In a lesson that asks what the checker will do, `Tab` goes to its answer box instead (below, under The course), and in the tour to its try box (under The tour); `:` still goes to the prompt. |
| `:config` | Open `config.toml` (the editor's keys, where notebooks go) in `$EDITOR`; each setting applies as soon as it is saved. |
| `:q`, or `Ctrl-c` at an empty prompt (not in tactic mode) | Leave. |

At the prompt, `Enter` runs the entry, `↑` `↓` go through earlier entries,
`Ctrl-f` finds a name to put in, `:t E` gives the type of `E`, `:ir E`
shows `E` at each stage of the compiler, `:tactic ?name` begins tactic mode
on a goal, `:w PATH` moves the notebook, `:q` leaves, and so does `Ctrl-c`
with nothing typed (in tactic mode it only leaves the prompt).

## The finder and the IR pane

`Space F`, or `Ctrl-f` in the document or at the prompt, floats the line
REPL's finder (its `Ctrl-F`, `idyll-driver/src/finder.rs`) over the
notebook: what the notebook's prompt sees, the module's code, its
package's and the prelude's, by name or by type as Hoogle matches one, or
`?` and a type for proof search. `Ctrl-g` (or `Alt-Enter`) goes to where
the name chosen is defined, to read its source, as `gd` goes to a name's
definition: one of the notebook's own at its line in the notebook, one of
Std's or the prelude's in its module of Std (opened as a source buffer,
below), and one of the package's in its module. `Enter` puts the name chosen on the prompt
at its cursor, and the prompt has the keys; a name that needs a `use` is
said so, and the `use` is entered before the line it was chosen for. The
module's own declarations are found at their lines in the notebook. What
the finder searches comes from the worker, made again only once the code
or the prompt's declarations have changed, so the first opening after a
change may say "a moment"; keys typed meanwhile are kept for it.

`Space i` shows the cursor's cell at each stage of the compiler, in the line
REPL's `:ir` viewer (`idyll-driver/src/viewer.rs`): its tokens, syntax
tree, HIR, Core, Cut, the Cut inlined, AxCut and LLVM IR, each a tab. A
code cell is shown after the notebook's other code cells, and an `eval` cell
or a sketch after all of them. At the prompt, `:ir CODE` shows `CODE`
after the prompt's session, `:ir` alone the last entry at the prompt (the
cursor's cell when nothing has been entered), and `:ir core,cut CODE` only
the stages named. What is wrong with the code is said above the prompt.
The stages are worked out on the worker; the pane says "a moment" until
they come.

The viewer opens in the side pane, on the right of the notebook, and has
the keys: `←` `→` (or `h` `l`, `Tab`, a stage's number) move between the
stages, `↑` `↓`, `PgUp` `PgDn`, `g` `G` scroll, `:` goes to the prompt, and
`Esc` or `q` closes it, the keys going back where they were. `Ctrl-w h`
leaves it open beside the notebook, and `Ctrl-w l` goes back to it. A
screen narrower than 100 columns has no room for it beside the notebook,
so there it floats over the notebook while it has the keys, and is behind
it while it has not.

## Running

A notebook has no hidden state: what is in the file is what a run sees.
Each run starts a fresh session, enters the module's code (every code cell,
where it is in the file), then the `eval` cells in order, so an `eval` cell
sees the code and the `eval` cells before it, and nothing typed at the
prompt. What each came to, as the REPL prints it, is written into the file
as the cell's ```` ```output HASH ```` block, `HASH` a short hash of the
code cells, the `eval` cells before it and the cell itself.

When the code has an error, the run and the prompt still see the rest of
it: each top-level declaration an error is in (a function's signature and
its equations together) is left out, again until what is left checks, and
an `eval` cell that fails says which declarations were left out. The error
itself is still shown where it is.

The prompt has a session of its own over the same code, which keeps what is
entered as `idyll repl` does.

The checker and the runs are on a thread of their own, so the screen never
waits on them. A notebook in a package's directory sees the package, as
`idyll repl` there does, and its code is entered after.

## Editing

The text and the cells are edited in place by the one cursor, with vim's
keys, or with Helix's if `config.toml` says `keys = "helix"`; the mode is
on the hints line, and in the cursor's shape.

With vim's keys, in normal mode `h` `j` `k` `l` and the arrows move (`j`
`k` going on into the text or cell above or below), `w` `b` `e` by words,
`0` `^` `$` to the line's start, first character and end, `gg` `G` (`5G`)
to lines and `%` to the matching bracket, a count before any of them
moving that many times. `d` `c` `y` `>` `<` take a motion (`dw`, `c$`,
`yj`, `dG`), a text object (`iw` `aw`, `i(` `a(` and the other brackets,
`i"` `a"` and the other quotes), or themselves for the line (`dd`, `cc`,
`yy`, `>>`, `<<`, `3dd`); `x` `X` delete a character, `s` `S` change one or
the line, `D` `C` delete or change to the line's end, `Y` copies the line,
`p` `P` paste, `r` replaces a character, `J` joins the next line on, `u`
and `Ctrl-r` undo and redo, `.` does the last change again, and `i` `a` `I`
`A` `o` `O` insert. `K`, `gd`, `gn` `gp` and `Space` are as below. `v` is
visual mode and `V` visual mode by lines: moves take the selection along,
`o` goes to its other end, `d` `c` `y` `>` `<` `J` act on it, and `v` `V`
or `Esc` go back. `Esc` in insert mode goes back to normal mode a
character back, as vim's does; in normal mode it drops a count or an
operator, and otherwise does what it does with Helix's keys. The line REPL (`idyll repl`)
has rustyline's vi keys with `keys = "vim"`, and its Emacs keys with
`keys = "helix"`.

With Helix's keys, in normal
mode `h` `j` `k` `l` and the arrows move, `j` `k` going on into the text or
cell above or below, `w` `b` `e` move by words and select the word moved
over, `gh` `gl` go to the line's ends and `gg` `ge` to the first and last
lines of the cell, or of the stretch of text between cells, the cursor is
in; `x` selects the line (again, the next too), `d` deletes what is
selected, `c` does that and inserts, `y` copies, `p` `P` paste after and
before, `u` `U` undo and redo, `i` `a` `I` `A` insert, `o` `O` open a line
below or above, `K` says what the name at the cursor is, `gd` goes to its
definition, `Space l` is the language menu, and `Esc` drops what is
selected. `v` is select mode, as Helix's: each move then takes the
selection along (`j` `k` stay in the cell), `y` `d` `c` act on what is
selected and go back to normal mode, and `v` or `Esc` go back too (`Esc`
dropping the selection); the status line says `SELECT`. In insert mode keys type, the arrows move (and cross into the
text or cell next to it, as `j` `k` do), `Enter` starts a line indented as
the last one (in a cell, two more after `=` or the word `where`, `of` or
`let`), `Tab` is two
spaces (but in a cell after a name, a `.` or a `|>`, where it completes),
and `Esc` goes back to normal mode. `Esc` never leaves the
document: `:` goes to the prompt, and so does `Tab`, but in a lesson that
asks what the checker will do, where `Tab` goes to its answer box.

In a cell, completion offers what may be written as you type, from the
language server in process (as its completion in an editor does): the
names in scope at the first letter of one, a module's after `Q.`, the
modules in a `use`'s path and what one gives in its `( )`, and after
`x |>` only the functions that take the type of `x`, best fit first (those
that take it as their only or last argument, then as their first of
several, then those that take any type), what is in scope before what the
type's module gives under its whole path. The offers float under the
word, each with its type, and are narrowed by what is typed: `Tab` takes
the one chosen, `Ctrl-n` `Ctrl-p` or the arrows choose, and `Enter` takes
it once one is chosen that way (else it starts a line, as ever); `Esc`
puts them away and is normal mode too, as Helix's does. `Tab` after a
name, or `Ctrl-n` anywhere, asks for them when they are not up, and then
`Enter` takes the first and `Esc` only puts them away.

Typing a fence (```` ``` ````) in text makes a cell of what follows it, and
changing a cell's fence changes where it ends: the notebook is read again,
the cursor where it was. Deleting all of a stretch of text leaves the
cursor where it was, in the emptied place, to type in; once the cursor
moves on, the empty stretch is gone.

The notebook is saved half a second after each change, and its code is
checked again then. It also watches its file and reads it again when
another editor changes it, so it can sit beside VS Code or Helix; changes
made in both at once keep the notebook's. `Space c o` hands the cursor's
cell to `$VISUAL` or `$EDITOR` in a file of its own, named as Idyll so the
editor colours it, and takes it back when the editor ends.

## Language features and the goals pane

The notebook asks the language server's own functions
(`idyll-driver/src/lsp/features.rs`) in-process, on the worker, with no
JSON-RPC between: the server's state holds the notebook as a file it has
open, its text as the notebook has it now, and its package read once.

**Diagnostics.** Each time the code is checked, what the checker says of
a place in a code cell is shown in that cell's box: the place underlined
(red for an error, yellow for a warning, magenta for a goal, and only
while the cell is as it was checked), and under the code, below a rule
that counts them, each message with its line and column in the file, and
what its label and help add. Above the prompt there is a line for each
error, saying where it is, so that one in a cell off the screen is not
missed; an error in no cell (in the package's own modules, say) is shown
there in full, as before.

**Hover.** `K` in a cell, in normal mode (or `Space l h`), opens a card
under the cursor with the type of the name there, what kind of name it is
and where from, and its doc comment, as VS Code shows them; in text it says
that hover is for code. `Space l h` from the file tree, with the cursor in a
cell, shows the cell's first goal (what is in scope, and the type wanted),
or else the first name the cell declares. The next key puts the card away;
`Esc` does only that.

**Go to definition.** `gd` in a cell, in normal mode (or `Space l d`
there), moves the cursor to where the name at it is defined: in this
notebook, onto the name in the cell it is in; in another notebook (a `.lidl` file), that one is opened beside this one (`g p` comes back); and
in a module of code, Std's or the prelude's or one of the package's, that
module is opened beside this one as a source buffer, on the line the name
is defined on (below). Where there is no file to open, the status line
says where (`path:line`).

**Source buffers.** A module of code opened to be read (by `gd`, by
`Ctrl-g` in the finder, or from the file tree or `Space f`) is a buffer
beside the notebooks, gone through with `g n` `g p`, chosen with
`Space b` and closed with `:bc` as they are. It is read-only: its lines
are numbered, the line gone to is marked in the margin, and the header
says the file, where it is from (`Std`, or the package) and where the
cursor is. The cursor moves with the editor's keys (`h` `j` `k` `l`, `w`
`b` `e`, `gg` `ge`, `gh` `gl`, `Ctrl-d` `Ctrl-u`, `v` to select and `y`
to copy, for `p` in a notebook), `gd` goes on to the definition of the
name at it (in this file, or in another opened beside it), and `K` says
what that name is; a key that would type or delete says the file is only
read here, and so do the cells', runs' and goals' keys. `Space F` and the
prompt work from it as from a notebook. It is read again when another
editor changes the file.

**Formatting.** `Space l f` sets out the cursor's code cell with `idyll fmt`,
as the formatter sets out each cell of a literate module, as a file of its
own; a cell that does not parse is left as it is, and so are `eval` cells
and sketches.

**The goals pane.** `Space g g` opens the goals pane in the side pane, on
the right, and gives it the keys: every goal in the notebook, `?name : T`,
with its line (and its cell's `id`, if it has one), and under it what is in
scope there, refreshed each time the code is checked. `j` `k` choose a
goal, `Enter` puts the cursor on it, in its cell (the pane stays open, and
`Ctrl-w l` goes back to it), `t` begins tactic mode on it, `p` (or
`Space g p`) runs proof search on it, and `Esc` closes the pane. Proof search tries what tactic
mode's `search` tries (a variable in scope, `Refl`, a variable applied to
another) and then the finder's proof search of the goal's type, each in
the goal's place in the code, and offers every one the checker takes in a
picker: `↑` `↓` choose, `Enter` puts it in the goal's place, and `Esc`
closes it.

## Tactic mode

A goal, `?name`, is a part of the code not written yet: the checker says
what type is wanted there and what is in scope, and the rest still checks.
Tactic mode fills one a step at a time
(`idyll-driver/src/notebook/tactic.rs`). `:tactic ?name` at the prompt, or
`Space g t` with the cursor in a cell, begins it on code that checks but for
its goals. The pane above the prompt then shows the goal worked on, under
what is in scope there, and the prompt takes a tactic per line:

| Tactic | What it puts in the goal's place |
|---|---|
| `intro x y`, `intros` | `(\x -> \y -> ?g1)`, for a goal that is a function; `intros` takes all its arguments, named as its type names them. |
| `exact e`, `refine e` | `(e)`, which may have goals of its own. |
| `apply f` | `(f ?g1 .. ?gn)`, the fewest arguments, up to six, that check. |
| `cases x`, `induction x` | A `case` on `x`, a goal for each constructor of its type. A recursive call on a field is the inductive hypothesis, which the checker sees is structural. |
| `search` | A variable in scope, `Refl`, a variable applied to another, then what proof search finds, the first that checks. |
| `undo` | The step before, back. |
| `:qed`, `:abandon` | Leave tactic mode with the proof in the code, or with the code as it was before it. |

There is no second checker in it: each step's text is put in the goal's
place in the notebook's code and checked, kept only if the checker takes
it, and then written into the file. So the new goals, their types and what
is in scope at each, are what the checker says of them. The goals a step
makes are worked on before the others left. `:t E` still answers at the
prompt. There is no `rewrite` yet. `tests/tactic.rs` builds a
proof by induction and the course's lesson on tactics a step at a time.

## The course

**Learn Dependent Types**, the course `:learn` opens, is a collection of
notebooks (`idyll-driver/src/notebook/course/`): twenty-one lessons in four parts,
each explaining one thing in its text, declaring what it uses in its code
cells, and asking one thing in the cell called `exercise`. What checks the
exercise, the hints, a model solution and why it works are kept apart, in
`course.json`, so that the page gives nothing away. **Learn Dependent Types**
on the start screen lists the lessons, the first not done chosen; `:learn` and
`:learn N` at a prompt do the same. A lesson's notebook is written into
`Learn` in the notebooks folder the first time it is opened, and is yours
from then on; the lessons done are kept in the user data folder (`learn`).

| Keys | What they do |
|---|---|
| `Tab`, `Space L a` | Go to the answer box, in a lesson that asks what the checker will do (`:` still goes to the prompt). In the box `Tab` goes on to the prompt, and `Esc` or `Enter` back to the document. A lesson with an exercise has nothing to type in its box, so `Space L a` is not in its menu, and `Tab` goes to the prompt. |
| `Space L k`, `:check` | Check the exercise. |
| `Space L h`, `:hint` | A hint; again, the next one, each telling more. |
| `Space L s`, `:solution` | A solution, and why it works. |
| `Space L n`, `Space L p`, `:next`, `:back` | The next lesson, or the last one. |
| `Space L c`, `:learn` | The lessons. |
| `:answer TEXT` | Answer a lesson that asks what the checker will do, at the prompt, as the box does. |

**The answer box.** A lesson that asks what the checker will do has a box
at the bottom, above the prompt, for the answer, checked as it is typed:
its border is neutral while it is empty, half typed or being checked, red
when it holds a whole answer that is wrong, and green when it is right,
which marks the lesson done as `Space L k` does. Red and green show, and
a right answer marks the lesson done, only once the box's text has stayed
as it is for a moment (350 ms) or the box is left, so that an answer met
on the way to another (`y` on the way to `yes`, `Type` on the way to
`Type 1`) does not flash. Its title says the same
in words (`✓ right`, `✗` and why), so that `--plain` shows it too. A type
is checked as a type first: the worker declares `check0 : (A) -> (A)`. When
that fails only as text on the way to an answer fails (a bracket still
open or an arrow still to finish, a name not in scope that begins one that
is, as `Ve` begins `Vec`, or a type still short of an argument, as
`Vec (S Z)`), or holds a goal, the box stays neutral, with the checker's
reason dim in its title. Any other failure is a whole answer, and wrong:
`Vec Bool (S (S Z))` (its arguments swapped), `Vec 2 Bool` (an `Int` for a
`Nat`), `Vec (S (S Z)) Bool Bool` (an argument too many) or `Boolean` (no
name in scope begins so) turn the box red. An answer in words is whole once a
word either way, or a number, is in it. The worker checks one answer at a
time, tagged with the text it is for: keys never wait on it, and an answer
about text since typed over is dropped and the box's text as it is then
checked. A lesson with an exercise has the same box, titled `exercise`,
with nothing to type in it: a moment after each change, once the code
checks with no goals left, the exercise is checked as `Space L k` checks
it, and the box turns red or green. While a change is not saved yet, or is
being read or checked, the box says `checking…` and is neutral; with goals
left it says `not finished yet: a goal is still to fill`.

A lesson asks for a declaration to write (`define`), one the checker
refuses to put right (`fix`), or what the checker will do (`predict`). A
declaration is checked by the checker itself, after the notebook's code: it
has to have the type the lesson wants (a hidden `check' : T` with
`check' = name`), no goal may be left in the code, the exercise may not be
`@terminating`, and each of the lesson's tests, an expression, must say what
the lesson wants, as the prompt says it. A typed answer is compared by the
checker, each of it and the type wanted taken where the other is wanted; a
worded one by its words. `tests/learn.rs` replays the course: every model
solution passes, a plausible wrong one does not, and no exercise passes as
it starts.

The lessons came from front/'s REPL (`IdyllBoot/port/front/src/Course.mw`). The
one on tactic mode (15) now proves `doublePlus` rather than `plusOne`, which
the checker proves with `Refl` alone, and three others were changed because the checker now knows addition (`plus n m` and
`plus m n` are one), so `times` stands in for `plus` where a proof by
induction is the point. front/ also turned down a native that takes a type
in a proof; the notebook does not check for that yet.

## Practice

**Competitive Programming**, the practice set `:practice` opens, is a
second course (`idyll-driver/src/notebook/practice/`), taken the way the
course on dependent types is: problems that get harder, in four parts
(Warm-up, Easy, Medium, Hard), and after them short lessons on the ideas
they use (recursion, hash maps, prefix sums, two pointers, stacks, greedy
choices, dynamic programming, sliding windows, binary search, depth-first
search). **Competitive Programming** on the start screen lists them, the
first not done chosen; `:practice` and `:practice N` at a prompt do the same.
They are written into `Practice` in the notebooks folder the first time
each is opened, and the ones done are kept in the user data folder
(`practice`).

A problem says what to write, with examples, and asks for it in the
`exercise` cell. It is solved when its code passes every one of its tests
(eight to thirteen, some of them large inputs built by an expression): the
exercise box turns green, and the note says `all N tests pass`; until then
it says which test failed first, `test 3 of 9 fails: ...`, and what the code
gave. `Space L h` gives hints, each telling more.

`Space L s` (`:solution`) opens the problem's **worked solution**, a
notebook of its own in `Practice/Solutions/`: what is asked, the first idea
that works and what it costs, where its time goes, the better idea, the
solution and why it is right, its examples run as `eval` cells, and what it
costs against the first idea. It links to the lessons on the ideas it uses. In it,
`Space L n` goes on to the next problem, `Space L p` back to its own, and
`Space L c` to the contents. A notebook is a problem of the set only in the
set's own `Practice` folder: a folder of yours called `Practice` is yours.

**Links.** A link in a notebook's text, `[hash maps](../hash-maps.lidl)`, is
drawn underlined, and `g d` (`Space l d`) with the cursor on it opens the
notebook it names, from the folder of the notebook it is in. A notebook
of a course that is not written yet, such as a lesson a worked solution
links to, is written first, as the course ships it. (Only into that course's
folder: a link elsewhere opens what is there, and writes nothing.) A web address is not
opened: the line at the bottom says to open it in a browser.

`tests/learn.rs` replays the set as it does the course: every model solution
passes, a plausible wrong one does not (greedy where only a table works, a
missed tie), and no exercise passes as it starts. `tests/practice.rs` checks
each worked solution's code against its problem's tests, its links, and
that every notebook in the folder ships (`practice/files.rs`). To add a
problem: its notebook and worked solution in the folder, a line each in
`files.rs`, and its entry in `practice.json` (type, tests, hints, a
solution, a wrong answer, and the ids of the lessons it uses).

## The tour

**Tour** on the start screen, or `:tour` at a prompt, is the line
REPL's tour (`idyll-driver/src/tour.rs`) in the notebook: a notebook a
section (the basics, grades, dependent types, pattern matching, effects,
modules), written into `Tour` in the notebooks folder the first time it is
opened, and yours from then on. Each step is a `##` heading, its words as
text, and its examples as cells: one that declares something a code cell,
so it is checked and coloured as any cell is, and seen by the cells, the
prompt and the try box; an expression an `eval` cell, run with `Space r`
(`Space R` runs them all); and one the checker turns down an `eval` cell
too, after a line saying what it is turned down with, so that running it
shows the error. (Declarations that start with `@linear` are an `eval`
cell, as `@linear` would make the whole notebook linear.) The few steps
whose words are about the line REPL say it the notebook's way. The header
says which step the cursor is in, `tour · step 7 of 68`.

| Keys | What they do |
|---|---|
| `Space T n`, `Space T p`, `:next`, `:back` | The next or the last step: the cursor on its heading, at the top of the screen; past a section's end, the next section's notebook. A step whose heading is not in your copy any more is gone past. |
| `Space T t`, `:try` | The step's next example of one line in the try box, to read, change and run, as the line REPL's `:try` puts it on the prompt: one of its `eval` cells (an example of more lines, or one that declares something, is in the step's cells already). The try box does not see `eval` cells, so an example that uses a name one of them declares (`app`, in Grade polymorphism) is left to its cell, and the step says so. |
| `Space T c` | The sections, each with its steps, in a pane over the whole notebook, on the one the cursor is in. `↑` `↓` or `j` `k` choose (`g` and `G` the first and the last), `Enter` goes to the section's first step, and `Esc` or `q` closes the pane and leaves the notebook as it was. |
| `:tour off` | Says how to leave the tour: it is its notebooks, so `:q`, or another notebook (`Space f`). |
| `:tour`, `:tour N`, `:tour grades` | The tour's first step, step `N`, or where a section starts (`basics`, `grades`, `dependent`, `matching`, `effects`, `modules`). |
| `Tab` | Go to the try box; in it `Tab` goes on to the prompt, and `Esc` back to the document. |

**The try box.** At the bottom, above the prompt, as a lesson's answer box
is, a box for code to try. As it is typed, its type is said in the box's
title (`: Int`, or what a declaration declares), its border neutral, and
the code is coloured as a cell's is; the worker is asked one question at a
time, and an answer about text since typed over is dropped and the box's
text then asked about (what it still begins with keeps its colours
meanwhile), so keys never wait. `Enter` runs it as the prompt runs an entry, in the prompt's session
(the section's code, and what was tried before, so a declaration tried is
kept): the border turns green (`✓ ran`) when it ran, and red, with the
first line of why, when it did not, until it is changed, and what it came
to is shown above the box, as an entry's is (`42 : Int`, coloured as the
line REPL colours it, as an `eval` cell's output is). The text stays, to change and
run again; `↑` `↓` go through what was tried, and `:t E` works there too.
Nothing runs before `Enter`, so code with effects (`writeLine`,
`intBetween`) runs only when asked. While it runs, the title says so;
`Esc` leaves the box, but a loop in it cannot be stopped yet. When the
notebook is read again, after a change to its code, the type is asked
again.

`idyll --plain` and the line REPL keep their own tour (`:tour`, `:next`,
`:back`, `:try`), as TUTORIAL.md describes. Every step's examples are
replayed by the tests both ways: in order in one session, each section from
a fresh session, and as the notebook takes them (the code cells a module
that checks, the `eval` cells run after it in order).

## Not built yet

A practice problem's tests have no time limit yet, so a slow answer that
is right passes; its worked solution says what the fast one costs.

In the design's order: editing a file that is not a notebook (an `.idl`
module opens only to be read, and `o` in the file tree hands it to
`$EDITOR`), and other panes in the side pane;
of the language features, references and rename (`Space l r`, `Space l n`),
completion at the prompt and in the try box, inlay hints, signature help, formatting a cell
when it is left, and the code actions the design lists; then MCP, the
debugger, packaging and the GUI. The cursor edits one cell or stretch of
text at a time, and what `u` would undo is forgotten when it moves into
another (coming back too); what `y` copied goes with it, and to another notebook open. What is
selected stays selected after `y`, as in Helix, until `Esc`.
Copying reaches the notebooks open here, not the system's clipboard. Hover and go to definition read a notebook in a package's folder
on its own, with Std, as the language server reads a file that is none
of the package's modules, so a name of the package's own is not found
there yet; and going to a definition in another notebook
opens it at its start, not at the definition. The finder's proof search (`?` and a type) runs where the finder
does, so the screen waits on it, as the line REPL's does; `:ir` does not
see the notebook's package, as the line REPL's does not see its, and the
viewer's lines are cut at the pane's edge, not wrapped. A run's `timeout=` is not used yet (every
run has the REPL's 20 seconds), a run cannot be stopped from the notebook,
and the prompt takes one line at a time.
