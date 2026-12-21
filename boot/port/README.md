# boot/port/: what is to come into boot/ from elsewhere

`front/` is front/, the compiler written in Meadow (with Lingua and
Strata), as it was when it was removed from the repository with Meadow
(`master` at `e7a603a`; its own account of itself is `front/README.md`).
It is Meadow source (`.mw`); it goes once each module is ported or
settled as not to be.
It is here unbuilt, as the source the features it had and the Rust
compiler has not are ported from into boot/, in Idyll. Nothing here is
compiled or run: boot/'s build reads `src/` only.

Each module of `front/src` is one of three things.

## front/'s own features: to port into boot/

What only front/ had. Most stand on the checker, and come into boot/ as
it gets there (ROADMAP.md, *The compiler in Idyll*, *front/'s features*);
what does not is ported first.

| Module | Lines | What it is | Waits on |
| --- | --- | --- | --- |
| `Server.mw` | 1044 | the language server, `idyll lsp` (an `lsp!`): diagnostics, hover, definitions, references and rename, completion, outline, semantic colouring, formatting, inlay hints, a code lens per `@test`, `idyll/ir` | its protocol: nothing; what it says: each pass (lexing, parsing, renaming now; types after the checker) |
| `Session.mw` | 1318 | the queries the server, the REPL and the agent share (a `database!`): a package's files checked once an edit | the checker |
| `Agent.mw`, `Harness.mw` | 288 | the agent server, `idyll agent` (an `mcp!`): `check`, `goals`, `typeAt`, `search`, `prove`, `tactic`, `fill` | the checker |
| `Prompt.mw` | 2368 | the REPL (a `repl!`): entries, `:tour`, `:learn`, `:tactic`, `:prove ?goal`, `:declarations`, `:theme`, the session checked as one program | the checker, and the driver |
| `Tactic.mw`, `Items.mw`, `Spelled.mw` | 789 | tactic mode: `:by` intro, intros, exact, refine, apply, cases, induction, rewrite, search, undo; a declaration's source rewritten in place; terms printed back as source | the checker |
| `Course.mw`, `Trust.mw` | 1438 | the course, `:learn`: twenty lessons, and what a proof may not rest on (goals, natives, `@terminating`) | the lessons' text: nothing; marking them: the checker |
| `Paint.mw` | 190 | colours for the tour's and the course's text | nothing |
| `Cek.mw`, `World.mw` | 814 | the CEK machine on Core, which the REPL ran entries on where no runtime was | the checker (Core) |
| `Tour.mw` | 1195 | the tour, written out from `idyll-driver/src/tour.rs` | the REPL |
| `Main.mw` | 720 | the command line (a `cli!`): with the Rust driver's commands, `check`, `lsp`, `agent`, `replay`, and the passes' dumps | each command's pass |
| `Driver.mw` | 1143 | builds, as the Rust driver's; and the runtime found through its installer as well as `PATH`, Std kept for the editor between runs | the driver |

A language server on boot/ places an error that has no place of its own on
the name it is about, not at the top of the file (front/'s did not, which
idyll-org/Idyll's PR 77 was to put right, in front/, and was closed when
front/ went).

## The checklist: every feature front/ had

Every feature front/ had that the Rust compiler has not, from the survey
made when front/ was removed, each ticked when boot/ has it, or said what
it waits on. None comes off this list but by being ticked.

**The language server, `idyll lsp`** (`Server.mw`, `Session.mw`)
- [ ] the protocol: standard input and output, files opened, changed and
  closed, `--stdio` (waits on nothing)
- [ ] diagnostics of lexing, layout, parsing and renaming, each where it
  is, one with no place of its own on the name it is about (waits on those
  passes saying their errors with places)
- [ ] diagnostics of the checker, a file checked as a module of its
  package, against the package's other modules and its dependencies (the
  checker; packages)
- [ ] hover: a term's type, and the doc comment of a name defined here
  (the checker)
- [ ] go to definition, across files (renaming; packages)
- [ ] references and rename (renaming)
- [ ] completion: names in scope with their types, and what a module gives
  after `M.` (renaming; the checker for types)
- [ ] the outline (parsing)
- [ ] semantic colouring by what each name resolved to (renaming)
- [ ] formatting (a formatter in boot/)
- [ ] inlay hints: the types of parameters and `let`s (the checker)
- [ ] a "Test" code lens per `@test` (parsing)
- [ ] the `idyll/ir` request: a definition as HIR or as Cut (renaming;
  the lowering)
- [ ] Std's compiled form kept between runs for the editor (the driver)

**The agent server, `idyll agent`** (`Agent.mw`, `Harness.mw`)
- [ ] the Model Context Protocol (waits on nothing)
- [ ] the tools `check`, `goals`, `typeAt`, `search`, `prove` (the checker)
- [ ] the tools `tactic` and `fill`, with `write` (tactic mode)

**The REPL** (`Prompt.mw`)
- [ ] entries checked and run, the session checked as one program, so an
  entry that changes what an earlier one means is refused (the checker;
  the driver)
- [ ] entries run on the CEK machine where no runtime is (`Cek.mw`,
  `World.mw`; the checker)
- [ ] `:tour`, from `Tour.mw` / `idyll-driver/src/tour.rs` (the REPL)
- [ ] `:prove ?goal`, with the goal's context (the checker)
- [ ] `:declarations`, the session's source (the REPL)
- [ ] `:theme`, the colours (`Paint.mw`; the REPL)
- [ ] a `:command` as the last line of a definition, still run (the REPL)

**Tactic mode** (`Tactic.mw`, `Items.mw`, `Spelled.mw`)
- [ ] `:tactic ?g`, `:qed`, `:abandon` (the checker)
- [ ] `:by` intro, intros, exact, refine, apply, cases, induction,
  rewrite, search, undo (the checker)
- [ ] a declaration's source rewritten in place, terms printed back as
  source (parsing; the checker for terms)

**The course, `:learn`** (`Course.mw`, `Trust.mw`, `Paint.mw`)
- [ ] the twenty lessons' text, as data (waits on nothing)
- [ ] `:learn`, `:learn contents`, `:learn N`, `:try`, `:next`, `:back`,
  `:learn off` (the REPL)
- [ ] `:hint`, `:edit [NAME]`, `:solution` (the REPL)
- [ ] `:check` and `:answer`, marked by the checker (the checker)
- [ ] a proof that rests on goals, natives or `@terminating` refused
  (`Trust.mw`; the checker)
- [ ] progress kept in `~/.idyll/learn` (the REPL)

**Commands** (`Main.mw`, `Driver.mw`)
- [x] `new DIR`: the Rust driver's (`init`'s alias), taken in when front/
  went; boot/'s driver to have it too (the driver)
- [x] acting as `idyll fmt` when started as `idyll-fmt`: the Rust
  driver's, likewise
- [ ] `check`, a package checked and nothing built (the checker; the
  driver)
- [ ] `repl`, the REPL by name as well as with no command (the REPL)
- [ ] `replay`: the tour and the course replayed, as a self-test (the REPL)
- [ ] the runtime found through its installer as well as on `PATH` (the
  driver)

## The compiler's passes: ported from the Rust compiler

boot/ ports each pass from the Rust compiler, which is the reference it is
held to; front/'s are its earlier port, to read beside it.

`Lex.mw`, `Layout.mw`, `Syntax.mw`, `Surface.mw`, `Fixity.mw`,
`Literals.mw` (done in boot/: `Lex.idl`, `Layout.idl`, `Parse.idl`,
`Items.idl`, `Literal.idl`); `Rename.mw` (done: `Rename.idl`); `Scc.mw`;
`Elab.mw`, `Elaborated.mw`, `Check.mw`, `Auto.mw`, `Overloads.mw`,
`Matching.mw`, `Termination.mw`, `Handlers.mw`, `Sequences.mw`, `Decl.mw`,
`Positivity.mw`, `Closing.mw`, `Same.mw`, `Num.mw`, `Recheck.mw` (the
checker); `Typer.mw`, `Prune.mw`, `Lower.mw`, `CutAst.mw` (the lowering to
Cut).

## What the Rust driver has as well

`Interface.mw`, `Compiled.mw`, `Link.mw`, `Parts.mw` (packages compiled
apart and linked), `Project.mw` (`new`, `init`, `add`, `clean`),
`Workspace.mw`, `Find.mw`, `Prove.mw`, `Format.mw`, `Messages.mw`: boot/'s
driver ports them from `idyll-driver/` and `compiler/`, with these beside
it.

One thing not to port: front/'s `Compiled.compiledOf` exported a
definition's value as its normal form, every callee unfolded into it, where
it meant the right-hand side as written (and `M.unwrapOr` worked the normal
form out even where the written one was there). A package whose functions
call each other a few levels deep took memory exponential in the depth to
build (eight levels went past 7 GB; reported from the port of genera), and
a large top-level value ran the checker out of memory. The Rust driver
exports what `packages.rs` does and builds the same package in a third of
a second at ten levels: boot/'s interfaces follow the Rust driver's.

