# Macros: syntax written in Idyll

`syntax! { … }`, `pass! { … }`, `vec![1, 2, 3]`: a name with a `!` and a
bracketed run of tokens is a **macro call**. The compiler runs an Idyll
function on the tokens inside the brackets while it compiles, and what the
function answers takes the call's place. This is the layer below
[derives](ELAB.md): a derive is given a declaration the parser has already
read; a macro is given tokens, so it can take a language the parser has never
heard of, and write Idyll from it. Lingua's grammars, languages and passes,
Scythe's lexers and every other embedded language are macros.

Lean 4 is the model, and it has the same two layers: `syntax`, `macro_rules`
and macros as functions over syntax, which run before elaboration and write
syntax; and elaborator reflection under them, which checks what they wrote.
Rust's procedural macros and `macro_rules!` are the same split one level
down. In Idyll:

| Layer | Written as | Given | Answers | Runs |
| --- | --- | --- | --- | --- |
| procedural macro | an Idyll function | tokens | tokens | before parsing |
| pattern macro | `macro name where` and its rules | tokens | tokens | before parsing |
| notation (later) | `syntax` declaration | the parser's own nodes | a macro call | while parsing |
| derive | an Idyll function | a declaration | declarations | before renaming |

Everything any of them writes is then parsed, renamed and type checked like
code written by hand: a macro cannot write a program that is ill-typed, only
one that is rejected. What **(v1)** marks is built; what **Later** or
*(later)* marks is not.

## What is built

Built: procedural macros, called where declarations, expressions and
patterns go; the tokens (laid-out blocks included); the `Expand` effect; the
package's bindings, with calls set aside until what they look up is defined;
`quote!`; pattern macros; `@derive(Reflect)`; expansion in the compiler and
the editor; and the errors below (`compiler/idyllic/tests/macros.rs`).

Not built: notation; bindings that cross packages; hygiene by marks; a cache
of expansions. IdyllBoot/ expands macros as the compiler does
(`IdyllBoot/src/Macros.idl`, held to `macros.rs` by `tests/boot.rs`), and
runs them on its own port of the reference interpreter; what differs is in
IdyllBoot/README.md, *Macros*.

## Calls

A call is a name, a `!` written right after it with no space, and one
bracketed run of tokens: `name! { … }`, `name!( … )`, `name![ … ]`, or with
a path, `Lingua.pass! { … }`. The `!` touching the name is what tells a call
from an effect annotation, `a ! e`, which is written with spaces.

A call may stand where a declaration does, and then answers declarations
**(v1)**, or where an expression does, and then answers one expression,
parenthesised when it is put in **(v1)**. A call at the start of a `case`
alternative is put in as written; one inside a pattern or a type is
parenthesised, as in an expression: `g : int!() -> Int`.

## Procedural macros

A procedural macro is an ordinary function of `Std.Macro`'s type:

```idris
use Std.Macro (TokenTree, Expand)

@pub
pass : List TokenTree -> List TokenTree ! Expand
pass tokens = tokens
```

`pass! { … }` runs `pass`, found by that name from the module's `use`s: the
import is of the name, `use Lingua (pass)`, and the `!` is written at the
call, as in Rust. Derives are imported by the name written in `@derive` too
(`use Scythe (Lexer)`, see [ELAB.md](ELAB.md)). As with them, the function
must come from a package the calling one depends on **(v1)**: it has been
compiled before the call is read, so compilation stays a straight line. A
function of any other type called with `!` is an error that says the type it
should have. Its effects are exactly `Expand`: a macro that wants state keeps
it in its own values, or in bindings (below), since nothing else is handled
while it runs. Functions whose effects are a variable, as `L.map` and `V.any`
are, can be called inside it.

### Tokens

What a macro is given is what the lexer read, with its brackets matched:

```idris
-- Where a token was written: bytes from .. to, in the compiler's one
-- address space for every file of the program. A token a macro makes up
-- was written nowhere, and stands where the call is.
data Loc = At Int Int | Nowhere

data Delim = Paren | Bracket | Brace

data TokenTree
  = Word String Loc            -- a name or a keyword: `let`, `x`, `Std.Num`
  | Punct String Loc           -- anything else: `=`, `->`, `|`, `;`
  | Str String Loc             -- a string literal, unescaped
  | Chr Char Loc
  | Num Int Loc
  | Real Float Loc
  | Group Delim (List TokenTree) Loc      -- `( … )`, `[ … ]`, `{ … }`
  | Laid (List (List TokenTree)) Loc      -- a block laid out by indentation
  | Code String                -- source text, read where it lands
  | Fail String Loc            -- what is wrong, and where (see Errors)
```

`Laid` is how indentation reaches a macro. Idyll's layout rule opens a block
after `where`, `of`, `let` and `with`, and the lines of the block are its
items; a macro is given such a block as a `Laid` of its items, so that code
written inside a call, `case` alternatives and all, comes through intact, and
a macro that passes it on writes it back as explicit braces and semicolons,
`{ a; b }`, which mean the same. A macro that reads a language of its own,
where those words are only words, flattens the blocks with `unlaid`.

Each token keeps its `Loc` through whatever the macro does with it. An error
in code a macro passed through, and the editor's names and renames, point at
where the caller wrote it; what the macro made up stands at the call.

### The `Expand` effect

```idris
effect Expand where
  -- give up, reported at the call, or at a token
  fail : {a : Type} -> String -> a
  failAt : {a : Type} -> Loc -> String -> a
  warn : String -> ()
  -- a name no other expansion in the package has
  fresh : String -> String
  -- compile-time bindings (below)
  lookup : String -> Maybe Datum
  define : String -> Datum -> ()
```

`fail` and `failAt` are effects so that a macro can give up from deep inside
the parser it reads its input with. A `Fail` token in an answer is reported
the same way.

### Compile-time bindings

Tokens in and tokens out is enough for `vec!`. It is not enough for an
embedded language, where one macro defines a grammar and a later one writes a
pass over it: the second has to know what the first defined. So a macro can
leave a value under a name, `define`, and a later one can ask for it,
`lookup`.

What is left is a `Datum`, data any macro can read:

```idris
data Datum
  = Sym String | Str String | Int Int | Bool Bool
  | List (List Datum)
  | Rec (List (String, Datum))
  | Tag String (List Datum)
  | Code (List TokenTree)
```

(written under their type, `Datum.Int 3`, since a bare `Int`, `Bool` or
`List` is the type)

and `trait Reflect a` turns a macro's own types into one and back
(`toDatum`, `fromDatum`), `@derive(Reflect)` writing the instance. That
derive is an `Elab` derive in `Std.Macro`: the first user of the layer below.
`defineAs` and `lookupAs` do both steps.

**(v1)** Bindings are the package's: a name defined by a call is seen by every
call after it in the package. A `lookup` of a name nothing has defined yet
sets the call aside, the rest are expanded, and it is run again once
something has; only when nothing more can be defined is
`Nothing` the answer. So the order calls are written in never matters, only
what they define. **Later:** bindings in a package's interface, for the
packages that depend on it, and scoped by the module's visibility.

### Writing tokens

A macro writes tokens with the constructors, as text with `Code`, or with
`quote! { … }` **(v1)**, a macro in `Std.Macro` itself, `use Std.Macro
(quote)`: `quote! { $name : Int -> Int }` is a list of tokens with `name`'s
tokens spliced in, through `ToTokens`. `$( … )` splices an expression. Layout is off inside explicit
brackets, as everywhere in Idyll, so declarations in a quote are separated
with `;`: `quote! { @pub; $g : Int; $g = $(value) }`. The tokens a quote
writes have no place in the caller's file, so they are given none.

Text is fine for what a macro makes up: `Code "x = 1"` is read where it
lands. Tokens passed through keep their places; text does not have any.

## Pattern macros

```idris
macro vec where
  () => Nil
  ($x:term) => $x :: Nil
  ($x:term, $($rest:term),*) => $x :: vec!($($rest),*)

vec![1, 2, 3]
```

A pattern macro is rules, one to a line, tried in order: a pattern of tokens
in parentheses, `=>`, and the tokens to write, with the pieces put in.
`$x:kind` stands for a piece, of kind `term`, `type`, `pat`, `ident`, `lit` or
`tt` (one token tree, which `$x` alone is), and `$( … )sep*` / `+` / `?` for
repetition. It needs no compiled code of its own, only the rules, so unlike
a procedural macro it can be used in the package that declares it, in any of
its modules, and only there **(v1)**. The matcher is Idyll
(`Std.Macro.rules`), run on the same evaluator, so the rules are data to it.
A piece of kind `term`, `type` or `pat` takes the tokens up to the next `,`
or `;` at its depth, what the pattern wants next, or the group's end, and is
checked when the answer is parsed. A macro's answer may declare a pattern
macro. `@cfg` on one is an error: macros are expanded before any condition is
read.

## Notation (later)

Lean's `syntax` declarations extend the parser itself, so that new notation
needs no `!`:

```idris
syntax "unless" term "then" term : term
macro_rules
  | `(unless $c then $t) => `(if $c then () else $t)
```

That is the third layer, and the one that needs the parser to be extensible
by category. The plan: a `syntax` declaration adds a production that starts
with a fixed token to a table the parser is given beside its fixities (as
operators are today), whose parse is a macro call to the rules that follow.
It waits until the first two layers have users; the rest of this design is
what it would expand into.

## How the compiler expands (v1)

In the pipeline's front, after layout and before parsing, for every module
of the package (`compiler/idyllic/src/macros.rs`):

1. **Find the calls.** A `Word` touching a `!` touching an opening bracket,
   in the laid-out tokens. Whether the call stands where a declaration does
   or where an expression does is read off the token before it.
2. **Find the macro.** A pattern macro of the package by its name, or else
   the function its name means: a small program of the module's
   `use`s of other packages and the call, checked against the package's
   dependencies.
3. **Run it.** The tokens are written as an Idyll expression building the
   `List TokenTree`, the macro is run on the reference interpreter under
   `Std.Macro.expanding` (a handler in Idyll, as `runDerive` is), with the
   package's bindings so far, and its answer is read back: the tokens, what
   it defined and its warnings, or that it is waiting on a name, or how it
   failed.
4. **Write it in.** The tokens are rendered as text, as a file of their own
   (`<expanded pass! at Main.idl:12>`), laid out, and put in the call's place
   in the module's tokens; each token a macro passed through is given back
   the span it was written at. A call in what was written is expanded again,
   up to a depth of 64.
5. Calls set aside waiting for a name are run again once a round defines
   something, until none is left or nothing changes.

Then the module is parsed, its derives run, and the rest of the compiler sees
ordinary code.

## Hygiene

**(v1)** Names a macro writes are resolved where the call is.
What keeps that safe is the same discipline as derives: a macro refers to its
own helpers by their full path (`Lingua.Lang.columnAt`), which no `use` in the
calling module can capture, and names its helper definitions with `fresh`.
**Later**, as Lean: every name a macro makes up carries a mark of the
expansion that made it, so that it binds and is bound only within that
expansion unless the macro says otherwise. Lingua's languages already carry
what is needed to take such marks off (`set` families).

## Errors

* No macro of that name in scope, or a function that is not one: at the call.
* `fail`, `failAt`, a `Fail` token: at the call or the token given.
* A macro that does not finish (out of steps, or stuck): at the call.
* A package's expansion that spends more than it may: at the call written in
  the package. Each run of a macro may take 2 · 10^8 steps (a derive's,
  2 · 10^9) and, on Linux, 2 GiB more memory than there was when it started; a
  package's macros may make 1,000 calls, those their answers make included,
  and be given and write 200,000 tokens in all (`IDYLL_MACRO_CALLS` and
  `IDYLL_MACRO_TOKENS` say otherwise), 8,000 of them in one call. Once a
  macro has run out of steps or memory, no call of the package is run after
  it. A macro whose answer calls it twice
  nests no deeper than 64, and yet would run 2^64 calls; expansion runs in
  every build and in the editor, so it is stopped.
* In the editor, a package's macros and derives have two seconds while an
  answer is waited for. What has not been run by then writes nothing, with a
  warning at the call that says so, and errors about types and names are left
  out, as they may be for want of it. It is run while nothing is asked of the
  editor, with the steps a build gives it, and what is wrong is then said as
  a build says it. What a call came to is kept, and the same call is not run
  again.
* What it wrote does not parse: in the expansion's file, and at the call.
* Passed-through code that does not check: at the place the caller wrote it.

## Formatting

`idyll fmt` keeps every call, and every pattern macro's declaration, exactly
as it was written: what is between the brackets is the macro's tokens, not a
term, and only the macro knows how they are read. What is around a call is
set out as anything else is, and a call's lines after its first move with the
line it starts on, as far further in as they were, so that a block laid out
by its lines inside it is still that block. The formatter cannot expand a
call, so it checks a program that calls macros by its tokens: what it writes
has to be laid out into the same tokens as what it read.

## Cost

A call costs what a derive does: a check of the small program that calls the
macro, a link, and a run on the reference interpreter, about a tenth of a
second for a small macro. Linking once per package and caching expansions by
the call's tokens and the macro's package hash would serve both; neither is
built ([ELAB.md](ELAB.md), "How the compiler runs a derive").

## Lingua

[Lingua](https://github.com/idyll-org/Lingua)'s `syntax!`, `lang!`, `pass!`,
`format!`, `make!`, `database!`, `cli!`, `repl!`, `lsp!`, `mcp!` and `dap!`
are procedural macros, all called where declarations go, with braces, and
read their input with parser combinators over `List TokenTree`. `syntax!` and
`lang!` leave their languages with `defineAs`, and what builds on one,
`lang!`, `pass!` and `format!`, reads it with `lookupAs`.
