# IdyllBoot/: Idyll's compiler, in Idyll

The bootstrap: Idyll's compiler written again in Idyll, so that Idyll
builds itself. It is the same compiler as the Rust one (`compiler/`),
written a pass at a time, and each pass is held to the Rust compiler's on
the same programs before the next is begun. It takes over from front/,
the compiler that shipped as `idyll` before it, which was removed from
the repository; what front/ had and the Rust compiler has not is to
come here (*front/'s features, to port*, below).

## Where it is

| Pass | Module | Status |
| --- | --- | --- |
| Tokens | `Token.idl`, `Lex.idl`, `LexMachine.idl` (written by Scythe from `lex/Token.scythe`; it calls the `Scythe` package, `vendor/Scythe`) | done: agrees with `idyllic-lexer` on every program, by its tokens and their kinds, `codata` and `cocase` among them |
| Layout | `Layout.idl` | done: agrees with `idyllic-layout` on every program, an equation's `with` among them (docs/VIEWS.md) |
| Parsing | `Parse.idl`, `Items.idl`, `Cfg.idl`, `Syntax.idl`, `Literal.idl`, `Dump.idl`, `Depth.idl` | done: agrees with `idyllic-parser` on every program, the ones it refuses among them, and views, `with` and `@match_pattern` (docs/VIEWS.md); on 34 corners of codata, `cocase` and copatterns (docs/CODATA-PORT.md); on 15 programs nested deeper than it takes, each refused; and on 91 corners of `@cfg` and of attributes for a derive, each under 6 configurations |
| Renaming | `Rename.idl`, `Hir.idl` | done: agrees with `idyllic-rename` on every program, the 836 it refuses among them, and 112 corners, and the 34 of codata; the 91 of `@cfg` under each configuration; 35 of `includeStr`, beside the files and with none; and a package whose modules each read beside their own file |
| Dependency order | `Scc.idl` | done: agrees with `idyllic-scc` on every program, and 140 corners, and the 34 of codata |
| Types | `Grades.idl`, `Core.idl`, `Value.idl`, `State.idl`, `Eval.idl`, `Counting.idl`, `Unify.idl`, `Elab.idl`, `Datas.idl`, `Positivity.idl`, `Termination.idl`, `Around.idl`, `Handlers.idl`, `Natives.idl`, `Packages.idl`, `Check.idl` | done: agrees with `idyllic-typecheck` on every program, the 1249 it checks (each with Std as its dependency) and the 689 refused before it, and 214 corners (36 of them views and match patterns, 21 natural numbers in types, 42 the holes `soundness.rs`, `soundness_ends.rs` and `soundness_nested.rs` close), and the 34 of codata (docs/CODATA-PORT.md), and the 91 of `@cfg` under each configuration and the 35 of `includeStr`; none but those is left `(unsupported ..)`; on Std itself, its 79 modules checked as one package; on 99 corners of programs with Std as their dependency (10 of them the holes `soundness_ends.rs` and `std.rs` close, 35 those the audit's fixes close, 4 large natural numbers in types worked out in one step and read back by halves), and 6 with a package of match patterns; and, checked as modules of Std, on 29 corners of linear types, natives and compact regions and on each of Std's 79 modules, those that stand alone checked |
| Linking | `Packages.idl` (`Code`, `link`), `Link.idl`, `Check.idl` (`checkEntry`) | done: the Core a program is lowered from, checked as the program to run and linked with Std where it uses it, its holes solved and what it never uses left out, agrees with the Rust compiler's on every program |
| Cut | `Typer.idl`, `Lower.idl`, `Wrappers.idl`, `Pipes.idl`, `Nats.idl`, `Cut.idl`, `Certain.idl`, `Flow.idl`, `Copies.idl`, `CutRead.idl` | done for the corpus: agrees with `idyllic-cut`'s `lower` byte for byte on all 827 programs it lowers, on the 21 it refuses (in the same words), and on the 1091 it does not (an error, or nothing to run); none is left `(unsupported ..)`; and on the 36 corners of views, `with` and `@match_pattern` (`VIEW_CORNERS`), 10 lowered and 26 not, 2 of the natives only Std uses, a nested type indexed by a sum, 2 of Std's pipes, 3 of small functions of a trait at a known instance and 7 of natural numbers held as numbers (functions of each shape that need not count and of none, literals worked out, `case`s and successors, answers shown), shown, and 3 of loops in a `where`, a `let` and an instance method's `where` that `@terminating` vouches for (`LOWER_CORNERS`), and 3 run on Glade with numbers past 64 bits (`RUN_CORNERS`); and on the 34 corners of codata (`CODATA_CORNERS`), 17 lowered and 17 not; the checks of Cut after it (`check`, `certain`, where functions go, the back end's copies) agree with `idyllic-cut`'s on what all 1979 programs are lowered to, and the 34 of codata, and on 3782 programs of Cut read back (19 corners written by hand, 15 of `idyllic-cut`'s tests, the 319 of `cut-corpus/` and 3430 of them made wrong), where `certain` finds something in 2019 |
| Evaluation | `Machine.idl`, `World.idl` | done: the reference interpreter (`idyll-eval`), the machine that runs a macro's call and a derive written in Idyll, ported step for step, frames, order, erasure, steps counted and all, with the captured world of `idyllic-world` (`World.idl`); what every program does run on it, linked as `Linking` has it, in a million steps (what it printed, and printed as errors, its answer as the REPL shows it and the steps it took, or why it stopped, in the same words), agrees with `idyll_eval::evaluate_in` on every program, the 4 programs of `idyll-eval`'s `tests/codata.rs`, the 34 corners of codata, the corners of `LOWER_CORNERS` and 28 of its own (`EVAL_CORNERS`: handlers, the world, the natives, what stops a run, what is shown); and on those 25 with one step, 300, as many as each takes and one fewer, the run stopped for want of steps at the same step; the macro expander and the derives written in Idyll call it (*Macros*, *Derives*) |
| Macros | `Macros.idl` (and `Build.compileSource`, `Front.parsedLaid`, `Rename.renameSaying`) | done: the macro expander (`macros.rs`), calls, pattern macros, the tokens a call is given, its program checked, linked and run on `Machine.idl`, what it wrote laid out and put in place, rounds, budgets and every error in the compiler's words and places; what each of 49 builds expands to agrees with `idyllic::macros::expanded` (*Macros*), and packages that call macros are built and run |
| Derives | `Derives.idl` (and `Rename.findDerives`, `Items.idl`'s `ForDerive`, `Build.derivesThen`) | done: derives written in Idyll (`derive.rs`, docs/ELAB.md), found as the renamer finds them, the declaration reflected, `Std.Elab.runDerive` checked, linked and run on `Machine.idl`, what it wrote read as a file of its own and added to the module, every error in the compiler's words and places; what each of 51 builds' derives write and say agrees with the compiler's (*Derives*), and packages that use derives are built and run |
| The driver: packages | `Paths.idl`, `TomlText.idl`, `Semver.idl`, `Lockfile.idl`, `Manifests.idl`, `Workspaces.idl`, `Graph.idl`, `Driver.idl` | step 1 done: the package model (`Idyll.toml`, `Idyll.lock`, versions, workspaces, the package graph and its features) agrees with `idyll-driver`'s on 674 directories' manifests (the driver's tests' packages, 64 corners of the reader, 21 of them its mistakes told by line, manifests by other names, and the repository's), 15 cases of versions and requirements, 12 lockfiles, 678 cases of workspaces (found, loaded and selected from every directory, and `add_member` on every manifest) and 363 builds' package graphs and features, words of every message included; 5 builds that reach a git dependency are `(unsupported ..)` |
| The driver: builds | `Build.idl`, `Parts.idl`, `Front.idl`, `Run.idl`, `StdSources.idl` (and `Rename.renamePart`, `Packages.merge`, `Lower.loweredMarked`) | step 2 done: a build's packages compiled in order, Std once, a package of several parts a part at a time, linked from what they compiled to and lowered: on 371 builds (every package of the driver's tests' tree, the packages that call macros and use derives among them, every example and every benchmark) it agrees with the driver, the Cut byte for byte where there is one (some 110, the examples' multi-module packages among them) and where there is none what stopped the build, the first package that does not compile, or that there is nothing to run; 5 that reach a git dependency are `(unsupported ..)`; what 26 examples and benchmarks print, answer and exit with, run on Glade, agrees with `idyll run`, and so does what 4 programs of codata do (`CODATA_RUNS`), 9 that call macros and 15 that use derives; `IdyllBoot build` and `IdyllBoot run` hand the Cut to Silo and Glade |

"Every program" is the corpus (`compiler/idyllic/tests/corpus/`, every
`.idl` file of `lib/`, `examples/` and `bench/`, the
tutorial's sessions), IdyllBoot/'s own sources, and the corners of the lexical
grammar, of the parser, of the renamer, of dependency order and of the
checker that the corpus has few of: 1938 programs (IdyllBoot/'s sources grow
with it), 224 corners of lexing and parsing, 112 of renaming, those 112
with 28 more of dependency order, and 210 of checking; 34 of codata,
parsed, renamed, put in order, checked and lowered; 29 of checking as
Std, with Std's 79 modules; Std, as a package; 95 of checking with Std;
and 6 of checking with a package of match patterns. The corpus has no
views, `with` or `@match_pattern` yet (docs/VIEWS.md): the corners have
each pass's (`VIEW_CORNERS` the checker's).
The corpus has no `@cfg` and no `includeStr`: 91 corners of `@cfg` are
lexed, and parsed, renamed, put in order and checked under each of 6
configurations (`tests/boot.rs`'s `cfgs`); 6 of a Std whose `Prelude`
gives on names with `@cfg`s, read with the platform alone; 35 of `includeStr`, renamed, put in order
and checked beside a directory of files made for them (text with every
kind of character, a file below, an empty one, one that is not UTF-8, a
directory, and one outside it), with two configurations, with the directory written with a
`/` after it, and, those whose paths are absolute, with no directory; and
a package of two files, each reading beside its own, under two.
Every program is renamed and checked as the root of a package `Main` with
Std as its dependency, as the driver checks every program: what it has in
scope with no `use` is what Std's module `Prelude` gives on
(docs/BOOT_PRELUDE.md).
And 11 programs that Rust's checker checks in a fraction of a second by
sharing what it works out (`tests/boot.rs`'s `shared_programs`, see *What
is shared*), each checked alone within a minute, and then compared.

## How it is checked

`IdyllBoot <pass> FILES...` writes each file's dump after a line
`== <file>`. `compiler/idyllic/tests/boot.rs`
builds IdyllBoot/ with the Rust compiler as the driver builds a package
(`idyll build --release`: what `Idyll.toml` depends on, `vendor/`'s
packages, compiled first), as native code on Silo (which needs `silo` on
the `PATH`), runs it over every program,
and compares each dump with what the Rust pass makes of the same program,
written the same way, with the harness in `tests/support/differential.rs`.

```sh
cd compiler && cargo test --release --test boot   # the comparisons
cd IdyllBoot && idyll run -- tokens ../examples/Hello/src/Main.idl
cd IdyllBoot && idyll run -- kinds ../examples/Hello/src/Main.idl
cd IdyllBoot && idyll run -- parse ../examples/Hello/src/Main.idl
cd IdyllBoot && idyll run -- rename --with $PWD/Std.txt $PWD/../examples/Hello/src/Main.idl
cd IdyllBoot && idyll run -- scc --with $PWD/Std.txt $PWD/../examples/Hello/src/Main.idl
cd IdyllBoot && idyll run -- types --with $PWD/Std.txt $PWD/f.idl
cd IdyllBoot && idyll run -- types --std --with $PWD/Std.txt $PWD/f.idl
cd IdyllBoot && idyll run -- package --with $PWD/Std.txt $PWD/Std.txt
cd IdyllBoot && idyll run -- types --with $PWD/Std.txt --with $PWD/Util.txt $PWD/f.idl
cd IdyllBoot && idyll run -- parse --cfg 'os=windows;arch=x86_64;profile=debug;backend=glade;test=false;flags=fast' $PWD/f.idl
cd IdyllBoot && idyll run -- rename --dir $PWD --with $PWD/Std.txt $PWD/f.idl
cd IdyllBoot && idyll run -- link --with $PWD/Std.txt $PWD/f.idl
cd IdyllBoot && idyll run -- lower --with $PWD/Std.txt $PWD/f.idl
cd IdyllBoot && idyll run -- held --with $PWD/Std.txt $PWD/f.idl
cd IdyllBoot && idyll run -- evaluate --fuel 1000000 --with $PWD/Std.txt $PWD/f.idl
cd IdyllBoot && idyll run -- cutheld $PWD/f.cut
cd IdyllBoot && idyll run -- cutread $PWD/f.cut
cd IdyllBoot && idyll run -- manifest $PWD/case.txt      # case.txt names a directory
cd IdyllBoot && idyll run -- semver $PWD/versions.txt   # a version or requirement a line
cd IdyllBoot && idyll run -- lock $PWD/Idyll.lock
cd IdyllBoot && idyll run -- workspace $PWD/case.txt     # find|load|select PATH .., add-member FILE M
cd IdyllBoot && idyll run -- resolve $PWD/case.txt       # entry PATH, feature F, release, cfg F, ..
cd IdyllBoot && idyll run -- cut $PWD/case.txt           # the same case: the Cut of the build
cd IdyllBoot && idyll run -- runcase $PWD/case.txt       # the same, run on Glade
cd IdyllBoot && idyll run -- build --emit cut $PWD/../examples/Hello
cd IdyllBoot && idyll run -- run $PWD/../examples/Hello -- Ada Grace
```

A package is named by a manifest: its name on the first line, then each
module's path in it (`-` for the root, first) and its file, a line each
(`tests/support/differential.rs`'s `manifest` writes Std's). Every pass
from `rename` on takes the packages a program depends on with `--with`,
Std first: each is read in order, one called Std depending on nothing and
any other on those before it, and the program is the root of a package
`Main` that depends on them all, its uniques after theirs. `rename` and
`scc` only rename them, for what they give; the rest check them, once a
run, and keep what they compiled to in memory. `package` checks each
package a manifest names, Std with nothing under it and any other with
the packages `--with` names.

The options come after the pass, in any order. `--cfg KEY` is what `@cfg`
conditions are tested against, written as `Cfg::key()` writes it
(`os=..;arch=..;profile=..;backend=..;test=..;flags=a,b`); without it, IdyllBoot/
takes a fixed one (`Cfg.fixed`: Linux on x86_64, a debug build on Glade, not
a test, no flags), which is what the tests give the Rust compiler too
(`harness_cfg`), not the machine's, since IdyllBoot/ cannot ask the machine yet.
A package named `Std` is read with its platform alone
(`Cfg::platform`). `--dir DIR` is where the files are, which `includeStr`
reads beside; without it a path is taken as it is. A package's modules are
each read beside their file, as the manifest names it.

(`idyll run` runs it where it builds it, so `types` wants its paths whole.)

Each pass ports the Rust pass: the Rust compiler is the reference.

## The lexer

The Rust lexer is logos: at each place the longest match wins, and of two
as long, the one of higher priority. IdyllBoot's is the same machine,
written by [Scythe](https://github.com/idyll-org/scythe), an Idyll port of
logos, from the Rust lexer's own patterns:

- `lex/Token.scythe` declares the tokens: each pattern of
  `compiler/idyllic-lexer/src/token.rs` as it is written there, read over
  characters (`@utf8`), as logos reads it. Scythe takes the first declared
  of two matches as long where logos takes the one of higher priority, so
  the patterns are in priority order, and `@strict` makes the generator
  refuse the declaration if the two rules would differ anywhere. A Rust
  variant with several patterns is several here (`Lex.kindOf` maps them
  back).
- `src/LexMachine.idl` is the machine, written by Scythe's generator and
  checked in: `scripts/lexer.sh` writes it again, with the generator of
  the vendored Scythe (`vendor/Scythe`), and `scripts/lexer.sh --check`
  says whether it is what the declaration makes. They need `idyll`, which
  `cargo test` does not run, so the tests do not run them. Scythe is
  pinned at `175d53967d67ea020cf9efa570aaff4d6edad8a1` in
  `scripts/vendor.sh` (see *Lingua, vendored*), and `LexMachine.idl`'s
  header, which the script writes, names that pin: when it moves, run
  both scripts. The script also writes, under the header, the `@allow` of
  the lints whose style Scythe's output is not held to, so that `idyll
  lint --deny warnings` (which CI runs over IdyllBoot) passes.
- What the machine calls, and what `Lex.idl` reads of its tokens, is
  Scythe's runtime, `Scythe.Scan`: IdyllBoot depends on the `Scythe`
  package (`Idyll.toml`), `vendor/Scythe`. Scythe is MIT or Apache-2.0, at
  your option, as logos is: its notice and both licences are there
  (`vendor/Scythe/COPYRIGHT`, `LICENSE-MIT`, `LICENSE-APACHE`).
- `Lex.idl` runs the machine (`nextLexeme`) and does what it does not: an
  error where no pattern matches is as far as the machine read
  (`reachLexeme`), rounded up to a whole character, as logos makes it; and
  strings with holes, `"a ${x} b"`, which the Rust lexer reads by hand too,
  are read by hand as it has them, the text of each hole lexed again on its
  own.

A token is its kind and its span (`Tok`); what a literal holds is read
from the source when it is wanted. What went wrong is not said yet, only
gone past as the Rust lexer goes past it: an error token, and lexing goes
on. `IdyllBoot tokens` dumps the tokens laid out, and `IdyllBoot kinds`
each token's span and kind before the layout; the tests hold both to the
Rust lexer.

`codata` and `cocase` are keywords, as they are to the Rust lexer, and
`cocase` opens a layout block; a program that uses either as a name is
refused, as the Rust parser refuses it.

## The layout

`idyllic-layout` as it is: a marking stage (where blocks open, where lines
begin, at what columns) and a stack of open blocks that reads the marks,
the state threaded through as a record (`St`) rather than changed in place.

## The parser

`idyllic-parser` is chumsky's combinators, and what it accepts is what they
do, so `Parse.idl` writes them again with the same meaning: an alternative
that fails gives way to the next from where it started, however far it got;
a repetition stops at the first element that fails; and what chumsky's
`validate` reports (an integer past 64 bits, an array written with commas,
an attribute where it does not go) does not stop the parse, but makes it an
error at the end, unless it was found in an alternative given up. A parser
is a function of the tokens, where it starts and how many such errors there
are so far (`P a`), so giving an alternative up gives its errors up too.

The grammar is the Rust parser's, rule for rule and in its order: terms,
patterns and declarations in `Parse.idl`, a program's items in `Items.idl`,
records, traits, instances and `@derive` desugared there as the Rust parser
desugars them. Operator chains are grouped by fixity as they are read, the
fixities read off the file's tokens first (`declared`). The tree
(`Syntax.idl`) is written out as `tests/support/differential.rs`'s
`w::program` writes the
Rust one (`Dump.idl`).

A program nested deeper than the passes after the parser can recurse on
is refused, as the Rust parser refuses it (`depth.rs`): first on the
tokens, by an upper bound of how deep the parser would go (brackets, and
since the innermost one's last separator what nests without them:
`if`, `\`, `let`, `case`, an arrow, an operator that groups to the right);
then on the tree, where an operator chain, an application's arguments and
a sequence's elements each nest in the one before (`Depth.idl`). Neither
recurses on the program.

What the lexer or the layout reports makes the dump `(error)`, as the
Rust side's does, so both now count what is wrong: error tokens, a string's
hole never closed, a layout block nested no further right, a `}` that
closes nothing; and `Literal.idl` checks each literal's escapes as the Rust
lexer does. A float is printed from the double it reads as, read to the
last bit however many digits it has by Std's `Num.Float.fromDecimal` (as
Rust's `str::parse` reads it) and printed by the runtime's `floatShow`,
which prints a double as Rust does.

`@cfg(..)` (`Cfg.idl`, `idyllic-parser/src/cfg.rs`) is read where the Rust
parser reads it: before an item, among its other attributes, and before a
constructor (either form, among the attributes for a derive, in any
order), a record's field and an effect's operation (before `@many`), and
before a definition in a `where` or a `let` (with `@terminating` and
`@allow`, the only others one may have). A part's, and a local
definition's, is evaluated as it is parsed, so one that cannot be read is
an error even in a module left out, and a constructor left out takes its
other attributes with it; a local definition's equations after one left
out go with it, as an item's do. An item's is evaluated when the program is
built (`build`), after the whole parse: a definition's equations after one
left out go with it, `@linear` on an item left out is still the module's,
and a module left out is not built, so what is wrong with an item's
`@cfg` inside it is not found. Several on one item must all hold; a
condition that cannot be read is an error. The one difference from the
Rust parser: there, what is wrong with a `@cfg` is kept even when the
alternative it was read in is given up, and here it is given up with it,
as `validate`'s errors are. No program tells them apart (a part is read in
an item that, given up, leaves nothing else to read it); the corners pin
the nearest ones. Attributes Idyll does not read (`@token("+")`, #93's)
are read, before an item and a constructor, and are an error unless the
data type has a derive that is not built in, as the Rust parser has them;
but `@allow("rule", ..)`, `idyll lint`'s (docs/LINT.md), is read past on
any item, and refused if it names no rule or is given anything but strings.

## The renamer

`idyllic-rename`'s `rename_package`, as the tests call it: the program, a
package `Main` of one module and the modules written inside it (`module M
where`), with the packages it depends on, each a namespace of its own with `use`, aliases, `@pub
use` and visibility as `rename_package` has them. Its three passes over the
modules are the Rust ones: every module's names bound, then what their
`use`s bring (twice, the first time quietly), then what each says.

What every module has in scope with no `use`, under its own names and
what it `use`s, is the prelude: the `@pub` names of Std's module
`Prelude` (`Rename.preludeModule`, `preludeScope`), Std's own when the
package is Std, the dependency called Std's otherwise, nothing if there
is neither. When the package is Std, `Prelude`'s own `use`s are brought
in first, quietly, so that each module's passes see what it gives. A
module keeps the names it gave (`HModule.mprelude`), which the checker
reads `List`, `fromInt` and `Eff` from, and those it gave on with `@pub
use` (`moGivenOn`), which a dependent sees after what the package
defines itself, as `PackageNames` lists them. The tuple type and what
`deriving` and the comparison operators stand for (`Pair`, `#display`,
`#eq` as `==`) are looked up in the prelude alone.
Signatures are paired with their equations, a signature's free names bound
in front of it, records built, read, updated and matched as constructors and
`case`s, sequences taken apart; a name that two `use`s (or a `use` and the
module itself) give keeps every meaning, for the checker to choose by type,
as a field that several records have does (and an update of one, as
`HTerm.Update`, the update for each record).

The tree it makes is `Hir.idl`, `idyllic-hir`'s, with what the Rust one
keeps in tables by node beside it (a name's several meanings) kept on the
node instead, and nothing of where anything was written, which no pass here
has wanted yet. It is written out as the tests' `h::module` writes the Rust
one: the program's own data types, traits, effects, natives and bindings, a
line each, and the uniques numbered by where they first appear on both
sides, so that what is compared is which use is of which binder.

The renamer leaves a program's bindings, and each `let`'s, as one
recursive group, in the order written; splitting them into dependency order
is `idyllic-scc`'s, the next pass, and the dump shows them so.

## Dependency order

`idyllic-scc`'s `scc_module` (`Scc.idl`): each group the renamer left, the
program's and every `let`'s wherever it is (in a type, a pattern's dot, a
guard, a handler), split into its strongly connected components by
Tarjan's algorithm (Std's `Collections.Graph`) over each binding's free
uniques, its edges in order, so the components come out as the Rust ones
do, dependencies first; a binding alone is non-recursive unless it uses
itself, is defined by matching with a signature, or is a hint with one.
Superclass projections, then hints, and what they need are moved as far
forward as they go (`early_first`).
`sccModuleWith` is `scc_module_with`: the same, with dependencies the
checker found that nothing names (a definition and the hint a search in it
took before that hint was checked), each an edge as a name would be. Data
types are put after those their kinds mention, and, when one mentions a
definition (`Span = (Int, Int)`, `data T = T Span`), among the groups:
each after what it mentions, the order `interleave` takes. A name with
several meanings mentions each of them where groups are split, but only
the one it was renamed to in `interleave` (the Rust pass's `MEANINGS` are
cleared by then): Std's `Attr (List Lit)` does not wait for `Term`, though
`Lit` is one of `Term`'s constructors too.

What the prelude gives is another module's, ordered where it is defined;
of it, the order wants only the uniques of the literals' methods
(`fromInt`, `fromFloat`, `fromList`), which a hint's group needs before
it if it uses a literal (`early`), read from what the module was given
(`HModule.mprelude`).

The dump is the rename dump with what the pass decides: a `let`'s groups
`(nonrec ..)` and `(rec ..)` in their order, the program's bindings a line
per group in their order, and each data type with how many of the
program's groups come before it (`(after n)`); `h::ordered` writes the
Rust module so, and `rename`'s dump is as it was.

The renamer's tables are cells (`Ref`s) in a record (`Rn`), changed as the
Rust renamer changes its fields, so that each function is the Rust one's
(the maps in them are persistent). What is wrong is counted, not said: a program with anything wrong
is `(error)`, as on the Rust side.

`includeStr "path"`, where nothing of that name is in scope, is the
file's text, read while renaming (so renaming has `Fs` among its effects,
`Renames`), a string literal from then on: the path taken beside the
directory of the module's file (`moDir`, which a module written inside a
file has too), an absolute one as it is; either way it is to be a file,
of at most 16 MiB, of the repository the module's file is in (the
nearest directory above it with a `.git`), or outside one of its package
(the nearest with an `Idyll.toml` or `Idyll.pkg`, or the one holding the
`src` it is under), or failing both of that directory (`includeRoot`, the
Rust `include_root`). The Rust renamer resolves links and `..` with the
file system first; Std's `Fs` has nothing to resolve a link with, so
here `..` is resolved as written and a link is taken as it is. What it read is kept
(`membedded`: the path as read, and the text), for the driver to come,
which is to record it as the Rust one does, its path made canonical and its
text a digest, and rebuild what embedded a file that changed.

## The checker

`idyllic-typecheck`'s `check_module`, ported in slices: what a slice
cannot check yet makes the program `(unsupported <what>)`, which the tests
count apart, and every program it does check must come out as the Rust
checker's, errors and all. The dump (`tests/support/differential.rs`'s
`typed`, front/'s as it was) is each of the program's declarations with
its type, the type of its expression, and each error by its kind, a line
each, sorted; metavariables numbered by where they first appear
(`renumbered_by(d, '?')`).

The modules are the Rust checker's: Core and its printing (`Core.idl`,
`core.rs`), grades (`Grades.idl`), values (`Value.idl`), normalisation by
evaluation and unfolding (`Eval.idl`, `eval.rs` with `termination.rs`'s
`unfold`), unification with pattern unification and pruning
(`Unify.idl`), the elaborator with grades worked out from uses, generalised
signatures, closing a declaration, number literals, dependent matching
after Cockx & Abel, auto arguments and instances, and what is local and
recursive (`Elab.idl`: `elab.rs`, `closing.rs`, `literals.rs`,
`matching.rs`, `auto.rs`, `overloads.rs`, `sequences.rs`, and
`handlers.rs`'s `handle`), data types (`Datas.idl`), effects and their operations declared
(`Handlers.idl`, `handlers.rs`), strict positivity (`Positivity.idl`), the
size-change termination checker, with what is followed where a group is
not seen to end by itself (`Termination.idl`, `termination.rs` and
`follow.rs`; what evaluation keeps while a group is judged is `Eval.idl`'s,
`judging.rs`), what is around a recursion inside another (`Around.idl`,
`around.rs`), and the module (`Check.idl`).
The state is a record of `Ref`s (`State.idl`'s `Tc`), changed in place as
the Rust `Checker`'s fields are; a trial on a copy (`*self = saved`) is
`copyTc` and `restoreTc`.

Hints are declared by their signatures before any definition is checked
(`declareHintsAhead`, `declare_hints_ahead`), so that a search finds an
instance written after what wants it; a search that takes one before it
is checked is noted (`aheadUses`), and the program is then put in order
again with those as dependencies and checked again (`Main.checkOrdered`,
as `idyllic::pipeline::ordered_and_checked` does), so that what is
checked never relies on a hint not yet checked.

A data type is declared where its group of the program is
(`Check.declarations`), and a literal in one whose `fromInt` is not
declared yet, Std's `Nat` in `Vec`'s kind, is its constructors
(`Elab.literalThrough`, `literal_through`'s `nat_literal`).

What a value is that the Rust checker keeps by address (an atom of a grade
under a binder, a stuck `case` in a key) is written with a `\u{1}` here,
and makes the program unsupported if it is ever compared or printed.

**Natural numbers in types** (`nats.rs`) are `Eval.idl`'s section of that
name: a value of a type made like Std's `Nat` is `Value.Nat`, a number and
a sum of atoms (`Value.idl`'s `NatSum`), compared as such by `Unify.unifyNat`
and by matching's index unification (`Elab.natIndices`), told apart by the
shower (`Typer.apart`, `Eval.natsApart`), and read back as constructors
and calls of the addition found (`Eval.natCore`). What constants are to
natural numbers, and each type's addition, are kept in `State.Aside`
(`aNatRoles`, `aNatPlus`; `Tc` has as many cells as Glade builds a record
of), and a trial's copy puts them back, as the Rust one's clone does: the
first addition found names a sum of several atoms. Where they differ, which
none of the tests meets:

- The Rust number is a `u128` that saturates, this one an `Int`: a number
  or a count past `2^63 - 1` makes the program `(unsupported a natural
  number past Int)` rather than wrap. So does one that a function that
  need not count (below) would make past it, where the Rust one computes
  up to `2^128` and unfolds as written past that.
- Two atoms are told apart by a key; where the Rust key has an address (a
  stuck `case` in an atom), this one has `\u{1}`, and two atoms taken to be
  the same by such a key make the program `(unsupported a natural number's
  atom keyed by an address)`.
- The Rust checker makes a sum afresh where forcing an atom gives back
  another value, by its address (`nat_is_stale`); this one where it gives
  one of another head (`Eval.natIsStale`): a solved metavariable, a
  constructor or a definition that unfolds, a primitive or a `case` that
  computes. An atom whose own arguments had a metavariable solved since is
  kept, its key with it, by both.

A function that need not count (`counting.rs`, here `Counting.idl`: a
case tree that recurses down one natural number adding the same each
time, or down two at once, such as Std's `plus`, `times`, `toInt`,
`minus`, `compare` and `max`) is worked out in one step where it is given
numbers (`Eval.unfoldCounted`, `termination.rs`'s `unfold_counted`), what
shape each transparent definition is kept in `State.Aside` (`aCounted`), so
that `Eq (N.times 1000 1000000) 1000000000` checks at once. A number above
64 reads back by halves, `let h = .. in plus h h` (`Eval.halves`), which
quoting, pattern unification's renaming and a literal in a data type's
declaration all reach through `Eval.natCore`.

**What is shared.** A few places work out much more than Rust's checker
would, unless they keep what it keeps, and two of its fixes are the same
here. An argument is evaluated only where something looks at it, where it
is a type or the result's type depends on it (`Elab.applyTo`,
`elab.rs`'s `apply_to`): `hk x = h(k-1) x + h(k-1) (x + 1)` was
evaluated into a tree of `2^k` leaves at every definition of the chain.
An application keeps no empty row of effects, and says that it calls
something in `Usage.calls` (`lib.rs`'s `Usage`): a list literal of
thousands carried a row for each of its elements into each. A stuck
primitive forces its arguments up to the first that is no literal
(`Eval.reducePrim`), as Rust's does.

And the termination check (`Termination.ends`, and `Elab.judgeAcross`
for what is local) makes a recursive group's bodies normal, each
definition they call put in place, to find the calls in them, as Rust's
does within its `judging`, `sharing` and `consing`
(`termination.rs`, `eval.rs`): a recursion calling the chain above is a
graph of `k^2` parts there, a tree of `2^k` spelled out; and a count to a
billion inside one is not computed, nor a picture a pixel at a time. Here
that is `Termination.normalBodies` with a `Consing` (`State.Aside`): the
context's definitions numbered by level, a top-level function's closure
made of the numbered context below it (`Eval.numbered`, the functions
noted by `aTops` as they are defined), each value made of numbered parts
numbered by its shape (`Eval.canonical`), a numbered function applied to a
numbered argument worked out once (`appShared`), each numbered value
forced once (`forceShared`) and read back once at each level, its parts
noted `Note.Shared` in what it reads back to (`quoteShared`); and the walk
over the bodies (`Termination.term`, `hasMeta`, `closedAt`,
`mentionsMember`, `Elab.namedIn`) going into a noted part once for what
is known there, and not into one that names no member. A recursion that
ends is not unfolded on data of literals alone while that runs
(`Eval.mayUnfold`, `isData`), and where a bound, a step or a `case` of
the walk is such data, it is worked out then (`Termination.number`,
`chosen`). What is decided is the same: the bodies are the same terms,
only shared.

While a group is judged, evaluation keeps what a `let` binds, a function is
given and may throw away, a `case` takes apart, or a definition unfolded is
given though the equation chosen throws it away (`Eval.keptGiven`), beside
what comes of it, where running it may call the group (`Eval.keptFirst`,
`FIRST`); and a
recursion inside another definition is given what is around it there
(`Eval.caught`, `AROUND`). A group not seen to end so is followed, a node
for each definition or method and what it is given (`Termination.follow`).
An instance is judged unless it is `@terminating` (`Program.judged`), with
what its lambdas whose type says `! Div` do left out
(`Elab.withoutDivParts`). A reference to a recursion inside another
definition is applied to the variables around it (`Elab.declareInner`),
then to those its group goes by (`Around.knownBy`), and is given without
them to what runs, to the termination check and to what is shown
(`Eval.withoutAround`). And the effects an alternative, a handler's clause
or a `let` leaves are told by nothing bound in it (`Elab.leaveEffects`,
looked at again at the end, `State.LeftOut`); a value of a linear type is
not held where an operation may be resumed more than once
(`Elab.noteHeld`, `heldIn`), nor are the arguments given before one
that may (`State.Aside`'s `aGivenApp` and `aLastGiven`, the Rust
`given_before`). A row has one effect of each head: a row variable given
a row beside an effect (`{State s | e}`) is noted, and once the definition
is closed each such row, and what a handler handles beside its row
variables, is held to it (`State.RowWant`, `Elab.checkRowWants`), a row
variable known to have none of an effect only where the type that binds
it says so (`Binder`'s `bBeside`, `Elab.besideIn`).

A local `let`'s value is worked out only when something asks for it, as
Rust's is (`Env::push_delayed`): a type that mentions it, matching on it,
a closure made where it is applied. Its slot holds the right-hand side and
the environment it is in (`Value.Delayed`), and the checker keeps what it
is worked out to, by a number the slot was given (`State.Aside`'s
`aDelayed`, `Eval.delayedValue`, the Rust `Checker::delayed`), so that a
trial's copy that is thrown away (`restoreTc`) takes what it worked out
under its own solutions with it; the numbers are never given twice
(`aNextDelayed`, which `restoreTc` does not put back). Only an
environment holds one: `eval` works it out where a variable names it
(`Eval.slotValue`), and so does what reads a slot (`Eval.valueAt`), but
`Typer.matchedOn`, which asks only whether a slot is a variable bound,
and a `let`'s is not. `let y = h20 x in y`, a value of `2^20` stuck `+`s
nothing looks at, was spelled out where it was bound; a `case` or an `if`
on `h20 x`, which lowering binds by a `let` of its own, by the Typer. The
unboxing `let [x] = ..` (`Elab.unbox`), the Typer's `let`s
(`Typer.growLater`) and a `let` evaluated in a term (`Core.Let`, but
while instances are opened, `Eval.letSlot`) are the same; a top-level
definition's value is wanted at once, for `globals`.

Matching, which substitutes what it learns into every slot after the
first it learns of (`Elab.refineFrom`, `matching.rs`'s `refine`), does it
by reading each value back and evaluating it again, and Rust's keeps what
the value shares shared by address (`substitute`). A value the elaborator
made has no numbers (see *Writing it*), so read back it is the tree it
spells: `let a = h (h (.. t))` with `h x = x * x + x` is `3^k` parts. So a
local definition's slot is refined by its right-hand side again in the
refined context, the term its binder keeps (`Binder.bDef`,
`State.defineBy`), still to be worked out (`Eval.delayed`): the same value
if it is, made as it was the first time, sharing what it did. The other
slots, and every slot's type, are read back and evaluated as before, and
the rest of matching's substitutions (`resubst`) too.

**The prelude.** Until docs/BOOT_PRELUDE.md, the prelude was a file of
the compiler's, checked once as a program of its own and each program
checked from a copy of what it left. It is Std's now, and checked as
Std is (below): each program starts from a checker with the builtins and
the primitives (`Check.Base`), imports Std, and reads what the prelude
gives from its module (`HModule.mprelude`). A native is taken at its
word only in a package called Std, and what the prelude gives is named,
in Std, by `Prelude` (`Prelude.showInt`, as the Rust `symbols` name it),
as a lowering finds `showInt` by.

**The first slice** (`types1`): the core language (Core, values,
evaluation, quoting, unification, metavariables and pruning, universes),
grades and usage with parameters' grades worked out from their uses,
definitions with and without signatures, signatures generalised over what
they leave out, lambdas, Pi types, `let` and `let [x]`, boxes, holes and
goals, literals (numbers read at the type wanted, deferred while it is not
known, through `Integer`'s `fromInt` at a type variable), implicit and
auto arguments (the search, superclasses, instances checked for orphans
and overlaps, methods of known instances specialized), data types with
kinds, indices and constructor signatures, strict positivity, dependent
pattern matching with its errors (missing, unreachable, impossible
clauses, absurd cases), `if` and `case`, guards, termination by size
change with its measures on `Int`, local recursive groups judged when
their definition closes, unfolding in types, array literals.

**The second slice** (`types2`): effects and handlers. The prelude's
effects and their operations, and a program's own (`Handlers.idl`,
`handlers.rs`'s `declare_effects` and `declare_ops`: an effect a constant
of kind `Effect`, or `Effect []` with an `@many` operation; an operation
a constant whose type has the effect's parameters in front, implicit, and
the effect on its last arrow, or `OpSignature`), declared in
`check_module`'s order: effects, the data types that mention no
definition, the operations, then strict positivity of the data types and
the effects together (`effect_shapes`: what an operation takes is a
field, what it gives is mentioned not at all). `handle` (`Elab.handleOf`):
the effect its clauses' operations belong to, its parameters read off the
body's row (fresh if the body does not have it, `AmbiguousHandler` if
twice), the `return` clause or the body's type held to the result, each
clause's arguments at the operation's type with its own implicit ones
erased, the resumption of the result's type and the effects of resuming,
how often a clause resumes worked out from its use of `k` and held to at
most once unless `@many` (`ResumesTooOften`), and what resuming does made
the body's other effects and the clauses' (`ResumedEffects`), with the
handler's errors as the Rust one has them. At the top (`lib.rs`'s
`world`, `unhandled`, `check_main`): the prelude's `Eff` is what the
runtime handles, a row variable at the top is closed empty, a definition
or the expression with effects beyond it is `UnhandledEffects`, and
`main` must be `() -> () ! e` with `e` in `Eff` (`MainType`). A recursive
definition whose signature has effects but no arrow is the error it is
(`EffectOutsideArrow`), and a handle in a metavariable's solution or a
data type's field is read back as the Rust checker does.

**The third slice** (`types3`): what the corpus had left, in three parts.

*Sized numbers and floats* (`literals.rs`'s `read_number` and
`same_number`): an integer read at `Int8` .. `UInt64` is held as its bits
(`Lit.Word`, the builtin and the bits, all 64 of a `UInt64` in an `Int`),
wrapped, and `NumberTooLarge` if they do not stand for it; a float read at
`Float32` is the text of the `Float32` nearest it (`Lit.Float32`), made by the
runtime's `floatToFloat32` and `float32Show`, which round and print as Rust
does. A number pattern is compared with what it is read as, and split on by
its type's own equality native (`int8Eq`, `floatEq`), as the Rust matcher
has it. Numbers print in types as the Rust checker prints them, `Q -1` for
an `Int8`'s 255.

*Sequences* (`sequences.rs`, in `Elab.idl`):
`#[a, b]` built as the type expected, with its `@seq` constructors (the
result of `cons` made that type first), or through its `Sequence`
instance, `fromList` with the instance found at once by the type's head
(`autoArgumentByHead`, a search on a copy given back if it fails); a
`List` where nothing says; `NotASequence` where neither will do. As a
pattern, taken apart by the constructors of what it is matched against, a
`List ?a` if that is not known yet.

*Names with several meanings, and modules in a file* (`overloads.rs`): a
term headed by a name two `use`s give is elaborated once for each meaning,
as a trial on a copy of the checker (`fits`), against the type wanted if
there is one (a question the trial put off and can answer by its end, and
answers no, is a mismatch too, and so is one with only one answer whatever
is found out later, `P Int` given where a `Q ?a` is wanted: `differ`); one
meaning that fits is elaborated for real, none is `NoMeaning`, several put the term off behind a placeholder till the
definition is done, when `settleDeferred` tries it again, round after round
with the searches and the literals, and reports what is left
`AmbiguousName`. The placeholder uses nothing and does nothing, which the
term need not: so a top-level definition (and the program's expression) a
term was put off in is checked again from a copy of the checker taken
before it, every name meaning what was chosen for it, and that check is the
one kept (`checkedAgain`, counting the terms given a meaning in
`Aside.aSettled`). A constructor in a pattern is the one of the type matched
against. The Rust checker keeps what it chose by node, and IdyllBoot/'s HIR has
no nodes: the renamer numbers each use of a name with several meanings
(a field several records have among them) instead, put in front of them,
negative (`Hir.HTerm`), and the checker
keeps its choices by that number (`Tc.overloads`). A module written inside
a file is checked as the Rust checker checks it, as one module, and the
dump writes a name of a module other than the root under that module's
(`Shapes.area`, `Shapes.Shape.Circle`): the renamer keeps which module each
top-level name is of (`HModule.mqualifiers`), as the Rust one does.

**The fourth slice** (`types4`): linear types (`linear.rs`, the section
at the end of `Elab.idl`), and the natives, so that what only Std can
declare can be checked. A type is linear if it is `MArray`'s, or a data
type with a field of a linear type, or applied to one (an `Array` of
`MArray`s); worked out once for each data type (`Linears.lDatas`). A
variable of one is used at most once whatever its grade says
(`LinearUsage`, from `leaveKey`, the grade's own question then not
asked); a function type's binder of one that says no grade is `[1]` in any
module; a value of one is never boxed (`LinearBox`); an implicit type
parameter of something that may hold a value of it more than once (`(x :
[] a)`, not `Pair`) is never given one (`LinearInstance`, noted where the
argument is given and asked when the definition closes, with the uses
whose types were not known yet then, `Linears.lUndecided`); matching a
value of one gives its fields of other types as often as wanted; and a
definition of one at the top is used at most once by the program, its
uses counted back from the expression's or `main`'s through each
definition's own (`LinearTopLevel` where there is neither). A parameter
that makes types (`(f : [0] () -> Type) -> (x : [] f ()) -> ..`), or a type
parameter held only as what one is given (`(x : [] f a)`), is checked with
the rest of the function's type (`LinearWant`'s `lwWithin`): each domain
it may share is to be no linear type with the argument in place
(`sharedInstance`), and what it answers a `Compact` of what a region may
hold (`compactedInstance`). A constructor's field that holds a type of the
constructor's own that its result does not show (`hiddenIn`: `MkEx : {a :
Type} -> a -> (a -> Array Int) -> Ex`) is `[]`, not `[1]`, where it says no
grade (`Datas.idl`'s `sharedFields`); written with a grade that keeps it to
a use, it makes the data type linear (`fieldLinear`). A `let`'s binder of a linear type is held to its uses in the body and
in the later bindings of the same `let`, each charged once per use of it,
as `leaveGroups` charges it (`linearLets`). The state is
one more cell of `Tc`, a record of its own (`State.Linears`), and a trial
in a search rolls back what it left undecided.

None of it can be seen in a program of the corpus: only Std may declare a
native, so outside Std nothing is linear, and every program of the
corpus checks as before. So `IdyllBoot types --std` checks a program as a
module of Std, as `typed_std` checks it with the Rust renamer told the
package is Std: its natives are declared as `natives.rs` declares them,
each looked up among the natives every back end implements (`Natives.idl`,
written out from `Native::all()`), held to its run-time arguments, proofs
and effect (`NativeSignature`), or `UnknownNative`. `tests/boot.rs` checks 18 corners of linear types
so, each after `MArray`'s natives and functions, one of natives, and each
of Std's 79 modules alone: the 17 that use no other module of Std, `MArray`
(a `@linear` module) among them, check as the Rust checker checks them.

*Compact regions* (`compact.rs`, the section after linear types in
`Elab.idl`): an implicit type parameter of a function type whose result,
through its arrows and effects, is or holds a `Compact` of something
mentioning it (`compacts`: `compact`, `compactAdd`'s second, `Std.Compact.make`,
and whatever else answers a `Compact` of what it is given) is to be given a
type a region may hold. That is noted where the argument is given, beside the
linear-type want (`LinearWant`'s `lwWant`, `Compactable`; a parameter may be
given both), and asked when the definition closes: a function, `Ref`,
`MArray`, `Task`, `Channel` or `TVar`, reached through boxes, native types'
arguments and data types' explicit fields that are there at run time (their
arguments in place of the binders their constructors' results apply bare; a
data type already being looked into gives only its arguments), is
`Uncompactable`. A `Compact` itself, and a variable, are fine: a variable is
checked where it is known, at the call of the function it is a parameter
of. `tests/boot.rs` checks 10 corners of it as a module of Std, each after
the natives as `Std.Compact` declares them, and 34 more among the programs
with Std as their dependency.

**The fifth slice** (`types5`): packages, and Std.

*Renaming a package* (`Rename.renamePackage`, `rename_package`): several
modules, each with its path in the package, renamed as one, and the
packages it depends on reached by their names, through what each gives
(`Hir.PackageNames`, the Rust one: its modules, each one's names and how
visible, its types' constructors, its effects' operations, its records'
fields, its traits' defaults, superclasses and methods), of which only what
they make `@pub` is seen. The package names its own things from a unique
of its own on (after its dependencies'), and says what it gives the
packages that depend on it in turn. `renameModule` is the package `Main`
of one module.

*Checking a package* (`Packages.idl`, `packages.rs`): what checking one
makes is a `Package`, its interface, what its dependents are checked
against: the types of its constants closed (a top-level definition, a
variable of its context, made the constant it is to everyone else,
`closeAt`), with what its metavariables were solved with put in their
places (`zonked`); the right-hand side of each transparent definition as
it was written; how each recursive one that terminates unfolds; what is
known of its constructors, data types, effects, operations, sequences and
natives; its hints, with the names a type shows them by, its traits and
its instances' fields. A dependent imports it first (`importPackages`,
`Checker::import`): each constant declared, a transparent one's value
among the checker's *globals* (`State.globals`, the Rust `globals`), by
which a dependency's closed terms name the definitions they mention, the
prelude's too (`Eval`: a `Core.Opaque` with a global is its value, and is
forced to it). Its code, for linking, is not kept yet (`lets`, `rec_defs`,
`body`); nor `kin` (a package's earlier parts, as `idyllic::parts` checks
one) or `homes` (where what an error names lives), which no test here can
see.

*`@export`* (`exports.rs`): the parser keeps what C may call and the name
it calls it by, the renamer each one's unique, and the checker holds each
to a function C can call (`ExportType`: arguments and answer each a
number, `Bool`, `Char` or `()`, nothing implicit, no effects beyond the
runtime's); what they use is used, as the program's expression's or
`main`'s is, for linear definitions at the top.

*The harness*: Std is checked as one package called Std, its modules in
the driver's order (the root, then each after those it uses: a module's
instances are there for the searches of those that use it), by both
checkers (`std_checked`; IdyllBoot/: `IdyllBoot package`), and the two dumps
compared; each program is renamed as `Main` with Std as its dependency
and checked against Std compiled (`typed`; IdyllBoot/: `types --with`, which
checks Std once, first, and keeps what it compiled to in memory). A search rolled back
(`Elab.rollBack`) now gives up the terms it put off, as the Rust one
truncates `deferred`.

*Speed*: a whole package is a context of thousands of slots, and what was
linear in them each time a metavariable was made (its slots' types, the
bound ones), a match's substitution built, or a context refined, is now
kept as it grows (`Ctx.bound`, `Ctx.idEnv`, `State.Types`) or done from
the first slot that changes. And `Std.Collections.Map` is a search tree
that nothing balances, so keys added in order (metavariables, levels,
uniques) made it a list: IdyllBoot/ uses `OrdMap`, the same functions on an AVL
tree. Std checks in IdyllBoot/ in about half a minute (in Rust, in twelve
seconds), and the corpus with it in a minute and a quarter.

What is next: the checker is done, and the lowering to Cut (below); then
the driver.

## Linking

What a program is lowered from (`idyllic::pipeline`'s `finish`): the
program checked as the one to run (`Check.checkEntry`, `check_module`'s
`entry`: a module with a `main` and no expression runs `main ()`, and an
expression whose type is neither a primitive's nor a natural number's,
and has an instance of the prelude's `Debug`, is made `debug` of itself,
`ckAnswerDebug`, `Elab.debugged`, so that its answer is shown as a user
writes it; so is the expression of a package a build checks, entry or
not, `HModule`'s `mshown`, the Rust `hir::Module::shown`, but not what a
derive's or a macro's run checks, whose value is read), its
elaborated Core kept as the Rust checker keeps it (`Packages.Checked`, the
Rust `TypeCheckResult`: the program's top-level definitions as `let`s
round its expression, the recursive ones apart, the
uniques of the `let`s, which are pure, every name's symbol), what each
placeholder stood for written over and each method of a known instance
specialized in the recursive definitions too (`Elab.resolveRecDefs`,
`specializeRecDefs`), and linked with the packages it is to be
(`Link.linked`, `to_link`: Std where it uses it, or the answer is shown
with its `showInt`, or there is another package; any other always), each
package's `let`s in order (`Packages.link`: each package's code, `Packages.Code`, put in the
slots after those before it, its variables renumbered and its constants
for others' definitions made the variables they are). Then, as the
lowering starts: `showInt` kept where the answer is shown, the holes
solved away, and what nothing uses left out (`Link.prune`, `prune.rs`).
`IdyllBoot link` writes that Core out whole, every note and name in it,
as `tests/support/differential.rs`'s `linked_core` does
(`boot_links_as_this_compiler_does`). A local definition's copy is named
after the program's own uniques, as the Rust checker names it.

## Evaluation

The reference interpreter (`idyll-eval`) is what runs Idyll at compile
time: a macro's call and a derive written in Idyll are evaluated by it,
on the Core the checker made, linked (*Linking*). `Machine.idl` is it
again, a CEK machine over the same Core: the same values, the same frames
on the same continuation, a step at a time in a loop that takes no deeper
stack with the run, so a program's steps are `idyll_eval`'s steps, one
for one. `evaluateWatched` takes a checked program, how many steps it may
take and a world, and every 65536 steps asks the caller's watch whether
to go on (the compiler's watch is of memory); `evaluateIn` asks nothing.
Steps are counted as Rust counts them: out of fuel when as many were
taken as it was given, before the next, and an answer with the step that
gave it counted. Types, grades and erased arguments are `Erased`; a match
its type decides takes its one alternative; a constructor, an operation
and a native gather their arguments, their type parameters not looked at;
a recursive definition is evaluated in the environment it was defined in
(`atLevel`); an operation looks for its handler down the continuation,
the frames above it its resumption, and goes to the world if there is
none. What Rust tells apart by an `Rc`'s address (a compact region counts
what it holds once) the port tells apart by a number each value is given
where Rust makes a new one. The natives are those of `idyll-eval`
(`idyllic-builtins`' numbers, words, floats, bits, hashes and strings;
arrays, cells, compact regions, bytes, characters), with the same words
when one stops a run. `World.idl` is `idyllic-world`'s captured world:
what is printed kept, standard input given, random numbers from the same
seed, the log written as errors, `exit`, `fail` and `abort` stopping the
run; the file system, the environment, the clock and processes are the
machine's own.

`IdyllBoot evaluate` writes what a program, checked and linked as
`IdyllBoot link` has it, does run with a million steps (`--fuel N`, or a
first line `-- fuel N`, for others): what it printed, and printed as
errors, then its answer as the REPL shows it (`-` for one with nothing to
show; as it is, where it is what its type's `Debug` instance wrote; a
list as its literal, `#[1, 2]`, only if it is of a type of lists, whose
constructors are `Nil` and `::`, `ciList`, so that a `Vec`'s `Nil` is
`Nil`) and how many steps it took, or why it stopped; as
`tests/support/differential.rs`'s `evaluated` does
(`boot_evaluates_as_idyll_eval`, `boot_runs_out_of_fuel_as_idyll_eval`).
Not ported, as nothing here can see it: Rust's tables of which
characters `{:?}` escapes are the ASCII ones and a short list of the
rest; `marrayNew`'s limit on memory is a fixed count of elements.

## Macros

`Macros.idl` is the macro expander (`macros.rs`, docs/MACROS.md), ported
whole: after layout and before parsing, a package's calls are found
(`callsIn`, a declaration's place or an expression's), its pattern macros
taken out (`takePatterns`, the `@cfg` refused on one), each call's tokens
written as the Idyll that builds their `List TokenTree` (`reflect`, a
laid-out block as `Laid`, each token with its place), and a program of the
module's `use`s and `Std.Macro.expanding ..` checked against the
package's dependencies, linked and run on `Machine.idl` with 200,000,000
steps and the watch; what it answers is written out as text (`rendered`),
a file of its own, lexed, laid out and put in the call's place, each token
the macro passed through given back the place it came from. Calls that
wait on a binding not yet defined go round again until nothing more is;
`fresh` names are numbered on from call to call; expansions nest 64 deep;
a package may make 1,000 calls and be given and write 200,000 tokens; every
error, warning and help is said in the compiler's words, at the
compiler's places (one address space, each file a byte after the last,
the files macros wrote after the package's modules).

A token here keeps what it says beside where it is (`MTok`), as the Rust
lexer's does, since one a macro passed through says what it was made to
say at the place it came from. IdyllBoot/'s parser reads text, not
tokens, and its syntax has no places, so a module macros wrote into is
parsed from a text of its own (`readable`): each token what it says, a
space between two the compiler does not have touching, the laid-out ones
of no width (`Front.parsedLaid`). Its fixities and its derives are read
from that too; its parts, as the compiler's, from what was written. A
name the parser makes up from where something is written (`_ = e`'s
`#_@N`, a lambda's pattern, a section, an instance with no name of its
own) says where the compiler has the token, after where the module's
file starts, as the Rust parser's `in_file` does, and not where that text
has it (`Parse.Env`'s `place`, from `Build.madePlace`); a derive's
answer is read from its own file, as the compiler reads it, so its names
need nothing more.

`boot_expands_macros_as_this_compiler_does` (`IdyllBoot expand`) holds it
to `idyllic::macros::expanded` over a build of each package of the
driver's tests' tree's `macros/` (`driver::expand_cases`): the files the
macros wrote, where each starts and what it says; what the expansion said,
with its labels and their places and its help; and each module's tokens,
expanded, each where the compiler puts it. The packages are
`tests/macros.rs`'s programs and corners of their own: a macro that runs
out of steps, one that nests too deep, one that writes more than a
package may, one that writes what is not Idyll, one that fails at a token
or with none, one that is not a macro, one that is no package's, `same!` over strings, numbers, blocks and
declarations, every literal, and pattern macros declared, called before
they are, twice, wrongly and under `@cfg`, and one whose macros write and
pass through what the parser names by where it is (`places`). Nine of
them are also built and run (`cut`, `runcase`).

What differs, and why:

- The watch decides as the compiler's does (every 65536 steps, the
  resident set of `/proc/self/statm`, stopped at 2048 MiB more than at the
  start, in the same words), but of IdyllBoot/'s own process, which takes
  more memory a step than Rust's: a run that takes too much is stopped
  at another step. No case is held to it.
- Of a macro's program that does not check, the compiler says
  `name! could not be run: ` and its checker's message; IdyllBoot/'s
  checker counts errors and keeps no words, so the test compares that
  diagnostic up to `could not be run`. Whether the macro's name was not
  in scope, which sets a call aside, is read from the renamer's first
  error, which it now keeps (`Rename.renameSaying`, `name not in scope: x`).
- Letters, digits and white space are Unicode's in Rust (`is_alphabetic`
  and the like); here ASCII's, Latin's, Greek's, Cyrillic's, CJK's and
  Hangul's, which is every name a test writes.
- `IDYLL_MACRO_CALLS` and `IDYLL_MACRO_TOKENS` are not read (boot/ reads
  no environment).

## Derives

`Derives.idl` runs the derives written in Idyll (`derive.rs`,
docs/ELAB.md), between parsing and renaming, as the compiler does, on the
package read whole or in parts (`Build.derivesThen`). The parser keeps,
for a data type or record that names a derive that is not the compiler's
own (`Items.forDerive`), what a derive is given beside the declaration
(`ForDerive`): the derives named and where, the attributes the compiler
does not read, the type's and each constructor's (`SAttr`, from their
`@`), where its name and each constructor's is written, and how to find
where a term of it is (`fdSpanOf`). A module's places are bytes of the
text parsed, said as the compiler's once it is parsed (`Derives.placed`,
`Build.placedModule`): its file's start added, or, for a module macros
wrote into, the place the token there came from.

`Rename.findDerives` is `find_derives`: the package's modules, outlined
(their `use`s, their derives and the data types that use one), renamed,
and what each `@derive(..)` means kept by the module it is in and where:
the function it runs, or that none is in scope (with the modules that give
one, shortest first), that it is private, that two are, or that it is the
package's own. For that the renamer now binds derives (`#derive@Name`, a
unique with bit 62 set, of none of the package's numbers), exports them as
visible as their functions, gives them on in `pnDerives`, and brings them
with `use M.Name`, a listed `use M (Name)`, a glob or a whole module, of
the two a name and a derive what may be seen, as `rename_use` does.

Each derive of each data type, in order, then each module written inside
(those a derive wrote among them): the declaration written as the Idyll
that builds its `Std.Elab.Data` (`reflectData`, a term `Std.Elab.Term`
has no constructor for given as its text, `Raw`); `Std.Elab.runDerive
Derive'.run (..) n` checked as the package `P'derive` against its direct
dependencies and `Derive'`, a package of nothing that gives `run`, the
derive's function (`Macros.checkedProgram`, which the macros use too);
run on `Machine.idl` with 2,000,000,000 steps and the macros' watch; its
answer read (`readResult`), its source a file of its own, `<derived Name
for T>`, a byte after the last, parsed with the package's fixities read
whole and its `@cfg`s, names made from where something is written in it
put after `T:i:` (`Front.parsedWithin`), and added to the module, its
instances taken to end. Every error and warning is the compiler's, in its
words, at its places: no derive in scope (and which `use` would bring
one), private, two, the package's own, a declaration it cannot be given,
one that could not run, did not finish, gave up (at the constructor or the
type it named), answered what is not an answer, or wrote what is not Idyll
or an expression. What a derive says is wrong is the package's error, as
far as it got, as a macro's is.

`boot_derives_as_this_compiler_does` (`IdyllBoot derive`) holds it to
the compiler (`idyllic::derive::recording`, around the driver's check of
each package, `idyll::pipeline::derivations`) over a build of each package
of the driver's tests' tree's `derives/` (`driver::derive_cases`): each
file the derives wrote, where it starts and what it says, then what they
said, with its labels and their places and its help. The packages are
`tests/derives.rs`'s programs and its package that gives derives on, and
corners: a derive that runs out of steps, gives up at the type or
anywhere, writes what is not Idyll, an expression, or a module with a
derive of its own, an attribute or a constructor's that a derive cannot
be given, a term given as its text, a record, a derive in a module macros
wrote, one in a package of two modules, one used with no dependency
that has it, and one that writes what the parser names by where it is
(`placed`). Those but the one that runs out of steps are also built
(`cut`), and 15 of them run (`runcase`).

What differs, and why:

- Of a derive's program that does not check, the compiler says
  `@derive(N) could not run f: ` and its checker's message, with the
  message's first label as help; IdyllBoot/'s checker keeps no words, so
  the test compares that diagnostic up to `could not run f`.
- The Rust parser keeps a term's span; IdyllBoot/'s syntax has none, so
  the text of a term given as `Raw` is found again: the shortest run of the
  declaration's tokens (the leftmost, of those) that reads as that term,
  inside any parentheses, as the Rust parser's span is.
- What a derive wrote that the lexer or the layout complains of is not
  read here (`Front.parsedWithin` refuses it); the compiler parses it
  still, and adds what it read. Either way the package does not compile.
- The watch is the macros' (*Macros*), of IdyllBoot/'s own process.

## Cut

`IdyllBoot lower` lowers that program to Cut and writes its text as
`idyllic-cut`'s `print.rs` does (`Cut.idl`), compared with what
`idyllic_cut::lower::lower` makes of the same program, unmarked
(`boot_lowers_as_this_compiler_does`, `harness::lowered`).

`Typer.idl` is `typer.rs`, whole: the type of a term worked out again
from the notes the elaborator left and the checker's tables, and how a
value of it is represented (`TRep`), what a head is given and gives back
(`walk`), the scope inside an alternative with what matching says of the
variables (`altScope`, `indices`), what a term performs, what an answer
looks like written out (`shown`). A `let`'s value is worked out when a
type first asks for it, as Rust's is (`Ctx::grow_later`): kept by the
checker (`Eval.delayed`), where the Rust Typer's slot keeps it itself.

`Lower.idl` is `lower.rs` with `lower/show.rs` and `lower/natives.rs`,
function for function, in the order of their names (every fresh name is
numbered as the Rust one numbers it): definitions as `def`s and `val`s,
terms in continuation-passing style, descriptors for type parameters,
closures and closures generic in a type, local recursive definitions
lifted, the rounds that learn what a part made a `def` of its own wants,
`def`s made of what is under a constructor that holds a type, functions
given two values at once, partial applications, constructors, `case`,
handlers and the resumptions of operations with types of their own, values
put in and taken out of `any`, the natives that are the runtime's
primitives, the answer shown (data, tuples, lists as their literals,
`#[1, 2]`, natural numbers as numbers, strings escaped, arrays, each
known by its type written out with a metavariable in it as `_`,
`Typer.shownKey`), or handed on as it is where the checker made it what
its type's `Debug` instance writes (`ckAnswerDebug`), and the table. Sized integer and `Float32` literals are an `Int` or a `Float`
converted: a `Float32`'s the shortest text of the `f32`, widened to the
`f64` it is (`float32ToFloat`) and printed as one. `Wrappers.idl` is
`lower/wrappers.rs`: once the program is pruned, a call that gives a small
function of a trait an instance whose record computes nothing, `toUInt8 k`
at `Int`, is made the call it makes, each method read off the record what
the instance gives, where that computes what it is given once, in order,
before it calls anything, and comes to no more than 24 applications (how
many arguments a native takes before it does anything is the lowering's to
say, `nativeTakes`); and the program is pruned again. Then `Pipes.idl` is
`lower/pipes.rs`: Std's `x |> f` and `f <| x` given all they take are made
the call `f x` (`x` bound first where both do something), and the program
is pruned again, before it is lowered.

*Types that compute*, the second slice: a descriptor worked out when the
program runs, of a type the typer could not settle. A type `Of b` stuck on
a variable (`Rep::Stuck`) is described by what the family's definition
makes of `b` (`describe`, `described`): a `case` on it lowered as the
program's own are, each alternative giving a descriptor, or a call of the
family's own `def`, `Of.#rep` (`family`), and a function that only types
use, called while a type is worked out, is a `def` of its own too
(`onlyInTypes`, `.#told`). What a family given as an argument, `f :
Type -> Type`, makes of some types (`Rep::Of`) is its descriptor, or the
one of those it makes what it is given as, chosen as the program runs
(`which`, `chosen`, `madeOf`). A record with fields that are types (a
trait's dictionary with associated types) is passed with a descriptor for
each (`Param.Dict`, `recordFields`), and a field's is read off the record
where nothing passed it (`readOff`); a value of what a family makes comes
after its descriptor (`Param.Keyed`, `bindKey`), captured by a local function
as well as given to one; a record computed for a function that is told
the types in it is bound first (`boundFirst`). A function given where one
of `any` is wanted, or the other way, is made one that takes and gives
what is wanted (`converted`, a `def` that does it, and `.#of` before it
where how what it is given is held is worked out), and a function told it
gives one is applied where it is (`walk.applied`).

The natives the runtime has no primitive for (`lower/natives.rs`) are
`def`s of the program's own, made the first time each is used:
`arrayToList`, `arrayFromList`, the mutable arrays on the runtime's
mutable ones, `stringByteAt`, `threadSpawn` told how the thread's answer
is held, and the tuples `Std.Ffi` and `Std.Process` hand the runtime.

A natural number is held as the number it counts (`Nats.idl`,
`lower/nats.rs`): once a program is lowered, no type made like Std's `Nat`
has a `data` declaration, its zero is the `val` `#nat.zero`, `toBig(0)`,
put first, a successor is `add(n, 1)` computed before the statement it is
in, and a `case` on one asks whether it is `0`; the fresh names go on from
the lowering's, in the Rust order. A recursive definition of
`Counting.idl`'s shapes (`Nats.recognised`, worked out once, before the
rounds) becomes one that takes one step and calls its body as written,
`.#counted`, once. A literal up to 1024 at such a type that checking works
out to a number is `toBig(k)` (`Typer.countedLiteral`), and such an answer
is shown by `display` (`natShow`).

What the Rust lowering refuses, IdyllBoot/ refuses in the same words, `(not
lowered)` and each, with the `def` it is in (`notLowered`, `refuse`,
`untold`, `holds`). A program it lowers is held to its representations
before it is given out (`Certain.idl`, `check.rs`'s `certain`): no
program of the corpus fails that, and none should.

*The checks of Cut*, the third slice: the rest of `idyllic-cut` that runs
after the lowering. `Certain.idl` is `check.rs` whole, `certain` and
`check` both (`lookedAt`, as Rust's `looked_at` with its flag): `check`
asks as well what a call gives back, from what each `def` gives its
continuation (`givesOf`, `results`), that a descriptor is given for every
representation variable, and that a pointer or a string is not given as
`any` as it is where it may be a word in a copy (`seenAsAny`). `Flow.idl`
is `flow.rs`: which objects and resumptions may reach each `apply`,
through variables, calls, continuations, fields, arrays and what an
operation is performed with, worked out to the least it can be
(`settle`), and what each is given and gives held to what they take and
give. Rust's tables of places and things are cells of maps here, keyed by
text, and a set is the same whatever order it is filled in. `Copies.idl`
is `copies.rs`: each `def` followed for each set of descriptors it is
called with and what it is given there, looking for a word given to
`any`. And `CutRead.idl` is `parse.rs`, Cut's text read back, so that Cut
written by hand can be checked as the lowering's is; a program's
positions and names are read and left out, as IdyllBoot/'s Cut has none, and
what is not Cut is `(not read)`, without `parse.rs`'s message (it writes
tokens as Rust's `Debug` does).

`IdyllBoot held` writes what each check finds of what a program is
lowered to (`tests/support/differential.rs`'s `findings`: `check`,
`each_place`, `certain` and `copies`, each after its name and how many),
compared over the corpus with what `idyllic-cut` finds
(`boot_holds_cut_as_this_compiler_does`): of the corpus, `check` finds the
calls that never happen (`support/held.rs`'s `NEVER`), and `certain`
nothing. `IdyllBoot cutheld` does the same of Cut's text
(`boot_holds_cut_written_out_as_this_compiler_does`): over corners written
by hand to be wrong in each way the checks say (`CUT_CORNERS`),
`idyllic-cut`'s own tests' Cut, every program of `cut-corpus/`, and each
of those made wrong by writing one representation in it as another
(`mutations`), which is where `certain` is shown to find what it should.

Nothing of the corpus is left `(unsupported ..)`: IdyllBoot/ agrees with the
Rust lowering, byte for byte, on all 827 programs it lowers and the 21 it
refuses. The natives only Std's `Ffi` and `Process` use, which no program
of the corpus calls, are held to it in 2 corners (`LOWER_CORNERS`). What
is left beyond it is what the corpus has none of: a program built to be
debugged (its positions and names), and what C may call.

## The driver

`idyll-driver` is the `idyll` that ships: it reads packages, resolves what
they depend on, compiles them in order and runs them. Its first part, the
package model, is ported (`Driver.idl` writes each piece out for the tests):

- `Manifests.idl` is `package.rs`'s manifest: the driver's own small reader
  of `Idyll.toml` (a line at a time, comments off, a value whose brackets
  or `"""` are open joined with the lines after it), `[package]`, `[dependencies]` (a bare path, `path`, `git`
  with `branch`, `tag`, `rev` or `version`, `features`,
  `default-features`, `workspace = true`), `[features]`, `[profile.*]`
  (`backend`, `native`, `profile`, `cfg`), `[build]` (`jobs`,
  `parallel-parts`, as `jobs.rs` reads them; `jobs = 0`, the machine's
  cores, is `(unsupported ..)`), `[workspace]` and its `package` and
  `dependencies`, with its warnings and problems, word for word, each
  with the line it is on: a line that is neither a `[section]` nor a `key
  = value`, a bracket left open or closing nothing, a value that is not
  one quoted string, a dependency with no source, two references or a
  version that is none, are problems; a section or key nothing reads is a
  warning, with what was meant where one is near (`Manifests.closest`, the
  letters added, left out, changed or swapped); `Manifest::load` (the file found by its name or misspelt, what a
  member takes from its workspace filled in, a package's version held to
  a release) and `find`. Dependency keys are identifiers, a dependency's
  table holds only the fields one has, with its texts quoted, and quoted
  strings are read as `toml_text.rs` reads them (`TomlText.idl`: `\"`,
  `\\`, `\u` and `\U` escapes, any other backslash kept, a single-quoted
  string literal).
- `Semver.idl` is `semver.rs`: versions, kept as their digits so that every
  `u64` compares and prints as Rust's, pre-releases, requirements (`1.2`
  and `1` short for `1.2.0` and `1.0.0`, but not `0`), `best`.
- `Lockfile.idl` is `lock.rs`: `Idyll.lock` read (a version not this one's
  read as nothing, values unescaped), entries inserted and kept, written
  sorted with every value quoted and escaped.
- `Workspaces.idl` is `workspace.rs`: a root manifest's problems, said
  though it is no package of the build, members by pattern and by path
  dependency, `exclude`, `default-members`, `find` from anywhere inside,
  what `-p`, `--workspace` and `--exclude` select, the profiles a member's
  own go unread for, and `add_member`'s edit of the text.
- `Graph.idl` is `package.rs`'s `PackageGraph` and `Builder` (dependencies
  first, one package however often reached, cycles, `Std` the standard
  library's name alone, a package's directory PascalCase inside a git
  repository, below its top), module discovery (`src/` or the directory,
  the root `Main`, `Lib` or `Mod`, every name PascalCase), `lock::dir_for`,
  `profile.rs`'s `Resolved`, and `pipeline.rs`'s `discover_with` and
  `configure` (which features are on, and the flags each package is built
  with).
- `Paths.idl` is what they ask of Rust's `str` and `Path`: `trim` as
  Unicode has white space, `lines`, a path's components, parent, stem and
  extension, `join`, and paths compared and sorted component by component.
  A path is made canonical by taking out `.` and `..`, where it exists:
  symbolic links are not followed, which the tests' directories have none
  of.

What is left out: fetching a git dependency (`git.rs`), so a build that
reaches one is `(unsupported git dependency ..)`; and so choosing a release
of one for a `version` (`Resolver::release_for`), though the semver it
rests on is here, and what is checked of a git checkout (its tree against
the lockfile's, its path dependencies inside it). Nor is a manifest's file
refused for being no regular file or too large (`package::read_text`), and
`--locked` writes no lockfile here to refuse. A package's directory is held
to PascalCase as Rust holds it, but for what Rust leaves alone because it
was fetched (under the cache of git dependencies, or a checkout of one):
nothing is fetched here, and a path into the cache is held to it.

`tests/boot.rs` holds each to the driver (`support/driver.rs` writes the
Rust side, and the packages: those of the driver's own tests, and corners
of manifests, modules, manifests by other names, dependencies, workspaces,
features and package directories in a repository), with every
`Idyll.toml` of the repository:
`boot_reads_manifests_as_the_driver_does`,
`boot_reads_versions_as_the_driver_does`,
`boot_reads_lockfiles_as_the_driver_does`,
`boot_finds_workspaces_as_the_driver_does`,
`boot_resolves_packages_as_the_driver_does`. Messages are compared word
for word, those of the file system's errors among them.

Its second part, builds (`Build.idl`): what `pipeline.rs`'s
`compile_graph` does with the graph, what `idyllic::pipeline`'s `front`
and `parted` make of each package, and `linked_keeping`, which puts the
program together.

- Std is the compiler's own, read in with `includeStr` (`StdSources.idl`,
  `stdlib.rs`'s `MODULES` in its order), its `Prelude` among its modules.
  Std is compiled first, once a run, with the platform alone, as a
  package that depends on nothing; in it every module imports `Prelude`
  (`Parts.idl`), so the prelude and the modules it gives on from are a
  part.
- Each package of the graph, dependencies first, is compiled against Std
  and the packages it depends on, directly or not, compiled (each by the
  name it calls it, `gpDepNames`), as a program whose `main` is run, with
  the `@cfg` flags `configure` gave it. Its uniques start where the
  driver's do: the package at place k of the order at (k+1) *
  `PACKAGE_SLOT` (1 << 32, `incremental::slot`), whatever the packages
  before it came to. The first that does not compile stops the build.
  (The driver compiles packages at once, on threads; IdyllBoot/ one after
  another, which names them the same.)
- A package's operators are grouped by what its modules and the packages
  it depends on declare (`fixities`), two that disagree an
  error; what it declares itself goes with it (`pkFixities`).
- A package whose modules import each other in more than one strongly
  connected component is compiled a part at a time (`Parts.idl`,
  `parts.rs`: the import graph read from the text, Tarjan's components,
  the root's part last), each part renamed with the names of the parts it
  imports as modules of its own (`Rename.renamePart`, `rename_part`) and
  checked against them, its uniques on the next boundary of 4096 after the
  part before (with `[build] parallel-parts`, each part in a window of
  `PART_WINDOW`, 1 << 20, of its own, as the driver's parts checked at
  once are, back to one after another if a part outgrows it; checked here
  one after another all the same, and `IDYLL_PARALLEL_PARTS` not read); then made one package (`Packages.merge`): each part's code
  moved to the slots after those before it, its metavariables solved
  away. Std is compiled so too, as the driver compiles it.
- The program (`Build.linkedProgram`): a program of nothing checked with
  Std, the root's compiled package made its own, and linked with Std and
  the root's dependencies in order (`Packages.link`, which now imports
  the root's constants and tables, as the Rust `link` does, since the
  checker of a program of nothing has not seen them), and lowered: plain
  for Silo, marked for Glade (`Lower.loweredMarked`, `lower_marked`: the
  answer after `answerMark`, and an `exit` handled so as to write
  `exitMark` first).
- `IdyllBoot build [--release] [--emit cut,exe] [DIR]` writes the Cut
  and, for a build Silo makes, the executable (`silo build`, as
  `native.rs` runs it); `IdyllBoot run [--release] [DIR] [-- ARGS]` runs
  it, on Glade (`glade run`, what it printed, its answer and its exit told
  apart as `runtime::watched` and `Output::display` tell them) or as
  Silo's executable. What IdyllBoot/ makes goes in `target/<profile>/boot/`,
  beside what `idyll` makes, never over it.

What is left out, as `(unsupported ..)`: a git dependency (as before);
`@export`, what C may call (in a program a macro or a derive runs too); a
package called `Std` (the repository's own, built as the root). And the
incremental cache (a package is compiled afresh every build), the Cut
cache, `update`, a build to be debugged, `--target`, a workspace's
members built at once, `idyll test`, sampling and training.

`tests/boot.rs` holds it to the driver: `boot_builds_as_the_driver_does`
(`IdyllBoot cut`, each case a build as `resolve` reads one: the Cut, or
`(stopped) ..`, `(error) NAME` for the first package that does not
compile, `(nothing to run)`, `(not lowered) ..`), over a build of every
package of the driver's tests' tree, every example and every benchmark
(copied, as a build writes `target/` beside a package); and
`boot_runs_as_the_driver_does` (`IdyllBoot runcase`: what the program
printed, its answer and its status, run on Glade with no arguments), over
the examples and benchmarks.

What is next (step 3): `@export` and C exports, a build to be debugged
(its Cut's positions and names), then `idyll dap`; and the incremental
cache, git dependencies and `update`.

## Lingua, vendored

`vendor/` holds [Lingua](https://github.com/idyll-org/lingua), Idyll's
framework for language tooling (`syntax!`, `lang!`, `pass!`,
`database!`, `lsp!`, ...), and the eight packages it depends on: each a
package of its own, its git dependencies made path dependencies on the
package beside it, its source and its licence and notice files as its
repository has them at the commit `scripts/vendor.sh` pins
(`scripts/vendor.sh --check` says whether the tree is what the pins
make). `vendor/README.md` says, for each, where it is from, the commit,
its licence and what was left out.

They are there for IdyllBoot to be written with Lingua's macros.
IdyllBoot depends on `Lingua` and `Scythe` from here (path dependencies
in `Idyll.toml`), and so on all nine: the lexer machine calls Scythe's
runtime (`Scythe.Scan`), and no module calls a Lingua macro yet.
`tests/boot.rs` builds IdyllBoot as the driver does (`idyll build
--release`), its dependencies compiled first, and CI's
`scripts/boot-tests.sh build` the same way, through the tests' own
`boot_is_built_as_the_driver_builds_it`; with the Rust compiler alone
(`idyllic IdyllBoot`, which reads `src/` and no `[dependencies]`) it no
longer builds. `tests/boot.rs`'s
`boot_builds_with_lingua_as_the_driver_does` builds a program that calls
`syntax!` (`compiler/idyllic/tests/lingua/TinySyntax/`, kept as text)
with them, by IdyllBoot's driver and by the Rust one, and holds what its
macros expand to, its Cut and what it prints run on Glade to the
driver's. The tests' passes over every file leave `vendor/` out: its
packages are not IdyllBoot's modules.

## front/'s features, to port

front/, the earlier compiler, was the `idyll` that shipped, and
had these, which the Rust compiler has not. They were removed with it, and
come here once the passes they stand on are (most need the checker). front/
itself is in `port/front/`, unbuilt, the source they are ported from;
`port/README.md` says what each of its modules becomes here and what it
waits on:

- **The language server**, `idyll lsp` (`Server.mw`, `Session.mw`, ~2400
  lines): diagnostics checked in the file's package, hover with doc
  comments, definitions across files, references and rename, completion,
  outline, semantic colouring, formatting, inlay hints, a code lens per
  `@test`, and an `idyll/ir` request. The VS Code extension
  (`editors/vscode`) starts one wherever an `idyll` serves it, and
  highlights until then.
- **The agent server**, `idyll agent` (`Agent.mw`, `Harness.mw`): the
  Model Context Protocol, with `check`, `goals`, `typeAt`, `search`,
  `prove`, `tactic` and `fill`.
- **Tactic mode** in the REPL (`Tactic.mw`, `Items.mw`, `Spelled.mw`):
  `:tactic ?g`, `:by` with intro, exact, refine, apply, cases, induction,
  rewrite, search and undo, `:qed`, `:abandon`.
- **The course**, `:learn` (`Course.mw`, `Trust.mw`, `Paint.mw`, ~1600
  lines): twenty lessons on dependent types, with `:hint`, `:check`,
  `:answer`, `:solution`, `:edit`, and a check that refuses proofs resting
  on goals, natives or `@terminating`.
- **The REPL's smaller ones** (`Prompt.mw`): `:prove ?goal` with the goal's
  context, `:declarations`, `:theme`, the session checked as one program,
  and entries run on the CEK machine (`Cek.mw`) where no runtime is.
- **Commands**: `check`, `replay` (the tour and the course as a self-test),
  and the runtime found through its installer as well as `PATH`. (`new`
  and `idyll-fmt` were taken into the Rust driver when front/ went.)

## The bootstrap

The order, each step checked before the next:

1. **The front end**, pass by pass against the Rust compiler: tokens and
   layout (done), the parser (done), the renamer (done), dependency order
   (done), the checker (done, packages and Std among it), the lowering to
   Cut (done for the corpus).
2. **The driver**: packages of modules, dependencies, Std, `build` and
   `run`, as the Rust driver has them.
3. **Self-hosting.** The Rust compiler builds IdyllBoot/ (stage 1); stage 1
   builds IdyllBoot/ again (stage 2); stage 2's Cut of IdyllBoot/ is stage 1's,
   byte for byte. From then on each release is built by the one before,
   with the Rust compiler as stage 0 until a release built without it has
   passed everything once.

After that, and not before: both runtimes, Glade and Silo, in Idyll's
low-level fragment (`docs/LOW.md`), matching the Rust runtimes exactly,
behind the C interface they have now.

## Writing it

IdyllBoot/ is ordinary Idyll, and what writing a compiler in it turns up goes to
the language's roadmap. So far:

- A `let` binding's next line goes on with it only if it is indented past
  the binding's name, as Haskell has it; a `case` under `let _ =` must be
  indented past the `_`.
- Every loop over an index is `! Div` (or `@terminating`): the checker sees
  a count up to a bound end only when the bound is tested in the same
  definition, and a lexer's bound is "the byte there is not one of these".
- A native build of IdyllBoot/ takes two minutes; it then parses all 1900
  programs in eight seconds, and renames them in fifteen.
- A `case` inside a `let` binding needs parentheses or braces: the `in`
  closes only the innermost block, which is the `case`'s.
- Two records with a `toks` field are told apart by the type of what the
  field is read off, which has to be known by the end of the definition
  (by where it is written, for an update): `lx.toks` with `lx : Lexed`.
- A lambda passed before the argument that fixes its parameter's type is
  checked first, without it: `mapP (\p -> ..) parser` fails where
  `via parser (\p -> ..)` works.
- A constructor's field cannot be a tuple type written bare: `C (A, B)`.
- A tuple was taken apart only by a `case` until lambdas and `let` took
  patterns, `\(a, b) -> ..`, `let (a, b) = e in ..`; IdyllBoot/ still has
  `\(s : (Bool, Maybe a)) -> case s of ..` in places. A negative number
  was `0 - 1` until `-1` was one.
- `++.` cannot be an operator's name.
- `record` cannot be a name, and there is no `not`: `if b then False else
  True`, or a function of one's own.
- A pass that wants part of what an earlier one made, which that one does
  not hand on, may get it by running the earlier one again on other input
  (the prelude renamed as a program, when it was the compiler's), so as
  not to touch a module
  another hand is changing; the two are then held together by name.
- A graph algorithm (a topological sort) reads well as cells of
  `Map Int ..` in a record, the Rust one's vectors indexed by place, and
  `Map Int Bool` serves as a set of uniques. Tarjan's strongly connected
  components are Std's (`Std.Collections.Graph`'s `stronglyConnected`,
  in `Parts.idl`, `Scc.idl` and `Positivity.idl`), in the order Tarjan's
  algorithm finds them, each the first met first; `Parts.idl` and
  `Scc.idl` reverse each, to the order it is popped.
- State that is changed all over, as a renamer's tables are, reads best as
  a record of `Ref`s and `effect Renames = {Mut, Div}`: each function is
  then the Rust one's, line for line. A function that is only `! Div` is
  taken where one `! {Mut, Div}` is wanted.
- A module cannot share its name with a type it declares (`Grade` in
  `Grade.idl`): `use Grade (Grade)` and `G.x` then mean the type. The
  grades are `Grades.idl`.
- `inf` is a keyword (the grade `∞`), and so is `data`: neither can name a
  variable.
- A `let` cannot take a tuple apart, `let (a, b) = e in ..`: write `case e
  of` with the rest of the block under its one alternative.
- A `case` inside explicit braces needs braces of its own, or the `}` that
  closes the outer ones closes nothing.
- A string has no `\u{..}` escape: `Std.Char.toString (Std.Char.fromCode 1)`.
- A derived `PartialEq` is not seen by the modules that `use` the type:
  give it a function of its own (`Grades.eq`).
- A function that takes a function of `{Mut, Div}` takes a lambda that is
  only `Div`, but not the other way round: a walk over a tree that
  callbacks write cells in (`Core.transform`) is `{Mut, Div}` throughout.
- A trial on a copy of a checker whose state is cells is a copy of every
  cell and a putting back of every one (`State.copyTc`, `restoreTc`), but
  for the flag that says the program is beyond the checker, which a trial
  must not lose.
- A native build of IdyllBoot/ with the checker takes six to eight minutes;
  checking all 1917 programs then takes about one.
- `effect` is a keyword: it cannot name a variable (`eff`).
- Two records with a field of one name (`Tc.effects`, `Usage.effects`)
  make every `u.effects` ambiguous, in the modules that see both: name
  the new one apart (`effectInfos`).
- A record of cells grows only so far: Glade runs out of registers
  building one of more than about sixty (`Tc`), so what is new goes in a
  cell of a record of its own (`Tc.overloads`, `Tc.linears`, `Tc.aside`, which holds
  `aheads` too, and what the termination check's consing keeps; `Tc` has 59).
- `Std.Collections.Map` is a binary search tree that nothing balances:
  keys added in order, as a counter gives them, make it a list, and each
  lookup walks it. A checker's tables are keyed so; IdyllBoot/ has its own,
  balanced (`OrdMap`). Std's wants balancing.
- What is linear in the size of a context, done each time a metavariable
  is made, is quadratic in a package of thousands of definitions: keep
  it as the context grows.
- A table of a few hundred entries (the natives) reads well as a few
  strings of names, each between spaces, with what they have in common:
  `S.contains (" " ++ name ++ " ")` finds one.
  The table in `Natives.idl` is generated from `Native::all()` and held
  to it by `compiler/idyllic/tests/natives_table.rs` (no `silo` needed):
  a native added or changed in Rust is written out again by
  `IDYLL_BLESS=1 cargo test --release -p idyllic --test natives_table`,
  from `compiler/`.
- `then`, `with` and `of` are keywords: none can name a variable (`thenS`,
  `by`, `ofv`).
- Two definitions of one name in a module (`applyArgs` twice in
  `Lower.idl`) made the Rust compiler run past 8 GB checking the module,
  rather than say so: when a build of IdyllBoot/ eats memory, look for one.
- A lowering's continuations are closures, `(p : Producer) -> Statement !
  Checks`, as the Rust lowering's `Then`s are: each moves into the
  statement it makes, and the fresh names come out in the Rust order.
- Idyll has no addresses: no `ptrEq`, and a `Ref` cannot be compared. So
  what Rust's checker keeps by an `Rc`'s address, what it evaluated, forced
  or read back already, has to be told apart some other way here, and a
  structural key (the value printed) costs what it saves. What is to be
  shared is given a number where it is made (`Value.Shared`): within the
  termination check's `consing`, the context's definitions by their
  levels, each value made of numbered parts by its shape, a key of their
  numbers (Rust's `canonical`, by numbers where it has addresses), and each
  function or value with a `case` waiting in it a number of its own; the
  memos are `OrdMap`s by number (`State.Consing`), and a term read back
  carries the numbers where it shares (`Core.Note.Shared`), for what walks it.
  The wrapper is made nowhere else, and `force` takes it off, so nothing
  outside sees it. What was made before, without numbers, is a tree to
  anything that goes over it, however much its parts are shared in memory.
- The Rust `Core`'s `==` ignores names (`C.same`), and a port that
  compares them as well (`Typer.exactly`) tells apart what Rust takes for
  one: two types read back with different names for one variable were two
  `Rep::Stuck`s, and what was told of one was not of the other. Where Rust
  compares by address, names and all is the nearer.
- All of IdyllBoot/ runs on Glade too, `idyll run -- cut case.txt`: checked,
  lowered and started in about a minute, where a native build takes ten
  or more. Std is compiled in IdyllBoot/ on Glade in about a minute and a half,
  so a few builds are tried so in minutes.
- A module named as a type of another module it uses (`Front`, a module,
  and a record `Front`) is asking for trouble: the record is `Prep`.
- A pass that needs few of IdyllBoot/'s modules (the checks of Cut need
  `Cut.idl`, `OrdMap.idl` and what `Value.idl` stands on) is tried in
  seconds as a package of copies of those alone, with a `Main` of its own
  run on Glade (`idyllic DIR -- FILES`), and `effect Checks = {Mut, Div}`
  for `State`'s: a native build of all of IdyllBoot/ takes ten minutes.
