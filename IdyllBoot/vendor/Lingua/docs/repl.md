# The prompt: `repl!`

`repl!` declares an interactive prompt over a compiler's database. What is
being typed is a file of a session, and each feature is a function of the
database and that file, the same shape `lsp!` takes. Several can be the very
functions the language server uses.

```idris
use Lingua (repl)

repl! {
  pub Prompt "miniml" for Session
    | text = setSessionSource
    | eval = shownIn
    | tree = treeOf
    | errors = errorsOf
    | completion = completionAt
    | declarations = declarationsOf
    | indent = indentStyle
    | prompt = "> "
    | history = ".miniml_history"
}
```

This writes `runPrompt ()`: entries are read and each printed as `eval` says,
until there are no more. `for Session` means the prompt makes its database with
`newSession ()`. The entry being typed is always file `0`.

It also writes `effect PromptEffects = {Console, Terminal, Fs, Mut, Thread,
Div}`, what every feature runs with: a feature is typed `! PromptEffects`, or
with a smaller row where it does less (`shownIn : SessionDb
-> Int -> String ! {Thread, Mut, Div}`). A prompt whose features need more
says so after the database: `for Session ! { Random }`.

## Features

Only `text` and one of `eval`, `answer` or `speak` are required. Each of the others
turns something on.

| feature        | type                                         | what it gives                              |
| -------------- | -------------------------------------------- | ------------------------------------------ |
| `text`         | `db -> Int -> String -> ()`                  | how what is typed reaches the compiler     |
| `eval`         | `db -> Int -> String`                        | what entering an entry prints; nothing, if it is empty |
| `answer`       | `db -> Int -> Vector Spoken`                      | in place of `eval`: what entering it answers, a part at a time, each `ToOut` or `ToErr` |
| `speak`        | `db -> Int -> (Spoken -> ()) -> ()`          | in place of `eval`: the same parts, each handed over as it comes and written then |
| `tree`         | `db -> Int -> MiniTree`                      | colour, multi-line entries, indentation    |
| `errors`       | `db -> Int -> Vector Int`                         | where the parser's errors are, in bytes    |
| `completion`   | `db -> Int -> Int -> Vector (String, String)`     | Tab: names and what each is, at a byte     |
| `declarations` | `db -> Int -> Vector (String, String, String)`    | Ctrl-F: name, what it is, what is said of it |
| `search`       | `db -> Int -> String -> Vector Hit`               | Ctrl-F, answered by the language: see [A language's own search](#a-languages-own-search) |
| `panes`        | `Vector (String, db -> Int -> String -> Int -> Opened e)` | the language's panes, each opened by a key or a command: see [Panes](#panes) |
| `modes`        | `Vector (String, db -> String -> Maybe String)`   | the modes a command may enter: see [Modes](#modes) |
| `status`       | `db -> Int -> String`                        | what is written above every line           |
| `start`        | `db -> String -> String`                     | what beginning says: a mode's, given the text it was entered with; the prompt's own, given `""` |
| `indent`       | `MiniTree -> String`                         | what a continuation line opens with        |
| `commands`     | `Vector (String, String, String, db -> String -> Reply)` | the language's own `:` lines        |
| `unknown`      | `db -> String -> Reply`                      | a `:` line that is no command: what it does, given the whole line |
| `prompt`       | text                                         | what a line starts with; `"> "` if omitted |
| `history`      | text                                         | the file entries are kept in between runs  |
| `theme`        | text                                         | the theme it starts in; `soft` if omitted  |
| `own`          | text                                         | which of the prompt's own commands it has: `"help quit"`; all three if omitted |
| `remember`     | text                                         | `"lines"` to keep `:` lines in the history too, as typed; `"entries"` if omitted |
| `interrupt`    | text                                         | `"quit"` for Ctrl-C to end the prompt; `"drop"`, giving the entry up, if omitted |

`prompt`, `history`, `theme`, `own`, `remember` and `interrupt` are text in
quotes; the rest are function names. Mixing them up, naming a feature a prompt
does not have, leaving out `text`, or giving more than one of `eval`, `answer`
and `speak` or none of them, is an error where it was written.

Each of `answer`'s parts is written on a line of its own: a `ToOut` to
standard output, a `ToErr` to standard error, in order. An empty one writes
nothing. `LinguaRepl.saying` makes an `answer` of an `eval`.

`answer` gives its parts once the entry has run, so anything the run itself
prints comes before all of them. `speak` is given a function to call with
each part instead, and each is written when it is given. A part said before
the run, such as an error or `name : scheme`, then comes before what the run
prints, and a part said after it comes after.

Without `tree` the prompt colours nothing from the tree, never indents, and
takes every entry as finished. (A database with a language server is still
coloured; see [Colour](#colour).)

## Entries of several lines

An entry is **unfinished** when the parser found something wrong with it and
every error is at its end. What is there is right as far as it goes.

| typed            | errors at       | Enter                    |
| ---------------- | --------------- | ------------------------ |
| `1 + 2`          | none            | enters it                |
| `let x =`        | the end         | starts a new line        |
| `let = 1 in x`   | inside          | enters it, as an error   |
| `let = 1 in`     | inside and end  | enters it, as an error   |

That is all a language has to supply to get multi-line entries: `tree` and
`errors`. No list of opening and closing brackets is needed.

The new line opens with what `indent` answers. Given a formatter's
`indent<Name>` (see [format.md](format.md#the-next-lines-indent)), an entry is
indented as it is typed the way the formatter would indent it:

```text
> let x =
    41 + 1 in x
42 : Int
```

Continuation lines are set in by the prompt's width, then by the indent.
Alt-Enter and Ctrl-J start a new line whatever the text.

## Keys

The line is [LineEditor](https://github.com/idyll-org/LineEditor)'s.

| keys                                   | do                                                |
| -------------------------------------- | ------------------------------------------------- |
| Left, Right, Ctrl-B                    | move by a character                               |
| Home, End, Ctrl-A, Ctrl-E              | to the start or end of the line                   |
| Ctrl-Left, Ctrl-Right, Alt-B, Alt-F    | move by a word                                    |
| Backspace, Delete                      | delete a character                                |
| Ctrl-W, Ctrl-K, Ctrl-U                 | delete the word before, the rest of the line, its start |
| Up, Down, Ctrl-P, Ctrl-N               | between an entry's lines, then through history    |
| Tab                                    | complete as far as every candidate agrees         |
| Enter                                  | enter a finished entry, or start a new line       |
| Alt-Enter, Ctrl-J                      | start a new line                                  |
| Ctrl-F                                 | open the finder                                   |
| Ctrl-C                                 | give the entry up; with `interrupt = "quit"`, end the prompt |
| Ctrl-D on an empty entry               | end the prompt                                    |

Pasted text goes in as it is.

## Completion

Tab asks `completion` for everything that could be written at the cursor, and
offers what starts as the name before the cursor does. A name is letters,
digits, `_` and `'`.

`completion` is given a **byte** offset, which is what a compiler counts in.
The prompt converts from the cursor's character position.

## The finder

Ctrl-F opens a finder under the line, listing what `declarations` answered,
or what the language's `search` finds.

- Typing narrows the list to the declarations the letters are found in, the
  likeliest first. Matching is [Fuzzy](https://github.com/idyll-org/Fuzzy)'s,
  against the name and what it is, so typing `String` finds a `lines` whose
  type mentions it.
- The pane beside the list shows the chosen declaration: its name, what it is,
  and what is said of it.
- Enter puts the chosen name where the cursor was, replacing the partial name
  before it. `to`, Ctrl-F, `tot`, Enter turns `to` into `total`.

| keys                         | do                    |
| ---------------------------- | --------------------- |
| any character                | add to the query      |
| Backspace                    | take one back         |
| Up, Down, Ctrl-P, Ctrl-N     | move the choice       |
| Enter                        | take the chosen name  |
| Escape, Ctrl-C, Ctrl-G, Ctrl-F | put the finder away |

It is drawn with [Doodle](https://github.com/idyll-org/Doodle), twelve rows
high and up to a hundred columns wide.

### A language's own search

`declarations` is a list the finder ranks by the letters typed. A language
that knows more, such as what fits a type, gives `search` instead:

```idris
search : db -> Int -> String -> Vector Hit
```

It is asked on every keystroke with the query as typed, and what it answers
is shown in its order: the language decides what a query means and ranks what
it finds. A query that looks like a type can be matched against signatures,
up to argument order or instantiation, with the closest first. With `search`,
`declarations` is not used.

A `Lingua.Repl.Hit` is six texts:

| part     | is                                                              |
| -------- | --------------------------------------------------------------- |
| name     | what the list shows                                             |
| kind     | what it is: its type, its kind                                  |
| from     | where it is from: a module                                      |
| doc      | what is said of it                                              |
| insert   | the text choosing it puts on the line, in place of the partial name before the cursor |
| before   | an entry to run before the line it was chosen for, or nothing  |

The pane beside the list shows the kind, where it is from, what is said of
it, and what choosing it will do: `first runs: use Std.List as List` when it
brings an entry with it, or `puts: List.map` when what it puts is not its
name. A name that is not in scope is chosen as `List.map` with the `use` that
brings it in; the `use` is entered just before the line, when the line is
entered.

For names, `Lingua.Repl.ranked query textOf xs` is the finder's own ranking,
and `declared query decls` is what it does with `declarations`; a `search`
can use either and add what it finds by type. `finderPane look text at` is the
finder itself over a search `look`, for one of a language's own `panes`.

The search runs on every key, so it should be quick: a query over an index of
declarations the database keeps, not a walk over the program.

## Panes

A pane is shown under the line until it is done with. The finder is one, and
a language gives its own with `panes`: a view of what a definition compiles
to, what a proof search found, a page of documentation.

```idris
repl! {
  pub Prompt "miniml" for Session
    …
    | panes = promptPanes
}

promptPanes : Vector (String, SessionDb -> Int -> String -> Int -> Opened PromptEffects ! PromptEffects)
promptPanes = V.fromList #[("ctrl-t", counter), (":count", counter)]

counter : (db : [] SessionDb) -> (file : [] Int) -> (text : [] String) -> (at : [] Int) -> Opened PromptEffects ! PromptEffects
counter db file text at = Lingua.Repl.pane counterOpen counterKey counterDraw db file text at

counterOpen : (db : [] SessionDb) -> (file : [] Int) -> (text : [] String) -> (at : [] Int) -> Int ! PromptEffects
counterOpen db file text at = 0

counterKey : (n : [] Int) -> (k : [] Key) -> Step Int ! PromptEffects
counterKey n k = case k.code of
  Code.Up -> Step.Go (n + 1)
  Code.Enter -> Step.Put ("n=" ++ showInt n) 3 ""
  _ -> Step.Close

counterDraw : (n : [] Int) -> (cols : [] Int) -> Buffer ! PromptEffects
counterDraw n cols = D.writeIn (D.blank 20 1) (D.area (D.blank 20 1)) 0 0 D.style ("count " ++ showInt n)
```

(`D` is `Doodle`, which the package depends on to draw: `use Doodle as D`,
`use Doodle (Buffer)`.)

Each pane is how it opens and the pane itself. `ctrl-x` opens it on a key,
on the line being edited; `:name` opens it as a command, and what follows
the command is the text it opens on.

`Lingua.Repl.pane open key draw` makes a pane of three functions over a state
of any type:

| function | type                               | does                                       |
| -------- | ---------------------------------- | ------------------------------------------ |
| `open`   | `db -> Int -> String -> Int -> s`  | its state, from the database, the entry, the line's text and the cursor |
| `key`    | `s -> Key -> Step s`               | what a key does                            |
| `draw`   | `s -> Int -> Buffer`               | how it is drawn, so many columns wide ([Doodle](https://github.com/idyll-org/Doodle)) |

A `Lingua.Repl.Step` is what a key does:

| step                  | the prompt then                                              |
| --------------------- | ------------------------------------------------------------ |
| `Go s`                | redraws the pane in state `s`                                |
| `Put text at before`  | closes it and puts `text` on the line, the cursor at character `at`; `before` is an entry run just before the line, or empty |
| `Enter text`          | closes it and enters `text` in place of the line             |
| `Close`               | closes it, and the line is as it was                         |

The finder is the pane Ctrl-F opens, unless a pane of the language's takes
Ctrl-F. A pane's state is hidden in what `pane` makes, so panes of different
states are one list.

A pane a command opens has no line to put text on: what it puts begins the
next entry instead, the cursor after it, for its user to go on with, and its
`before` is entered with that entry. Without a terminal, a pane a command
opens is closed at once, as nobody is there to press a key.

## Colour

What is typed is coloured token by token, each token having a class: `keyword`,
`function`, `variable`, `type`, `number` and so on. Where the classes come from
depends on the database:

- **The database has a language server.** If an `lsp!` with a `tree` feature
  was declared for the same database **before** the prompt, the prompt asks
  the server's `tokens<Server>`. That is the same answer the server gives an
  editor, name resolution included, so a file and an entry are coloured alike.
- **It has none.** The prompt classifies the tree's tokens itself, by kind and
  spelling.

No setting chooses between them; `repl!` finds the server at compile time.
[highlighting.md](highlighting.md) explains the classes and how a compiler
refines them.

## Themes

How each class is shown is a theme. Six are built in:

| theme    | character                                                                  |
| -------- | -------------------------------------------------------------------------- |
| `soft`   | the default: pastel shades from the 256-colour palette, the same whatever the terminal's own colours are |
| `bright` | a colour for everything name resolution tells apart, variables included    |
| `quiet`  | few colours, keywords bold; reads as well on a light ground as a dark one  |
| `editor` | like an editor's dark theme: functions blue, types yellow                  |
| `warm`   | red keywords, yellow functions, numbers apart from both                    |
| `plain`  | nothing coloured                                                           |

A class a theme does not mention is shown as it is. `soft`, for instance,
colours a function's name and leaves an ordinary variable uncoloured.

Start in a particular one with `| theme = "quiet"`. A name no theme has falls
back to `soft`.

## Commands

A line that starts with `:` is for the prompt, not the language. It is not
coloured, never counts as unfinished, and is not evaluated. It is written to
the history file only with `remember = "lines"`, and then an entry the
command answers with is not written as well. A command's name ends at
blank space of any kind, so `:t` and an entry on the line after it is `:t`
given that entry.

Every prompt has three, unless `own` names fewer:

| command        | does                                                             |
| -------------- | ---------------------------------------------------------------- |
| `:help`        | list the commands, each with what is written after it and what it is for |
| `:quit`        | end the prompt                                                   |
| `:theme`       | list the themes, each with a sample in its colours, the current one marked `*` |
| `:theme quiet` | switch to that theme for what is typed from then on              |

An unknown theme lists the ones there are. A name that is no command is
answered with what there is: `` `:x` is not something this prompt does: it has
`:type`, `:help`, `:quit`, `:theme` ``. With `unknown`, the language answers
it instead, given the whole line: `Reply.Entry line` hands it to the parser,
as a language whose own syntax has `:` lines would. A prompt command `own`
leaves out is such a line too.

Tab completes a command's name while the cursor is in it.

### A language's own

`commands` gives the prompt the language's commands, as a list. Each is four
things: its name, what is written after it, what `:help` says of it, and what
it does.

```idris
repl! {
  pub Prompt "miniml" for Session
    …
    | commands = promptCommands
}

promptCommands : Vector (String, String, String, SessionDb -> String -> Reply ! PromptEffects)
promptCommands = V.fromList #[
  ("type", "EXPR", "what an expression is, without running it", typeOfEntry),
  ("try", "", "enter an example", tryOne)]

typeOfEntry : (db : [] SessionDb) -> (rest : [] String) -> Reply ! PromptEffects
typeOfEntry db rest =
  let
    u = setSessionSource db 0 rest
  in case toResult (\(v : ()) -> sessionTyped db 0) of
    Ok (Ok t) -> Reply.Said (rest ++ " : " ++ t)
    Ok (Err ds) -> Reply.Said (renderToOutput "input.ml" rest ds)
    Err e -> Reply.Said "miniml: a query could not be answered"

tryOne : (db : [] SessionDb) -> (rest : [] String) -> Reply ! PromptEffects
tryOne db rest = Reply.Entry "let double = fun x -> x + x in double 21"
```

A list of commands is a vector of functions, so each says its row in full,
and its parameters `[]` (a function whose signature names no grades is
taken to use them at most once, and does not fit beside the others).

What a command does is a function of the prompt's database and the rest of
the line, trimmed. It answers a `Lingua.Repl.Reply`:

| reply          | the prompt then                                              |
| -------------- | ------------------------------------------------------------ |
| `Said text`    | writes `text`, or nothing if it is empty, and reads on       |
| `Pages title pages` | shows `pages`, each a name and its text, a page at a time (see below) |
| `Entry text`   | enters `text` as if it had been typed: evaluated, and kept in the history file unless the command's line was |
| `Edit text`    | begins the next entry with `text`, the cursor after it, for its user to go on with |
| `Leave text`   | writes `text` and ends the prompt; in a mode, leaves the mode with nothing |
| `Mode name text` | enters the mode `name` with `text` (see [Modes](#modes))   |
| `Back text`    | in a mode: leaves it, and the next entry of the prompt below begins with `text` |

The database is the one the entries are typed into, so a command asks the
compiler what an entry would: `:type` above sets the text and asks for its
type. What a command has to remember between lines, such as which module
entries are read in, it keeps in an input of the database.

**Pages** are for more than a line or two: what an entry is at each stage
of the compiler, say. At a terminal they are a pane under the line, `title`
in its border and each page's number and name across its top:

```
╭─ :ir 1 + 2 ──────────────────────────────────────────────╮
│ 1 tokens · 2 parse · 3 types                             │
│──────────────────────────────────────────────────────────│
│Int 1                                                     │
│Plus                                                      │
│Int 2                                                     │
╰─ ←→ page · ↑↓ scroll · esc close ────────────────────────╯
```

←/→, Tab and Shift-Tab, `h`/`l` or a page's number go from page to page, each
keeping how far it was scrolled. ↑/↓, PgUp/PgDn, Space, Home/End, `j`/`k`,
`g`/`G` and Ctrl-D/Ctrl-U scroll, and the bottom edge says which lines are
shown when not all of them fit. Escape or `q` closes it and reads on. The pane
is as tall as the longest page needs, up to what the terminal has room for.
Without a terminal each page is written under its name, a line between them
(`Lingua.Repl.pagesText`):

```
── tokens ──
Int 1
…

── parse ──
…
```

A test reads pages as it reads anything else said, from what the command
answered: `case act db "1 + 2" of Reply.Pages _ pages -> …`. The pane
itself is `Lingua.Repl.pagesPane title pages rows`, which a language can also
give as one of its own `panes`.

A language's command with the name of one of the prompt's own replaces it:
give a `quit` to say something on the way out, or a `help` to write your own.
`:help` lists the language's commands first.

## Modes

A mode is a prompt of its own inside the prompt: its own evaluation, grammar,
completion, commands, panes and prompt string, such as a proof assistant's
tactic mode, where each line is a tactic. It is a `repl!` written
`for Session mode`:

```idris
repl! {
  Scratch "scratch" for Session mode
    | text = setSessionSource
    | eval = keptIn
    | commands = scratchCommands
    | start = scratchStarted
    | status = scratchStatus
    | prompt = "scratch> "
}

promptModes : Vector (String, SessionDb -> String -> Maybe String ! PromptEffects)
promptModes = V.fromList #[("scratch", modeScratch)]
```

That writes `modeScratch db text` rather than `runScratch ()`. The prompt
that can enter it lists it in `modes`, by name, and one of its commands
enters it:

```idris
("scratch", "[NOTE]", "try things in a scratch prompt", scratchOne)

scratchOne : (db : [] SessionDb) -> (rest : [] String) -> Reply ! PromptEffects
scratchOne db rest = Reply.Mode "scratch" rest
```

- **Entering.** `Reply.Mode name text` enters the mode. Its `start`, a
  function of the database and `text`, sets the mode up (a tactic mode's
  goal) and answers what to say on entering.
- **Leaving.** In the mode, a command answers `Reply.Back text` to leave it
  and hand `text` back: the next entry of the prompt below begins with it,
  such as the term a tactic block built. `Reply.Leave ""` leaves with
  nothing, and so does Ctrl-D.
- **Nesting.** A mode may have `modes` of its own; leaving one returns to the
  one below.
- **State.** A mode shares the database of the prompt that entered it. What
  it keeps between lines, such as a goal stack, goes in an input of the
  database. The entry being typed is file 0, and its text is whatever is on
  the line, so state cannot be kept there.
- **History.** Each mode has its own `history` file, or none.

**`status`**, a function of the database and the entry, is written above
every line, for a prompt or a mode: a goal and the context it is proved in.
For now it is written again before each line, not drawn in place.

[examples/Session](../examples/Session/src/Prompt.idl)'s `:scratch` is a
mode, and its tests enter it, keep an entry and leave.

## History

With `history`, each entered entry is appended to that file and loaded on the
next run. Up and Down walk through it. Add the file to `.gitignore`; Lingua's
own ignores `.*_history`.

## Without a terminal

When input is a file or a pipe, entries are read a line at a time, as many
lines as each takes to be finished, and nothing is drawn. A prompt run by a
script prints what it would have: a command's pages one after another, each
under its name, and no pane a command opens.

## Testing a prompt

The editor and the finder are each a state and a function of a key, so a prompt
is tested by giving it keys:

```idris
charKey : Char -> Key
charKey c = T.key (Code.Character (C.toString c))

typing : String -> Vector Key
typing text = V.map charKey (V.fromList (S.chars text))

pressed : Key -> Event
pressed k = Event.Pressed k

prompted : Vector Key -> String ! {Console, Fs, Mut, Thread, Div}
prompted keys = snd (withOutput (\(u : ()) -> T.withEvents (V.map pressed keys) (\(v : ()) -> runPrompt ())))

@test
anEntryIsEvaluatedWhenItIsEntered : () -> () ! {Test, Console, Fs, Mut, Thread, Div}
anEntryIsEvaluatedWhenItIsEntered u =
  assertEq (S.contains "\n\r5 bytes\n" (prompted (V.append (typing "1 + 2") (V.singleton (T.key Code.Enter))))) True "what it says, on a line of its own"
```

[examples/Session](../examples/Session/src/Prompt.idl) has tests of
evaluation, commands, modes and colour from a server written this way (8),
and the library's `src/TestsRepl.idl` tests the prompt's parts (30):
continuation, completion, the finder, panes, pages and themes.

## Limits

- **A running entry cannot be interrupted.** Ctrl-C while `eval` is running
  ends the whole prompt. An entry that loops forever has to be killed with it.
  This waits on a way to interrupt a running evaluation from the console.
- **The theme is not remembered.** `:theme` lasts for the run; set the starting
  one with `| theme = …`.
- **Tab completes a command's name, not what follows it.** A command that takes
  an expression gets no completion inside it.
