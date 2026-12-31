# Pretty

Wadler-style pretty printing, for [Idyll](https://github.com/idyll-org/Idyll).
You build a document from text, line breaks, groups and nesting. Rendering
lays it out in a given width: each group goes on one line if it fits, and is
broken if it does not.

This package is a port of Rust's [`pretty`](https://github.com/Marwes/pretty.rs)
0.12.5. It renders documents exactly as the crate does, annotations included.
Text that is not ASCII is measured with
[UnicodeWidth](https://github.com/idyll-org/UnicodeWidth), the port of
the `unicode-width` version the crate uses.

## AI disclosure

Pretty is written with AI coding agents: Anthropic's Claude, through Claude
Code. Most of the code, the tests, the documentation and the commit messages in
this repository were written by an agent, under the direction of the project's
author, who decides the design and what goes in. Read it, and rely on it, with
that in mind.

## Install

In `Idyll.toml`:

```toml
[dependencies]
Pretty = { git = "https://github.com/idyll-org/Pretty", branch = "main" }
```

## Use

```idris
use Pretty.*
use Std.Collections.Vector as V
use Std.Collections.Vector (Vector)

data Sexp = Atom String | List (Vector Sexp)

@terminating
sexp : Sexp -> Doc ()
sexp s =
  case s of
    Sexp.Atom a -> text a
    Sexp.List xs -> intersperse (V.map sexp xs) line |> nest 1 |> group |> parens

square : Sexp
square =
  Sexp.List (V.fromList #[
    Sexp.Atom "define",
    Sexp.List (V.fromList #[Sexp.Atom "square", Sexp.Atom "x"]),
    Sexp.List (V.fromList #[Sexp.Atom "*", Sexp.Atom "x", Sexp.Atom "x"])
  ])

shown : Vector (Result String String)
shown = V.map (\w -> render w (sexp square)) (V.fromList #[40, 20, 10])
```

The three widths give:

```text
(define (square x) (* x x))
```

```text
(define
 (square x)
 (* x x))
```

```text
(define
 (square
  x)
 (* x x))
```

The crate builds documents with methods on an allocator. Here they are plain
functions, taking the document last so that calls chain. `append` stands in
for the crate's `+`. Lists of documents are `Vector`s.

### Building

- **Text:**
  - `text s`, where text that is not ASCII is measured in terminal columns;
  - `asString x`, for any `x` with `Display`;
  - `space`;
  - `reflow s`, which fills lines with the words of `s`.
- **Breaks:**
  - `hardline`, which always breaks;
  - `line`, a break or a space;
  - `line_`, a break or nothing;
  - `softline` and `softline_`, which break only where they must.
- **Combining:** `append a b`, `concat docs`, `intersperse docs sep` and
  `optional (Maybe doc)`.
- **Layout:**
  - `group d`, which is flat if it fits;
  - `nest n d`, `align d`, `hang n d` and `indent n d`;
  - `flatAlt broken flat`.
- **Enclosing:** `enclose before after d`, and `parens`, `brackets`, `braces`,
  `angles`, `singleQuotes` and `doubleQuotes`.
- **Context:** `column f` and `nesting f` build a document from the current
  column or indentation. `widthOf f d` follows `d` with `f` of the width `d`
  took. The crate calls this `width`, which here names the text-measuring
  function.
- **Choice:** `union a b` renders `a` if it can and `b` otherwise. `fail` is a
  document that cannot be rendered.
- **Annotations:** `annotate value d`.
- **Blocks:** `format indent (block affixesVector body)` lays a body out
  inside layers of prefixes and suffixes (each `affixes prefix suffix`),
  fitting as many layers on the first line as it can. `nested` indents what a
  layer encloses. This is the crate's `BlockDoc`.

The `Doc` constructors are public, as the crate's are. The crate's `Nil` is
`Empty` here, because lists already use `Nil`. A `Text` made by hand is
measured in bytes, as in the crate.

### Rendering

- `render width d` gives `Ok` of the text, or `Err` if the document failed.
- `renderChunks width d` gives the text as `Write` chunks, with `Push` and
  `Pop` around annotated parts, so a caller can style them. Adjacent text is
  joined into one chunk.
- `printDoc width d` prints the text.

## How it's made

The modules in `src/` translate the crate's builders and its renderer.
The renderer's stack of commands is kept entry for entry as the crate keeps
it: a hard line break takes its indentation from the next command on the
stack, and an annotation ends when the stack returns to the size it had. Both
behaviours depend on the stack's exact shape.

**`src/Cases.idl`** holds 2,000 random documents. Each records the calls that
build it and what the crate renders for it, including the annotations, in
three widths. The documents use every builder and every kind of text, and
they include:

- column, nesting and width functions;
- unions and failures;
- blocks.

`src/Tests.idl` builds each document and checks that the port renders it as
the crate did. Run `scripts/generate.sh` to regenerate the cases; it needs a
Rust toolchain.

## Licence

MIT, like pretty: see [LICENSE](LICENSE) and [COPYRIGHT](COPYRIGHT).
