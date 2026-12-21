# boot/: Idyll's compiler, in Idyll

The bootstrap: Idyll's compiler written again in Idyll, so that Idyll
builds itself. It is the same compiler as the Rust one (`compiler/`),
written a pass at a time, and each pass is held to the Rust compiler's on
the same programs before the next is begun, as MeadowBoot was to Meadow's.
It takes over from front/, the compiler written in Meadow, which was
removed with Meadow; what front/ had and the Rust compiler has not is to
come here (*front/'s features, to port*, below).

## Where it is

| Pass | Module | Status |
| --- | --- | --- |
| Tokens | `Token.idl`, `Lex.idl` | done: agrees with `idyllic-lexer` on every program |
| Layout | `Layout.idl` | done: agrees with `idyllic-layout` on every program |
| Parsing | `Parse.idl`, `Items.idl`, `Syntax.idl`, `Literal.idl`, `Dump.idl` | done: agrees with `idyllic-parser` on every program, the ones it refuses among them; two floats left (below) |
| Renaming | `Rename.idl`, `Hir.idl` | done: agrees with `idyllic-rename` on every program, the 805 it refuses among them, and 71 corners; one float left (below) |
| Dependency order | `Scc.idl` | done: agrees with `idyllic-scc` on every program, and 93 corners |
| Types | | next |
| Cut | | |
| The driver: packages, builds | | |

"Every program" is the corpus (`compiler/idyllic/tests/corpus/`, the
prelude, every `.idl` file of `lib/`, `examples/` and `bench/`, the
tutorial's sessions), boot/'s own sources, and the corners of the lexical
grammar, of the parser, of the renamer and of dependency order that the
corpus has few of: 1900 programs, 78 corners of lexing and parsing, 71 of
renaming, and those 71 with 22 more of dependency order.

## How it is checked

`IdyllBoot <pass> FILES...` writes each file's dump after a line
`== <file>`. `compiler/idyllic/tests/boot.rs`
builds boot/ with the Rust compiler, as native code on Silo (`idyllic boot
-o ..`, which needs `meadow` on the `PATH`), runs it over every program,
and compares each dump with what the Rust pass makes of the same program,
written the same way, with the harness in `tests/support/differential.rs`.

```sh
cd compiler && cargo test --release --test boot   # the comparisons
cd boot && idyll run -- tokens ../examples/hello/src/Main.idl
cd boot && idyll run -- parse ../examples/hello/src/Main.idl
cd boot && idyll run -- rename --prelude ../compiler/idyllic/src/prelude.idl ../examples/hello/src/Main.idl
cd boot && idyll run -- scc --prelude ../compiler/idyllic/src/prelude.idl ../examples/hello/src/Main.idl
```

Each pass ports the Rust pass: the Rust compiler is the reference.

## The lexer

The Rust lexer is logos: at each place the longest match wins, and of two
as long, the one of higher priority. `Lex.idl` writes that machine out by
hand, a rule a byte at a time, each taking what its pattern would take
(`Lex.idl`'s header lists them). Strings with holes, `"a ${x} b"`, are
read by hand in the Rust lexer too, and ported as it has them: the text of
each hole lexed again on its own.

A token is its kind and its span (`Tok`); what a literal holds is read
from the source when it is wanted. What went wrong is not said yet, only
gone past as the Rust lexer goes past it: an error token, and lexing goes
on.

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

What the lexer or the layout reports makes the dump `(error)`, as the
Rust side's does, so both now count what is wrong: error tokens, a string's
hole never closed, a layout block nested no further right, a `}` that
closes nothing; and `Literal.idl` checks each literal's escapes as the Rust
lexer does. A float is printed from the double it reads as, made exactly
where its digits fit below 2^53 and its power of ten in 10^22; two of the
corpus's floats do not (30 and 17 digits), and their programs are counted
`(unsupported)` until there is arithmetic on larger numbers.

## The renamer

`idyllic-rename`'s `rename_module`, as the tests call it: the prelude
renamed first, into scopes of its own under the program's, then the
program, a package of one module and the modules written inside it
(`module M where`), each a namespace of its own with `use`, aliases, `@pub
use` and visibility as `rename_package` has them. Its three passes over the
modules are the Rust ones: every module's names bound, then what their
`use`s bring (twice, the first time quietly), then what each says.
Signatures are paired with their equations, a signature's free names bound
in front of it, records built, read, updated and matched as constructors and
`case`s, sequences taken apart; a name that two `use`s (or a `use` and the
module itself) give keeps every meaning, for the checker to choose by type.

The tree it makes is `Hir.idl`, `idyllic-hir`'s, with what the Rust one
keeps in tables by node beside it (a name's several meanings) kept on the
node instead, and nothing of where anything was written, which no pass here
has wanted yet. It is written out as the tests' `h::module` writes the Rust
one: the program's own data types, traits, effects, natives and bindings, a
line each, and the uniques numbered by where they first appear on both
sides, so that what is compared is which use is of which binder.

`rename_module` leaves a program's bindings, and each `let`'s, as one
recursive group, in the order written; splitting them into dependency order
is `idyllic-scc`'s, the next pass, and the dump shows them so.

## Dependency order

`idyllic-scc`'s `scc_module` (`Scc.idl`): each group the renamer left, the
program's and every `let`'s wherever it is (in a type, a pattern's dot, a
guard, a handler), split into its strongly connected components by
Tarjan's algorithm over each binding's free uniques, its edges in order, so
the components come out as the Rust ones do, dependencies first; a binding
alone is non-recursive unless it uses itself, is defined by matching with a
signature, or is a hint with one. Superclass projections, then hints, and
what they need are moved as far forward as they go (`early_first`). Data
types are put after those their kinds mention, and, when one mentions a
definition (`Span = (Int, Int)`, `data T = T Span`), among the groups:
each after what it mentions, the order `interleave` takes.

The Rust pass orders the whole module, the prelude's group with the
program's; boot/'s renamer gives the program's part alone. All the
program's order wants of the prelude's is where its groups are, for a data
type that mentions one of its definitions (`So (intNe 1 2)`): that is
worked out once, from the prelude renamed as a program of its own after an
empty one (`preludeOrder`), its definitions found again by name in the
scope the prelude left. The prelude's data types mention none of its
definitions and none of each other in a cycle, so they all come first, and
its groups in a row, as the order shows them standing in for them.

The dump is the rename dump with what the pass decides: a `let`'s groups
`(nonrec ..)` and `(rec ..)` in their order, the program's bindings a line
per group in their order, and each data type with how many of the
program's groups come before it (`(after n)`); `h::ordered` writes the
Rust module so, and `rename`'s dump is as it was.

The renamer's tables are cells (`Ref`s) in a record (`Rn`), changed as the
Rust renamer changes its fields, so that each function is the Rust one's;
the prelude is renamed once, and each program starts from a copy of the
cells it leaves (the maps in them are persistent, so a copy is a cell
each). What is wrong is counted, not said: a program with anything wrong
is `(error)`, as on the Rust side. The one program with a float the parser
cannot yet print (above) that renames is counted `(unsupported)`.

## front/'s features, to port

front/, the compiler written in Meadow, was the `idyll` that shipped, and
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
   (done), the checker, the lowering to Cut.
2. **The driver**: packages of modules, dependencies, Std, `build` and
   `run`, as the Rust driver has them.
3. **Self-hosting.** The Rust compiler builds boot/ (stage 1); stage 1
   builds boot/ again (stage 2); stage 2's Cut of boot/ is stage 1's,
   byte for byte. From then on each release is built by the one before,
   with the Rust compiler as stage 0 until a release built without it has
   passed everything once.

After that, and not before: Meadow's compiler in Idyll (Meadow's
`docs/MEADOW-IN-IDYLL.md`, ported from MeadowBoot), and both runtimes,
Glade and Silo, in Idyll's low-level fragment (`docs/LOW.md`), matching
the Rust runtimes exactly, behind the C interface they have now.

## Writing it

boot/ is ordinary Idyll, and what writing a compiler in it turns up goes to
the language's roadmap. So far:

- A `let` binding's next line goes on with it only if it is indented past
  the binding's name, as Haskell has it; a `case` under `let _ =` must be
  indented past the `_`.
- Every loop over an index is `! Div` (or `@terminating`): the checker sees
  a count up to a bound end only when the bound is tested in the same
  definition, and a lexer's bound is "the byte there is not one of these".
- A native build of boot/ takes two minutes; it then parses all 1900
  programs in eight seconds, and renames them in fifteen.
- A `case` inside a `let` binding needs parentheses or braces: the `in`
  closes only the innermost block, which is the `case`'s.
- A field is found by its name, not by the type of the record it is read
  off: two records with a `toks` field need `Lexed.toks lx`.
- A lambda passed before the argument that fixes its parameter's type is
  checked first, without it: `mapP (\p -> ..) parser` fails where
  `via parser (\p -> ..)` works.
- A constructor's field cannot be a tuple type written bare: `C (A, B)`.
- A tuple was taken apart only by a `case` until lambdas and `let` took
  patterns, `\(a, b) -> ..`, `let (a, b) = e in ..`; boot/ still has
  `\(s : (Bool, Maybe a)) -> case s of ..` in places. A negative number
  was `0 - 1` until `-1` was one.
- `++.` cannot be an operator's name.
- `record` cannot be a name, and there is no `not`: `if b then False else
  True`, or a function of one's own.
- A pass that wants part of what an earlier one made, which that one does
  not hand on, may get it by running the earlier one again on other input
  (here the prelude renamed as a program), so as not to touch a module
  another hand is changing; the two are then held together by name.
- A graph algorithm (Tarjan's, a topological sort) reads well as cells of
  `Map Int ..` in a record, the Rust one's vectors indexed by place, and
  `Map Int Bool` serves as a set of uniques.
- State that is changed all over, as a renamer's tables are, reads best as
  a record of `Ref`s and `effect Renames = {Mut, Div}`: each function is
  then the Rust one's, line for line. A function that is only `! Div` is
  taken where one `! {Mut, Div}` is wanted.
