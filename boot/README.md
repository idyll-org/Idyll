# boot/: Idyll's compiler, in Idyll

The bootstrap: Idyll's compiler written again in Idyll, so that Idyll
builds itself. It is the same compiler as the Rust one (`compiler/`) and
front/'s (in Meadow), written a pass at a time, and each pass is held to
the Rust compiler's on the same programs before the next is begun, as
front/ was and as MeadowBoot is to Meadow's.

## Where it is

| Pass | Module | Status |
| --- | --- | --- |
| Tokens | `Token.idl`, `Lex.idl` | done: agrees with `idyllic-lexer` on every program |
| Layout | `Layout.idl` | done: agrees with `idyllic-layout` on every program |
| Parsing | | next |
| Renaming, dependency order | | |
| Types | | |
| Cut | | |
| The driver: packages, builds | | |

"Every program" is front/'s corpus (`compiler/idyllic/tests/corpus/`, the
prelude, every `.idl` file of `lib/`, `examples/` and `bench/`, the
tutorial's sessions), boot/'s own sources, and the corners of the lexical
grammar the corpus has few of: 1893 programs.

## How it is checked

`IdyllBoot <pass> FILES...` writes each file's dump after a line
`== <file>`, as front/ writes its own. `compiler/idyllic/tests/boot.rs`
builds boot/ with the Rust compiler, as native code on Silo (`idyllic boot
-o ..`, which needs `meadow` on the `PATH`), runs it over every program,
and compares each dump with what the Rust pass makes of the same program,
written the same way. It shares front/'s harness
(`tests/support/front.rs`).

```sh
cd compiler && cargo test --release --test boot   # the comparisons
cd boot && idyll run -- tokens ../examples/hello/src/Main.idl
```

Each pass ports the Rust pass, not front/'s: the Rust compiler is the
reference both are held to.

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

## The bootstrap

The order, each step checked before the next:

1. **The front end**, pass by pass against the Rust compiler: tokens and
   layout (done), the parser, the renamer and dependency order, the
   checker, the lowering to Cut.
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
- A native build of boot/ takes a minute and a quarter.
