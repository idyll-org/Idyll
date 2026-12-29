# lingua

Compilers written as their specification, in Idyll.

You write the grammar, the languages after it and what changes between them.
Lingua's macros write the rest: a parser that never gives up, a lossless tree
with every byte of the input in it, the typed syntax read off that tree, where
every node came from, and the plumbing of each pass.

```idris
use Lingua (syntax, lang, pass)
use Scythe (Lexer)
use Std.Collections.Vector as V
use Std.Collections.Vector (Vector)

@derive(Lexer, PartialEq, Debug)
@pub
data Token
  = @regex("[ \t\r\n]+") Whitespace        -- no `@skip`: the tree keeps it
  | @token("let") Let
  | @token("=") Equals
  | @token("+") Plus
  | @token(";") Semi
  | @regex("[0-9]+") Number String
  | @regex("[a-zA-Z_][a-zA-Z0-9_]*") Ident String

syntax! {
  pub Mini
  lexer Token
  trivia { Whitespace }
  tokens { "let" = Let, "=" = Equals, "+" = Plus, ";" = Semi, "ident" = Ident _, "number" = Number _ }
  precedence Expr { left "+" }
  grammar {
    File = Binding*
    Binding = "let" name:Name "=" value:Expr ";"
    Name = "ident"
    Expr = Number | NameRef | Add
    Number = "number"
    NameRef = "ident"
    Add = lhs:Expr "+" rhs:Expr
  }
}

-- The language the grammar implies, and one without `+`.
lang! { pub Surface from Mini }

lang! {
  pub Core extends Surface
  Expr - Add
  Expr + Prim { op : String, args : Vector Expr }
}

-- Only what changes. Everything else is copied, and every node written says
-- where it came from.
pass! {
  pub lower : Surface -> Core
    | Add { lhs, rhs } -> Prim { op = "add", args = V.fromList #[lhs, rhs] }
}

-- parseMini       : String -> (MiniTree, Vector (Int, String))
-- surfaceFromMini : MiniTree -> Maybe SurfaceProgram
-- lower           : SurfaceProgram -> CoreProgram
```

That is all a compiler imports. What a macro writes is named after what it
was given, so the names above come from `Mini`, `Surface`, `Core` and `lower`,
and the parser, the trees and the tables behind them stay behind them.

The syntax is an [ungrammar](https://rust-analyzer.github.io/blog/2020/10/24/introducing-ungrammar.html).
The guides are in [docs/](docs/README.md), and the whole design in
[docs/DESIGN.md](docs/DESIGN.md).

## AI disclosure

Lingua is written with AI coding agents: Anthropic's Claude, through Claude
Code. Most of the code, the tests, the documentation and the commit messages in
this repository were written by an agent, under the direction of the project's
author, who decides the design and what goes in. Read it, and rely on it, with
that in mind.

## The macros

All of them come from `Lingua`: `use Lingua (syntax, lang)`, then `syntax! { … }`.

- **`syntax!`** reads the grammar and two tables beside it -- which lexer
  token each quoted token is, and how left-recursive rules bind -- checks it,
  and writes the parser and the typed tree: `parseMini`, a type and a cast per
  rule, an accessor per element (`miniBindingName`), and what reads the tree
  (`rootMini`, `childrenMini`, `textMini`, `spanMini`). A mistake in the
  grammar is reported where it is written.
- **[`lang!`](docs/languages.md)** declares an intermediate language, read off
  a grammar or as changes to another, with a pattern per production
  (`coreExprPrim!{op, args}`).
- **[`pass!`](docs/passes.md)** is the cases that change something between two
  languages. Cases are ordinary Idyll, effects and all, and a pass may carry a
  context down the tree or fold a program into a value.
- **[`database!`](docs/drivers.md)** declares a compiler's steps as queries:
  each remembered and run again only when something it read has changed, for
  an editor, or each worked out once, for a build.
- **[`format!`](docs/format.md)** declares a formatter against a grammar's
  rules, laid out within a width.
- **[`cli!`](docs/cli.md)** declares a command line: commands, options, help,
  completions, and mistakes drawn against what was typed.
- **[`make!`](docs/build.md)** declares a build over compilation units, each
  compiled on a thread of its own and again only when it has to be, with
  dependencies fetched and locked.
- **[`lsp!`](docs/server.md)** declares a language server over a database:
  diagnostics, hover, definition, references, rename, completion, symbols,
  formatting and [highlighting](docs/highlighting.md).
- **[`repl!`](docs/repl.md)** declares a prompt over a database, coloured as
  the server colours a file, with completion, a finder and commands.
- **[`dap!`](docs/debugger.md)** declares a debugger over a machine the
  language can step.
- **[`mcp!`](docs/mcp.md)** declares a language's tools for agents.

## The modules beside them

A macro that is given functions has types for them to take and answer. Each is
in a module of its own:

| module              | holds                                                          |
| ------------------- | -------------------------------------------------------------- |
| `Lingua.Diagnostic` | what a compiler says about a program, the effect a pass reports with, and drawing it |
| `Lingua.Span`       | where something in the source is                               |
| `Lingua.Table`      | a side table a pass fills as it goes: its binders, say         |
| `Lingua.Data`       | `Datum` and `Reflect`: a value written down, to keep between runs |
| `Lingua.Query`      | `QueryError`, what asking a database may raise                 |
| `Lingua.Cli`, `Lsp`, `Repl`, `Dap`, `Mcp`, `Make` | what each of those macros' features take and answer, and how a test talks to one |

`Lingua.Internal` is what the macros' code calls, and changes without notice.

## Examples

[Calc](examples/Calc) is a calculator's grammar, languages and passes;
[MiniML](examples/MiniML) a whole compiler with every tool around it;
[Session](examples/Session), [Tool](examples/Tool), [Format](examples/Format)
and [Build](examples/Build) a small one of each macro.

## Building

```sh
idyll build
idyll test
```

## Licence

BSD 3-Clause: see [LICENSE](LICENSE).
