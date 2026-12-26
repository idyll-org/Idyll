# Idyll for VS Code

Language support for Idyll (`.idl`) and literate Idyll (`.lidl`). Syntax
highlighting is a TextMate grammar, there from the start, **Idyll: Run
Test** runs the `@test` under the cursor with the `idyll` you have, and F5
debugs (`idyll dap`, below).

Everything else comes from the language server, `idyll lsp` (docs/EDITOR.md
says what it answers and how). Where no `idyll` that serves one is found, the
extension highlights and starts no server. With one running, it gives:

- **Semantic highlighting**: the server colours each name by what it
  resolved to, which tells a type from a constructor (`Maybe` and `Just` are
  both capitalised) and a function from a variable.
- **Diagnostics**: syntax, name and type errors as you type, each where it
  was found. A file is checked as a module of its package, against the
  package's other modules and its dependencies.
- **Lints**: what `idyll lint` finds in an open `.idl` file (docs/LINT.md),
  with a quick fix for each that can be fixed, and **Fix all safe lints in
  the file**.
- **Hover**: the type of the name under the cursor (or of the term, where
  it is no name), where it is from, and the `--` comment above its
  definition, in the package or in Std.
- **Go to definition, references and rename** (F2): to a definition in the
  file, in another module of its package, or in Std or the prelude (their
  sources, written out to a directory of their own to be read); every use
  of a name in the package; and a rename of one the package defines
  everywhere it is meant, in every module. A name from the prelude, Std or
  another package cannot be renamed from here.
- **Inlay hints**: the type the checker gave each parameter and `let` that has
  none written (not the parameters of a function written with guards or in
  several equations); each type named in it is a link to its declaration.
- **Completion**: the names in scope, with their types (the definition's
  locals first); after `x |>`, what `x` can be piped into (a function taking
  it last, then one taking it first of several); after a module's name or
  alias and a `.`, what it gives, and after a type's, its constructors; in a
  `use`, the modules under the path, and in its `( )` what that module gives.
  A definition half written, which does not parse, is completed from the file
  as it last parsed, and from what it binds as written.
- **Outline and symbols**: a file's declarations, and **Go to Symbol in
  Workspace** (Ctrl+T) over every declaration of the package, the prelude,
  Std and the dependencies, by name or, for a query such as `Int -> String`,
  by type, as the REPL's finder searches.
- **Formatting**: `idyll fmt`, on save by default and on Format Document
  (Shift+Alt+F). It formats what is in the editor, unsaved changes included,
  replacing only the lines that change, and a file that does not parse is
  left as it is.
- **Testing**: a **▶ Test** link above each `@test` runs that one test with
  `idyll test --exact`, as a task, exactly as the command line would.
  **Idyll: Run Test** runs the one the cursor is in, with the links hidden
  too.
- **Debugging**: a **▶ Debug** link above each top-level function, which
  runs that function alone in the debugger ([below](#debugging)).
- **IRs**: **Idyll: Show IR** opens the definition under the cursor as HIR
  (names resolved), as Core (what the checker elaborated), as Cut (what
  Idyll's runtimes are handed) or as AxCut (what they lower it to; this one
  needs `glade`), beside the source, read in its package as a build reads
  it. It follows the cursor, and marks in the IR the name the cursor is on.

**Idyll: Restart Language Server** starts it afresh, as changing
`idyll.server.path` does.

## Literate Idyll

A `.lidl` file is a literate module: Markdown, with Idyll in fenced cells
(```` ```idyll ````, ```` ```idyll eval ```` for an entry run against the
module, ```` ```idyll skip ```` for a sketch). It is highlighted as Markdown
with Idyll inside each cell, and the server serves it as it does a `.idl`
file: semantic highlighting, diagnostics, hover and the rest work in its code
cells, at the file's own lines and columns, and formatting sets out the code
cells and leaves the prose alone. Lints are not given in it. Breakpoints and
the **▶ Debug** and **▶ Test** links work in it too.

## Colour theme

The extension comes with the Idyll colour scheme, as two themes: **Idyll
Dark** and **Idyll Light**, chosen with **Preferences: Color Theme**. Each
kind of name has a colour of its own:

| What                          | Dark      | Light     |
| ----------------------------- | --------- | --------- |
| Keywords                      | `#B393F4` | `#8A3FB5` |
| Types                         | `#FFB07A` | `#B4541A` |
| Modules and paths             | `#E0A3F5` | `#9A3FB8` |
| Constructors                  | `#889FEC` | `#3F5BC4` |
| Functions and operators       | `#FFE08A` | `#9A6A0E` |
| Variables and parameters      | `#A5B7F2` | `#4A67D6` |
| Numbers                       | `#FFD866` | `#8A5D08` |
| Strings                       | `#A9DC76` | `#1E7A4F` |
| Attributes and goals          | `#E6B66C` | `#8A6A2A` |
| Comments                      | `#8C898D` | `#5C6576` |

An effect's operations and macros are coloured as functions, and so is a
local function. Punctuation, arrows and the operators built into the language
are left the colour of the text. The window and the terminal's sixteen colours
follow the same palette, with a royal blue accent.

A type, a constructor and a module are all capitalised, and only the
language server knows which is which, so those three are told apart by
semantic tokens, with `idyll lsp` running. The themes are not tied to Idyll
files, and colour any language whose server sends semantic tokens the same
way.

## Debugging

`idyll dap` is the debug adapter (docs/DEBUGGER.md): it builds the package
with positions and names and hands it to Glade's debugger, `glade dap`, with
`glade` found as `idyll run` finds it.

- **F5** with no `launch.json` debugs the package of the open file (or the
  file alone, where it is in none), from `main`. Breakpoints are set in the
  gutter of any `.idl` or `.lidl` file of it, before or while it runs; function
  breakpoints take a function's name.
- It stops at a breakpoint, steps over, into and out, and pauses; the call
  stack shows each function by its Idyll name, and **Variables** its locals
  with their Idyll types (a constructor, a record or a list opens up), the
  effect handlers in force, and, folded away, Glade's registers and heap.
  What the program prints is on the debug console.
- **▶ Debug**, the language server's link above each top-level function, asks
  for its arguments, written as Idyll writes them (`42 "text" True`), and
  debugs that function alone, stopping as it is entered; what it answers is
  printed when it returns. **Idyll: Debug Function…** does the same for the
  one under the cursor.
- A program that does not compile is not launched: what the compiler said is
  on the debug console.

A `launch.json` entry takes `program` (a package's directory, or a `.idl` or
`.lidl` file), `args`, `stopOnEntry`, `cwd`, `env`, `package` (a workspace's
member), `backend` (`"glade"`, for a package whose debug builds run on Silo),
and `entry` (`function`, `args`, and the `file` it is in) to debug one
function:

```json
{
  "type": "idyll",
  "request": "launch",
  "name": "Debug double",
  "program": "${workspaceFolder}",
  "entry": { "function": "double", "args": ["21"] }
}
```

Not yet: programs that start threads, stepping backwards, conditional
breakpoints (a condition is ignored), and positions in Std (its functions are
shown by name, with no source).

## Settings

|                            |                                                       |
| -------------------------- | ----------------------------------------------------- |
| `idyll.server.path`        | the `idyll` that serves `lsp`                         |
| `idyll.driver.path`        | the `idyll` that runs a test and debugs               |
| `idyll.inlayHints.enabled` | show the types of parameters and `let`s               |
| `idyll.test.codeLens`      | show a "Test" link above each `@test`                 |
| `idyll.debug.codeLens`     | show a "Debug" link above each function               |
| `idyll.trace.server`       | log the traffic with the server, for debugging        |

Format on save and semantic highlighting are on for Idyll files (`[idyll]`
and `[literate-idyll]`) through VS Code's own settings, and this extension is
the default formatter for them, so that another formatter set as the default
for every language (Prettier, say) does not take Idyll files. They are turned off as any other setting is:

```json
"[idyll]": { "editor.formatOnSave": false, "editor.semanticHighlighting.enabled": false }
```

## The server

The extension runs `idyll lsp`. It looks for an `idyll` (`src/resolve.js`) on
your `PATH` first, then in `$IDYLL_HOME/bin` and `~/.idyll/bin`, where
`idyllup` installs it, then, in a workspace you trust, a checkout's own build
at `target/release/idyll` in a folder you opened. Each it finds is started as
the editor starts it, `idyll lsp --stdio`, with nothing to read, and must take
that and stop before it is chosen, so an `idyll` with no `lsp` is passed over.
`idyll.server.path` names one instead. Without one, the extension highlights,
and says nothing.

The test runner and the debugger look for `idyll` in the same places, but for
a checkout's own build, which `idyll.driver.path` can name; the test runner
asks each it finds whether it has `idyll test --exact`; the debugger, whether
it has `idyll dap` (started with nothing to read, it ends at once).

`build.sh` packages the extension as `idyll-<version>.vsix`, which every
release carries too; `scripts/install.sh --with-extension` builds and
installs it.

`npm test` runs the search's tests, those of how "▶ Debug" splits the
arguments typed for it, and checks of the colour themes and of literate
files' highlighting (`node --test`, no VS Code needed).
`npm run test:e2e` runs the real VS Code, headless (under `xvfb-run -a` on
Linux), with this extension, against `idyll lsp` on a small package
(`test/e2e/Demo`), and asks for each of the server's features through
VS Code's own commands: `IDYLL_SERVER` names the `idyll` to serve (the
checkout's `target/debug/idyll` by default), `IDYLL_GLADE` a `glade` to run
the Test lens with (without one, that test is skipped), and `VSCODE_PATH`
a VS Code already on disk (otherwise one is downloaded into `.vscode-test/`).
