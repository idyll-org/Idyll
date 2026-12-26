# Literate Idyll

A literate module is a Markdown document with its code in fenced cells,
named `Name.lidl`, and it is a module exactly as `Name.idl` is. A notebook
([NOTEBOOK.md](NOTEBOOK.md)) is a literate module, so a folder of notebooks
is already most of a package. This file says what is built, and at its end
what is not.

The reader is `compiler/idyllic/src/literate.rs`.

## The format

A literate file is CommonMark. A fence (three or more backticks or tildes)
whose info string starts with the
word `idyll` is a *cell*; everything else is prose, fences in other
languages included (and what is inside them, so a ```` ````markdown ````
block can show a cell without being one).

| Info string | Kind | What the compiler does with it |
|---|---|---|
| `idyll` | Code | Part of the module's text. |
| `idyll eval` | Run | Not part of the module: an entry run against it, as one typed at `idyll repl` is, its result kept in the `output` block after it. |
| `idyll skip` | Sketch | Shown as Idyll, never compiled: a wrong example, or an idea. |
| `output HASH` | Result | Written by the tool, after a run cell, and ignored by the compiler. `HASH` is a short hash of the cell and what it depended on, so that a stale result can be shown as stale. |

After the kind, a cell may carry `key=value` attributes: `id=name`, a name
for links and tools that stays put (a letter, then letters, digits, `-` and
`_`, one cell to a name), and `timeout=60s` (or `500ms`, `2m`), how long a
run of it may take (which nothing keeps to yet).

A file may open with TOML front matter between two `+++` lines. Its keys are
`title`, which the notebook's course names its lessons by, and `defer`, for
the deferred type errors of the typed-holes design, which does nothing yet. A
`[dependencies]` table is an error: a module takes its dependencies from its
package's `Idyll.toml`.

````markdown
+++
title = "Collatz"
+++
# Collatz

How many steps it takes to reach 1:

```idyll
steps : Int -> Int ! Div
steps n
  | n == 1 = 0
  | n % 2 == 0 = 1 + steps (n / 2)
  | otherwise = 1 + steps (3 * n + 1)
```

27 is the famous slow one.

```idyll eval id=slow
steps 27
```

```output 9c1e
111 : Int
```
````

## How it compiles

The reader makes every byte of the file that is not in a code cell a space,
line breaks kept. What is left is ordinary Idyll at the file's own byte
offsets, lines and columns, read by the passes as any module is: a
literate module means what the same code in a `.idl` file means, and
diagnostics, goals, breakpoints and the language server need no mapping of
positions. A cell starts at column 0, not inside a Markdown list, so that
its columns are the module's; one indented is an error.

The compiler reads a `.lidl` file so where it lexes a module, keeping the
file's own text for what it says about it, so a message shows the line as
written. What is wrong with the Markdown is said there too:

- a cell of no kind (```` ```idyll run ````), which is then compiled as a sketch;
- an attribute that is not `id` or `timeout`, or a bad value of one;
- two cells of one `id`;
- a cell indented, or inside a list;
- front matter that is never closed, or that has `[dependencies]`;
- and, as warnings, a cell never closed (it runs to the end of the file)
  and a front-matter key that is not known.

## Where it is read

- **Packages.** `src/A/B.lidl` is the module `A.B`, as `src/A/B.idl` is.
  Both for one module is an error, as `Main.idl` beside `Lib.idl` is;
  `Main.lidl` and `Lib.lidl` are roots. A `.lidl` file alone is a package of
  one module, as a `.idl` file is.
- **`idyll fmt`** sets out each code cell on its own, and leaves the prose,
  run cells and sketches alone (docs/STYLE.md). `idyll lint` skips a literate
  file.
- **`idyll tree`, `idyll names`, `idyll rename`** read the code cells where
  they are in the file; `rename --write` edits only code.
- **The language server** serves a `.lidl` file as a `.idl` one
  (docs/EDITOR.md), and the VS Code extension highlights it as Markdown
  with Idyll in each cell.
- **The notebook**, `idyll notebook File.lidl`, shows the file with each
  cell in a box of its own, runs its `idyll eval` cells and writes their
  `output` blocks (docs/NOTEBOOK.md).

Not built yet:

- a notebook outside a package with `[dependencies]` of its own;
- what `timeout` and `defer` are for;
- running `idyll eval` cells as doc tests in `idyll test`, with `--bless` to
  rewrite their outputs;
- reading a literate module in `IdyllBoot/`, the compiler written in Idyll.
