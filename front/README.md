# front/: Idyll's compiler, in Meadow

This is Idyll's compiler written again in [Meadow](https://github.com/meadow-lang/meadow),
using [Lingua](https://github.com/meadow-lang/Lingua) for the grammar and
trees. When it is finished it will lower Idyll to Cut, the IR of Meadow's back
end, so that Meadow's runtimes (Glade, a JIT, and Silo, native code) run Idyll
programs. A CEK machine on Idyll's Core, also written in Meadow, will be the
reference that says what a program means.

The Rust compiler in `compiler/` is the working implementation today. `front/`
is checked against it pass by pass, so that each pass here does exactly what
the Rust one does before the next is written. This file says what each pass
does, how it is checked, and why it is built the way it is.

## Where it is

| Pass | Module | Status |
| --- | --- | --- |
| Tokens | `Lex.mw` | done: agrees with the Rust lexer on every program |
| Layout | `Layout.mw` | done: agrees on every program |
| Grammar | `Syntax.mw` | done: a Lingua `syntax!` grammar |
| What the tree means | `Surface.mw`: a `lang!`, written from the tree by `pass!`es | done: agrees with the Rust parser on every program; errors drawn at the nodes they are about |
| Renaming | `Rename.mw` (a `pass!` from `Surface` to `Hir`, a `lang!`), `Hir.mw` | done: packages of modules, after the prelude and their dependencies |
| Dependency order | `Scc.mw` (a `pass!` from `Hir` to `Hir`) | done |
| Types | `Elab.mw` (a `pass!` from `Hir` to `Elaborated`, a `lang!`), `Check.mw`, `Auto.mw`, `Matching.mw`, `Termination.mw`, `Calls.mw`, `Trace.mw`, `Heads.mw`, `Handlers.mw`, `Sequences.mw`, `Decl.mw`, `Positivity.mw`, `Ctx.mw`, `Usage.mw`, and the machinery under them | done: agrees on every program that gets this far (431, Std's users among them), and on the whole Std package (475 declarations) |
| The CEK machine | `Cek.mw`, `World.mw` | done: the same answer, in the same number of steps, as `idyll-eval` on every program that runs (211) |
| Cut | `Lower.mw`, `Typer.mw`, `Prune.mw`, `CutAst.mw`, `Emit.mw` | done: the same Cut as `idyllic-cut` on every program that lowers, and the same reason on one that does not |
| The formatter | `Syntax.mw` (a `format!`), `Format.mw` | done: `Idyll fmt`; every program comes out as the same program, and formatting it again changes nothing |
| The language server | `Session.mw` (a `database!`), `Server.mw` (an `lsp!`) | begun: `Idyll lsp` publishes what is wrong with each open file where it is, says a term's type on hover, goes to definitions across files, colours a file and sets it out; one check an edit answers its requests, and Std is kept between runs |
| The REPL | `Prompt.mw` (a `repl!`), over the same session; `Course.mw` | begun: `Idyll repl` keeps the declarations entered, runs expressions on Glade (the CEK machine where Meadow cannot be run), and says each answer and type as the Rust REPL does; it finds by type, searches for proofs, fills goals in tactic mode, and teaches dependent types (`:learn`) |
| Tools for agents | `Agent.mw` (an `mcp!`), `Harness.mw`, over the same session | done: `Idyll agent` serves checking, goals, types, search, proof search and tactics over the Model Context Protocol |

"Every program" means 1082 programs: the test corpora in
`compiler/idyllic/tests/corpus/`, the prelude, every `.idl` file in the
repository (the standard library, the examples, the benchmarks), and every
entry of TUTORIAL.md's REPL sessions, as the program its session has made by
then.

## How it is run

`front/` is a Meadow package (`Meadow.toml`). Its executable, `Idyll`, is
Idyll's command line, installed as `idyll`, on a package (a directory with
an `Idyll.toml` and a `src/`):

```sh
idyll                 # no command: the REPL, with `:tour` and `:learn`
idyll new Hello       # a package in a new directory (`idyll init` here)
cd Hello
idyll run             # build it, and run it on Glade
idyll run --release   # on Silo, as native code
idyll run -- in.txt   # what follows `--` is the program's
idyll build           # build it into Cut, and say where it is
idyll test [FILTER]   # run its `@test`s
idyll check           # check it and what it depends on
idyll add owner/name  # a dependency, from GitHub, a URL or a directory
idyll clean           # remove its `target`
idyll fmt FILE..      # set files out
idyll help
```

The commands are Meadow's (`meadow help`), but for those about bytecode
(`exec`, `link`, `dis`) and its debugger (`dap`), which Idyll does not
have. `idyll lsp`, `repl` and `agent` serve an editor, a prompt and an
agent.

Programs run on Meadow, so `idyll` needs a `meadow`: `IDYLL_MEADOW`, else
the one `meadowup` names in `idyll.meadow` beside `idyll`, else
`$MEADOW_HOME/bin`, else the one on the `PATH` (`Driver.meadowExe`).

**`test`.** Each part records its `@test`s as it is compiled, and whether
each is one, `() -> ()` with at most the runtime's effects
(`Check.testsChecked`; what is wrong with one is drawn then, and said only
by `idyll test`). `idyll test` builds into `target/test`
(`target/testRelease` with `--release`), so that no other build writes
over the program of tests while they run, and its link writes `Std.Test`'s
runner as the root package's body, in place of its `main` (`testsBody`).
Every definition there is named by its unique, which linking puts in its
slot. Each test then runs in a process of its own, eight at a time, as
`meadow test` runs Meadow's. (The link may read only what the build wrote,
which is why the runner is made from what each part compiled to rather
than by checking the sources again.)

**`new`, `init`, `add`, `clean`** are `Project.mw`, the Rust driver's
`init.rs`, `add.rs` and `clean.rs`, with the same messages.

**The tour.** `:tour` in the REPL is the Rust REPL's tour, written out into
`Tour.mw` by `cargo test --bin idyll write_tour -- --ignored` in
`idyll-driver/`; `the_tour_is_written_out` fails while the file is behind.
Every example is replayed in both REPLs: front/'s by `idyll replay`, which
the comparison test `front_takes_the_tour` runs (natively, since
`meadow test` runs on Glade, where the replay takes many minutes).
`idyll replay` then takes the course (`:learn`, front/'s own, below).

**Entries.** An entry of one line is entered as it parses, unless it is a
signature, has a bracket open, or ends in `where`, `=`, `->` or the like;
one of several lines, by an empty line: the Rust REPL's rule
(`Prompt.wantsMore`). The session is checked as one program, so an entry
can change what an earlier one means (a `use` of a name the session has
declared). Such an entry is refused, with what then fails drawn against
the session. The Rust REPL, which compiles an entry at a time, keeps the
earlier meaning instead.

The command line is one `cli!` (Lingua's command line) in `Main.mw`: these
commands, and the passes' dumps below, theirs a named group of options
(`--prelude`, `--std`). The commands are `Driver.mw`'s, over a `make!`
(Lingua's build), each package a unit. A part of a package is parsed with
the fixities its own modules declare and those of the parts it imports and
the packages it depends on, each of which carries its own
(`Compiled.fixities`). A package's `[dependencies]` are
the units it depends on, read as the Rust driver reads them: by `path`, or
by `git`, at a `version` (the newest release tag it allows), a `tag`, a
`branch` or a `rev`. Lingua's resolver (`Lingua.Resolve`, the `lock`,
`cache` and `cacheEnv` of the `make!`) fetches what is by git into
`~/.idyll/git`, and writes what it chose to `idyll.lock` beside the
manifest, in the Rust driver's format, so either driver reads the other's;
a build after that needs no network. `--offline` never fetches, `--locked`
refuses a build that would change the lock, and `Idyll update [names]
[--dry-run]` moves dependencies forward. Std is a unit too, which this
program holds (`includeStr`) and writes out under `~/.idyll/std/<hash>`
(`$IDYLL_HOME` moves both), so that every package's path to it holds (a
file already as it should be is not written again, as another build may be
reading it); the
prelude is in the program, `compiler/idyllic/src/prelude.idl`, the Rust
compiler's own. The link puts the program together from the compiled packages
(`Link.linked`), lowers it to Cut, its `main` the entry, into
`target/<profile>/link/program.cut`, and `run` hands that to `meadow cut`.

A build is made as a profile, `make!`'s `options` and `profile`s: debug runs
on Glade and release on Silo, `backend = "silo"` in the root package's
`[profile.<name>]` says otherwise, and `--backend`, `--silo` and `--glade`
say otherwise over that. The backend is an option `for link`: changing it
compiles nothing. Each profile keeps its build in a directory of its own, so
going from one to the other and back compiles nothing the second time. On
Silo the link builds the executable too, into `link/bin` (`executableBuilt`),
Silo's own objects kept beside it, and `run` runs what is there, or else the
Cut. A backend no one named gives way if there is no `meadow` to build with.
A package with nothing to run is only checked: its build makes nothing, and
running it is the error.

A workspace is several packages developed together, `Workspace.mw` saying
what one is as the Rust driver's `workspace.rs` does: a `[workspace]` with
`members` and `exclude` (`*` and `?` match in a segment) and
`default-members`, the path dependencies under the root joining, and a
member taking `version.workspace = true` and `name = { workspace = true }`
from the root. `selected` works out which members a command means, from
`-p`, `--workspace`, `--exclude` and where it was run, and that is all
`make!` hears: the root is its *home*, where `target/` and `idyll.lock` are,
and the members chosen are its *roots*, one graph with a link for each
(`buildUnitsIn`, `linkDirOf`). So `-p` keeps what the other members built and
pinned, and `update` is always told every member, since it is what drops from
the lock. A member's version is an option `overrides` sets, and so part of
what it is compiled from, because a compiler reads only its own unit: a
change at the root compiles what took it, and nothing else.

Inside a package the unit of work is a *part*: the modules that import each
other, in a circle or not, as `idyllic::parts` has them in the Rust
compiler (`Parts.mw` is that, for compiling a package's parts in one go).
A part's modules, and a package checked whole, are checked the root first
and then each after the modules it imports, so that a module's instances
are there for the searches of the modules that use it.
`make!`'s `parts` is told each module's imports (`partsOf`); it takes the
import graph's SCCs, compiles each with `compileScc` once the parts it
imports are done, the parts that do not import each other at once, and each
again only when its modules or what it imports changed; `assembleUnit`
makes the package's interface. A part is renamed against the names the
parts it imports and the packages its package depends on give
(`Rename.renamePackageWith`), checked against what they compiled to
(`Check.checkedWith`), and compiles to an interface of its own
(`Compiled.compiledOf`, an `Interface.Compiled`: `CompiledPackage` as Meadow
data, `Reflect` so the build keeps it); a package's interface is its parts'
made one (`Link.merged`), with every package it reaches. Each part names its
things from a room of its own: its first module's place among the package's
sources (Lingua's `partUnitPaths`, sorted), so no two parts compiled at once
share a unique. A package has a room too, for the same reason: packages that
do not depend on each other are compiled apart, and neither is told of the
other, so each names its things past all it reaches and at a place worked
out from its own name (`Driver.roomOf`). If two rooms ever meet, the build
stops and says so (`overlapping`) rather than mixing the two up.

`front_builds_and_runs_a_package_with_a_dependency`,
`front_keeps_packages_that_do_not_know_each_other_apart` and
`front_runs_every_example_itself` hold it to that.

A unit, and each of its parts, is built again when its sources or what it
was compiled against changed, or when the compiler did: `make!`'s `salt`
(`Driver.compilerSalt`) is a hash of the prelude, Std and front/'s own
modules. `make!` can tell compilers apart by the file running, but under
`meadow run` that is `meadow`, however front/ changes.

`Idyll fmt files` sets files out in place (`--check` changes nothing, and
fails if one is not set out). It is a `format!` (`Syntax.mw`, `Style`)
over the lossless tree, which holds the lexer's spaces, line ends and
comments as `syntax!`'s trivia. Idyll's layout is part of its meaning, and
`format!` writes a layout token, which has no text, as nothing. So `Sep`
(the layout's `;`) is one line break, and a block's items each start a
line at its column, after what opens the block or under it a level in. A
body that does not fit after its `=` or `->` goes under it a level in, and
guards go a line each. The layout puts a block's virtual close where its
last token ends (`Layout.closedEarly`), so the blank lines and comments
after a block are around it, not in it. One blank line is kept where there
were any, and a line that goes on with the one before keeps how far further
in it was. A long signature is an entry a line, the colon three spaces in and
each arrow two (`indent N(..)`, and `nogroup` so that a chain of arrows
breaks as one). An attribute is a line of its own, and a sequence that does
not fit is an item a line. A program with errors is left as it is
(`Format.formatted`).
`front_formats_every_program_as_the_same_program` formats every corpus
program and checks three things: the Rust parser reads it as the same
program, formatting again changes nothing, and the Rust driver's `idyll fmt`
(`compiler/idyllic-format`, the same formatter by hand) sets it out alike.

The same executable, given a pass and some files, writes what that pass
made of each file, after a line `== <file>`:

```sh
cd front
meadow test                                   # its own unit tests
meadow run . -- tokens file.idl               # the tokens, after layout
meadow run . -- parse file.idl                # the syntax tree, as S-expressions
meadow run . -- errors file.idl               # what is wrong with its syntax, drawn where it is
meadow run . -- tree file.idl                 # Lingua's lossless tree, drawn
meadow run . -- rename --prelude p.idl f.idl  # the renamed tree (HIR)
meadow run . -- types --prelude p.idl f.idl   # each declaration's type, and the errors
meadow run . -- types --prelude p.idl --std ../lib/Std/src f.idl   # the same, Std given
meadow run . -- package --prelude p.idl Std ../lib/Std/src         # a whole package checked
meadow run . -- run --prelude p.idl f.idl     # its answer, steps and output, on the CEK machine
meadow run . -- cut --prelude p.idl f.idl     # its Cut, which `meadow cut` runs
meadow run . -- run --prelude p.idl --std ../lib/Std/src f.idl     # run and cut take --std too
meadow run . -- build --prelude p.idl --std ../lib/Std/src ../examples/hello > hello.cut
meadow cut hello.cut                          # a whole package, built by front/, run
meadow build --release                        # native, into target/release/native/silo/
```

`build` makes a package's Cut: its modules (`src/`, `Main.idl` or `Lib.idl`
the root, as the Rust driver has it), and Std if any of them names it, its
`main` the entry (`Check.checkedAt` with `entry`: `main ()` is run and its
`()` not shown), its symbols named `Name@version` as `Idyll.toml` says. The
test `the_example_packages_build_and_run_alike` builds every package in
`examples/` so, and holds it to the Rust compiler's Cut and to what that
compiler's build prints when run.

## How it is checked: the differential tests

`compiler/idyllic/tests/front.rs` is a Rust test. It builds `front/`
natively, runs it on every program, and compares what it writes with what
the Rust compiler makes of the same program, written in the same form. A
program whose two outputs differ is reported with its first difference.
The machine is held to the Rust reference interpreter the same way, by
`idyll-eval/tests/front.rs`; both use the harness in
`compiler/idyllic/tests/support/front.rs`. Run them with:

```sh
cd compiler && cargo test --release --test front -- --nocapture
cd idyll-eval && cargo test --release --test front -- --nocapture
```

It prints, for each pass, how many programs there are and how many are an
error to `front/`. A program that is an error must be an error on both sides,
so an error counts as agreement only when both agree there is one.
`the_messages_agree` compares what each says about the error as well, and
`the_error_places_agree` the bytes each says it about.

`IDYLL_FRONT_SHOW=handwritten-0003,prelude` prints both sides' output for the
programs named, which is how a difference is looked into.

For the passes so far:

- **tokens**: each token as its source text, and the layout's virtual ones as
  `«{»`, `«;»`, `«}»`.
- **parse**: the syntax tree as S-expressions, nothing about where anything
  was written. `Surface.mw` writes it from a `Surface` program; `w` in
  `front.rs` writes the Rust parser's tree the same way.
- **rename**: the renamed tree, every name `text@unique`. The two renamers
  number things differently, so the test renumbers both sides' uniques in
  the order they first appear. What is compared is which use refers to which
  binder.

- **types**: a line each, sorted: every declaration of the program with its
  type (`Nat.S : (_ : [1] Nat) -> Nat`), the type of its expression
  (`body : Int`), and every error, by the name of its kind
  (`error: UsageMismatch`). Metavariables are numbered by first appearance,
  on both sides.

- **run**: the answer as the REPL shows it (`answer: (1, True)`, or `-`
  for a function or a type) and how many steps the machine took, or how
  it stopped (`stopped: division by zero`, `stopped: out of fuel`); then
  what it printed and what it wrote as errors. The step counts agreeing
  is what says the two machines are the same machine, not just two that
  get the same answers.

- **cut**: the program's Cut, as text. The two printers lay it out
  differently, and the Rust lowering takes the recursive definitions in a
  hash map's order, so it names things differently from run to run; so
  both sides are made canonical before they are compared: no whitespace,
  the names the lowering made (`k_23`) numbered afresh in each declaration,
  and the declarations sorted.

A program that uses something the pass in front/ does not handle yet comes
out `(unsupported: case, recursion)`; the test counts these and compares
the rest. So a pass written in slices is checked from its first slice, and
its coverage can be watched growing.

If `meadow` is not installed, the test says so and passes.

## The passes

### Lex

`Lex.mw` declares Idyll's tokens with Scythe, Lingua's lexer generator (a
port of Rust's `logos`). The variants are written in priority order: Scythe
breaks a tie between two matches of the same length by the order of
declaration, which is how `logos` priorities come out. Spaces, newlines and
comments are tokens too, not skipped, so that nothing of the source is lost.

Where nothing matches, Scythe's `lexRaw` stops. The Rust lexer goes on, so
`lexed` here does too: what the machine read before it gave up (at least one
character) is an error token, and lexing goes on after it.

A number with a point is a `Float` token, with digits on both sides, so
`0..1` is still a range; the surface reads its value as its digits divided
by the power of ten its fraction is, one rounding, which is the nearest
`Float` for any literal of fifteen digits or fewer.

A Scythe regex matches bytes, where a `logos` one matches characters. Where
that matters, a character literal, `'é'`, which is one character but two
bytes, the regex spells a character out in UTF-8's byte classes, as
MeadowBoot's own lexer does.

A string with a hole in it, `"a ${x} b"`, is read by hand from its quote
(`interpolated`), as the Rust lexer reads it: its pieces are tokens of
their own (`InterpStart` `"a ${`, `InterpMid` between two holes,
`InterpEnd` `} b"`), and what is in each hole is lexed again as code, so a
hole may hold anything, strings with holes of their own too. (Scythe wants
a pattern for every variant, so the three have patterns of control
characters no source has; the lexer makes them itself.)

### Layout

`Layout.mw` is the offside rule, ported from `compiler/idyllic-layout`:

- `where`, `of` and `with` open a block that dedenting closes. `let` opens
  one that `in` also closes. (`do` and `type` are names: one effect follows
  another with `let _ =`, and an alias is a definition.)
- A line starting at the block's column is a new item (a virtual `;`).
  Further right, it continues the line before. Further left, it closes
  blocks.
- Explicit braces turn layout off inside them, and so do a sequence
  literal, `#[ … ]`, brackets and parentheses: what is inside may run over
  lines at any indentation. A block opened inside them is laid out as any
  is, and their `]` or `)` closes it, as does a `,` between their items,
  which is Haskell's parse-error rule for the cases that come up: `(case m
  of` with its alternatives on the lines after, then `)`, is one
  expression. Each open block is of one `Kind`: `Layout`, `Brace`, `Seq`,
  `Bracket` or `Paren`.

Virtual tokens take no bytes. Each stands where the next real token starts,
so the tokens stay in order, as a tree needs them to be.

### Syntax

`Syntax.mw` is the grammar, written with Lingua's `syntax!`. Lingua turns it
into a parser, a lossless tree (every byte of the source is in it) and a
typed view of that tree, named by the grammar's labels: a `Lam` node is an
`IdyllLam`, whose binders are `idyllLamBinders` and whose body is
`idyllLamBody`; a `Term` is an `IdyllTerm`, one of `Lam`, `LetE`, `CaseE`,
`IfE`, `HandleE` and `Op`. Those typed nodes are what the passes after it
read the tree with.

Lingua's parsers never backtrack: each choice is decided by looking at most
four tokens ahead. The Rust parser (chumsky) does backtrack, so where it tries
one form and then another, this grammar reads one form that covers both, and
`Surface.mw` decides afterwards which it was:

- **An item is a term, then perhaps `! row`, then perhaps `= e` or guards.**
  `f x = e` is an equation, `f : a` a signature, `l + r = e` an operator's
  equation, `f p impossible` an equation with nothing to say, and anything
  else the program's expression.
- **Patterns and binders are read as terms**, and read again as what they
  are: `Cons x xs`, `(a, b)`, `(x y : [2] a)`.
- **Operators are read as flat chains** (`a + b * c`) and grouped afterwards
  by their fixities (`Fixity.mw`). This is how MeadowBoot reads Meadow too.
- **`{ … }` in a term** is one form for an effect row, a record update, an
  implicit argument or binder, and a record's fields: each item is a term,
  perhaps with `= e` after it, and after its `|` comes either a field with
  its `=` or a term (a row's tail, or with more fields after it, a field
  alone). A capitalised name and the braces after it are a record when
  every item is a name, perhaps with `= e`: `Point { x, y = 2 }`. Only `P
  {}` is a `RecordLit` of its own.
- **A section** is `(+ 1)`, an `OpName` with an operand, or `(1 +)`, a
  `Paren` with an operator after its term.

`record` is a keyword only before a capital letter (Lingua's `context`
section); anywhere else it is a name, as it is to the Rust lexer. So are
`infixl`, `infixr` and `infix` before a number.

### Lingua's languages and passes

From here on, each pass of `front/` is what Lingua is built for: a
**language** declared with `lang!`, and a **pass** to it declared with
`pass!`.

- A `lang!` names the sorts of a language (`Expr`, `Pat`, `Decl`), each a
  choice of productions (`App { func : Expr, arg : Expr }`). A program of
  it is not a tree of values but a few tables: a node is a row number, and
  every node knows the bytes of the source it came from (its `meta`).
  Lingua writes the rest: `newSurfaceExprApp out meta f a` to write a node,
  `surfaceExprAppFunc a e` to read a field, and a pattern per production,
  `SurfaceExprApp f x`, to `match` on.
- A `pass!` from one language to another is written as the cases that
  change something. Lingua writes a function per sort (`resolveExpr`,
  `resolvePat`), translates every node's children before its case sees
  them, and copies every production the target has unchanged. A case can
  take a child `later`, as a function, to translate it in a scope of its
  own; or `raw`, to look at it before saying how to translate it. A pass
  carries a context down the tree (`with r`), and its cases are ordinary
  Meadow.

### Surface

`Surface.mw` declares `Surface`, the program as Idyll means it: what the
Rust parser makes of it, with names still their text. It is written from
the lossless tree by two passes from the grammar: `lowerSurface` for files,
terms and atoms, and `lowerPat` for patterns. A pattern is written as a
term (`Cons x xs`, `x :: xs`, `(a, b)`) and read here again as the pattern
it is. Most cases look at the node as the tree has it, through the typed
views (`asIdyllOp node`, `idyllOpTail`), before they say what it is. That
is where the grammar's single forms are told apart.

What the Rust parser does on the way is done here too, writing new nodes,
each at the place it was made from:

- curried telescopes, lambdas and dependent function types;
- operator chains grouped by fixity (`Fixity.mw`, `idyllic_parser::
  fixity`): the language's own (`*` `/` `%` `infixl 7`, ..., the prelude's
  `|>` `infixl 1` and `<|` `infixr 0`), a file's `infixl 6 <+>`, and what
  the driver hands `parsedWith` (the packages it depends on and the parts
  it imports), or `infixl 9`. Two operators of one level that do not group
  alike are an error. A fixity declaration is read off the tokens first
  (`Fixity.declared`) and is nothing to the program;
- `a and b` and `a or b`, short-circuiting, as a `case` on `a`
  (`if a then b else False`, `if a then True else b`), grouped with the
  other operators (`infixr 3`, `infixr 2`); and a name in backticks,
  ``a `plus` b``, an operator by its name (`infixl 9` unless declared);
- a section, `(+ 1)` or `(1 +)`, as a lambda whose parameter is named
  `#section@<offset>` (a type is shown without it);
- `_ = e` in a block, a definition named `#_@<offset>`;
- `where` after an equation, as a `let` around its body, or around each
  guard and what it chooses, read again for each;
- a field alone, `Point { x }`, `{ p | x, y = 2 }`, as `x = x` (a
  pattern's binds `x`);
- `if` as a `case` on `Bool`;
- tuples as pairs;
- a record as its data type and one projection per field. A field's type
  reads the fields before it off `self`, through the pass's context;
- an effect alias as a definition;
- `f {a}`, an argument in braces after the function's first atom, as an
  implicit argument given by hand (`ImplicitApp`, in `Hir` too), which the
  checker gives the next implicit binder of `f`'s type;
- `{auto d : t}` and `t => ..`, auto binders (`Icit.Auto`), `@hint` on a
  signature, and `f @{d}`, an auto argument given by hand (`AutoApp`;
  after a name the grammar reads `@{d}` as the name's `AsTail`, and the
  pass tells it apart);
- `trait C a => T (a : Type) where` and its block, as the Rust parser's
  `trait_decl` makes it: a record whose fields are the superclasses
  (`#super0`, ...) then the methods, marked a trait, with its defaults; a
  function per method, `describe : {a : Type} -> {auto self : Describe a}
  -> a -> String`, reading its field off the record found for it; and a
  definition per default, `Describe.#twice`. The head is read as a term
  and taken apart (`traitHead`), afresh wherever a part of it is written,
  so that no node is shared;
- `@test` on a signature, which is read and checked to be on one (a
  definition `idyll test` runs); the tests themselves are run by the Rust
  driver, front/ having no `test` command yet;
- `instance [name :] head where` and its equations: a definition of the
  record, a hint unless it is named, whose body is
  `RecordOf` (the trait, its arguments, each method's equations as
  `Equations`, which the renamer makes a `Match` as it does a definition's,
  and the instance's own name, `#instance@<offset>` when it has none),
  which the renamer builds;
- `@derive(Display, Debug, PartialEq, PartialOrd)` on a data type: an
  instance of each, as the Rust parser's `derived` writes it (`derived`
  here), its methods equations by the constructors (patterns `T.C #a0 ..`,
  comparing with `#eq` and `#lt`, the prelude's `==` and `<`), its head
  the trait at the type, each type parameter constrained, its name
  `#instance@<the data type's byte, plus which trait it is>`;
- a string with holes, its pieces and each hole's `#display` (`#debug`
  after `:?`) joined with `#append`, as the Rust parser joins them: the
  renamer makes those the prelude's `display` and `debug` and the
  primitive `++`, whatever is in scope by those names;
- `module M where` and its block, a `File` of its own among the file's
  `modules`, which the renamer lifts out into the module `M` under the
  file's, as the Rust renamer does;
- attributes (`@pub`, `@seq`, `@native`, ...), read first and handed down
  in the context to what they are on.

Something wrong is reported where it is found, with Lingua's `Report`, as a
`Diagnostic` at the node it is about. A program the Rust parser rejects is
rejected here too. `Idyll errors file.idl` draws what was found, with
Nettle:

```
Error: only :: joins patterns
   ╭─[ bad.idl:4:5 ]
   │
 4 │   y + 1 -> 3
   │     ─┬─
   │      ╰─── only :: joins patterns
───╯
```

`Icit`, `Literal` and `Visibility`, which every pass after this one uses,
are in `Hir.mw`.

### Rename

`Rename.mw` is `compiler/idyllic-rename`: a package of modules, after the
prelude and the packages it depends on. It declares `Hir`, a `lang!` that is
`compiler/idyllic-hir`: `Surface` with every name resolved to an `Ident`,
the uniques it may stand for.

Terms and patterns are renamed by a pass, `resolve : Surface -> Hir with r`,
whose context `r` is the renamer and its scopes. It has a case for each
production that names or binds something; the rest (applications, rows,
literals, ...) it copies.

- `Var { name }` becomes the binder the name means.
- `Lam` and `Pi` take their bodies `later`, so that they are renamed in the
  scope the binder makes. A `Pi`'s domain sees nothing of its own name.
- A pattern answers a function that writes it once every name it binds is
  bound, so an equation's patterns bind all their names before any `.e`
  among them is renamed.
- A `case`'s alternatives, a term's equations and a handler's clauses are
  cases of their own, each binding its names in a scope of its own; their
  right-hand sides and guards, the same in `Hir`, are copied.
- A data type's or an effect's parameters are a case, each bound after its
  kind is renamed. A constructor and an operation answer what writes them
  given their name, which the data type or effect was bound with before
  (`bindDatas`).
- `let` takes its declarations `raw`, to bind and pair them, and calls the
  pass's own functions inside the scope that makes; so does a definition's
  equation (`renameClause`), its result type around each body.

What collects something from a tree rather than writing one is a `pass!`
with `fold`: an empty answer and a way to put two together, which every
production without a case answers of its children. There are five such folds:
- Rename's `unbound`: a signature's free lower-case names, in order;
- Scc's `free`: what a term uses and does not bind;
- Prune's `refs`: the levels and constants a term refers to;
- Lower's `mentions` and `used`.

Each has cases only for the names and binders it cares about.

What is around the pass is ordinary code that hands each term and pattern
to it: a package's modules, their `use`s, and each module's declarations,
bound and paired. What it answers is the package's tables, with what is
known beside them (`Renamed`: its `main`, the uniques each package named
its things with, ...). `dumped` writes the HIR out for the rename test.

- Each module is a namespace of its own (`src/Collections/List.idl` is
  `Collections.List`, `Lib.idl` the root), whose names others reach with a
  `use` or written in full. A directory of modules with no module of its
  own is a step on the way to one. A package that says how visible
  anything is (`@pub`, `@pub(pkg)`, `@pub(super)`) keeps the rest to its own
  module and those under it; another package gives only what it makes
  `@pub`. `@pub use` gives on what it brings.
- Every module's names are bound first, so any may mention any other; then
  their `use`s are taken, twice, since a `@pub use` may give on what
  another's brings it; then what each says is renamed.
- A module's own names and what its `use`s bring are one layer: a name with
  more than one meaning there keeps them all, its own module's first,
  `(overload x@u x@v)` in the dump, as the Rust renamer keeps them in
  `hir::Module::overloads`. A local name shadows them, and they shadow the
  prelude's. The checker chooses among them by type, as the Rust one does
  (`Overloads.mw`).
- A dependency (Std) is renamed in the same run, before the package, with
  uniques before the package's own. Its declarations go into the module
  beside the prelude's, so the checker checks them alongside, much as the
  Rust checker imports a compiled package: its definitions are constants
  whose values unfold. `--std <dir>` gives a program that names `Std` the
  standard library this way.

- Every binder gets a fresh unique, and every use is resolved to the binder
  it means, with lexical scoping. A group of declarations is recursive.
- Signatures are paired with their equations. One equation of variables
  becomes a lambda; anything else becomes a `Match` of all the equations.
- The lower-case names a signature mentions but does not bind are bound in
  front of it, implicitly: `Vec n a -> a` is `{n} {a} -> Vec n a -> a`.
- Records are taken apart: a literal is its constructor applied to the
  fields in order, `e.x` is the projection of the one record in scope with
  an `x`, and an update is a `case` that builds the record again.
- An instance's `RecordOf` is its trait's constructor, given the trait's
  arguments by hand (`ImplicitApp`), then each method in field order: a
  superclass is `Search`, what a search finds, and a method left out is
  the trait's default given the instance itself, `Describe.#twice
  @{instance}`, under a lambda when the method is a function.
- A trait's methods (by the method's unique: the record, the field, how
  many parameters the trait has), its superclass projections and its
  defaults are tables beside the HIR, as `hir::Module` has them; the
  rename test writes the first two as a `(trait ..)` line.
- Sequence literals become `SeqCons`/`SeqNil`.

It differs from the Rust renamer in one way, on purpose. A name that several
`use`s bring in, or that a `use` and the module itself both define, keeps
every unique it could stand for, so that the type checker can choose between
them by type (ROADMAP.md, phase 3). The Rust renamer lets the last `use`
win. No program of the corpus depends on the difference yet.

### Scc

`Scc.mw` is `compiler/idyllic-scc`, as a pass from `Hir` to `Hir`, `regroup`,
with two cases: the module and a `let`, the two places groups are. It
copies everything else. The renamer makes every `let`, and the
top level, one recursive group, which is the safe guess. This pass makes the
groups the definitions' strongly connected components (Tarjan's algorithm,
which finds each after the ones it uses): a definition that does not reach
itself through the others is not recursive, definitions that mention each
other are one group, and each group comes after what it uses. A definition
by matching with a signature is recursive even if it never calls itself,
because the checker keeps such a definition a constant that unfolds only
when its cases can choose. So is a hint with a signature, since an
instance's methods find the instance itself. The hints and the superclass
projections, which a search finds without their being named, are moved as
far forward as what they need lets them (`earlyFirst`, the pass's context
saying which they are). The data types are put in order too, since a data
type's kind may mention only the types before it.

### Types

The type checker is `compiler/idyllic-typecheck` ported, in slices, each
checked against the Rust checker on every program.

**How a definition is checked.** Bidirectionally, by a pass,
`elab : Hir -> Elaborated with cx` (`Elab.mw`), with a case for each of
`Hir`'s expressions. The context `cx` carries the checker's state, the
variables in scope, and a goal:

- with no goal, a case infers the term's type (`infer`);
- with one, it checks the term against it (`check`).

Every case first does what checking always does (`within`). A goal that
failed already is not looked at again. Where an implicit function is wanted,
its argument is bound there, and the term is checked against what is under
it. Then the case does its own work. A lambda, a box, a grade literal, a
`case` or a handler is told its type and uses it. Any other term is
inferred, and the type found must be a subtype of the goal (`fallback`).

Most cases take their children `raw` and elaborate them where they say, in
the context they give them. What a child is decides how: `()` where a type
is wanted, an omitted type in a signature, `a + b` where a grade is. The
matcher, the handlers and the declarations read the same tables. Each
clause's right-hand side is handed back to the pass at the leaf of the case
tree it wins.

A case answers the term in Core, the fully explicit language of `Core.mw`,
with its type and its `Usage` (`Usage.mw`): how often the term uses each
variable, and the effects of what it calls. The checker computes with Core
as data, since normalisation by evaluation reads it, makes values of it and
quotes them back in the middle of checking. What it hands on is
`Elaborated` (`Elaborated.mw`), the same Core as a Lingua language: the
pass's target. The whole module is checked inside one `runSt` whose state
is `Elaborated`'s tables. The usage rules are Granule's, read bottom-up:

- a variable uses itself once, and the uses of two subterms add;
- `f e`, where `f : (x : [r] a) -> b`, uses what `e` uses `r` times over,
  and so does a box, `[e] : a [r]`;
- leaving a binder, the uses of its variable must fit its grade
  (`UsageMismatch` if not).

A term is never charged for its types: signatures and annotations are
checked for what they mean, and their usage is dropped.

Where the checker does not know something yet (a lambda's argument type, an
implicit argument), it makes a metavariable, an unknown that unification
(`Unify.mw`) solves later. Every metavariable is applied to the variables in
scope, which keeps it closed: `?3 x y`, solved as `\x y -> ...`. `check`'s
last case is where the two directions meet: infer, fill in the implicit
arguments, and ask that the type found be a subtype of the one expected. A
question that cannot be answered yet, because one side is stuck on a
metavariable applied to something, is kept and asked again after each
definition.

**Closing** (`Closing.mw`, `closing.rs`). An unknown does not outlive the
declaration it arose in. At the end of a top-level definition (with its
recursive group, and everything local to it), and of each type that stands
alone (a constructor's signature, a field, an operation, a kind), whatever is
still open is settled as far as anything says what it is: a number is read at
its default, a grade being worked out is `[]`, a row with nothing in it is
none. The rest is an error there, and solved as one. So everything in scope is
known, which `stillOpen` asks each time (`Outlived` if not, a bug of the
checker's), and what comes after a declaration never changes what it means.
Why: the judgements made of a declaration are made once. A data type with an
unknown in a field is strictly positive, and a function with one in its body
ends, until a later use finds the unknown to be the type itself, or a call; each
was a proof of `Void`. What judges a declaration therefore does it after it is
closed:
- strict positivity (`Positivity.mw`), and how large fields are;
- whether a recursion ends. One nested in another definition is asked of again
  if it had an unknown in it, and then every recursion that goes through more
  than one group, `f` calling a local `h` that calls `f`, which neither's own
  calls show. Each definition is made a function of everything around it, and
  they are looked at together (`judgeNested`). A type has terms in it, so this is
  asked of every declaration that is closed (`judgeClosed`), a constructor's type
  as a definition's. Definitions that all say `! Div` are not looked at;
- what looked at a type before it was known: the universe and the kind of row
  each solution is in, and that it is no computation, `Int ! Abort`, which no
  variable for a type stands for (`checkSolutions`); and whether a value used
  twice is of a linear type (`checkUndecided`).

**Termination** (`Termination.mw`, `termination.rs`) is `Strata.Termination`,
but for how it closes the calls. A call's summary has a source for each of the
callee's parameters, of which there is at most one, rather than a matrix.
Parameters that never go round a loop of calls smaller are left out first, and of
two ways between the same definitions only one that says less is kept
(`terminates`). Why: a local definition is looked at with everything around it as
parameters, and each `Int` among those is measured against each other, so the
matrices were large and there were very many.

**What a signature leaves open** (`generalise`). A variable a signature
mentions and does not bind is bound in front of it by `Rename`, with no type;
unification finds it from how the signature uses it. What is still open once
the whole signature is checked, its numbers read, is bound in front of that:
first the types, as `{a : Type}` (each in the least universe it is wanted in),
whether or not it names a variable; then whatever else is in its variables'
types, such as the `n` of a `Vec n a`, a grade or a row, each after what its
own type mentions. Anything hidden anywhere else is an error where it is left
out, `SignatureLeavesOut` (but for a row, which is none). So nothing in a
generalised signature is settled by its body: one metavariable standing for a
`G a`, for every `a` at once, would be found at `Int` and believed at `Void`.
What something older in the same definition depends on is left to that. An
error about a variable bound this way says where it came from and what to write
(`generalised`, by the binder's key). The type of such a variable may not
mention a later one, so a metavariable in it that was made where both are in
scope has to let go of the later (`narrow`).

**Strict positivity** (`Positivity.mw`, `positivity.rs`) is `Strata.Positivity`
but for effects and indices, which that does not look at. A module's data types
and effects are judged together, since either loops through the other. The
effect of `op : A -> B` is the tree of what a computation performs: an `A`, and a
tree for each `B` it may be answered with. So what an operation takes is a field
of it, and what it gives back is to the left of an arrow. `fork : Task -> ()`,
for a `Task` that forks, is then fine, and `get : () -> Thunk E` is not, as a
handler could resume with the very computation it handles. What a constructor
makes mentions what its indices do, never positively: `IsA : Is (Ask X)` is an
equation that whoever matches on it has. Each type has an edge to each that it
mentions; a group that goes round (`components`) is refused if a mention in it is
not strictly positive, and the error names the circle. A type's parameters, and
an effect's, have the polarity their uses give them.

**Auto arguments** (`Auto.mw`, `compiler/idyllic-typecheck/src/auto.rs`).
Where an auto binder's argument is to be inserted (`{auto d : t}`, `t =>
..`; a trait's method wants its record so), a term of its type is
searched for: first among the auto binders in scope, innermost first, and
what each holds of its trait's superclasses (the paths of `#super`
projections); then among the hints, a trait's instances. A candidate is
tried by applying it to new metavariables for its implicit arguments,
unifying what it comes to with the type wanted, and searching for its own
auto arguments in turn, 16 deep. A goal with an error in it (`Debug ?!`,
for a field whose type named nothing) is not searched for: its error has
been reported, and every instance would fit it, each one's own goals
tried in turn, exponentially many. Each trial is made on the checker itself
and undone: `Elab.saveChecker` copies every table of `Tc` and of `Front`
(each a value, so the copy is cheap) and `Elab.restoreChecker` puts them
back. The innermost auto binder that
fits is taken; of the hints, exactly one must fit, and only those whose
type could come to the one wanted (by its head and its first argument's)
are tried. A search whose type still has a metavariable in it waits
behind a placeholder until the definition is checked (`settle`), and is
`UnknownInstance` if it never becomes known; what is found is written over
the placeholder in the definition's Core (`resolve`). One the rest of its
function's type mentions (`{auto o : Ord k} -> k -> MapBy k o v -> ..`)
waits so till the end of the definition even if its type is known, and a
placeholder met by unification is solved there and searched for no more
(`Unify.solveDeferredAuto`): which instance it is is then what the
arguments' types say, whatever order they are checked in. An auto binder
of a type is what a search later in that type finds, so a signature may
say `Map k v` after `{auto o : Ord k}`. A goal that waits on a metavariable
(`T.Elem ?p`, a projection of an instance still to be found) waits, as one
that is a metavariable does (`Eval.blocked`). An instance that refers to
itself, through a default, is no value the types see; it unfolds only
where a `case` reads a field a type may compute with off it, an associated
type or a superclass (`Eval.opened`: `tc.onCase`, the fields in
`tc.opens`), so `Elem (List Int)` is `Int` while a method stays a call.
A trait's associated type, `Elem : Type`, is a field that is a type: its
record lives in `Type 1` (`tc.large`), its accessor `Elem c @{self}`
takes the trait's parameters, and the other methods' types read it off
`self` (`Surface.traitDecl`). Once a definition is
checked, a call of a method at an instance with no parameters, whose
field is a constant or a primitive, is made a call of that field
(`specialize`), so that `plus2 n n` at `Int` lowers to `prim add`. At the
end of the module every instance is checked to live with its trait or its
type (`OrphanInstance`) and not to be for types that unify with another's
(`OverlappingInstances`).

**Overloaded names** (`Overloads.mw`, `overloads.rs`). A term headed by a
name with several meanings (an `Ident` with several uniques) is elaborated
once per meaning, as a trial on the checker that is then undone, against
the type wanted if one is; the meanings whose trial made no error fit. One
fitting is elaborated for real, the meaning recorded by the name's node;
several put the term off behind a placeholder, tried again once the
definition has been checked (`settle`, which settles the searches for auto
arguments with them); none is `NoMeaning`, and several still at the end
`AmbiguousName`. A constructor in a pattern is chosen by the type of what
it is matched against. The hook is where every term is inferred or
checked (`elaborate`), after an implicit function wanted has bound its
argument.

**Effects.** A top-level definition that is no function, `c : Int !
Abort`, has its effects in its type, worked out where it has no signature,
and a reference to it has them (`variable`), as a call to a function has;
so does an implicit argument worked out for what has effects once given it
(`insert`). A term's effects are collected in its usage as rows. Where a
lambda ends, they become its type's (`a -> b ! {Log}`), and must fit what
an expected type allows (`EffectNotAllowed`). A row variable still to be
found takes what is missing and stays open for more, which is how
`compose logged addAsk` comes out at `{Ask, Log}`. At the top of the
program, what is left must be among the prelude's `Eff`, which the runtime
handles (`UnhandledEffects` if not).

**Declarations** (`Decl.mw`). Each is a constant at its type:

- `data T a = C a (T a)` declares `T : Type -> Type` and
  `T.C : {a : Type} -> (_ : [1] a) -> (_ : [1] T a) -> T a`: the type's
  parameters implicit and erased, each field used once. A constructor with
  a signature (`C : a -> Vec n a -> Vec (S n) a`) may choose the type's
  indices, and is checked to end in the type.
- `effect E where op : a -> b` declares `E : Effect` and
  `op : a -> b ! E`.
- `@native` declares a type or an operation that every back end implements.
  Only the prelude and Std may (`foreignNatives`): its type is taken at
  its word, so one of a false type would prove anything. For that reason
  nothing else may be called Std: a build refuses a package of that name,
  wherever it is read from, and a dependency given it (`misnamedStd`,
  `dependenciesOf` in `Driver.mw`; `stdlib::named` in Rust), but for the
  repository's own `lib/Std`, built or tested from its own directory. Its
  symbols have no version (`Std`, not `Std@0.1.0`), so that its modules
  can name each other as every package names them.
  Its type is checked to take as many arguments at run time as the native
  does (`native` in `Decl.mw`), after any implicit ones, then as many
  proofs at grade 0 as it takes (`proofsOf`): `arrayAt`'s one, an
  `InBounds i (arrayLen xs)`, without which a read past the end would be a
  pure term of any type, and so a proof of anything. A proof is erased, as
  an implicit argument is: the CEK machine waits for it and does not look
  at it, and the lowering skips it.

The data types are then checked for strict positivity (`Positivity.mw`): a
type may occur in its own fields only to the right of every arrow, since
`data Bad = Bad (Bad -> Int)` would loop with no recursion in sight. Inside
another type it may occur only where that type is positive itself (a rose
tree's `List (Rose a)`), which is decided for each type's parameters in
turn.

**The module** (`Check.mw`) is read off the renamed program's tables: the
declarations, then the definitions in the order `Scc.mw` found, then the
expression; then the holes are reported, the kept
questions asked a last time, unconstrained row variables closed to no
effects, and any metavariable nothing solved reported. The context
(`Ctx.mw`) starts with the builtin types and the primitive operations at the
uniques the renamer reserves for them.

The prelude's definitions come first and are checked like the program's.

**Linear types** (the end of `Elab.mw`, `linear.rs`). A grade is a
binder's, and a value may end up in any binder; so some types are linear
themselves, their values never shared, and changing one in place never
seen: `MArray`, an `Array` of linear values (an element read from it twice
would be one value under two names), and a data type with a field of a
linear type or applied to one (`isLinear`, each data type worked out once, `tc.linearDatas`). A
variable of one is used at most once whatever its grade (`linearUsage`,
from `leaveKey`, and for a `let`'s variables, which have no grade of their
own, `linearLets`); a function type's binder of one that says no grade is
`[1]` (`inferPi`); a value of one is never boxed (`linearBox`); an
implicit type argument given to something that holds values of that type
at a grade over one (`shares`: a binder holding it, not under a function
type) is kept (`noteLinearWant`, `tc.linearWants`) and is an error if it
turns out linear (`checkLinearWants`, at the end of the module); and a
program's top-level definition of one is used at most once, counted as a
`let`'s uses are, a library's being an error (`linearTopLevel`). Matching
a value of a linear type uses it once (`slotGrade`), and its fields of
other types come out of it as often as wanted (`instantiate`).

**Matching** (`Matching.mw`, `matching.rs`) turns equations and `case`
alternatives into case trees, with dependent matching, after Cockx and
Abel's *Elaborating Dependent (Co)pattern Matching*. Each equation is a
problem: patterns waiting to be matched. The first problem decides:

- while it has patterns for arguments not bound yet, the function type's
  next argument is bound, for each problem's next pattern;
- once its patterns are all names, or constructors that agree with what
  they are matched against, it has won, and its right-hand side is checked
  with its names bound;
- a constructor that disagrees drops the equation;
- a constructor matched against a variable is where the tree branches:
  for each constructor of the variable's type, its arguments become new
  variables, and the variable is unified with it applied to them, and the
  type's indices with the constructor's.

That unification solves the context's own variables (not metavariables):
matching `xs : Vec n a` against `Cons x rest` defines `n` as `S m`,
everywhere it occurs, the goal included. Two different constructors mean
the case cannot happen, so `head : Vec (S n) a -> a` needs no `Nil` case.
The branching and that unification are the kernel's (`Cases.mw`:
`instantiate`, `unifyIndices`, `refine`), given by `Matching` the rule for
how often a field may be used (`fieldGrades`); reading the patterns and
deciding where to branch is `Matching`'s.

What a variable was found to be may mention newer ones, which a pattern
further in finds out: in `ap (RP RI RS) f = f (1, "x")`, the `a` of `f : a ->
Int` is a `(b, c)` by the first constructor, and `b` and `c` are `Int` and
`String` by those inside it. `refine` brings up to date only what comes after
the first variable it solves, so the slots before that may be behind
(`front.moved`, `front.behind`), and `catchUp` and `catchUpNamed` bring up to
date the ones that are looked at next, or have a name in the right-hand side.

An alternative's effects are said as they are outside it (`alternative`,
`effectsOutside`). `front.allowed` is the row the function being checked has
its effects in, and each alternative knows it as the match says it is: where
`a` is a `List b`, `Exn a` is `Exn (List b)`, and what the alternative does that
is an `Exn (List b)` is that `Exn a`. What the row doesn't say is put back as it
is outside (`saidOutside`): an effect no row is given for, and a row still to be
found, as what resuming does is in a handler's clause. An effect told by what is
bound only in the alternative (the `t` of a `Pack` whose constructor hides it) is
an error there. It can't be kept: a variable is a level, and at that level there
will be another outside.

Missing cases and unreachable equations are reported. `if` is a `case` on
`Bool`. The fields a split binds are used as often as the value was, times
their own grade (once, for a data type's fields).

An equation may name an implicit argument, `len {n} _ = n`, or an auto one,
`shout @{e} x = ..`: `{p}` (`@{p}`) is a pattern for the implicit (auto)
binder the type has next, and a binder no pattern takes is bound without
one, under the name the signature gives it if it gives one
(`checkAgainstSig` binds the signature's implicits itself only up to the
first one the equations name). The surface reads `x @{p}` as two patterns,
as the Rust parser does, though Lingua's grammar reads `x@{p}` as one name
with a tail; and a lambda that names one, `\{m} v -> m`, is one equation.

**Termination** (`Termination.mw`, `termination.rs`). Each recursive
group's case trees are examined with the size-change principle, as Agda
does: every recursive call is summarised by how its arguments relate to
the caller's parameters (smaller, because a split took it out of one; the
same; or unknown), and the group terminates if every loop of calls,
composed with itself until nothing new appears, makes some parameter
smaller. This covers structural recursion, mutual recursion and
lexicographic orders like Ackermann's. A group that terminates becomes
*transparent*: from then on it unfolds in types, when its case tree can
choose a right-hand side (`Eval.unfold`), so `first (Sigma x y)` is `x` in
`second`'s type. What it unfolds to has to have an end too, written out with
its parameters unknown (`Calls.normalises`), and nothing is known there of what
a `case` waits for: `size e = 1 + (case e of A a b -> size a + ..)` ends, and on
a variable would unfold to a `case` with `size a` in it, and so on for ever. Such
a one unfolds with its `case`s put first (`Heads.mw`, `heads.rs`), which is the
same function and waits for `e`. One with no end even so, `f n = go (\x -> f x)
n`, stays opaque. A group that may not terminate must say `! Div`, or be
vouched for with `@terminating` (`MayNotTerminate` otherwise). A group
that `@terminating` vouches for is taken at its word and not checked, so it
stays opaque. One with a member that is not marked is judged whole, and that
one reported; what is defined inside a marked definition goes with it
(`Closing.judgeNested`).

What calls what is found by `Calls.mw` (`calls.rs`). Everything that runs is a
node: a definition of the group, a method of an instance, the making of one, a
function written inside something, and a definition from outside that is given a
function which names one of the group (`map size kids`), knowing that function.
Each is gone through once, as it would run, by `Trace.mw` (`trace.rs`), and each
call it makes is an edge, with how what is given compares with what the node was
given. Evaluation is strict, so a call whose result is thrown away is an edge as
any is (`f n = let u = f n in 3` never ends). What is known of a function that is
given is its shape: which functions, written where, hold which others. The data
in it is a parameter, so `map (\k -> n + size k) kids` is a node with `n` one of
its parameters. A function whose use is not known (given to a variable, a native,
one of the group) is gone through where it goes to that, given anything.

This was once judged on normal forms, with what normalising throws away kept
beside them. That unrolled each function wherever it was used, and needed limits
which small programs met, some of them by saying that nothing was there. Here a
limit makes less known, which can only refuse, or else says that the group is too
large to look at; the comment at the top of `Calls.mw` goes through them.

An instance is a record, so it has a node for each of its methods, and one for
making it: a method that is no function is worked out when the instance is made,
and one that uses the instance is refused (`InstanceMayNotTerminate`), or two
that are each made with the other. One of the group's own instances that is given
one of the group, `m @{mk f}`, is another node again, which knows what it is
given. A method whose type in
the trait says `! Div` by the arguments it has lambdas for is not looked at. What `@derive` writes is vouched for: it
may go through what cannot be looked at, an array's elements, and it gives a
`Bool` or a `String` and never unfolds, so nothing is proved by one.

A recursion on an `Int` has nothing a split takes apart, so where the
parameters alone do not show a group ends, and a call passes a parameter
plus or minus a number, it is looked at again with measures (`Slot`): each
`Int` parameter counted down, under a test (`intLt`, or its negation) that
it is above something; and counted up, under one that it is below something,
`i < n` whatever `n` is, which is nearer each time to the largest `Int`; and not
past that, where it goes round to the smallest (`i + 1` under `i < n` is not, and
may be under `i <= n`, as `i + 2` may under either). Each measure
is a parameter of its own to the size-change test, so a loop that counts
up and then down again does not end. `f 0 = ..; f n = f (n - 1)` does not
(a negative `n` goes on for ever), and `MayNotTerminate` then says how to
bound it.

**Handlers** (`Handlers.mw`, `handlers.rs`). `handle e with clauses` takes
care of every operation of one effect in `e`'s row. The effect's
parameters are read off that row, and each clause `op x k -> body` is
checked with them: `x` has the type of the operation's argument, and `k`,
the resumption, takes the operation's result and gives back what the
whole `handle` does. Handlers are deep, so resuming has the handle's own
effects: those of `e` but the handled one, and those of the clauses, which
are solved for once the clauses are checked. A clause that gives back a
function, resuming inside it and performing the handled effect again
there (`Std.Console`'s `withInput`, passing what is written on), makes
resuming that function's effects, more than the handler's; that is a
sound claim, so the handler is accepted when what it does fits within
what resuming was found to (`effectsFit`). How often a clause resumes is
inferred from how it uses `k`, and may be more than once only for an
operation declared `@many` (`ResumesTooOften`).

**Sequences and arrays** (`Sequences.mw`). `#[a, b, c]` is built with the
constructors of the sequence type expected (a data type declared
`@seq(nil = Nil, cons = (::))`), so an indexed family gets its length in
its type for nothing; with nothing expected it is a `List`. The same form
is a pattern. `#[a; b]` is an array: the native `arrayFromList` applied to
the list of its elements.

**Number literals** (`Literals.mw`, `literals.rs`). A literal is read at
the type wanted: `5` is an `Int8` where an `Int8` is (`Literal.Word`), `1.5`
a `Float32` where a `Float32` is, and too big for its type is an error
(`NumberTooLarge`). Checked against a type still to be worked out (a
metavariable, perhaps applied to the binders it is under), it waits behind
a placeholder, as an auto argument does, and is read when `Auto.settleAutos`
runs: after an application, so `1 + x` at `Int8` checks, or at the end of
its definition, where an unknown type is taken to be `Int` or `Float`. A
literal pattern is read at the type of what it is matched against, and a
sized or float one compared with its type's `Eq` native, a character by
its code (`charCode`), and a string by `stringCompare`, which is 0 for the
same string. Every literal is a pattern; one of a type with more values
than can be listed (all but `()`) leaves a case for the rest. At a type variable, a
literal is read through its `Integer` instance (`Floating`'s for one with
a point): `fromInt 0`, the prelude's method applied as any function is,
its instance searched for (`Elab.literalThrough`; the settling of a
waiting literal reaches it through `tc.through`, as `Check` reaches the
elaborator through `tc.elab`, `Literals` being imported by `Elab`).

**Not in yet**: packages (a module's `use` of another package, which the
renamer does not do yet either), and choosing by type among the names
several `use`s bring in. No program of the corpus needs either.

The machinery underneath, each piece a port of its Rust module with tests
of its own (all but `Matching` now Strata's, the kernel shared with
Meadow: see *The kernel: Strata*):

- **`Grade.mw`** (`grade.rs`): the semiring of use counts (`0`, `1`,
  `0..1`, `1..∞`, `0..∞`, exact counts), with its laws as tests.
- **`Core.mw`** (`core.rs`): the elaborated terms, with de Bruijn indices,
  and the builtins (`Int`, `Bool`, ... and the primitive operators). Its
  printer is the Rust one exactly (`{a : Type} -> a -> a`,
  `(_ : [1] Int) -> Int`, `(Int, Bool, String)`, `Int ! {Ask, Log}`),
  because the differential tests compare printed types. Rust switches
  linear printing with a thread-local; here it is a parameter.
- **`Value.mw`** (`value.rs`): values, closures, and stuck terms as a head
  and its spine; grade polynomials (so `r + r` and `2 * r` are one
  polynomial), and effect rows as sorted sets.
- **`Num.mw`** (`idyllic_builtins::num`): the sized integers and floats:
  each type's natives by name (`int8Add`, `floatLt`, `uint64FromInt`),
  which of Meadow's primitives each is (`add`, `addF`, `toUInt64`,
  `display`), what each takes and gives, and what each computes, for the
  CEK machine: a sized integer is an `Int` wrapped to its width (`wrap`),
  a `UInt64` past `Int`'s largest the `Int` with its bits, read with
  Meadow's own `UInt64`. The bit operations (`int8BitAnd`, `uint32Shl`,
  `intPopCount`, a shift's amount an `Int` whatever is shifted) and each
  number type's hash (`floatHash`) are Meadow's primitives (`bitAnd`,
  `shl`, `popCount`, `hash`), which the CEK machine computes with at the
  type's own width (`onBits`); `stringHash`, `charHash` and `boolHash` are
  Meadow's `hash` too, and the byte natives (`stringToBytes`,
  `bytesToHex`, ...) Meadow's primitives of the same names.
- **`Tc.mw`**: the checker's state: the metacontext (each metavariable
  unsolved or solved, with where it came from and its type), the errors,
  the holes, the kept questions, and the tables of what is declared. It is
  `Tc s f p`, generic in what a front end keeps of its own (`f`) and in
  its places in the source (`p`), which it only keeps and hands back.
  Idyll's checker is `Elab.Checker s`, `Tc s (Front s) Lang.Meta`, where
  `Elab.Front` holds the renamed program, the function that elaborates an
  expression, and the terms an overloaded name put off.
- **`Eval.mw`** (`eval.rs`): evaluation and reading back (`quote`),
  primitives computing on literals, `case` choosing its alternative, and
  `force`, which looks a metavariable's solution up wherever one is met.
- **`Unify.mw`** (`unify.rs`): pattern unification. A metavariable applied
  to distinct variables is solved as a function of them (with the occurs
  and scope checks, and a solution too large for its universe reported);
  grades compare as polynomials; two open rows meet through a fresh tail;
  and `subtype`, which lets a smaller universe, a function using its
  argument less, or one with fewer effects stand where more is allowed.
  A metavariable is solved with the other side as it was given, a
  definition by its name (`forceNamed`), so that a solution holds
  `instance Hash Int` and not what it unfolds to; only if that mentions
  what the solution may not is the unfolded form read instead.

Some rules the checker follows that came with associated types and Std's
parsers, each as the Rust compiler has it:

- A data type is declared after the definitions its declaration mentions
  (a type alias, a type family, an associated type), and whatever
  mentions it after it: `Scc.interleave` puts the data types and the
  groups in one order, and `Check` declares and enters them in it, as
  `Compiled` reads them back.
- A trait or record with no written kind, holding a large record (a
  superclass with an associated type), lives where that record does
  (`Decl.inheritedLevels`).
- In a type, a binder that is a trait's superclass field (`#super0`) or a
  projection's `self` is what a search finds, as an auto binder is.
- A type a constructor is given, and a field that is a type read off a
  record, count as no use (`Elab`, `Matching`).
- A question whose type waits on a metavariable inside it, not only at
  its head, is put off (`Elab.stuckWithin`); and in the last pass, the
  searches that can be made are made before a literal is given its
  default type (`Auto.finalRounds`, `Literals.settleFreeLiterals`).
- A package's definition is exported as its right-hand side, closed over
  the definitions before it, not as its normal form, which takes in
  everything it uses (Std's parsers came to 18 MB that way).

### The CEK machine

`Cek.mw` is `idyll-eval`, the reference interpreter: it says what a program
computes, and the Cut that `front/` emits will be held to it. A state is a
**C**ontrol (a term to evaluate in an environment, or a value being
returned), an **E**nvironment, and a **K**ontinuation, a stack of frames
saying what to do with a value once there is one. Each step takes a term
apart, pushing a frame for what is left, or hands a value to the frame on
top, so the machine is one loop and needs no deep recursion:

```text
eval  f a             E  K               ->  eval f  E        arg(a, E) : K
ret   v               arg(a, E) : K      ->  eval a  E        call(v) : K
ret   w               call(\x -> b, E') : K  ->  eval b  E', x = w   K
eval  case e of alts  E  K               ->  eval e  E        case(alts, E) : K
ret   C v..           case(alts, E) : K  ->  eval body  E, x.. = v..   K
```

What running Core means, rule by rule:

- call by value, left to right;
- types and grades are erased, and so is whatever the checker marked as
  never used (an argument to a grade-`0` parameter is never computed, so
  one that would loop does no harm);
- a recursive definition is a constant, its body evaluated again in the
  context it was defined in;
- a solved metavariable stands for its solution;
- integers are 64 bits and wrap; a sized integer wraps at its width, and a
  float is Meadow's (`Num.apply`).

`handle` pushes a handler frame. Performing an operation looks down the
stack for the nearest handler of it, and the frames above it, the handler
included, become the resumption, a value the clause is given as `k`;
resuming puts them back. An operation with no handler in the program is
the world's (`World.mw`): a captured world, as tests use, which keeps what
is printed, has no input, and draws its randomness from a fixed seed (the
Rust world's SplitMix64), so a run is the same every time. Its file
system, environment and clock operations are not in yet.

### Cut

Cut is the IR of the back end Idyll shares with Meadow: a sequent
calculus, typed only by how values are represented, which `meadow cut`
lowers to AxCut and runs on Glade or compiles natively with Silo. Its
definition is `docs/CUT.md` in the Meadow repository.

**Lowering** (`Lower.mw`, `compiler/idyllic-cut/src/lower.rs`). Each
top-level definition becomes a `def` if it is a function and a `val` if
not, and the expression becomes the entry, a `def` with nothing but its
continuation. Terms are lowered in continuation-passing style: a term and
the consumer its value goes to make a statement, and an argument is
computed into a variable first, so arguments are computed left to right
before the call. What erasure promised is kept: an argument of grade `0`
is never computed and a binder of grade `0` is no parameter, except that a
type parameter becomes a descriptor parameter and a type argument a
descriptor, which tells a function generic in a type how its values are
represented. A function value is codata, an object with one method,
`apply`; a partial application is an object waiting for the rest. A
recursive definition inside another is lifted out to a `def` of its own,
what it uses of where it was defined becoming its first parameters, and
the effect variables of the one it was in its own. A
handler becomes Cut's `handle`, an operation `perform`, a resumption an
object called with `resume`.

Each `def` and each closure's `apply` says what it may perform once it has
its parameters, a row: `! {idyll:Main/Choose | e}`, the effects it may
perform and the effect variables it may perform through, or `! {}` for
nothing. Meadow keeps a continuation on the heap only where an operation
resumed more than once (`@many`) may be performed while it is live, and
gives the rest stack frames; without a row it must assume anything.
`Typer.performs` works the row out from the body: what each call it makes
performs, as the type of what it calls says, other than what a handler in
it handles, and nothing for a lambda until it is called. A resumption
called in a clause adds nothing, since resuming does what the handle does.
A lambda's type, as the typer works it out, says what calling it performs,
so that a call to one bound in a `let` is counted too. A row is left off
(unknown) where a call's type is not known, and on the last object of a
partial application. Linking moves a recursive definition inside another
to new levels, and its type with it (`Ty.declareLocal`), since that type may
name the enclosing definition's variables.

Every binder needs a representation, which comes from its type. The
elaborated program does not say the types, so `Typer.mw` (`typer.rs`)
works them out again from the checker's state, by normalisation by
evaluation, as checking did. An associated type is held the same way a
type parameter is: a record's field that is a type holds its descriptor
(the record's Cut field is a `desc`), and a parameter that is such a
record, a trait's dictionary, brings a descriptor for each of those fields
after it, `<'d_Elem = d_d_Elem>`, so that a value of `Elem c` there has
the representation variable `'d_Elem` (`TRep.Field`: a type that unfolds
to a `case` on a variable reading such a field). A caller passes what that
field of the dictionary it gives is (`Typer.fieldRep`): a constant for a
known instance, its own descriptor for one it was given. A family there that
computes (`sh = Sh Of pick get`) has none, and what is of it is `any` where a
function is told of it, so a known instance's own methods, `sh.un True
(sh.mk True)`, are told the same (`Typer.toldRecord`). One given only some of
its arguments, `ap (sh.un True) (sh.mk True)`, is the function that takes the
rest and calls it (`Typer.expanded`).

A constructor is given a type as a function is: a field that is one is its
descriptor, and an implicit argument that is one, the `a` of `Sh : {a : Type} ->
a -> (a -> String) -> Sh`, is held in the value as its descriptor too, before
the fields (`Typer.heldTypes`), since nothing else says it where the value is
matched on. One the value's own type says, the `a` of a `Just : a -> Maybe a` or
of `If : Ex Bool -> Ex a -> Ex a -> Ex a`, is not held: what is matched on is at
that type. A family that takes types is held as two things, as it is passed. A
value of such a type is `any` in the constructor's field, as of any type a field
tells.

An erased argument is not passed to a `def`, and an erased field of a
constructor is not there (`Typer.erasedFields`). But a function that is a
value, an object with an `apply`, is applied to an erased argument all the
same, to `()`: what it does waits for it, as it must where the argument is
a proof that it can (`arrayAt xs i`, `\(ok : [0] So (y != 0)) -> x / y`).
So too a partial application with nothing but erased arguments to come
(`waiting`), which takes as many as its `def` or primitive does and no
more. And it is every erased argument, not only the last: where a type
variable stands for a function type, which is last is not known.

A lambda read back from a value (a solved metavariable's, say) has no
types on its binders; passed as an argument, it takes those of the
parameter it is passed for (`Ty.annotateArgs`, kept in `noted` for
`lambda` to find), so that `\x -> 7` passed for `hash : Int -> Int` takes
an `i64`, not an `any`. Before lowering, `Prune.mw`'s pass, `prepare :
Elaborated -> Elaborated`, makes each solved metavariable its solution
(`Core::zonked`), so that what only a solution uses is kept; a solution
applied to the variables it was made a function of is applied to them
then, rather than lowered as a closure (its context carries what its
lambdas' variables are, under how many binders). And it leaves out the
definitions nothing live uses (`prune.rs`; most of the prelude). A program is linked with Std only if what it
computes uses something of Std's (`Link.toLink`, `pipeline::to_link`):
through solutions, not into what is erased.

The runtimes print only strings, so the lowering also writes code that
turns the program's answer into text as the REPL shows it: a `def` per
data type in the answer's type, `#show ..` and `#atom ..` for when it is a
field, one per array type, the prelude's `showInt` for integers, and
`#escape` for strings, and for a character the same escape between single
quotes. (A program that runs its `main` shows no answer, so `showInt` is
kept for it only where it uses it, as the Rust lowering does.) A native the runtime has no primitive for (`arrayToList`, the
mutable arrays) becomes a `def` of the program's own, built of the array
primitives it does have. A mutable array is the runtime's own, written in
place (`stNewArray`, `stSetArray`, `stFreeze`, ...), not Cut's persistent
array, which a write copies: a read or a write gives it back, as Idyll's
types say. A shared cell, `Ref`, is the runtime's too: `newRef`, `getRef`
and `setRef` are its primitives of those names, the only natives whose
types end in an effect (`Mut`, with no operations a handler could take);
what `getRef` gives is bound at its representation, as an array's
element is. On the CEK machine a cell is `Value.Cell`, a Meadow `Ref`,
and `apply` hands its operations to the machine's loop (`Control.Mutate`),
which has the effect `Mut` that `eval` and `apply` do not. The string
natives are the runtime's own primitives, of the same names (`stringSlice`, `stringToChars`,
`charCode`, ...), but for `stringByteAt`, whose byte the runtime gives as
a `u8`: its `def` makes it an `Int` with `toInt`. A character is Cut's
`char`, written `'\u{61}'`.

**Writing it.** The lowering builds Cut's own tables with
[meadow-lang/Cut](https://github.com/meadow-lang/Cut), the package
MeadowBoot uses too, which writes its text. `CutAst.mw` keeps what Cut's
package has no type of its own for: the representations (`Rep`: `i64`,
`u8`, `bool`, `char`, `unit`, `str`, `ptr`, ...) and symbols. Each
declaration is a row of Cut's language from when it is made.

What tells a representation is a descriptor, whatever the type is told by.
A type family, `b : a -> Type`, is a parameter as a type is: `b x` is held
as its descriptor says, for every `x` (`TRep.Var`). One that takes types,
`f : Type -> Type`, is passed as two things (`PFamily`): the descriptor of
what it makes, or the place of the type it is given that what it makes is
as; and `f a` (`TRep.Of`) has a descriptor worked out from those. A type
that computes and is stuck, `Of b` (`TRep.Stuck`), has one too: the family
is also a `def` from what it looks at to a descriptor, `Of."#rep"`
(`familyDef`, `described`: its definition lowered as a term is, each type at
the end of it written as its descriptor). Only a `def`'s signature binds a
representation variable, so a term that needs to know how such a value is
held (`needs`) is made a `def` of its own, `f."#generic1"`, that is given the
descriptor (`opened`). It is worked out there, as the term is reached, and no
sooner: what tells a type may stop, or take for ever, where the term is not
reached, `Of (10 / n == 5)` where `n` is `0`. Nor sooner than what is written
before it: where arguments before one that needs it perform or may stop, they
are computed first, each in a `let` (`step`). Such a `let` puts the variables
after it one further out, and a recursive definition inside another says what
it uses by where that is, so one defined after it is copied, with what it uses
where it now is (`movedBy`). What is under a constructor that
holds a type is made a `def` the same way, and a closure that takes one
(`genericClosure`), and what an operation's clause computes of a type it is
told. The resuming is left out of that where it can be: what it was in would be
waiting for the whole rest of the program, and a loop that performs would keep
one for each time round. So a clause that ends in resuming whichever way it
goes resumes in its own body, with what each way gives (`resuming`), as a
clause that is told nothing does. So for an operation that gives a value of its
effect's parameter, which comes in a box as well. A resumption used as a value is made the
function that resumes, which takes what its type says: what the runtimes resume
with may be a box of that. A call of a recursive definition inside another is
made a `def` too where what that uses of where it is has a type only a
descriptor tells (`capturedNeeds`).

What a `case` looks at is asked about where it is lowered, and again for each
`case` it is in: how what it gives is held, and what it performs (a `let` of
what performs something is only a variable to the types). So what is found of
the right-hand side of a `let` is found of each term inside it in the same
scope, once, and kept with the scope (`facts`, `LEnv.known`). The Rust compiler
keeps what it finds by the scope and where the term is in memory
(`typer::Found`).

A type is looked for (`stuckAt`) as it is once what is matched is put for the
variables it mentions (`matchedIn`). In the alternative where `t` is `TB`, `Of
(f t)` and `Of (f TB)` are one type, and whatever is kept by a type is kept by
the second; what was kept before the alternative was entered is kept by its
new name too (`knowing`).

A variable's slot says how its binder holds it, `SVar x rep`, and the two are
made together (`holding`), the one place where a type that nothing here tells
how to hold (`settled` gives `None`) is held as `any`. Anything else that needs
to be told refuses the program. Where an alternative says more of a variable
than its binder could, it is bound again as that (`knownAs`).

A type may be what an alternative says more of. In `si : {a : Type} -> Rep a ->
a -> Int`, an `n : a` comes at `'a`, and is an `Int` where the `Rep a` is `RI`.
`indices` compares the type of what is matched with what its constructor makes,
and what that says of each variable in scope is kept beside what is matched on:
that `a` is `Int`, or is the `b` it was told apart from until then (`Idn : Iso c
c` making an `Iso a b`), each by what was known before it (`resolved`, `learn`).
`rep` asks it, so `n` is an `i64` there whatever it is in: an argument, a
function's, what another match found. Its descriptor still says the same.

A pointer or a string given where `any` is wanted is `any` as it is, but goes by
a call of `#any` (`kept`, `keeper`), which gives it back. Meadow copies `si` for
each way an `a` is held, and puts a variable for another bound to it: in its copy
for an `Int`, the alternative for a string is there, though nothing reaches it,
and has the number wherever the string was. `any` is the one thing that minds,
since Meadow refuses a word given to it (`docs/CUT.md`, open question 2). `#any`
calls itself, where nothing gets to, so that no call of it is put in place.

A `def` made of part of another is given what that part is seen to use, and a
recursive definition inside another is lowered by what is known at every use
of it, and not by what its first is in: `go`, used where `b` is `True` and
where it is `False`, knows neither. Both are found out only as the rest is
lowered, so what was missed is noted and the program lowered again, until
nothing is (`Learned`, `lowerAgain`).

A type that computes from something erased is told by nothing. What a call
gives of one can be given back at once; anything else done with it is
refused, with a message that names the type and the function, and says to
take what is erased as an argument that is not (`refuse`). So is asking for
a descriptor that nothing tells (`untold`): nothing is ever lowered on a
guess. A parameter of such a type, though, and whatever Cut declares `any` (an
operation's slot of a type its effect is generic in, a field whose type a
field before it is), holds one form: a pointer or a string as it is, and a
word in `#Box`, a data type of one field of any representation, declared
when used (`toAny`, `fromAny`; for what is at a representation variable its
descriptor is looked at as the program runs). Where an argument is wanted so
it is given so (`gathered`), and a variable that holds its value so (`SVar x
Rep.Any`) is taken out where what the type computes to is known: in the
alternative where `b` is `True` (`Scope.matched`). A family is told
to a constructor by what is known of it there (`Ty.walk`), and to what matches
the value by what is known there (`Ty.altReps`). Those must come to the same,
so one that is `F a`, a family only once `a` is known, is refused where it
isn't (`keeps`): where `a` is `True` what it makes may be an `Int`, and where
it is `False` an `Of b`, which is `any`. A function generic in
a family that computes is told that what is of it is `any`, which is right
where it takes or gives one as it is, and is refused where it is inside
something else (`Ty.walk`). A function it is given that takes or gives what
is of it is made one of `any`: an object that takes one in that form, takes
it out, calls the function given, and does the same the other way with what
comes back (`converted`). What it gives may be a function itself, `app {W} True
f 4` with a `W True` an `Int -> Int`: that comes back first, and is applied then
(`Walk.applied`). An operation's own family is told so as well, and
one its effect is of is not (`effectParams`): `E Of` says it to the performer
and to the handler alike, so both hold what is of it as `Of` says.

A package keeps the type of each recursive definition inside another, as it
does of its own (`Compiled.mw`), and linking tells the typer them
(`Ty.declareLocal`): they are all that says how what `go` gives is held. The
elaborator may check one such definition more than once, where a catch-all
equation is the alternative of several constructors, and each time after the
first it is another definition, under other variables. So it has a unique of its
own from before it is checked (`declareRecursive`): its type, how it unfolds and
whether it ends are kept by that, and the context says which of them its name is.

A function only types use is left out of a program (`Prune`), and what a type
says may still need it: the typer is given every top-level definition as it
was (`toplevels`), and one that working a type out calls as the program runs
is made a `def` then, `isE."#told"` (`onlyInTypes`).

The runtimes take a value at its word: an `i64` given to a `str` answers
wrongly or crashes, and may do neither for small numbers. So the Cut is
checked (`compiler/idyllic-cut/src/check.rs`, on front/'s text too): every
call, jump, constructor, primitive, operation and alternative is given values
held as what takes them says, with a call's descriptors put for its
representation variables. A function is a `ptr`, and nothing where it is
called says what it takes, so `flow.rs` works out which functions may be
there, through what they are kept in and performed with, and holds what is
given and wanted back to what one of them says. `run.rs` runs the Cut on a
machine whose values say how they are held, for what depends on them. `idyll-eval/tests/front.rs` does both for front/'s Cut of every program,
`spec.rs` for the Rust compiler's, whose debug builds check every program they
lower.

`idyll-eval/tests/front.rs` also runs front/'s Cut of every program with
`meadow cut`, on Glade and on Silo, and holds it to the reference
interpreter: the same printed, the same answer, the same exit status. All it
runs do, on both. (A
panic in Meadow's back end, should there be one, is counted apart as
Meadow's.)

The Cut corpus (`cut-corpus/`, which `idyllic-cut` writes) runs on Glade:
all 276 programs pass, the 19 with handlers among them, and on Silo too.

A primitive whose answer is whatever was stored (`arrayGet`, which is what
the native `arrayAt` lowers to, its proof erased) has it bound at
the element's representation before it goes on: given straight to a
continuation, whose representation is always `ptr`, it would be taken for a
pointer, which Glade survives (its values carry tags) and Silo does not.

## The editor: a session of queries

`Idyll lsp` is a language server written with Lingua's `lsp!` (`Server.mw`).
It answers from a session of the compiler's queries, a `database!`
(`Session.mw`). Each open file's text is an input, and what is worked out
from it is a query: its tree, what is wrong with it, and how it is set out.
After an edit, a query is worked out again only if something it read
changed. A file is checked in its package, if it is a module of one, else
as a lone program after the prelude, against Std if it names Std. Std is
compiled once a session, from the copy this program holds
(`Driver.stdModules`), its modules each after those it imports.

When the editor opens a file, the server (`lsp!`'s `opened`) looks for an
`Idyll.toml` in the directories above it. If one is there, it reads the
package's other modules into the session (its `package` input). What is
wrong with the file (`Session.problemsIn`) is then what is wrong with it
in its package. The package is checked whole, its modules in the order of
their imports, each parsed after as many newlines as the modules before
it have bytes. So every module has places of its own in one source map, as
the Rust compiler's files do, and the open module's diagnostics are those
in its places, shifted back to its text. Hover, definitions, references,
completion and the outline work the same way (`Session.preparedFor` gives
the renamed package and the module's base): the place asked about is moved
up by the base, and each answer back down.

The server also reads every package the file's package reaches, by the paths
and the lock file a build goes by (`Driver.dependencyDirs`), each after those
it depends on. It never reaches the network: a repository the cache does not
hold is left out, and what names it says so. They are compiled once, in
turn, each against Std and those before it (the `dependencies` query), so no
two share a unique. The file's `use`s name only the packages its manifest
does, and it is checked against all of them. Because the query reads only
what was read at `opened`, an edit to a dependency is seen when the file is
next opened.

A query may perform nothing but asking other queries, so that its answer
can be kept. That is why the renamer, the checker and the lowering keep
their state in `Std.St` cells (`StRef s`, under `St s`), never in `Mut`
ones. `Tc`, `Rn`, `Checked` and the records that hold cells take the state
type `s`. Each entry point does all its work in one `runSt`: renaming a
package, checking and compiling a module, lowering one to Cut. The checker's
state and the pass's tables share that one `St`. Only the CEK machine (`Cek`,
`World`) keeps `Mut` cells, for Idyll's own `Ref`s.

So far the server:
- publishes diagnostics: the syntax's, drawn at their nodes, and the
  renamer's and the checker's, each at the node it was renaming or
  checking when it found the problem (or at the start of the file, for a
  declaration's own);
- says on hover what a term's type is, then the name's doc comment
  (TUTORIAL.md's "Doc comments"): the run of `--` lines just above its
  declaration, past its attributes and its signature, all its lines, if it
  is the signature of that name (`docAbove`). `docFor` finds the doc
  wherever the declaration is, in the texts the session holds, never on
  disk, which may have moved on:
  - in the file: the declaration (`Rename.declarationsNamed`) held by one
    of the name's places, as a binder's place holds its whole declaration;
  - in another module of the package: where `definedFrom` finds it, in that
    module's text as the session read it (`moduleText`);
  - in another package: the module that gives it, Std's as this compiler has
    it built in (`D.stdModules`), another's as the session read it;
  - in the prelude (`sessionPrelude`); a type the kernel has built in
    (`Int`, `String`, `Type` and the like) has `builtinDocs`.

  A local name has none, nor has what names nothing (a word in a string or
  a comment). Std is looked in only if the file names it (`checkedWith`),
  so a hover never compiles Std for a file that does without it. Why: hover
  showed a doc only for names the open file declared, so Std's documented
  functions and types showed a bare type, and `Int` and the other built-in
  types showed nothing at all;
- goes to a name's definition, in whichever file it is, and finds every
  place it is named in the file, from every name of the renamed program
  with its place (`Rename.programNamed`). The name clicked on is the
  innermost one written there, as wide as it is spelled, so a name the
  program takes from elsewhere is never the definition around it. A name
  of the package's own goes to its binder: of its places, the one that holds
  a declaration of it in its module's text (`Rename.declarationsNamed`).
  That is not simply its first place, as the package's root module comes
  first, and a constructor's place is its type's whole declaration. A name
  below the package's first unique is another package's, Std's among them,
  and is looked up in what that package exports (`Exported`, a type's
  members): the module that gives it, read from disk (Std as it is written
  out, `Driver.stdModuleFile`), and the declaration there that binds it.
  Lingua answers a definition only in a file the editor has open, so
  `textDocument/definition` is the server's own request;
- completes names: the variables in scope at the cursor, then the
  program's and the prelude's, with their types. The variables are what a
  goal there would list: the name being written is made a goal,
  `?completing`, and the program checked (so `n + na` is `n + ?completing`,
  and a line that stops where a name should be parses). After a module's
  name and a `.` it is what that module gives instead: the module a `use`
  calls so (`L.` after `use Std.Collections.List as L`), or the one at
  that path, of a package the program depends on (each export typed from
  the package's compiled constants) or of its own. A program that does not
  parse is checked without the line being written;
- gives an outline of the program's own declarations;
- colours a file from its tree, and each name by what it resolved to
  (`lsp!`'s `resolved`, `Session.resolvedIn`). A unique the checker has as
  a data type or an effect is a type, one it has as a constructor a
  constructor, and an operation a function; anything else is what the type
  it was declared with makes it (the program's declarations, and each
  dependency's compiled constants). The names are the program's own
  (`Rename.programNamed`): the prelude is renamed with the file, but its
  places are in its own text, and would land on whatever bytes of the file
  are there. A name's place is often its whole declaration (`data Choice =
  ..`), so its colour goes on the name where it is written in it, and a
  qualified name's on its token, `S.trim`. A `use` is read off the text: its
  module and its alias are namespaces, `as` a keyword, and a name it brings
  in what the file uses it as;
- shows inlay hints, the type each parameter and `let` with none written
  got. With `want` -2 the checker keeps every such binder, its unique, its
  level and its type (`Tc.noteBinder`, called where a lambda or a local
  `let` binds), and the analysis quotes each and says it after the name's
  first place;
- puts a lens above each `@test`, which the extension runs with the Rust
  driver's `idyll test --exact`, by its whole name (`Module.test`);
- answers `idyll/ir`, of its own: the definition the cursor is in, as HIR
  or as Cut, and where the name at the cursor is in that text. The file's
  HIR and Cut are queries (`hirShown`, `cutShown`), kept until it changes,
  so following the cursor slices what is kept. Lowering keeps only what the
  program reaches, so a file that only declares is lowered with an entry
  that names each of its definitions (`let seen = f in .. ()`). A
  package's file is lowered linked with what it depends on, which its calls
  need (`Lower.cutTextOwn`);
- formats a file as `Idyll fmt` does.

**One check an edit.** Everything the server says of a file comes from one
query, `analysis` (`Session.Analysis`): the file renamed in its package and
checked once, keeping every name with its uniques, spelling and place, the
type of every one of the program's own terms with its place, what the names
the file uses are declared to be, the binders' hints, and the file's
diagnostics, colours, outline and every declaration with its type. The
`problems`, `resolved` and `symbols` queries read their part of it, and
completion takes the declarations from it, checking again only to find the
variables in scope at the cursor. The checker keeps the terms' types when asked
(`Check.checkedForEditor`, Idyll's own `Front.typing`). It keeps them only
while it checks the program's own top-level groups and expression, since
the prelude's are checked with them and have places in the prelude's text.
A type is shown with what its metavariables were solved with, as a
mismatch's are (`Messages.solvedIn`). Why: each hover used to rename and
check the package again, once for each thing it said, up to three renames
and two checks a hover (half a second to a second); and diagnostics,
colours and the outline each checked it again too, the outline on every
request. Now an edit costs one check, the first time it is asked about,
and everything after it nothing. Meadow's
server is built the same way: one compile an edit, then lookups by
position in what it built (its `Analysis`).

**Std, kept between runs.** Compiling Std takes half a minute, which is
what every start of the server used to wait before it could say anything
of a file that names Std. The `std` query is `persisted`
(`Session.StdBuilt`, `Reflect`). The first time a file that names Std is
checked (`Server.stdKept`), the server reads back what an earlier run kept,
`~/.idyll/std/<hash>/editor-<salt>.json`. If there is none, it compiles Std
and writes it there. The salt is the compiler's (`Driver.editorStdFile`:
its prelude, Std and sources), so a compiler built from other sources
never reads another's, and writing one removes the others beside it. A
start is then a second and a half to the first diagnostics, not thirty.
The server makes `std/<hash>/` itself before writing there: a compiler whose
Std no build has written out yet has none, and the write used to fail
unsaid, so that every start compiled Std again.

**A file of Std.** Going to a definition Std gives opens Std's module as
this compiler writes it out, under `std/<hash>/src` (`Driver.stdModuleFile`).
That directory has an `Idyll.toml` naming the package Std, so such a file
used to be checked as a module of all of Std, every module renamed and
checked again, once for each query: a minute and more before anything was
said of it. A file there (`Driver.isStdDir`) is now checked alone, as
Meadow's server checks a module of its Std, against Std compiled, which an
earlier run kept: its package is called `Std#`, not Std, so its
`use Std.` names are Std's, compiled. Std's modules use nothing of each
other's that is not `@pub`, which is all another package sees. Opening
`Maybe.idl` then takes half a second, and `Json.idl` three.

What is wrong is said as the Rust checker says it (`Messages.mw`): where
the checker reports an error, it keeps what
the error's words are made of (`Tc.errorOf`: a `Report` of its kind, the
types it names as Core, and its names), beside the kind the dumps
compare. Once the module is checked, `Messages.diagnosticsIn` pairs each
error with its report and says it with the Rust checker's headline and
label, a mismatch's types with what was solved since put in (as
`solved_in` does). `Idyll messages` prints them, and the differential
`the_messages_agree` holds them to the Rust checker's, every kind but the
two `idyll test` reports, which front/ has no command for. An overloaded
name's message lists its candidates in a note, and the differential
compares those too: how each is written and where it is from are looked
up only when a message wants them (`Check.meaningOf`, `Check.homeOf`), so
that a program with nothing wrong pays nothing for them.

An error is found at `tc.at`, the node being checked, which `elaborate`
sets for each expression. What is about something else says so: `T.errorAt`
for one error at a place, and `T.placing` for everything a step finds. A
pattern's errors are found at the pattern (`simplify`), a clause's at the
clause, a declaration's at what it declares. What is found after it was
written keeps where it was written: a metavariable carries the place it was
made (`MetaInfo`, read with `T.placeOfMeta`, which is where a deferred auto
argument or literal is reported), and so do a hole (`HoleAt`) and a
postponed mismatch (`Postponed`). `the_error_places_agree` holds each to the
Rust checker's bytes.

A build draws what is wrong in the files it is in, as `Idyll errors` draws a
syntax error (`Driver.drawnWrong`). A part may be several modules, and each
module's places start from 0, so a part that failed is read again with each
module after as many newlines as those before it have bytes, which gives each
places of its own in one source map, and `Messages.drawnInFiles` draws each
diagnostic against the file its place is in. A build that goes well does none
of this.

The checker keeps the node it is checking (`Tc.at`, set around each node by
`Elab.elaborate`) and each error with it (`Tc.placed`), beside the kinds
the differential tests compare. The renamer does the same around the names
it resolves (`Rn.at`, `atNode`; `Renamed.problemsAt`). For hover, the
type of the innermost term that holds the place is looked up in the file's
analysis (above), and Std and the prelude come from the session. Where
there is no session to keep one, the file is checked again with the place
asked about (`Check.checkedWanting`, `Tc.found`).

`Idyll repl` (`Prompt.mw`) is a `repl!` over the same session. It does
what the Rust REPL does (`pipeline::Session`):
- it keeps the declarations entered so far as source (the session's
  `earlier`), and checks each entry after them;
- an entry of declarations alone, with nothing wrong, extends them and
  says each new one's type;
- an expression runs on the CEK machine, and the prompt says what it
  printed, then its value and type (`3 : Int`; `: Int -> Int` for a
  function, which has no value to show);
- what is wrong with an entry is drawn against the entry;
- an entry that ends in a signature waits for its equations.

On a terminal it starts as Meadow's prompt does (the `repl!`'s `start`):
Idyll's name drawn, a welcome, and a cheat sheet of the commands and keys
most wanted. It is coloured under Meadow's rules (`NO_COLOR`,
`CLICOLOR_FORCE`, `CLICOLOR`, stdout a terminal). Input from a file or a
pipe gets no banner. `:help` and `:h` are the prompt's own: Lingua's list of
every command (`helped`), then the line editor's keys.

Answers are coloured under the same rules, as Meadow's prompt colours them.
An entry's declarations and what an expression is (and `:t`, `:module` and
`:time`) show the name bold and the type coloured (`typeShown`): capitalised
words cyan, keywords magenta, grades dim. What is wrong is drawn by Nettle
in colour (`drawnAs`, after `MeadowBoot.Paint.drawn`): the span red, yellow
for a warning, and every other label yellow. What a program prints is never
coloured. `entered`, which the tests and `Idyll replay` use, stays plain.
What is typed is coloured from the tree, as Meadow's prompt colours it:
keywords, literals and comments.

Tab completes names as the server does, Ctrl-F finds what has been
declared, and `:type`, `:reset`, `:declarations`, `:module` (`:browse`),
`:find`, `:time`, `:ir`, `:goals`, `:prove`, `:tactic`, `:by`, `:qed` and
`:abandon` are its commands. `:module`, `:find` and `:time EXPR` say what
the Rust REPL's say: each declaration with its type; the finder's first
dozen hits; and the entry, then how long it took (`:time` alone says it
of every entry from then on, until it is said again). `:ir [STAGES] [CODE]`
shows the code, after the declarations so far (or the last entry, after
those it came after), at each of front/'s passes, as `Idyll tokens`,
`parse`, `rename`, `types` and `cut` write them: in a pane on a terminal,
a page a stage (Lingua's `Reply.Pages`), each page in turn off one.

A goal, `?name`, is a term of its own from the lexer on (`Lex`'s `Goal`,
`Syntax`'s `GoalA`, `Surface`'s and `Hir`'s `Goal`):
- `Elab` checks it as whatever is wanted where it is, its usage unknown,
  and elaborates it to `Core.Runtime (Note.Goal name) Core.Error`, as the
  Rust checker does;
- it is kept in `Tc.goals`, and reported at the end as a warning,
  "goal ?name : T" (its kind `Goal` among the dump's errors);
- reaching one stops the program, saying so on standard error, with exit
  status 1: the CEK machine's `Control.Goal`, and `Lower.goalReached`.

The prompt finds by name or by type (`Find.mw`, the `repl!`'s `search`),
and looks for proofs (`Prove.mw`): `:prove T` builds candidate terms of
`T` from its shape, and the checker keeps those it takes; `:prove ?name`
does the same for a goal, its variables in scope, each candidate tried in
the goal's place.

Tactic mode (`Tactic.mw`) fills a goal a step at a time: `:tactic ?name`
begins, `:by TACTIC` takes a step, `:qed` keeps what was built in the
declarations, and `:abandon` drops it. A proof is the program's source,
what has been built so far in the goal's place, and the goals left (the
session's `proving` input). Each tactic writes source for the goal worked
on, which may hold goals of its own:
- `intro x`, `intros`: `(\x -> ?g1)`, as many as the goal's type takes;
- `exact e`, `refine e`: `(e)`;
- `apply f`: `(f ?g1 .. ?gn)`, the fewest arguments that check;
- `cases x`: a case on a variable of a data type, a goal for each
  constructor, laid out two columns in from the goal's line
  (`Session.goalFacts` gives each variable's constructors);
- `induction x`: the same as `cases`, a recursive call on a field being
  the inductive hypothesis, which the checker sees is structural;
- `rewrite e`: a case on a proof of an equality, whose `Refl` refines the
  goal (`e` named by a `let` first if it is no variable, and checked once
  to find its constructor). Where matching cannot make the two sides one,
  as `plus n Z` and `n` of `plusZero n`, the goal is rewritten as Agda's
  `rewrite` does it: `((\x1 eq1 -> (case eq1 of Refl -> ?g1)) : (x1 : [0]
  Nat) -> (eq1 : [1] Eq x1 n) -> G) (plus n Z) (plusZero n)`, where `G` is
  the goal with `x1` wherever it had `plus n Z`. `Spelled.mw` writes `G`, a
  type the checker made, as source: the arguments a program leaves out left
  out, and each constructor under its type;
- `search`: the first term proof search finds;
- `undo`.

The program is then checked again, and the step is taken only if nothing
is wrong; the new goals are what the checker says they are, type and
context, as for any goal. So the tactics need no theory of their own: a
step the checker does not take is not taken. One check before a step and
one after give all a step needs (`Session.checkup`: what is wrong, the
goals in order and how each is said, and the facts of the goal worked on).

`:learn` is a course on dependent types (`Course.mw`), twenty lessons in
four parts: types as values, indexed families, proofs, and further (empty
types, dependent pairs, decidable equality, erased proofs, a well-typed
little language). The tour shows what is there. The course has the learner
work things out, so each lesson explains one thing and asks one thing:
- **define**: write a declaration. It is checked in the session, by the
  checker itself: a hidden `check' : T` with `check' = Main.name` must
  check, so the type is compared as the checker compares types, its grades
  inferred, and everything the learner declared is there for it (operators
  with their fixities, traits, what a `use M.*` brings). Then comes what
  the definition rests on (below), and then each test, an expression, must
  say what the lesson wants, as the prompt says it (`ran`). What the lesson
  uses must be there as the course declares it: with a `plus` of the
  learner's own, the lesson has nothing to check. `T`, and everything a
  lesson declares, binds each variable it uses: a variable a signature
  leaves unbound is bound for you only where the program declares nothing
  of that name, and a learner may well have an `n`. Where the learner's own
  signature means that `n`, the verdict says so (`Trust.capturedIn`);
- **fix**: the same, from a definition the checker refuses;
- **predict**: say what the checker will do, with `:answer`. A word counts
  whatever is around it ("2 equations", "yes!"), if no other answer is there
  too (`Course.answersWith`), and a type without its quotes or a full stop
  (`Course.answeredType`). A type is compared by the checker, after
  what the lesson uses alone: the answer and the type wanted are each
  accepted where the other is wanted, so universes must agree as well as
  what computes. An answer with brackets that do not pair, a `=`, `?`,
  `_`, `;`, a comment or a line break is no type.

What a definition rests on is read off the terms the checker made, never
off the source (`Trust.mw`, `reachedBy`): from the hidden check's, whose
body is the exercise's definition and no other of that name, through
every definition they mention, the instances the checker found for them,
the prelude, and Std's own compiled code (`Interface.Compiled`). A name in a
comment, or the same name somewhere else, is no use of it. Of what is
reached:
- a goal, `?name`, is still to be filled, in a definition or in the type of
  one. One the exercise does not reach is no matter;
- a definition that uses itself and that nothing shows to end is turned
  down: one marked `@terminating`, however it is written, and, in a proof,
  a derived instance that uses itself, which is vouched for too (`Surface`'s
  `Item.Derived`). One written by hand is judged as any recursion is, so one
  that is accepted ends. `Compiled.terminating` says which of Std's are taken
  on trust;
- a native that takes a type is turned down in a proof (an exercise no test
  runs, or whose type has an `Eq`, a `Dec` or a `Void`), however it is come
  by (`Std.Collections.MArray`'s `read` is made of some). Its type is a
  declaration, and one that can fail is a value of any type at all. One that
  takes no type gives an `Int` or the like, which proves nothing false.

The session's `learning` input says where the course is: the lesson open
and the one open last; the hints given (`:hint`, one at a time, each telling
more); what `:try` has offered (the example, then the exercise's start, and
the solution once `:solution` has shown it); what the course has declared;
and the lessons done. Those are kept in `~/.idyll/learn` (`$IDYLL_HOME`,
`Driver.idyllHome`, which takes a variable set to nothing as not set), one
id a line, read once a session from its first 16 KB. The file is read again
before it is written, so that two sessions keep each other's lessons, and
ids this course has not got stay. A file that cannot be read, or is longer
than that, is never written over; when a lesson done could not be kept, the
verdict says so.

A lesson declares what it uses (`Course.givens`: `Nat`, `Vec`, `plus`, `Eq`
and the rest, each with what it needs) after the session's declarations,
unless the session has them already. What the session has by one of those
names must be the course's own text, set out as it may be, or the lesson
says so, declares nothing, and suggests `:reset`. So any lesson can be taken
first. No given is named as an exercise is, so what one lesson declares is
never another's answer. `:reset` with a lesson open declares them again.

What a session declares is read by the parser (`Items.mw`): its top-level
items, each with what it defines (an instance, its head; a fixity, its
operators) and its own piece of the source, the
pieces together the whole. So `y <+> z = e` defines `<+>`, `foo (let x = 3 in
x)` defines nothing, and a trait's methods are its trait's. While a lesson
is open, an entry that defines a name defined already replaces it
(`Items.replacedBy`), with the attributes and comment above it, so that a
wrong attempt can be put right; equations alone keep the signature there
is. The old one comes back if the new one is refused. What the course
declared is never replaced: entered again just so, or as the lesson shows it,
it is passed over, and something else by its name is not taken. An
expression at the end of an entry is run once the rest is declared, and code
copied from a lesson's page, set in as it is there, is moved to the left
first (`Items.setOut`). An entry that defines the
exercise's name is checked as `:check` checks it, and so is a proof kept by
`:qed` that changed it.

Tactic mode works on the session as it is when the proof began. Each `:by`,
and `:qed`, first puts what has been built in the session as it is now
(`Tactic.rebased`): in the place of the definition the goal was in, with
whatever has been entered since. If that definition is gone, it says so.

An answer can be gone over before it is entered and after. While a lesson
is open, an entry of one line that declares something is unfinished
(`Prompt.errorsIn`, `startsAnswer`), so a definition takes lines until an
empty one, and the line editor's Up and Down go between them. What was
answered last, the exercise and no helper, is kept in `Learning.attempt`, and
`:edit` puts it back on the prompt; after `:qed`, that is the definition with
the proof in it. `:edit NAME` does the same with a declaration of the
learner's, all of it, wherever its pieces were entered. With no answer, or no
lesson open, `:edit` puts back the last entry. What is entered after an
`:edit` replaces what it declares, a lesson open or not. A command typed as
the last line of a definition still open enters the definition, and then is
run (`Prompt.commandAtEnd`).

A lesson is set out in parts: its words under a rule, what is asked in a box
(`Paint.boxed`), and what is said of an answer with a bar down its side
(`Paint.barred`), green for right and yellow for not yet. On a terminal the
course and the tour are coloured (`Paint.mw`): what is in backticks or set in
by four spaces is code, coloured as the prompt colours what is typed, by the
same parse and theme (`Lingua.Repl`'s `soft`). A token's spelling does not
say whether a name is a type, a constructor or a function, so `Paint.Names`
has the ones the lessons and the steps declare, and those are coloured too.
Only colours are added, never a word changed, which a test holds for every
lesson and step. `:theme` changes what is typed, and not yet these: Lingua
keeps the theme to itself.

`:next` and `:back` move through the course while a lesson is open, and
through the tour otherwise; after `:learn` has listed the lessons, `:next`
opens the first not done. Opening either the tour or the course leaves the
other, and `:learn` takes up the lesson open last. `Idyll replay` takes
every lesson after the tour (`replayedCourse`): each example and what `:try`
offers is tried and must go through, each model solution passes its check,
and each lesson's plausible wrong answer does not. After them come sessions
that have gone wrong, or could: `cheats`, each turned down for what is wrong
with it; `rightAnswers`, put in other ways or in a session with other things
in it; `entriesInCourse`; and `withStd`. The unit tests run all but the last.

A type function's signature (`Pick : Bool -> Type`, a capitalised name
whose type ends in a universe) waits for its equations, as a function's
does, while `True : Bool` is still an expression; a `=` that is part of an
operator (`d == 0`) does not stop a line being a signature.

The prompt runs an expression on Glade, as a program runs: the program,
the declarations so far and the entry, is lowered to Cut (`Session.cutIn`,
linked with Std where it names it) and handed to `meadow cut`, and what it
prints is split from its answer. A definition the entry does not use is left
out, one with a goal in it too (`Lower.cutTextToRun`): a top-level value that
is a goal would stop the program before it began. The same thing said many
times by the parser is said once (`drawnAs`). Where Meadow cannot be run, or
`IDYLL_REPL_CEK` is set, the CEK machine runs it instead.

`Idyll agent` (`Agent.mw`, an `mcp!`) serves the same things to agents,
over the Model Context Protocol on standard input and output. Its tools
(`Harness.mw`), each answered as JSON:
- `check`: a file's diagnostics, each with its severity and place, and
  how many goals are left;
- `goals`: each goal with its type, its place, and the variables in scope;
- `typeAt`: the type of the term at a line and column;
- `search`: the finder, by name or by type;
- `prove`: proof search on a goal, or for a type written out;
- `tactic` and `fill`: a step of tactic mode on a goal, or a term in its
  place, answered with the program and the goals it made; written to the
  file only when asked (`write`), so that an agent may try a step first.

A tool reads its file each time, so the agent may edit it between calls.

## Dependencies

- **Lingua** and **Scythe**: the grammar, the trees and the lexer. Lingua is
  pinned at the revision the Cut package pins, since Cut's builders take
  Lingua's source positions and two Lingua revisions in one build would be two
  types of them.
- **meadow** itself is built from the `idyll-dev` branch of the meadow
  repository, which the Meadow session keeps with whatever Idyll is waiting
  on, in a clone of its own (`cargo build --release --manifest-path
  buildtools/Cargo.toml -p meadow`, then `meadowup install --from
  <target>/release --force`).
- **Cut**: building Cut and writing its text (rev d12a905, which has the
  roles and native sections, effect variables on definitions, and `@many`
  operations).

- **Strata**: the kernel, shared with Meadow (below), from the meadow
  repository's `Strata/` at a pinned revision.

### The kernel: Strata

The kernel is a package of its own, **Strata**, in the meadow repository
(`Strata/`), which this compiler depends on by revision and Meadow's
two-level plan (`docs/2LTT.md` there) checks both its levels with. Why: one
dependent checker for the two languages, not two that drift apart in their
logic (Axiom K, `Int`, `Div`, which terms a type may mention). Its modules
were this compiler's, moved as they were, and are used as `Strata.X`:
`Grade`, `Hir`, `Core`, `Value`, `Tc`, `Ctx`, `Eval`, `Unify`,
`Termination`, `Positivity`, `Usage`, `Graph` (Tarjan's algorithm, which
`Scc` and `Positivity` share) and `Cases` (splitting a variable into its
constructors, with their indices unified). The sections above that name
them (`Tc.mw`, `Unify.mw`, ...) describe Strata's files.

What ties the checker's state to Idyll's front end is `Tc`'s `f` and `p`
(above). `Matching` stays Idyll's own: it reads Idyll's patterns
(overloaded constructors, number literals, sequences, implicit and dot
patterns) and decides where to split, as a front end's match compiler
does, splitting with `Cases`.

Strata also has Meadow's compile-time level, beside the run-time `Type n`:
`MetaType n`, `Code a`, `quote { t }` and the splice `$c`, with
`$(quote t)` reducing to `t`. Idyll has no compile-time level, so its
elaborator never makes these. Where front/ matches on every form of a
term, these get the plain arm: `Elaborated` writes them as an error, and
`Typer` knows no type for them and gives `MetaType` and `Code` no
representation (they are compile-time). `Link` looks inside them for what
a package uses.

Strata has a checker of whole Core terms of its own, `Strata.Check`,
separate from either language's elaborator: bidirectional and blind to
grades, made of the kernel's evaluator, unifier and `Cases`. `Recheck`
(the `recheck` command) runs it over what this compiler elaborates. Each
of a program's own declarations is checked where the elaborator left it,
with every solved metavariable substituted (`Core.zonked`):
- each top-level `let`, against its binder's type, in the context of the
  definitions before it (`Ctx.prefix`);
- each recursive definition, against its constant's type, in the context it
  was checked in (one inside another definition has that one's variables);
- the program's expression.

A recursive definition must perform nothing (`Check.definition`). A
top-level `let` and the expression run as the program starts, so they may
perform what the runtime handles, the prelude's `Eff`
(`Check.definitionAllowing`, given `Checked.world`).

The differential test `strata_accepts_what_front_elaborates` fails on any
declaration it rejects, and counts the forms it does not check yet. Why:
the elaborator and this checker share the kernel but not their rules, so
a declaration the elaborator lets through wrongly is one the other is
unlikely to accept for the same wrong reason.

Strata also has an ascription, `Runtime (Note.Has t) e`. Matching writes one
on a `case` whose alternatives are not all of one type (`Matching.caseAt`):
`case b of { True => 3; False => "no" }` is an `Of b`, which neither
alternative says and the lowering asks. So it does where matching tells what
another variable is (`Matching.tells`): `case r of { RI -> n; RS -> 0 }` is an
`Int`, and its first alternative an `a`. `Lower` runs one as the term it
ascribes.

A change to the kernel is made in Strata, and keeps these differential
tests passing (or comes with the change here that does), so that the Rust
compiler remains a check on it. front/'s manifest is part of what
`Driver.compilerSalt` hashes, so a new Strata revision is a new compiler
to the caches.

## Meadow lessons

Things that cost time, for whoever works on this next:

- `end`, `handle`, `record` and `def` are keywords: none can be a name.
- A function annotated with a return type that uses a `Ref` must say
  `! { Mut | e }`.
- A vector pattern can only be `[]`; match on `V.len` and `V.get` instead.
  Negative literals cannot be patterns.
- Record fields cannot name another module's types; use a data type with
  type parameters instead.
- Windows caps a command line at about 32,000 characters, so the
  differential test runs `front/` on a couple of hundred files at a time.
- `effect` cannot be a function's name either. A constructor can be named
  through a module alias (`H.Term.App`) only from meadow's 04f96f4 on (PR 10);
  front/ is built with meadow from the `idyll-dev` branch, which has it.
  Where two modules have a type
  of one name (`Hir`'s `Grade` and `Grade.mw`'s), give the one module
  accessor functions (`H.gradeSubject`).
