# Lingua's documentation

[DESIGN.md](DESIGN.md) is the design: why each part is the way it is, from the
grammar to the build, and what Idyll changes in what the macros write. Start
there for the whole picture.

The guides below each cover one area in the detail needed to use it: what to
write, what gets generated, the defaults, the errors and the limits.

| guide                              | covers                                                                 |
| ---------------------------------- | ---------------------------------------------------------------------- |
| [drivers.md](drivers.md)           | `newSession`, `batchSession`, `parallelSession`, `sharedSession`: one set of queries as an editor's compiler or a batch compiler, and when threads are used |
| [build.md](build.md)               | `make!`: units, what the compiler is given and the files it may touch, options and profiles, parts, parallel scheduling and `parallel = false` |
| [languages.md](languages.md)       | `lang!`: names scoped by sort, pattern macros over a sort's view, writing a program in a language's effect, `with reflect`, tree languages |
| [passes.md](passes.md)             | `pass!`: what the traversal does on its own, `Sort.Prod` cases, `node`, cases that answer several nodes, `from` for a pass over part of a program, and folds |
| [format.md](format.md)             | `format!`: rules, layout within a width, indent-only mode, and the next line's indent |
| [cli.md](cli.md)                   | `cli!`: commands and fields, how a flag is written (dashes, a letter, other names), options given more than once, one of a few values, options several commands or every command takes, a version and a default command |
| [server.md](server.md)             | `lsp!`: features, a language's own requests, what the server says it can do, and testing one |
| [debugger.md](debugger.md)         | `dap!`: a debugger from a machine the language can step -- breakpoints, steps, pause, frames, variables, the console -- and testing one |
| [repl.md](repl.md)                 | `repl!`: features, multi-line entries, keys, completion, the finder, themes, and commands: `:help`, `:quit`, `:theme` and a language's own |
| [mcp.md](mcp.md)                   | `mcp!`: a language's tools served to agents over the Model Context Protocol -- tools, their parameters and answers, and testing a server |
| [highlighting.md](highlighting.md) | semantic tokens: how a token gets its class, `resolved`, and how the editor and the prompt share one answer |

Every macro is an ordinary function of tokens (`Std.Macro`), brought into
scope by `use` and called with `!`:

```idris
use Lingua (syntax, lang, pass, database, format, cli, make, lsp, repl, dap, mcp)
```

Those macros are Lingua. What one writes is named after what it was given --
`syntax! { pub Calc … }` leaves `CalcTree`, `parseCalc`, `rootCalc` -- and
nothing of the parser, the trees or the tables behind them has to be named to
use it. The types that a macro's features take and answer are in a module for
each: `Lingua.Diagnostic`, `Span`, `Table`, `Data`, `Query`, `Cli`, `Lsp`,
`Repl`, `Dap`, `Mcp` and `Make`. What is under `Lingua.Internal` is what the
macros' code calls. A program should not: it changes without notice.

Most examples in the guides are taken from tested code in
[examples/](../examples): `Calc` (the grammar, languages, passes and a
database), `Session` (a database with `mcp!`, `repl!`, `lsp!` and `dap!`),
`Tool` (`cli!`), `Format` (`format!`) and `Build` (`make!`).

## Defaults at a glance

| choice                                   | default                     | to change it                          |
| ---------------------------------------- | --------------------------- | ------------------------------------- |
| a compiler's queries                     | sequential                  | `parallelSession db`                  |
| a batch's threads and their inputs       | a copy each                 | (`sharedSession db` is the same here) |
| a build's units                          | parallel                    | `\| parallel = false`                 |
| a language's programs as `Datum`s        | not `Reflect`               | `with reflect`                        |
| a formatter                              | indents only, 2 spaces      | `width N`, `indent N`                 |
| a prompt's theme                         | `soft`                      | `\| theme = "…"`, or `:theme` at run time |

## Related packages

The prompt is built on three packages that work without Lingua:

- [LineEditor](https://github.com/idyll-org/LineEditor): reading an entry, with
  history, completion and multi-line editing.
- [Fuzzy](https://github.com/idyll-org/Fuzzy): ranking texts by a few typed
  letters.
- [Doodle](https://github.com/idyll-org/Doodle): drawing in a terminal, a cell
  at a time.
