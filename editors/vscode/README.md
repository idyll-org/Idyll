# Idyll for VS Code

Language support for Idyll (`.idl`). Syntax highlighting is a TextMate
grammar, there from the start, and **Idyll: Run Test** runs the `@test` under
the cursor with the `idyll` you have.

Everything else comes from a language server, `idyll lsp`, which the Rust
`idyll` serves (docs/EDITOR.md says what it answers and how). An `idyll`
older than it has none, and then the extension highlights and starts no
server. With one running, it gives:

- **Semantic highlighting**: the server colours each name by what it
  resolved to, which tells a type from a constructor (`Maybe` and `Just` are
  both capitalised) and a function from a variable.
- **Diagnostics**: syntax, name and type errors as you type, each where it
  was found. A file is checked as a module of its package, against the
  package's other modules and its dependencies.
- **Hover**: the type of the name under the cursor (or of the term, where
  it is no name), where it is from, and the `--` comment above its
  definition, in the package or in Std.
- **Go to definition, references and rename** (F2): to a definition in the
  file, in another module of its package, or in Std or the prelude (their
  sources, written out to a directory of their own to be read); every use
  of a name in the package; and a rename of one the package defines
  everywhere it is meant, in every module. A name from the prelude, Std or
  another package cannot be renamed from here.
- **Inlay hints**: the type the checker gave each parameter and `let` that
  has none written.
- **Completion**: the names in scope, with their types (the definition's
  locals first), and what a module gives after its name or its alias and a
  `.`. A definition half written, which does not parse, is completed from
  the file as it last parsed, and from what it binds as written.
- **Outline**: a file's declarations.
- **Formatting**: `idyll fmt`, on save by default and on Format Document
  (Shift+Alt+F). It formats what is in the editor, unsaved changes included,
  and a file that does not parse is left as it is.
- **Testing**: a **▶ Test** link above each `@test` runs that one test with
  `idyll test --exact`, as a task, exactly as the command line would. **Idyll: Run Test** runs the one under the cursor.
- **IRs**: **Idyll: Show IR** opens the definition under the cursor as HIR
  (names resolved) or as Cut (what Idyll's runtimes are handed) beside the
  source. It follows the cursor, and marks in the IR the name the cursor is
  on.

There is no debugger yet: Idyll has no debug adapter.

## Settings

|                            |                                                       |
| -------------------------- | ----------------------------------------------------- |
| `idyll.server.path`        | the `idyll` that serves `lsp`                         |
| `idyll.driver.path`        | the `idyll` that runs a test                          |
| `idyll.inlayHints.enabled` | show the types of parameters and `let`s               |
| `idyll.test.codeLens`      | show a "Test" link above each `@test`                 |
| `idyll.trace.server`       | log the traffic with the server, for debugging        |

Format on save and semantic highlighting are on for Idyll files through VS
Code's own settings, so they are turned off as any other is:

```json
"[idyll]": { "editor.formatOnSave": false, "editor.semanticHighlighting.enabled": false }
```

## The server

The extension runs `idyll lsp`, where an `idyll` serves one: the Rust
driver's does, from the release that has this server on.

The extension looks for it (`src/resolve.js`): on your `PATH` first, then
in `$IDYLL_HOME/bin` and `~/.idyll/bin`, where `idyllup` installs it, then,
in a workspace you trust, a checkout's own build at `target/release/idyll` in a
folder you opened. Each it finds is started as the editor starts it, `idyll
lsp --stdio`, with nothing to read, and must take that and stop before it is
chosen, so an `idyll` with no `lsp` is passed over. `idyll.server.path` names
one instead. Without one, the extension highlights, and says nothing.

The test runner looks for `idyll` in the same places, and asks each it
finds whether it has `idyll test --exact`.

`npm test` runs the search's tests (`node --test`, no VS Code needed).
