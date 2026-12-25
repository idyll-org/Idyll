# `idyll lint`

`idyll fmt` only moves the space between tokens. It never adds, removes or
reorders one, so it can't turn one way of writing something into another.
Section 2 of the style guide (docs/STYLE.md) is the rules for those
choices, and `idyll lint` points out where code breaks them: an `if` chain
that should be guards, a chained `let ... in let`, a full path written
twice, a prefixed constructor. Where it can, it fixes them.

The design, and Chris's decisions on it (2026-12-24), are in the Claude Doc
"Idyll linter design". This page is what is built.

```
idyll lint [PATHS] [--fix] [--unsafe-fixes] [--deny WHAT] [--json]
```

`PATHS` are files or directories, as for `idyll fmt`: a directory means
every `.idl` under it, but for what is built (`target`) and what is hidden.
The default is `.`.

## Rules

Each rule is one rule of section 2 of the style guide, and its help links
back to it. None finds anything yet: each is built in its own step, with a
sweep of Std and the ports so that turning it on breaks nothing.

| Rule | Asks for | Level | Fix |
|---|---|---|---|
| `guards` | a definition whose whole body is an `if` chain takes guards | warning at 2+ `if`s, hint at 1 | safe |
| `let-chain` | one `let` block, not `let ... in let` | warning | safe |
| `repeated-path` | `use` a module whose full path is written twice | warning | unsafe (it picks a name) |
| `ctor-prefix` | constructors don't repeat their type's name | warning | rename, private types only |
| `codata-case` | codata destructors are upper case | warning | rename, private types only |
| `compare-plus-one` | `x < y + 1` on `Int` is `x <= y` | warning | safe on a literal, unsafe otherwise |

A hint is advice: an editor draws it faintly, and it never fails a run.

## Turning lints off

**For a package**, its `Idyll.toml`:

```toml
[lint]
allow = ["ctor-prefix"]   # off
deny = ["guards"]         # its warnings are errors
```

A workspace's `[lint]` table is its members', and a member's own table
changes what it names on top of it. A name no lint has is an error.

**For a declaration**, `@allow` on its own line above it, as the style guide
writes attributes. Above a signature, it covers the equations under it too:

```idris
@allow("guards")
step : Int -> Int
step n = if n < 0 then 0 else n
```

**For a module**, the same at the top of the file with a blank line after
it, as `@linear` is written:

```idris
@allow("repeated-path")

use Std.Collections.Vector as V
```

`@allow` takes one or more names, each a string. The compiler passes over
it; a name no lint has is reported (`unknown-lint`). There is no comment
form, `-- lint: allow`: a mistyped comment silently does nothing, and a
mistyped attribute is said.

## Fixes

Every fix is labelled, as clippy's applicability and ruff's fix safety are:

| Label | Means | Made by |
|---|---|---|
| safe | the same program: shown to compile to the same Cut | `--fix`, and the editor's quick fix |
| unsafe | valid code, but it may change what the program does, or it picks a name | `--fix --unsafe-fixes`, or the editor's quick fix, which says so |
| none | too wide to make blindly, such as renaming a public constructor | nothing: the lint only says it |

`--fix` makes each finding's first safe fix (or its first fix of either
kind, with `--unsafe-fixes`). A fix whose edits overlap one made before it
waits for the next run. Then:

1. The file is read again. If it can't be, none of its fixes are kept.
2. It is set out by `idyll fmt`, if it was set out before.
3. Its package is checked. If the fixes would add an error, none are kept.

The file is linted again, and what is left is said.

## Output and exit status

Findings are drawn as the compiler draws warnings, on standard error, each
with its rule in brackets (`[guards]`), and a last line counts them. With
`--json`, one object is written on standard output, `"format":
"idyll-lint/1"`:

```json
{
  "format": "idyll-lint/1",
  "files": [
    {
      "file": "src/Main.idl",
      "diagnostics": [
        {
          "rule": "guards",
          "severity": "warning",
          "message": "...",
          "start": { "offset": 7, "line": 1, "column": 8 },
          "end": { "offset": 15, "line": 1, "column": 16 },
          "help": ["..."],
          "fixes": [{ "title": "...", "applicability": "safe", "edits": [{ "start": 7, "end": 15, "text": "..." }] }]
        }
      ]
    }
  ],
  "skipped": [{ "file": "...", "why": "..." }],
  "fixed": [{ "file": "...", "fixes": 2 }],
  "unfixed": [{ "file": "...", "why": "..." }],
  "failed": [],
  "problems": [],
  "counts": { "errors": 0, "warnings": 1, "hints": 0 }
}
```

Offsets are bytes, from 0; lines and columns count from 1, a column in
characters. Only files with findings are listed. The same tree always
writes the same text. A file that does not parse, or that the formatter's
grammar can't read (a grammar macro's examples), is skipped and listed.

The run fails if a file can't be read, a `[lint]` table or `--deny` names
no lint, or an error is found. `--deny warnings` fails it on any warning
too; `--deny guards` makes that rule's warnings errors. A hint never fails
it.

## In the editor

`idyll lsp` publishes each open file's lints with the compiler's
diagnostics, and offers their fixes as quick fixes (docs/EDITOR.md,
section 4).

## Where it lives

The rules are `compiler/idyllic-lint`, beside `idyllic-format`, whose
lossless tree they read: the parser turns `if` into `case` and keeps no
comments, so an `if` chain and a hand-written `case` look the same to it.
A rule that needs names or types asks for them through `Facts`.
`idyll-driver/src/lint.rs` is the command, and the language server calls
the same crate.

boot/ has no lossless tree or formatter yet, so the linter is Rust only
for now; it is held to golden tests so that boot/ can port it once it has
a formatter. boot/'s parser will need to pass over `@allow` as the Rust
one does.
