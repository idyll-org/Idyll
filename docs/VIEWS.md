# Views, `with`, and `@match_pattern`

Haskell's pattern synonyms give a pattern a name. In a dependently typed
language there are two better things to have, and Idyll has both instead:

- **Views**, as in Idris and Agda: a function that says something about its
  arguments in an indexed type, and `with`, which matches on what it says.
  Matching on the view refines the arguments' types, and the view's
  constructors are what coverage is checked against.
- **Definitions a pattern may name**, as Lean's `@[match_pattern]`: an
  ordinary definition, marked `@match_pattern`, that a pattern may use; the
  checker unfolds it to the constructors it is made of, so the pattern is
  checked, and covers what it covers, as if it had been written out.

Neither is a feature of its own beside the match compiler: a `with` is more
matching, and a definition a pattern names is a pattern by another name.
The pattern macros of the macro layer ([MACROS.md](MACROS.md)) still name a
pattern by its syntax; what they write is checked only once written, and so
can have no coverage or types of its own.

What is built: both, in the Rust compiler (`compiler/idyllic/tests/views.rs`),
the formatter, and the tutorial; and both in IdyllBoot/, but for a formatter,
which it has none of yet (see the end).

## Views and `with`

```idris
data Parity : Nat -> Type where
  Even : (k : Nat) -> Parity (double k)
  Odd : (k : Nat) -> Parity (S (double k))

parity : (n : Nat) -> Parity n
parity Z = Even Z
parity (S Z) = Odd Z
parity (S (S n)) with parity n
  ... | Even k = Even (S k)
  ... | Odd k = Odd (S k)

half : Nat -> Nat
half n with parity n
  half .(double k) | Even k = k
  ... | Odd k = k
```

`f ps with e` checks `e` where the names `ps` bind are in scope, and the
equations under it, a block of their own, each match what `f ps` matched and,
after a `|`, what `e` is. An equation under a `with` is written two ways:

- `f qs | p = ..`: its own patterns for `f`'s arguments, which may say more
  than `ps` did (a dot pattern, `.(double k)`, for what matching `p` taught
  the checker), then the pattern for `e`. Under `with`s nested `d` deep, it
  gives `d` patterns after its own, one for each, `f a b | True | False`.
- `... | p = ..`: the equation above's patterns, again, as they were (and
  its `with` patterns, if it is under a `with` itself), then the pattern for
  `e`.

Its right-hand side is anything an equation's is: `= e`, guards, `where`,
`impossible`, or a `with` of its own. A guard comes after the `with`
patterns, and the parser tells them apart by counting: an equation `d` deep
has exactly `d` `| p` before its right-hand side.

**What `with` does.** `e` is matched as a `case` matches its scrutinee:

- A variable, `with b`, is matched where it is. What its equations learn of
  it, everything that mentions it learns: the goal, and the types of the
  other variables (`check b p with b` with `p : Eq b True` needs no
  `False` case).
- Anything else becomes a new variable, `w`, and the goal has `w` wherever it
  had `e` (Agda's *abstraction*: `decide n with isZero n` with the goal `Dec
  (isZero n)` gives `Dec True` and `Dec False` in its two equations). Only
  the goal is abstracted, not the types of the variables before it; where
  that matters, match on a variable, or on a view, whose indices say what
  the variables are.

Matching `w` against a constructor unifies the constructor's indices with
its type's, as any split does (`matching.rs`): `Even k : Parity (double k)`
against `w : Parity n` defines `n` as `double k`, in the goal and in every
other variable's type. That is what makes a view a view.

**Coverage.** The equations under a `with` cover its cases among
themselves: a case none of them matches is missing, and is reported as the
patterns it would take (`missing: _ False`), even if an equation after `f ps`
would have matched it. An equation that no case reaches is unreachable, as
anywhere.

**Grades and termination.** `e` is a scrutinee, graded as a `case`'s is: what
it uses, it uses as often as its equations use what it matched. A variable
used by `e` and by an equation's right-hand side is used by both
(`(n : [1] Nat)` cannot be given to `isZero n` and returned too). A recursive
call under a `with` is held to the termination checker as any is: in
`parity`, `n` is a field of the argument, so `parity n` is smaller.

**Layout.** `with` opens a block, as `where` and `of` do, but an equation's
`with` has its scrutinee on its line: the block opens at the first token of
the next line. A `with` is an equation's when it is not the first thing on
its line, no `handle` waits for it since the last line at the margin, and
nothing before it on the line is `=`, `->` or `<-` or leaves a bracket open.
Anything else is a handler's. The scrutinee is one line; braces after it,
`f n with g n { .. }`, write the block out by hand.

### How it is built

- **Layout** (`idyllic-layout`): `equation_with` and `mark_equation_with`
  above.
- **Syntax** (`idyllic-ast`): `Rhs::With(e, clauses)`, each a `WithClause`
  of `lhs` (`None` for `...`), `with` (the last pattern), and `rhs`. The
  parser builds its right-hand sides `WITH_DEPTH` (4) deep, a parser for each
  depth, so that each knows how many `| p` it takes.
- **Renamer**: each equation under a `with` becomes an `hir::Clause` whose
  patterns are its own (or, for `...`, the equation above's, renamed again)
  and then the one for `e`: `hir::Rhs::With(e, clauses)`. The names the
  equation above bound are in scope under it, though an equation rebinding
  them, as `...` does, hides them.
- **Checker** (`matching.rs`, `with_of`): where the equation above has won
  (`leaf`), `e` is inferred; a variable's slot, or a new one for `e`, is
  where the last patterns are matched; each equation's other patterns are
  matched against the slots its patterns were matched against (each
  problem's `tops`), an implicit `{p}` against an implicit pattern of the
  equation above's, which it may leave out; and the equations are matched as
  a definition's of their own (`run_match`). The Core is `let _ = e in` the
  case tree, which needs nothing new from the lowering or the runtimes.
- **Formatter**: `WithRhs`, `WithClause`, `Ellipsis` and `WithPat` nodes; the
  equations a line each, a level in.

## `@match_pattern`

```idris
@match_pattern
two : Nat
two = S (S Z)

@match_pattern
succ2 : Nat -> Nat
succ2 n = S (S n)

name : Nat -> String
name Z = "zero"
name (S Z) = "one"
name two = "two"
name (succ2 n) = "many"
```

`@match_pattern` goes on a definition's signature, as `@hint` does. The
definition is an ordinary one, used in expressions as any is; and a
pattern may name it, by itself (`two`) or applied to patterns for its
explicit arguments (`succ2 n`, `single x`, `M.two`). Matching unfolds it:
its value, under its arguments, has to be made of constructors, literals
and those arguments, each explicit one at most once, and the pattern is
that, with the patterns given where the arguments are. So `name two` is
`name (S (S Z))`, and coverage counts it so; without the last equation, the
case `S (S (S _))` would be missing.

A lower-case name in a pattern is a definition `@match_pattern` lets a
pattern name when that is what the name means where it is written, and a
new variable otherwise: a local variable of the same name hides the
definition, as it would in an expression (Lean's rule). A lower-case name
applied to patterns, `(succ2 n)`, parses as such a pattern wherever a
constructor applied to patterns does.

The errors: a definition that unfolds to something else (`bump n = n + 1`:
`+` is no constructor), one whose pattern gives an argument it never
unfolds to anything but `_` (`first x y = x` matched as `first x y`), and a
pattern with the wrong number of arguments. The equation is then set aside,
as one with the wrong number of patterns is, so nothing else is said of it.

### How it is built

- **Parser**: the attribute; a lower-case or qualified name applied to
  patterns is `Pat::Con` (the renamer tells what it is); `M.two` alone is
  `Pat::Con` too.
- **Renamer**: `Module::match_patterns`, the package's and its
  dependencies' (`PackageNames::match_patterns` carries them to dependents,
  and from one part of a REPL session to the next); a `Pat::Bind` whose name
  means one of them is a `PatKind::Con` of it. The SCC pass already counts a
  constructor pattern's name as a use, so the definition is checked first.
- **Checker** (`match_patterns.rs`): before a definition's equations, a
  `case`'s alternatives or a `with`'s equations are matched, each pattern
  naming one is unfolded: the definition's value is applied to variables
  past the end of the context, one per binder of its type, and read off as
  constructors (their parameters skipped, as a pattern skips them), literals
  and those variables. Across packages its value is the transparent
  definition's body the interface carries.

## For IdyllBoot/

IdyllBoot/ matches each of these, pass by pass (2026-12-22): every dump
`compiler/idyllic/tests/boot.rs` compares agrees on the corners of
`LEXICAL_CORNERS`, `PARSE_CORNERS`, `RENAME_CORNERS`, `SCC_CORNERS` and
`VIEW_CORNERS` that use them, and on `MATCH_PATTERN_PROGRAMS`, checked with
a package of match patterns as their dependency. The corpus has none of
them yet, and the tutorial shows both in blocks that are not sessions
(sessions would show the REPL's answers as well). What IdyllBoot/ ported:

1. **Layout** (`Layout.idl`): the equation `with` rule above, with the
   pending-`handle` count reset at each line at the margin.
2. **Parser** (`Parse.idl`, `Syntax.idl`): `Rhs.With`, `WithClause` with an
   optional left-hand side, `...` (an operator token `...`), exactly `d`
   `| p` at depth `d` (up to 4) for a spelt-out left-hand side and one after
   `...`; `impossible` after the last pattern (`... | False impossible`,
   where `False` and `True` stay literals); a lower-case or qualified name
   applied to patterns as a constructor pattern, and a qualified lower-case
   name alone; the error for an equation naming another function; and
   `@match_pattern` on signatures, in `Program.match_patterns` (and, on
   both sides, a `(match_pattern x)` line in the parse dump).
3. **Renamer** (`Rename.idl`): `...` renamed again from the equation above's
   syntax, its own scope; `Module.match_patterns` and the packages' lists; a
   name bound by no pattern when it means one of them.
4. **Checker** (`Elab.idl`, the matcher): `with_of`, `with_problems`, the
   variable case, `abstract_over` (structural equality on Core, as
   `Core`'s own `PartialEq`), `tops` on each problem, and
   `unfold_match_patterns` with its three errors.
5. **Formatter**, if IdyllBoot/ gets one: the four nodes. Not yet: IdyllBoot/ has no
   formatter.
