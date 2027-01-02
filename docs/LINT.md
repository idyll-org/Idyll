# `idyll lint`

`idyll fmt` only moves the space between tokens. It never adds, removes or
reorders one, so it can't turn one way of writing something into another.
Section 2 of the style guide (docs/STYLE.md) is the rules for those
choices, and `idyll lint` points out where code breaks them: an `if` chain
that should be guards, a chained `let ... in let`, a full path written
twice, a prefixed constructor, calls nested on one value that read better
piped. Where it can, it fixes them.

The design, and Chris's decisions on it (2026-12-24), are in the Claude Doc
"Idyll linter design". This page is what is built.

```
idyll lint [PATHS] [--fix] [--unsafe-fixes] [--deny WHAT] [--json]
```

`PATHS` are files or directories, as for `idyll fmt`: a directory means
every `.idl` under it, but for what is built (`target`) and what is hidden.
The default is `.`. A literate module (`.lidl`) is not linted yet: it is
listed among the files skipped.

The rules that ask the checker need a file read as a module of its package,
against what the package depends on. So, as a build does, `idyll lint` first
fetches each package's dependencies into the cache (`--offline` and
`--locked` hold as for a build, and `Idyll.lock` is read, not written). A
package whose dependencies can't be had is still linted, alone with Std, but
that is a problem, so the command fails: `--deny warnings` in CI then means
what it says.

## Rules

Each rule is one rule of section 2 of the style guide, and its help links back
to it. `guards`, `let-chain`, `compare-plus-one`, `repeated-path`,
`ctor-prefix`, `pipe`, `unused-binder` and `default-grade` are built.
`codata-case` needs no check: the parser already refuses a lower-case
destructor, so its name is known (an `@allow` of it is no mistake) and it
finds nothing.

| Rule | Asks for | Level | Fix |
|---|---|---|---|
| `guards` | a definition whose whole body is an `if` chain takes guards | warning at 2+ `if`s, hint at 1 | safe |
| `let-chain` | one `let` block, not `let ... in let` | warning | safe |
| `repeated-path` | `use` a module whose full path is written twice | warning | unsafe (it picks a name) |
| `ctor-prefix` | constructors don't repeat their type's name | warning | rename, private types only |
| `codata-case` | codata destructors are upper case | none: a parse error | none |
| `compare-plus-one` | `x < y + 1` on `Int` is `x <= y` | warning | safe on a literal, unsafe otherwise |
| `pipe` | a chain of three or more calls on one value is written with `\|>` | warning, hint without a safe fix | safe where the steps are given values, unsafe otherwise |
| `unused-binder` | a type names an argument only when a later part of it uses the name | warning | safe |
| `default-grade` | the grade `[]` is written only where the binder wouldn't have it anyway | warning | safe |

A hint is advice: an editor draws it faintly, and it never fails a run.

### `guards`

Fires on an equation with a parameter, or a `where` equation, whose whole
right-hand side is an `if` (or a `case` on `True` and `False`), after
looking through parentheses; and on a `case` alternative whose whole body
is an `if`, which takes alternative guards (`Just n | n < 0 -> 0`). Each
`else if` becomes a guard and the last `else` becomes `otherwise`.

It stays quiet where the style guide keeps the `if`:

- the `if` is inside a larger expression;
- the equation has guards or a `with` already, or no parameter;
- the equation has a `where` that binds a value (`where_is_functions`). The
  value is worked out once under guards that end in `otherwise`, so these
  could be guards too: the rule is more careful than it has to be;
- the body is `let ... in if ...`, which guards can't see;
- a condition is a parameter the signature binds by name, as `b` in
  `choose : (b : Bool) -> Of b`: an `if` on it refines the type, and a guard
  does not.

There is no fix where a comment sits between the parts. A `where`
equation of a definition whose signature binds a name gets an unsafe fix:
there, the guarded local function can be lifted where the `if` was a
closure, which runs the same but lowers to different Cut.

### `compare-plus-one`

A decision of the design (2026-12-24) with no rule of its own in the style
guide yet. Fires on `a < b + 1`, `a + 1 <= b`, `a <= b - 1` and `a > b - 1`
where the checker says `a` is an `Int` and the comparison stands alone in its
operator chain, or beside `and`, `or` or a pipe. Quiet on `Float`, where the
two differ, and where the checker has nothing to say (a file being typed, a
package with errors). `Int` wraps, so at the largest `Int` `b + 1` is the
smallest and the two differ: the fix is safe only where what is given or taken
the 1 is a literal that does not wrap (`a < 9 + 1` to `a <= 9`), and unsafe
otherwise. Its safety is that arithmetic, not the corpus check, since the fix
changes the sums the program does.

### `pipe`

The style guide's "Pipes for a chain of calls on one value": where a value
goes through one function after another, it is written first and piped through
them, as an object language's `.` chain reads (Chris, 2026-12-24). The rule
fires on three or more calls, one inside the next, each given the one inside
it as its last argument: `sum (map sq (filter even xs))` is `xs |> filter even
|> map sq |> sum`, and `f a (g b (h x))` is `x |> h |> g b |> f a`. Two calls,
`showInt (length xs)`, are left alone.

A step is a function's name, a path in front of it or not, given what it
takes before the value. The chain stops before anything else: a
constructor (`Just (Left (f x))`), an operator or a section, a lambda, a
`case` or an `if` in the function's place, and a call given an implicit
argument (`f {Int} x`). Nothing in a type, a pattern, a macro's call or a
string's hole is looked at, and a chain whose value is not every step's
last argument is not one. Nor is one that gives its value to a step again,
`stringToChars (stringSlice s i (stringByteLength s))`.

What is piped is the data the calls work on, as an object language's `.`
chain starts from it; chains that pipe an index or a literal key are
skipped (Chris, 2026-12-24). So what the innermost call is given is not
piped, and that call is the chain's value, when it is:

- a literal of any kind (`"Connection"`, `3`, `'c'`, `#[..]`, `()`) or an
  empty start (`V.empty`, `Nil`, a constructor given nothing):
  `getHeader h "Connection"` starts the chain, not `"Connection"`;
- a `Bool`, a flag;
- an `Int` or a `Nat` that the call is given beside other arguments: an
  index, a count or an offset into them, as `i` in `S.take s i`. An `Int`
  that is the data, `n |> abs |> showInt`, is piped.

Further out, a call is given the data the calls work on, as a method is
called on its object, and the chain on the data stops at a call that is
given something else, which is then the value (the chains the sweep kept
nested, Chris, 2026-12-26: "Tighten the pipe lint"):

- a function, a predicate or a handler: `comma (runUntil isComma)`,
  `router (V.singleton (Router.get "/" handler))`;
- an `Int` or a `Nat` given beside other arguments, a bound or an index:
  `V.range 0 (V.len xs)`, so `V.range 0 (V.len xs) |> V.map f |> V.toArray`
  pipes the range, not its length;
- given beside another value of its type: `combine a b`, `alt p q`;
- given beside a value of the type the call gives, which it adds to: the
  element in `V.pushBack acc x`, `Array.replace xs i v`;
- for the innermost call, given beside a name of a type of its own that is
  not a function's: `c` in `preCompare v c`.

A literal, a constructor and a function given beside it are none of these:
`S.join "" xs`, `V.map f xs`.

What is left has to be three calls still. The value has to be a name, a
call or a field: `f x` checks `x` against what `f` takes, where `x |> f`
works out `x`'s type from `x` alone, which a lambda, a sequence or an
operator such as `::` may not give.

A call of the function the chain is in (or of one it is inside, a `where`
function's) is no step: the chain stops before it, and the call is its
value. Given to `|>`, the function is a value, and inside its own
definition the checker has not yet settled the grades its signature leaves
unwritten: `|>`'s grade variable takes them, and a field the clause
matches is "used (0..1) * ?0 times" against its grade `?0`. Nor does the
rule look in the right-hand side of a local value (`let` or `where`) with
no signature that an `if`, a `case` or a guard of the definition splits
on, its name the whole condition (`if b`, not `if b and c`): there a call
of a function whose effects are a variable, as `|>`'s are, leaves them
unknown while the value is checked, the checker takes it for one with
effects, which types can't see, and the `if` on it refines it to `True`
and `False` in each branch, where what is still to be solved (`V.empty`'s
element) can't be. A signature on the value, `b : Bool`, lets the chain be
piped.

`|>`'s type, `(x : [r] a) -> (f : (y : [r] a) -> b ! e) -> b ! e`, does
not depend on `x`, and takes `a` and `b` in `Type`. So a call is a step only
where the checker's type of its function takes the value by an explicit
binder that nothing after it names, with no implicit or `auto` binder
right after it, and neither that binder nor what follows it is a type or
a type the file declares in `Type 1` or above. `|>`'s `a` and `b` are type
parameters that may be shared, which the checker gives no linear type: so
no step's type may mention `MArray`, `StArray`, a type of a
`Std.Collections.Mut` module the file names, or a type the file declares
that holds one. `replicate` given `n`, of
`(n : Nat) -> a -> Vec n a`, is a step; `vec : (n : Nat) -> Vec n Int` is
not. Grades and effects pass through `|>` as they are. Where the checker
has nothing to say, the rule is quiet. A type declared above `Type`, or
linear, in another module is not seen; `--fix` checks the package after its fixes,
and keeps none that do not check.

The chain is put in parentheses wherever it is an operand, but where it
comes first before nothing but `|>`. Written on one line, it
stays on one; written over lines, the value is on the first and each step
on a line of its own, a level in, as `idyll fmt` sets out a long chain.
A chain that is a whole right-hand side, `let` line, body or guard's
result may be long, as `idyll fmt` stacks it a step a line. One inside
parentheses, an argument, an operand or a field is reported only where it
fits on its line, piped: `idyll fmt` would break it before each `|>`
inside them, which reads worse than the calls.

With pipes lowered as the calls they are (idyll-org/idyll#219), `x |> f`
computes `x` and then `f`, where `f a x` computes `a` first. So the fix is
safe where every step is given only values before the value (names given
no implicit arguments, literals of `Int`, `Float`, `Char` and `String`,
lambdas, sections, constructors given values; a literal of another type,
a `Nat`, is a call of `fromInt`, and a polymorphic name or a method,
`V.empty` or `show`, a call on its implicit arguments): there the Cut is
the same, which the corpus check holds it to once #219 is in. Where a step
is given a call (`append (reverse ys) (append ys (append ys xs))`), that
call would be made after the value, and the fix is unsafe. There is no fix where a comment
sits inside the chain, nor in a function no signature gives a type (a
lambda bound by `let` or `where`, an equation with no signature): the
checker works its effects out from its body, and `|>`'s effect, a variable
of its own, would be left unknown there.

`pipe` is a warning only where its fix is safe, so that `idyll lint --fix`
makes what it asks for; where the fix is unsafe, or there is none, it is a
hint. Its sweep of idyll-org has merged, and Idyll's CI denies it over
`lib`, `examples` and `bindings`, what the sweep covered.

### `repeated-path`

Counts the names a file writes with their module's whole path in front,
`Std.Collections.Array.all`, by the module the renamer resolved, not by
text: `V.getOr` after `use Std.Collections.Vector as V` is short already,
and `Term.Var` is a type's constructor. A path of one segment, `Net.read`
inside Std, is as short as an alias, and is left alone. Two or more from one
module fire, at the first. The fix adds a `use` after the file's last one
(or at the top, after the module's own attributes) and shortens each: it
brings the names into scope, `use M (a, b)`, where there are at most four
and none is written elsewhere in the file; otherwise it gives the module an
alias, its last segment or that segment's first letter or its segments'
initials, the first that is free. Choosing a name is taste, so the fix is
unsafe.

### `ctor-prefix`

Fires when two or more of a data type's constructors share a prefix and
taking it off leaves a name that starts upper case: the type's name
(`TermVar`), its initials or first letter (`VPub` and `VPriv` on `Vis`), or
`Mk`. A constructor may share its type's name, as `Pair` does. Quiet where
only one has the prefix, where what is left would start lower case
(`Square` on `Shape`), and where it would be another constructor's name.
For a `@pub` type there is no fix: renaming breaks every package that uses
it (decision 7). For any other, the fix renames each constructor
everywhere it is written, if the package writes them in this file alone
and the new names are written nowhere in it; it is unsafe, since a `use`
of another module's names could bring one of the new names in, and
`--fix` checks the package after it. Elsewhere, an editor's rename (or
`idyll rename`) changes every module.

### `unused-binder`

Fires on an explicit binder in a function type, `(x : a) -> b`, when
nothing after its arrow writes `x`, since `a -> b` says the same. The fix
takes the name and its colon out, and the parentheses where the type can
stand alone left of an arrow: `(x : Maybe a)` to `Maybe a`, `(f : a -> a)`
to `(a -> a)`. Its edits are only those bytes, so the binders inside a
domain, `(f : ((x : a) -> a))`, are fixed in the same run. A group,
`(x y : a)`, is written out a binder at a time, the used names kept
together. The names are read off the tree, not asked of the renamer, so a
later binder of the same name, or a field or path written `x`, keeps it
quiet: it may stay quiet where the name could go, never the other way.

It stays quiet where the name may be needed:

- an implicit or `auto` binder, `{a : Type}` or `{auto d : Show a}`: its
  name is in scope in the equations too;
- a binder with a grade, `(x : [0] a)`: the grade needs the parentheses,
  and the parser reads `(_ : [0] a)` as an annotation, so there is no
  binder without a name to write instead.

A name in a type is no part of the program: the corpus check makes 597 of
these fixes and the Cut is the same.

### `default-grade`

Fires on a binder that says `[]`, in a type, a lambda or an equation, when
it would have that grade saying nothing. The tree can't tell: a definition's
own parameter has its grade worked out from the body, so `[]` on one that is
used once makes the type another type. So the rule asks the checker
(`Facts::grade_unneeded`), which checks each definition with a `[]` in it
again, on a copy of itself, with every `[]` taken as not written
(`unwritten.rs` in `idyllic-typecheck`). Those whose grade comes to anything
else are kept and the definition is tried again, until the rest all come to
`[]`. A program being compiled is not checked twice: only the linter and the
language server ask, and the server only of the part being edited.

It stays quiet, as the grade there says something, on:

- a parameter its definition uses at most once, which would be `[1]` or
  `[0..1]`;
- an implicit argument, `{n : [] Nat}`, erased without it;
- a constructor's own field, and the value a codata destructor observes,
  which have other defaults;
- a binder of a linear type, and any in a `@linear` module, `[1]` without it.

It is quiet too in a file with an error, and on a `[]` needed only
because another in the same recursive group is kept. (A name that doesn't
resolve is such an error: a definition checks against what stands for it, and
its grades say nothing. That is how a package linted without its dependencies
once had `[]`s it needed called unneeded, in CI, where nothing was fetched.)

The fix takes `[]` out. Grades are not in the Cut, so the corpus check also
holds this rule to the types: it makes 363 fixes, and no definition's type
changes. Where what is left is a name nothing uses, `(x : a) -> b`,
`unused-binder` finds it on the next run.

### `let-chain`

Fires where the body after a `let` block's `in` is a `let`, and makes one
block of as many of the chain's blocks as can be one. It stays quiet where
joining would change what the program means: a later block binds a name an
earlier one binds (shadowing), or any name written in the earlier blocks
(capture: the rule asks no renamer, so it is quiet a little more often than
it has to be), or a block unboxes, `let [x] = e`. There is no fix where a
comment sits between the blocks, or a block is written in braces.

## Turning lints off

**For a package**, its `Idyll.toml`:

```toml
[lint]
allow = ["ctor-prefix"]   # off
deny = ["guards"]         # its warnings are errors
```

A workspace's `[lint]` table is its members', and a member's own table
changes what it names on top of it. A name no lint has is an error.

**For a declaration**, `@allow` on its own line above it, as the style guide
writes attributes. Above a signature, it covers the equations under it too:

```idris
@allow("guards")
step : Int -> Int
step n = if n < 0 then 0 else n
```

A local definition, in a `where` or a `let`, takes one the same way, over
its signature or its first equation.

**For a module**, the same at the top of the file with a blank line after
it, as `@linear` is written:

```idris
@allow("repeated-path")

use Std.Collections.Vector as V
```

`@allow` takes one or more names, each a string. The compiler passes over
it; a name no lint has is reported (`unknown-lint`). There is no comment
form, `-- lint: allow`: a mistyped comment silently does nothing, and a
mistyped attribute is said.

## Fixes

Every fix is labelled, as clippy's applicability and ruff's fix safety are:

| Label | Means | Made by |
|---|---|---|
| safe | the same program: shown to compile to the same Cut | `--fix`, and the editor's quick fix |
| unsafe | valid code, but it may change what the program does, or it picks a name | `--fix --unsafe-fixes`, or the editor's quick fix, which says so |
| none | too wide to make blindly, such as renaming a public constructor | nothing: the lint only says it |

`--fix` makes each finding's first safe fix (or its first fix of either
kind, with `--unsafe-fixes`). A fix whose edits overlap one made before it
waits for the next run. Then:

1. The file is read again. If it can't be, none of its fixes are kept.
2. It is set out by `idyll fmt`, if it was set out before.
3. Its package is checked. If the fixes would add an error, none are kept.

The file is linted again, and what is left is said.

A rule's fix is labelled safe only once the corpus check has shown it
gives the same program: `compiler/idyllic-lint/tests/corpus.rs` makes
every safe fix of `guards` and `let-chain` in the compiler's corpora (about
1,400 programs), lowers each program changed before and after, and compares the
Cut definition by definition, local and generated names numbered afresh.
Any difference demotes the fix until the rule is narrowed. The rules
themselves are held to golden files, `tests/golden/<rule>/`: each case's
diagnostics and, fixed, its text.

## Output and exit status

Findings are drawn as the compiler draws warnings, on standard error, each
with its rule in brackets (`[guards]`), and a last line counts them. With
`--json`, one object is written on standard output, `"format":
"idyll-lint/1"`:

```json
{
  "format": "idyll-lint/1",
  "files": [
    {
      "file": "src/Main.idl",
      "diagnostics": [
        {
          "rule": "guards",
          "severity": "warning",
          "message": "...",
          "start": { "offset": 7, "line": 1, "column": 8 },
          "end": { "offset": 15, "line": 1, "column": 16 },
          "help": ["..."],
          "fixes": [{ "title": "...", "applicability": "safe", "edits": [{ "start": 7, "end": 15, "text": "..." }] }]
        }
      ]
    }
  ],
  "skipped": [{ "file": "...", "why": "..." }],
  "fixed": [{ "file": "...", "fixes": 2 }],
  "unfixed": [{ "file": "...", "why": "..." }],
  "failed": [],
  "problems": [],
  "counts": { "errors": 0, "warnings": 1, "hints": 0 }
}
```

Offsets are bytes, from 0; lines and columns count from 1, a column in
characters. Only files with findings are listed. The same tree always
writes the same text. A file that does not parse, or that the formatter's
grammar can't read (a grammar macro's examples), is skipped and listed.

The run fails if a file can't be read, a `[lint]` table or `--deny` names
no lint, or an error is found. `--deny warnings` fails it on any warning
too; `--deny guards` makes that rule's warnings errors. A hint never fails
it. CI runs `--deny warnings`, in this repository (all but `IdyllBoot/`) and in every
idyll-org package, so no warning merges (Chris, 2026-12-27).

## In the editor

`idyll lsp` publishes each open file's lints with the compiler's
diagnostics, and offers their fixes as quick fixes (docs/EDITOR.md,
section 4).

## Where it lives

The rules are `compiler/idyllic-lint`, beside `idyllic-format`, whose
lossless tree they read: the parser turns `if` into `case` and keeps no
comments, so an `if` chain and a hand-written `case` look the same to it.
A rule that needs names or types asks for them through `Facts`: `idyll
lint` analyses a file's package only once a rule asks, and the language
server answers from the package it has analysed, while the file is as it
was then.
`idyll-driver/src/lint.rs` is the command, and the language server calls
the same crate.

IdyllBoot/ has no lossless tree or formatter yet, so the linter is Rust only
for now; it is held to golden tests so that IdyllBoot/ can port it once it has
a formatter. IdyllBoot/'s parser refuses `@allow`, which it will need to
pass over as the Rust one does.
