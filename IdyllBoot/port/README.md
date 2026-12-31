# IdyllBoot/port/: what is to come into IdyllBoot/ from elsewhere

`front/` is front/, the compiler written in Meadow (with Lingua and
Strata), as it was when it was removed from the repository with Meadow
(`master` at `e7a603a`; its own account of itself is `front/README.md`).
It is Meadow source (`.mw`); it goes once each module is ported or
settled as not to be.
It is here unbuilt, as the source the features it had and the Rust
compiler has not are ported from into IdyllBoot/, in Idyll. Nothing here is
compiled or run: IdyllBoot/'s build reads `src/` only.

Each module of `front/src` is one of three things.

## front/'s own features: to port into IdyllBoot/

What only front/ had. Most stand on the checker, and come into IdyllBoot/ as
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
| `Driver.mw` | 1143 | builds, as the Rust driver's; and the runtime found through its installer as well as `PATH`, Std kept for the editor between runs | the driver (its package model is in IdyllBoot/ now, `Graph.idl` and the modules beside it; compiling and running a graph is next) |

A language server on IdyllBoot/ places an error that has no place of its own on
the name it is about, not at the top of the file (front/'s did not, which
idyll-org/Idyll's PR 77 was to put right, in front/, and was closed when
front/ went).

## The checklist: every feature front/ had

Every feature front/ had that the Rust compiler has not, from the survey
made when front/ was removed, each ticked when IdyllBoot/ has it, or said what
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
- [ ] formatting (a formatter in IdyllBoot/)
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
  went; IdyllBoot/'s driver to have it too (the driver)
- [x] acting as `idyll fmt` when started as `idyll-fmt`: the Rust
  driver's, likewise
- [ ] `check`, a package checked and nothing built (the checker; the
  driver)
- [ ] `repl`, the REPL by name as well as with no command (the REPL)
- [ ] `replay`: the tour and the course replayed, as a self-test (the REPL)
- [ ] the runtime found through its installer as well as on `PATH` (the
  driver)

## The compiler's passes: ported from the Rust compiler

IdyllBoot/ ports each pass from the Rust compiler, which is the reference it is
held to; front/'s are its earlier port, to read beside it.

`Lex.mw`, `Layout.mw`, `Syntax.mw`, `Surface.mw`, `Fixity.mw`,
`Literals.mw` (done in IdyllBoot/: `Lex.idl`, `Layout.idl`, `Parse.idl`,
`Items.idl`, `Literal.idl`); `Rename.mw` (done: `Rename.idl`); `Scc.mw`;
`Elab.mw`, `Elaborated.mw`, `Check.mw`, `Auto.mw`, `Overloads.mw`,
`Matching.mw`, `Termination.mw`, `Handlers.mw`, `Sequences.mw`, `Decl.mw`,
`Positivity.mw`, `Closing.mw`, `Same.mw`, `Num.mw`, `Recheck.mw` (the
checker); `Typer.mw`, `Prune.mw`, `Lower.mw`, `CutAst.mw` (the lowering to
Cut).

## What the Rust compiler gained since: to port into IdyllBoot/

What the Rust compiler has had since IdyllBoot/'s passes were ported, each
ticked when IdyllBoot/ has it and agrees, or said what it waits on.

**`@cfg` and `[features]`** (PR 122) **and `includeStr`** (PR 126)
- [x] `@cfg(..)` in the parser (`Cfg.idl`, `Parse.idl`, `Items.idl`):
  items, constructors, fields and operations; the equations of a
  definition left out with it; `--cfg KEY`, Std read with the platform
  alone (`idyllic-parser/src/cfg.rs`; `tests/boot.rs`'s
  `CFG_CORNERS`, under six configurations).
- [x] Other attributes (PR 93's) on items and constructors, kept for a
  derive (an error where no derive but the built-in ones would read them),
  for `ctorAttr ::= (cfgAttr | otherAttr) ';'?`.
- [x] `includeStr` in the renamer: `Fs` in `Renames`, each module's
  directory (a module written inside a file has its file's), `--dir`, a
  package's modules each beside their file (`EMBED_CORNERS`).
- [ ] The files embedded, recorded with their paths canonical and a digest
  of each (FNV-1a, 64 bits), the build's cache invalidated by them (the
  driver; IdyllBoot/ keeps the path as read and the text, `membedded`, and has
  no `canonicalize` yet, which is an operation of `Fs` to add to
  Std and the runtimes).
- [ ] Features and flags: `[features]`, `default`, `--features`,
  `--no-default-features`, `--all-features`, `--cfg`, a profile's `cfg`,
  a dependency's `features` and `default-features`, `--target`'s os and
  arch, `test` for the root package alone, Std on the platform, and
  `cfg.key()` in fingerprints and part keys (the driver; and the host's os
  and arch, which IdyllBoot/ cannot ask for yet: it takes `Cfg.fixed`).
- [ ] `@cfg` and macros: an error on `macro … where`, and what a macro
  writes read with the package's configuration, a derive's output too
  (macro expansion in IdyllBoot/).
- [ ] The formatter: `CtorAttr` and `AttrLine`, and `@cfg` lines before
  fields and operations (a formatter in IdyllBoot/).

**Views, `with` and `@match_pattern`** (PR 139, docs/VIEWS.md)
- [x] Layout: an equation's `with`, its scrutinee to the end of the line
  and its block opened at the next, and the count of `handle`s waiting
  for their `with`, reset at each line at the margin (`Layout.idl`).
- [x] Parsing: `with` blocks to depth 4, `...`, exactly one `| p` per depth
  for an equation spelt out, `impossible` after the last pattern, the error
  for an equation naming another function (`Parse.idl`, `Syntax.idl`).
- [x] Parsing: a lower-case or qualified name applied to patterns as a
  constructor pattern, a qualified one alone, `x impossible` as an
  alternative; `@match_pattern` on a signature (`Items.idl`), and
  `(match_pattern x)` in the parse dump, on both sides.
- [x] Renaming: `with` clauses, `...` renamed again from the equation's
  syntax; the match patterns in `HModule` and `PackageNames`; a name that
  means one is a constructor pattern (`Rename.idl`, `Hir.idl`).
- [x] Dependency order: `with` right-hand sides (`Scc.idl`).
- [x] Checking: `with_of` (the variable case, the goal abstracted over what
  is matched, `tops`, its cases covered among its own equations),
  `with_problems`, `abstract_over` (`Elab.idl`).
- [x] Checking: `@match_pattern` unfolded where a pattern names one, its
  three errors, and across packages (`Elab.idl`; the set kept in
  `State.Overloads`, `Tc` being full).
- [ ] The tutorial's two sections as sessions (`TUTORIAL.md`, "Views and
  `with`" and "Patterns by name"): they are plain blocks, and sessions
  would show the REPL's answers too.
- [x] Lowering: nothing new (a `with` is the Core a `case` makes);
  `VIEW_CORNERS` are lowered with the corpus (`tests/boot.rs`'s
  `boot_lowers_as_this_compiler_does`), none left `(unsupported ..)`.
- [ ] Lowering `MATCH_PATTERN_PROGRAMS`: they need a package besides Std,
  and the lowering differential lowers with Std alone.
- [ ] The formatter: `WithRhs`, `WithClause`, `Ellipsis` and `WithPat`,
  each equation on its own line, one level in (a formatter in IdyllBoot/).

**Compact regions** (PR 141)
- [x] The checker's part (`compact.rs`): an implicit type parameter of a
  function that compacts values of it is given only a type a region may
  hold, noted beside the linear-type want (`State.Want`, `LinearWant`'s
  `lwWant`) and asked when the definition closes (`Uncompactable`; the
  section after linear types in `Elab.idl`; `tests/boot.rs`'s
  `COMPACT_CORNERS`, and the compact regions among `PACKAGE_CORNERS`).
  `Std.Compact` and its natives check as before (`Natives.idl` was
  written out again with the PR).
- [ ] The lowering's part: the natives' representations (`compact` takes
  what is stored, `getCompact` and `compactSize` a pointer, `compactAdd`
  both), `getCompact` reading what is stored (`lower.rs`, `flow.rs`), and
  the Cut machine's regions (the lowering to Cut).

**Thunks** (`Std.Thunk`)
- [x] The checker's part: `Thunk` is covariant as `Array` is
  (`natives.rs`'s `covariant_params`, in `Check.idl`'s `declareNatives`)
  and holds its parameter (`unify.rs`'s `holds_its_params`, `Unify.idl`;
  both through `State.holdsAsSeen`); a thunk is as linear as what it holds
  (`linear.rs`'s `is_linear` and `shows`, `Elab.idl`); no region holds one
  (`compact.rs`, "a thunk", `Elab.idl`'s `uncompactableIn`); and the
  productivity check takes `delay` of a function as a `cocase` with one
  destructor and `force` as that destructor (`termination.rs`, in
  `Termination.idl`'s `termSpine` and `delayed`). `Natives.idl` and
  `StdSources.idl` were written out again with it.
- [x] The lowering's part (`lower/natives.rs`): the helpers `#delay`,
  `#force` and `#fix`, made of `newRef`, `getRef`, `setRef` and a closure's
  `apply` (`Lower.idl`'s `helperShape` and `makeThunk`, from `makeNative`).
- [x] delay and force put in where the types say (`thunks.rs`), as Idris
  does with `Lazy`: `Elab.idl`'s `thunked`, `delayed` and `forced`, from
  `fallback` after `insert` (a term put off is charged without limit and
  loses its effects); `applyTo` forces a thunk of a function; `caseOf`
  forces a thunk it matches (`matchedThunk`), which is then no variable to
  split in place; and `Termination.idl`'s `unnoted` looks through a
  `Binds` note for the lambda given to `delay`. `shift` is `C.transform`
  with `shiftVar 1`.
- [ ] The machine's part (`idyll-eval`'s `Value::Thunk`, `Frame::Memo` and
  `Control::Force`, in `Machine.idl`).

## What the Rust driver has as well

`Interface.mw`, `Compiled.mw`, `Link.mw`, `Parts.mw` (packages compiled
apart and linked), `Project.mw` (`new`, `init`, `add`, `clean`),
`Workspace.mw`, `Find.mw`, `Prove.mw`, `Format.mw`, `Messages.mw`: IdyllBoot/'s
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
a second at ten levels: IdyllBoot/'s interfaces follow the Rust driver's.

