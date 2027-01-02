# Scythe

A lexer written for you, from the tokens you declare.

```idris
-- src/Tokens.idl
use Scythe (Lexer)

@derive(Lexer, PartialEq, Debug)
@pub
data Token
  = @regex("[ \t\r\n]+") @skip Whitespace
  | @token("+") Plus
  | @token("let") Let
  | @regex("[0-9]+") Number String
  | @regex("[a-zA-Z_][a-zA-Z0-9_]*") Ident String
```

`@derive(Lexer)` writes, beside the type, while the package is compiled,
`lexToken`: the tokens as a [`Std.Stream`](https://github.com/idyll-org/Idyll/blob/master/lib/Std/src/Stream.idl),
each yielded as it is read. (The derive is Idyll code, `Scythe.Derive`, that
the compiler runs: [Idyll's derives](https://github.com/idyll-org/Idyll/blob/master/docs/ELAB.md).
`use Scythe (Lexer)` brings the derive, and the run-time lexer's type of that
name with it.)

```idris
use Std.Stream as Stream
use Calc.Tokens (Token, lexToken, lexTokenAll)

Stream.toVec (lexToken "let x 1 + 23")
-- [Ok Let, Ok Ident("x"), Ok Number("1"), Ok Plus, Ok Number("23")], each a `Lexed`

lexTokenAll "let x 1 + 23"
-- Ok [Let, Ident("x"), Number("1"), Plus, Number("23")]
```

A variant marked `@skip` is matched like any other and left out of what is
lexed. Leave the `@skip` off and it is a token too — `Whitespace` between every
pair above — which is what a lossless syntax tree is built from. (A pattern
with no variant of its own can also be skipped from the type,
`@skip("--[^\n]*")`.)

The same declaration can also be written as ordinary Idyll data and turned
into a lexer while the program runs, with no step before the build:

```idris
use Std.Collections.Vector as V
use Std.Collections.Vector (Vector)
use Scythe (Rule, lexer, literal, regex, regexText, skip, lexAll)

data Token = Whitespace | Plus | Let | Number String | Ident String

tokens : Vector (Rule Token)
tokens =
  V.fromList #[
    skip (regex "[ \t\r\n]+" Token.Whitespace),
    literal "+" Token.Plus,
    literal "let" Token.Let,
    regexText "[0-9]+" Token.Number,
    regexText "[a-zA-Z_][a-zA-Z0-9_]*" Token.Ident
  ]

-- lexer tokens : Result String (Lexer Token), then
-- lexAll lx "let x 1 + 23" answers what lexTokenAll does
```

A port of the Rust crate [logos](https://github.com/maciejhirsz/logos).

## AI disclosure

Scythe is written with AI coding agents: Anthropic's Claude, through Claude
Code. Most of the code, the tests, the documentation and the commit messages in
this repository were written by an agent, under the direction of the project's
author, who decides the design and what goes in. Read it, and rely on it, with
that in mind.

## Install

In `Idyll.toml`:

```toml
[dependencies]
Scythe = { git = "https://github.com/idyll-org/Scythe", branch = "main" }
```

## Three ways to declare a lexer, and why

logos is a derive: the token type carries its patterns as attributes, and the
compiler writes the lexer while the crate is built. So is Scythe, and two more
ways in share everything with it — the pattern reader, the automaton and its
passes — differing only in when the machine is built and whether it is written
out as code or walked as tables:

- **The derive** (`Lexer`), above: `@token`, `@regex`,
  `@skip`, `@priority` and `@virtual` on the variants, `@skip("…")`, `@utf8`
  and `@strict` on the type, and the lexer written as code beside it, a
  function per state, every time the package is compiled. A pattern that is
  not one is a compile error at its variant. The one to use for a fixed
  grammar.
- **The generator** (`Scythe.Gen`, run by `scripts/generate.sh`) reads the same
  declaration from a `.scythe` file and writes the same code into a module to
  check in: the derive's work moved to a step before the build, for a grammar
  kept outside the program, or a program of your own (a compiler framework
  writing its own front end, say) that calls `generate` and puts the text where
  it likes. `Bench/` uses it.
- **The run-time lexer** (`Scythe.Lexer`) takes the declaration as a vector of
  rules — `literal` for `@token`, `regex` for `@regex`, `regexText` and
  `literalText` for a variant with a `String` field, `skip` for a variant's
  `@skip`, `skipping` for the type's — and builds the same machine when
  `lexer` is called, answering it or what is wrong with a pattern (the
  derive's compile errors, at run time). A variant with no rule is never
  lexed, so the rules need not name every variant: that is `@virtual`.
  `lex`, `lexAll`, `fold`, `nextAt`, `reach`, `nextBefore` and `reachBefore`
  take it and answer what the derived functions answer. It walks
  the tables rather than code written for them, so it is the slower road
  (about a tenth the speed), and it pays for building the machine once per
  `lexer` call: bind it once and pass it down. It is for a grammar that is only
  known when the program runs, or for trying one out.

## What it does

The patterns are read off the declaration and built into a deterministic
finite automaton — the patterns are parsed, turned into a nondeterministic
machine, made deterministic by the subset construction, then pruned and
minimised. The generator then writes the machine out as code, as logos does: a
function per state, each reading one byte and jumping to the next. No regex
engine, no backtracking, no table to consult, one pass over the bytes.

Two rules decide what a token is, the first of them logos's:

- the **longest** match wins, so `letter` is an identifier rather than `let`
  followed by `ter`;
- where two patterns match the same text, the one **declared first** wins,
  which is what lets a keyword beat an identifier.

The second is where Scythe and logos part. logos picks the pattern of
highest **priority** (2 for each character of text, 2 for a class, summed
along a sequence, the least of an alternation, nothing for what may be left
out; or `priority = n`), and refuses to build a lexer where two that match the
same text share it. Scythe goes by order, and never refuses.

`@strict` on the type asks for logos's rule as a check. At every state of the
machine where more than one pattern matches, one must have the highest
priority, and it must be the one declared first. Otherwise the declaration is
refused, with each disagreement and the shortest text that shows it:

```
`@strict`: where two patterns match the same text, logos takes the one of highest priority, and refuses a tie; Scythe takes the one declared first.
  `A` and `B` both match "a" at priority 2, which logos refuses: give the one that should win a higher `@priority(…)`
  `Upper` and `TypeWord` both match "Type": `Upper` wins here, being declared first, where logos takes `TypeWord` (priority 8 over 2): declare it first, or give `Upper` a higher `@priority(…)`
```

`@priority(n)` on a variant is logos's `priority = n`. It is read only by the
check: order still decides what is lexed, and under `@strict` order and
priority agree everywhere, so a declaration that passes lexes as logos would.
The check is opt-in because order is Scythe's documented rule, and a
declaration that relies on it (a keyword before an identifier, with no
priorities written) is correct as it stands. A type-level `@skip("…")` is
numbered after every variant, so where logos would prefer one, it has to be
written as a variant marked `@skip`. The check is the generator's and the
derive's; for a lexer built from data, `overlaps` (where patterns meet, and
the text that shows it) and `priority` are there to run it yourself.

## What you get

From the generator, for a type `Token`:

```idris
lexToken : String -> () -> () ! Yield (Result Error (Lexed Token))
lexTokenAll : String -> Result Error (Vector (Lexed Token))
foldToken : {b : Type} -> (b -> Token -> Int -> Int -> b ! e) -> b -> String -> Result Error b ! e
nextToken : String -> Int -> Result Error (Maybe (Lexed Token))
reachToken : String -> Int -> Int
nextTokenBefore : String -> Int -> Int -> Result Error (Maybe (Lexed Token))
reachTokenBefore : String -> Int -> Int -> Int
```

- `lexToken input` — the tokens as a stream, for `Std.Stream`'s consumers
  (`forEach`, `fold`, `take`, `toVec`, ...): each is yielded as it is read, as
  `Ok` of the token and where it was. Where the input stops making sense,
  `Err` of where, and nothing after. This is logos's `Lexer`, an iterator of
  results. A consumer that stops asking stops the lexer:
  `Stream.take 3 (lexToken input)` reads three tokens and no more.
- `lexTokenAll input` — every token at once, with where it was, or where the
  input stopped making sense.
- `foldToken f acc input` — the tokens one at a time, into
  `f acc token start stop`, keeping none of them. A stream without the
  handler: the one to reach for where every bit of speed counts. It skips
  building the vector, which is most of what `lexTokenAll` costs. `f` may have
  effects of its own.
- `nextToken input at` — the one token at byte `at`, past anything skipped,
  or `Nothing` at the end. logos's `Lexer::next` after a `bump`: what a lexer
  is made of that reads part of a text with one set of tokens and part with
  another, as logos's `morph` does -- the text inside a string literal, say,
  and the code in its `${…}` holes.
- `reachToken input at` — how far the machine reads from `at`: to the end of
  the longest match, or, where nothing matches, to where it stopped. That is
  the span logos gives the error it makes there -- `'ab'` stops after `'a`.
- `nextTokenBefore input at end` and `reachTokenBefore input at end` — the
  same two, reading `input` as if it stopped at byte `end`: nothing at `end`
  or after it is read, and `Ok Nothing` is the answer at `end`. A part of a
  text — the code inside a string's `${…}` hole, say — is lexed where it is,
  without `Std.String.slice` cutting it out and every span then being moved back.
  An `end` past the input is its end.
- `token l`, `start l`, `stop l` — the token and the bytes it covers.
- `errorAt e` — where a scan stopped, when nothing matched.

`@entry("…")` above the type, once for each, writes only the entry points it
names — `lex`, `lexAll`, `fold`, `next`, `reach`, `nextBefore`,
`reachBefore` — and only what they need. Without it, all of them are written.

The run-time lexer's `lex lx`, `lexAll lx`, `fold lx`, `nextAt lx`,
`reach lx`, `nextBefore lx` and `reachBefore lx` are the same seven.

## A lexer checked in where Scythe is not a dependency

What the generator writes names Std and Scythe by whole paths and nothing
else, so it needs no `use` of its own. What it names of Scythe is the
`Lexed` and `Error` types and a few one-line helpers in `Scythe.Scan`. A
project that checks the generated module in without depending on Scythe —
a compiler's bootstrap, say, that must build from its own tree — gives the
generator the module that has them instead:

```idris
@runtime("MyCompiler.LexRuntime")
@entry("next")
@entry("nextBefore")
@entry("reach")
data Token
  = …
```

The code then names `MyCompiler.LexRuntime.Lexed`,
`MyCompiler.LexRuntime.found` and so on, and nothing of Scythe's. The module
needs only the pieces the entry points written call:

| entry point            | what it calls in the runtime                                    |
| ---------------------- | --------------------------------------------------------------- |
| `next`, `nextBefore`   | `Lexed`, `Error`, `found`, `ended`, `stuckAt`                   |
| `lexAll`               | `Lexed`, `Error`, `noTokens`, `pushToken`, `scanned`, `stuckAt` |
| `fold`                 | `Error`, `scanned`, `stuckAt`                                   |
| `lex`                  | `Lexed`, `Error`, `yieldFound`, `yieldStuck`                    |
| `reach`, `reachBefore` | nothing                                                         |

[`Example/src/Runtime.idl`](Example/src/Runtime.idl) is all of them, copied
from `Scythe.Scan` and needing nothing but Std: copy it, and its licence
notice with it. [`Example/src/Vendored.idl`](Example/src/Vendored.idl) is a
lexer over it.

## The declaration

What the generator reads (`Scythe.Decl`) is the derive's input as written:
an optional `@derive(Lexer, …)` line (other traits named there are put on the
type; with none, it derives `PartialEq` and `Debug`), any `@skip("…")` lines,
then `data Name` (`@pub data Name` to export it; otherwise it is `@pub(pkg)`)
and its variants, each `@token("text")` or `@regex("pattern")`, perhaps
`@skip`, then the constructor and its fields. A variant with a `String` field
is given the text that matched it.

A variant marked `@virtual` has no pattern: it is part of the type, and the
lexer never makes it. It is for tokens that code beside the lexer makes —
the pieces of a string whose `${…}` holes are read by hand, or a token a
later pass inserts, such as a layout rule's virtual braces — so that the one
type covers them all. Being made by hand, it may have any fields. A variant
with no pattern and no `@virtual` is still an error, so a forgotten pattern
is not quietly made virtual.

```idris
@derive(Lexer, PartialEq, Debug)
@pub
data Token
  = @regex("[a-z]+") Ident String
  | @token("\"") Quote
  | @virtual Hole Int Int
```

`--` comments are passed over. String literals take `\\`, `\"`, `\n`, `\t`,
`\r`, `\0`, `\xNN` and `\u{…}`.

A pattern is bytes, not characters: classes, `.`, `*`, `+`, `?`, `|`,
groups, `\d \w \s` and their negations, and `\xNN` for a single byte, which is
how a pattern names one of UTF-8's above 127. A `@token`'s text is matched
exactly, a character at a time.

`@utf8` above the type reads its patterns over characters instead, as logos
reads them for a `&str` (`#[logos(utf8 = true)]`, its default): `.`, a negated
class and `\D \W \S` match one whole character other than the ones they
leave out, however many bytes it takes, and never half of one; a class may
name characters above 127 (`[é∞]`); a character of several bytes is one atom
(`é+`); and `\xNN` is the character U+00NN. Each such class is written out as
the UTF-8 byte sequences of its characters, as regex-syntax's `Utf8Sequences`
cuts them, so the machine still reads a byte at a time and costs the same per
byte. A pattern written for logos can then be copied as it is: `'[^'\\]'` is a
character literal of one character, where over bytes `'é'` would not match
it. `\d \w \s` stay ASCII, where regex-syntax's are Unicode classes, and
surrogates are never matched. Without `@utf8` nothing changes: bytes are the
default. The run-time lexer's way to the same is `lexerUtf8`, and the
machinery's is `parseUtf8`.

```idris
@derive(Lexer, PartialEq, Debug)
@utf8
@pub
data Quoted
  = @regex("'[^'\\\\\n]'") Char String
  | @regex("[ ]+") @skip Space
```

## Using the machinery directly

The pieces are exported, so a lexer can be built from them too:
`parse` reads a pattern, `compile` turns a numbered list of them into a `Dfa`,
and `scan` (or `foldScan`) walks an input with one.

## What it does to the machine before it writes it down

The subset construction answers a machine that is correct, not one that is
small or quick. logos puts passes between that machine and the code it emits,
and these are here, in `src/Automaton.idl`, which says at the top which is
which:

- **dead ends are pruned.** A state that cannot reach an accepting state can
  only ever end in a backtrack, so the graph is walked backwards from the
  accepting states and everything it does not reach is thrown away. A scan that
  would have read to the end of a word before giving up now stops at the byte
  that made it hopeless.
- **equivalent states are merged, to a fixed point.** Two states that accept the
  same token and move the same way are one state. Merging a pair can leave two
  more identical, so the pass repeats until the count stops falling.
- **the alphabet is cut to byte classes.** Two bytes no pattern tells apart cost
  one column between them rather than two — logos's `ByteClass`, seen from the
  table's side. Columns that every state treats alike are merged as well.

It is written to do each piece of work once. Every state's closure over empty
edges, the letter each byte falls in, and what each state accepts are worked
out before the subset construction starts, not inside it. Each state of the
machine is then made in one pass over its edges, where the first version asked
every letter about every edge. The table is filled edge by edge rather than
cell by cell.

## How it writes the machine down

What `src/Gen.idl` writes is logos's shape:

- **a function per state.** Moving from one state to the next is a call in
  tail position, which compiles to a jump. The machine is the program's control
  flow, not data the program reads.
- **a jump table per state.** A state picks where to go by the byte's class,
  with a chain of tests on one `Int`. Classes that lead to the same state share
  an arm.
- **lookup tables, packed.** A byte's class is one byte of a 256-byte string
  literal, read with `Std.String.byteOrStop`, which is one load. A state with an edge
  back to itself — an identifier, a number, a run of spaces — gets one _bit_ of
  a second table, which says of each byte whether the state stays put on it.
  That is logos's fast loop, and its trick of packing several such tables into
  the bits of one: seven to a byte here, because a string is UTF-8 and a lone
  byte above 127 would not survive. (Where there are 128 classes or more, a
  class takes two bytes of the table, seven bits each.)
- **one word per match.** A state answers where the longest match ended and
  which token it was as one `Int`, so nothing is allocated until a token is.
- **the input is read where it is.** An Idyll string is bytes already, so it
  is never copied into an array; the text of a token is cut from it only for a
  token that is kept and carries its text, which is logos's `Lexer::slice`.

Everything written has its signature, tables included.

## How fast

`Bench/` lexes 48 KB of calculator source (10,270 tokens) with this library
and with the Rust crate, the same way both times — best of several runs, since
the work is deterministic and the spread is the machine's doing. On one cloud
machine, Idyll with `idyll run --release` (Silo) and Rust with `--release`:

| lexer                                             | best    | throughput |
| ------------------------------------------------- | ------- | ---------- |
| idyll, the first engine (`before` in the bench)   | 58 ms   | 0.8 MB/s   |
| idyll, `lexTokenAll`                              | 1.5 ms  | 32 MB/s    |
| idyll, `lexKindAll` (no token carries text)       | 1.1 ms  | 43 MB/s    |
| idyll, `foldToken`                                | 857 µs  | 56 MB/s    |
| idyll, `foldKind`                                 | 596 µs  | 81 MB/s    |
| idyll, the run-time lexer, collecting             | 8.6 ms  | 5.6 MB/s   |
| rust logos                                        | 125 µs  | 383 MB/s   |
| rust logos, borrowing each token's text           | 133 µs  | 360 MB/s   |
| rust logos, building an owned `String` per token  | 180 µs  | 266 MB/s   |

`foldKind` against `logos` is the like-for-like pair — both iterate, neither
keeps a token — and it is about **5×** behind. What is left is per token, not
per byte: the state functions walk a byte in a couple of loads and a jump, but
each token costs calls that are not in tail position -- into the machine, into
the constructor, into your function.

## Example

`Example/` is a calculator's lexer, with comments and floats, written by
`@derive(Lexer)` in `Example/src/Tokens.idl`. `idyll run` in that directory
prints its tokens; `idyll test` checks it.

`Bench/` is the same grammar written four times — twice through the generator
(with and without text), once as the engine as it was, and once in Rust for
logos — over one corpus, plus the run-time lexer. `./Bench/run.sh` runs the
lot and prints the table above.

## Licence

MIT or Apache-2.0, at your option — the crate's own terms. See
[LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE) and
[COPYRIGHT](COPYRIGHT).
