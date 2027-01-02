# Idyll style

How Idyll code in idyll-org is written. It has two parts:

1. **What `idyll fmt` does.** Run it, and the layout is settled. In this
   repository, CI fails on any `.idl` file it would change.
2. **What `idyll fmt` can't decide.** The formatter only moves the space
   between tokens. It never adds, removes or reorders a token, so it can't
   turn one way of writing something into another. Those choices are the
   writer's, and the rules for them are here.

Each rule says where it came from. A rule marked *Chris* is a decision of
the project's author, with its date.

Agents working in any idyll-org repository read this file before writing
Idyll code, and run `idyll fmt` before every push (see
[For agents](#for-agents)).

## 1. What `idyll fmt` does

`idyll fmt [--check] [--stdout] [paths]` sets files out in place. A
directory means every `.idl` and `.lidl` under it, and `--check` changes
nothing and fails if a file would change. `idyll-fmt FILES... [--check]` is the same
program. The rules are `compiler/idyllic-format/src/style.rs`, and its
tests in `compiler/idyllic-format/src/lib.rs` show each one.

A literate module (`.lidl`, [LITERATE.md](LITERATE.md)) is set out a code
cell at a time, each cell as if it were a file of its own; its prose, run
cells and sketches are left as they are, and so a declaration is kept in
one cell rather than split across two.

Formatting never changes what a program means. The formatted text is read
again, and if its tokens differ from the source's in any way, that item is
kept exactly as it was written. A program with errors is left alone.

### Lines and levels

A line is at most 100 columns, and a level is two spaces.

### Blocks

A block's items each start a line of their own: after what opens the block
if the whole block fits there, and under it a level in if not. This holds
for `case ... of`, `handle ... with`, `where`, and a `with`'s equations.

A `let` that fits on one line, `in` and all, stays on one. One that does
not keeps its first binding on the `let`'s line and puts each binding after
it on a line of its own, under the first, at its column. Its `in` goes
under the `let`. (*Chris*, 2026-12-24.)

```idris
x = let a = 1 in a

y =
  let a = 1
      b = 2
  in a + b
```

A block of declarations (`where`, a `data` type's constructors in `where`
form, `effect`, `trait`, `instance`, `module`) is always under what opens
it, a level in.

```idris
effect Ask where
  ask : () -> Int
```

A `case` or `where` block that something else follows on its line ends
that line, since anything after it would be read as part of its last item.
So `if c then case x of Just y -> y else 1` becomes:

```idris
f c x =
  if c
    then case x of Just y -> y
    else 1
```

### Bodies and guards

A body goes after its `=` or `->` if it fits, and under it a level in if
not. Guards go a line each, a level in.

```idris
abs n
  | n < 0 = 0 - n
  | otherwise = n
```

An `if` that does not fit on one line puts `then` and `else` a line each, a
level in.

### Pipe chains

A chain of `|>` steps (or of `<|` steps) that fits on one line stays on
one. One that does not puts the value alone on its first line and each
step on a line of its own, a level in, its operator first. A chain inside
brackets (an argument, an operand, a list's item) and one that mixes other
operators with the pipes are left as they were written.
(*Chris*, 2026-12-24.)

```idris
long xs =
  xs
    |> filter (\x -> x % 2 == 0)
    |> map (\x -> x * x * x * x + 1)
    |> map (\x -> x + 1000000)
    |> map (\x -> x + 1)
    |> sum
```

### Signatures

A signature that fits on one line stays on one. One that does not is set
out an entry a line: the name alone, the colon three spaces in, each arrow
two spaces in, so every type starts in the same column. The result is last,
with its effects. (*Chris*, 2026-10-16, ROADMAP's principles.)

```idris
compose
   : {a b c : Type}
  -> {r s : Grade}
  -> ((y : [s] b) -> c ! e)
  -> (g : [s] ((x : [r] a) -> b ! e))
  -> (x : [s * r] a)
  -> c ! e
compose f g x = f (g x)
```

A constructor's type in a `where` block breaks the same way, a level in, so
no line of it sits in the next constructor's column.

### Data types, records and values

A data type's constructors go on the line of the type if they fit, and a
line each if not, with `=` before the first and `|` before the rest. A
constructor's fields go on its line if they fit, and a line each, a level
in, if not. A field such as `(Int -> Int)` is never broken while the
constructor can be broken between fields.

```idris
data H
  = Keys (Int -> Int)
  | Other (String -> Bool) (Int -> Int -> Int) (List (Int -> String))
```

A record's fields, and the fields given to a record's value
(`P { x = 1, y = 2 }`) or a constructor's value, follow the same rule: on
one line if they fit, a line each if not.

```idris
record H = {
  onKey : Int -> Int,
  onMouse : String -> Bool,
  onSomethingElse : (Int -> Int -> Int) -> List (Int -> String)
}
```

A sequence literal, `#[a, b, c]`, fits on its line or is an item a line.
An array literal, `#[a; b; c]`, the same. A last `;` with nothing after it
is closed up to the `]`: the empty array is `#[;]` and an array of one is
`#[x;]`, never `#[; ]` or `#[x; ]` (Chris, 2026-12-26).

### Attributes

An attribute goes on a line of its own, above what it is on (*Chris*,
ROADMAP's principles). There are two exceptions. An attribute on a
constructor that a derive reads, like `@token("+") Plus`, stays in front of
it, and a `use` that is given on is written `@pub use M (x)`, on one line
(*Chris*).

```idris
@pub
@terminating
x : Int
x = 1
```

### Comments and blank lines

Comments stay where they are. Several blank lines in a row become one.

### Kept as written

A string with holes (`"${x}"`), a macro's call (`name!(..)`) and a pattern
macro's declaration (`macro name where`) are kept exactly as written, since
their insides are not ordinary terms. Lay them out by hand.

## 2. What `idyll fmt` can't decide

`idyll fmt` keeps every token you wrote. If the code is shaped wrong, it
lays out the wrong shape neatly. These rules cover that.

### One `let` block, not a chain of `let ... in let`

*Chris*, 2026-12-24.

`let` opens a layout block, so several bindings go in one block with one
`in`. Don't write a `let ... in` for each binding.

Before:

```idris
join f ri rj (Forest parents sizes values parts) =
  let si = V.getOr 1 sizes ri
  in let sj = V.getOr 1 sizes rj
  in let top = if si < sj then rj else ri
  in Forest (V.set parents top top) (V.set sizes top (si + sj)) values (parts - 1)
```

After:

```idris
join f ri rj (Forest parents sizes values parts) =
  let si = V.getOr 1 sizes ri
      sj = V.getOr 1 sizes rj
      top = if si < sj then rj else ri
  in Forest (V.set parents top top) (V.set sizes top (si + sj)) values (parts - 1)
```

A later line of a block can use an earlier one: a block's declarations are
one group, and a line that binds a pattern, `(a, b) = e`, is in scope for
the lines after it (`let_lines` in `compiler/idyllic-parser/src/lib.rs`).

A step on a value takes a new name: `x = ..` and then `x = f x` in one block
is one name declared twice, and `f x` in a nested `let x = f x` is that same
`x`, a recursion.

Keep a separate `let` only where one block can't say it:

- **Capture.** A block's declarations are one recursive group, so every
  line sees every name the block binds. If an earlier line uses an outer
  name (a parameter, or a type variable in its signature) and a later line
  binds that same name, joining them makes the earlier line see the inner
  one. Rename the inner binding if you can; if not, nest the `let`.
- **Unboxing**, `let [x] = e in ...`, which takes a single binding.

### Guards over `if` and `case`

*Chris*, 2026-12-23: "In general I think guards should be preferred if
you can make something a clean top-level definition".

When a definition with parameters has a whole body that is an
`if ... then ... else` (or a chain of them, or a `case` on `True` and
`False`), write it with guards, `otherwise` last.

Before:

```idris
make n x = if n < 1 then empty else Forest (V.range 0 n) (V.replicate n 1) (V.replicate n x) n
```

After:

```idris
make n x
  | n < 1 = empty
  | otherwise = Forest (V.range 0 n) (V.replicate n 1) (V.replicate n x) n
```

A `case` alternative whose whole body is such a chain takes guards of its
own the same way:

```idris
f m =
  case m of
    Just n
      | n < 0 -> 0
      | otherwise -> n
    Nothing -> 0
```

An `if` or `case` inside a larger expression stays. A `where` that binds a
value costs nothing extra under guards that end in `otherwise`: the value is
worked out once, before the first guard. (Guards that can all fail fall
through to the next equation, and work it out again in each guard tried.)

### `use` a path you need more than once

*Chris*, 2026-12-21.

When a file names something by its full path more than once, `use` the
module instead: bring the names into scope, or give the module a short
alias.

Before:

```idris
allPositive xs = Std.Collections.Array.all (\x -> x > 0) xs
anyNegative xs = Std.Collections.Array.any (\x -> x < 0) xs
```

After:

```idris
use Std.Collections.Array (all, any)

allPositive xs = all (\x -> x > 0) xs
anyNegative xs = any (\x -> x < 0) xs
```

or `use Std.Collections.Array as A`, then `A.all` and `A.any`. Both forms
are used in Std:

```idris
use Std.Collections.Vector (Vector)
use Std.Collections.Vector as V
```

A path written once may stay a full path.

### Import a derive by its own name

*Chris*, 2026-12-25: derives import as they do in Rust.

`use` the name written in `@derive`, not the function that writes the code.
A package gives its derives at its root, with `@pub use` if they are written
in another of its modules.

Before:

```idris
use Scythe.Derive (deriveLexer)

@derive(Lexer)
data Token = @token("+") Plus
```

After:

```idris
use Scythe (Lexer)

@derive(Lexer)
data Token = @token("+") Plus
```

The function is marked with the name: `@derive_macro(Lexer)` over
`deriveLexer : Data -> List Decl ! Elab` ([ELAB.md](ELAB.md)).

### Constructors are not prefixed

*Chris*, 2026-10-02 and 2026-10-16 (ROADMAP's principles), and again
2026-12-23.

Constructors are namespaced under their type, so they don't repeat it.
Write `Term.Var`, or `Var` after `use Term.*`, never `TermVar`, `TVar` or
`MkTerm`. A constructor may share its type's name (`Pair`, made by `Pair`).
This is about constructors only: a type's own name may keep a prefix.

Before:

```idris
data Vis = VPub | VPriv
```

After:

```idris
data Vis = Pub | Priv

use Vis.*
```

### Codata destructors are upper case

*Chris*, 2026-12-23.

A `codata` type's destructors are written in upper case, and so are their
uses: `v.VisitLeaf x`, and in a copattern `(leaf x).Walk v = ...`
([CODATA.md](CODATA.md)).

### Packages, and their directories, are PascalCase

*Chris*, 2026-12-24.

A package's name is PascalCase, because it is the first segment of a `use`
path: `MiniML`, `RockPaperScissors`, `UnicodeWidth`. So is the directory
that holds it, wherever a repository chose that directory's name:
`examples/MiniML/`, never `examples/miniml/`. Usually the directory is the
package's own name, as Idyll's examples are; a shorter one, like Lingua's
`examples/Calc/` for its `Calculator`, is fine as long as it's PascalCase.

An initialism keeps its capitals: `MiniML`, not `MiniMl`. A run of
capitals is fine anywhere after the first letter, and the build only
asks that a name start with a capital and hold nothing but letters and
digits. (`idyll init` suggests `MiniMl` for a directory called `mini-ml`,
since it can't tell an initialism from a word; write `--name MiniML` if
that's what you mean.)

Unlike the other rules here, the build enforces this one. A manifest whose
`name` isn't PascalCase is an error, and so is a package directory inside
a git repository, below its top, that isn't. The top of a checkout and a
directory outside any repository are left alone, since whoever cloned or
made them chose their names, and so is anything fetched as a git
dependency. So is a path dependency in another repository than the package
being built (*Chris*, 2026-12-29), as a game's scripts depend on Mira's
`bindings/idyll`: its name was chosen there, where the build can't rename it.

### A type names an argument only when it uses the name

*Chris*, 2026-12-24.

In a function type, write `(x : a) -> b` only when a later part of the type
mentions `x`, as `(n : Nat) -> Vec n a` does. Otherwise write `a -> b`. A
name nothing refers to tells the reader nothing, and two arguments that
happen to share a name, like the `x` of `f`'s type and the `x` after it
below, read as if they were linked.

Before:

```idris
both : {a : Type} -> (f : ((x : a) -> (y : a) -> a)) -> (x : Maybe a) -> (y : Maybe a) -> Maybe a
```

After:

```idris
both : {a : Type} -> (a -> a -> a) -> Maybe a -> Maybe a -> Maybe a
```

This is about explicit arguments, in parentheses. It doesn't touch:

- an implicit or `auto` binder, `{a : Type}` or `{auto d : Show a}`: its
  name is in scope in the equations too, so it may be used there;
- a binder with a grade, `(x : [0] a)`: the grade needs the parentheses,
  and Idyll has no way to write one without a name.

`idyll lint`'s `unused-binder` rule finds these and drops the names.

### Several traits are a list

*Chris*, 2026-12-26.

When a type wants more than one trait, write them as one list, in parentheses
with commas between them, and not as a chain of `=>`.

Before:

```idris
sumText : {n : Type} -> Num n => Display n => List n -> String

instance Hash a => Hash b => Hash (a, b) where
```

After:

```idris
sumText : {n : Type} -> (Num n, Display n) => List n -> String

instance (Hash a, Hash b) => Hash (a, b) where
```

The two mean the same: a list is read as the chain of its traits, in order,
so an argument given by hand (`@{d}`) is given in the same place either way.
It goes wherever a constraint can: a signature, an instance's head, a trait's
superclasses. One trait alone takes no parentheses, `Display a => a ->
String`.

### `[]` is written only where it says something

*Chris*, 2026-12-25.

The grade `[]`, any number of times, is what most binders have when they say
no grade. Write it only where leaving it out would give the binder another
grade.

Before:

```idris
sieveFrom : (n : [] Int) -> (i : [] Int) -> StArray Bool -> StArray Bool
```

After:

```idris
sieveFrom : Int -> Int -> StArray Bool -> StArray Bool
```

Its body uses `n` and `i` several times, so both are `[]` either way. These
do say something, and stay:

- a parameter that its definition uses at most once, as the accumulator of a
  loop often is: with no grade it would be `[1]` or `[0..1]`, a different
  type. That type is the more useful one to a caller, so keep `[]` only if
  you mean to promise no more than it does;
- an implicit argument, `{n : [] Nat}`, which is erased without it;
- a constructor's own field, which is `[1]` without it;
- the value a codata destructor observes, which is `[0..1]` without it;
- any binder in a `@linear` module, which is `[1]` without it.

`idyll lint`'s `default-grade` rule finds the ones that say nothing: it asks
the checker, so it knows what each body does.

### Pipes for a chain of calls on one value

*Chris*, 2026-12-24: "where you have some data and you want to call
successive functions on it like OO languages have `.` chains".

`x |> f` is `f x`, and `f <| x` is `f x` too (the prelude's, both looser
than every other operator). When a value goes through one function after
another, write the value first and pipe it through them, so the steps read
in the order they happen.

Before:

```idris
sumOfEvenSquares : List Int -> Int
sumOfEvenSquares xs = sum (map (\x -> x * x) (filter (\x -> x % 2 == 0) xs))
```

After:

```idris
sumOfEvenSquares : List Int -> Int
sumOfEvenSquares xs = xs |> filter (\x -> x % 2 == 0) |> map (\x -> x * x) |> sum
```

Each step is given the value as its last argument, so a step can be a
function given the rest of what it takes, as `filter (\x -> ..)` is. A
chain too long for its line puts each step on a line of its own (see
[Pipe chains](#pipe-chains)):

```idris
build : () -> Result String Output ! Process
build () =
  command "make"
    |> withArgs #["-j", "4", "--keep-going"]
    |> withEnv "CC" "clang"
    |> withDir "build"
    |> runCommand
```

`<|` saves the parentheses around a last argument that is a long
expression:

```idris
report : List Int -> () ! Console
report xs = putStrLn <| "even squares: " ++ showInt (sumOfEvenSquares xs)
```

Keep the nested calls where a pipe doesn't help:

- **One or two calls.** `showInt (length xs)` stays as it is; `xs |> f` for
  a single `f xs` adds nothing.
- **The value isn't every step's last argument.** Piping it would need a
  lambda for each step; give the steps names in a `let` block instead.
- **Both pipes in one expression.** Don't mix `|>` and `<|`.

In a small function whose argument is only the chain's start, go one step
further and leave the argument out: `sumOfEvenSquares = filter (\x -> x % 2
== 0) >> map (\x -> x * x) >> sum` (see
[Point-free](#point-free-for-a-small-function-that-only-pipes-its-argument)).

A function written to be piped takes the value it works on last, as Std's
`map`, `filter` and `foldl` and `Std.Process`'s `with..` builders do.

A pipe costs nothing at run time: `x |> f` is compiled as the call `f x`
(idyll-org/idyll#219). `idyll lint`'s rule `pipe` finds a chain of three or
more nested calls and rewrites it (docs/LINT.md).

### Point-free for a small function that only pipes its argument

*Chris*, 2027-01-01: "in small functions like this we should prefer
point-free style to the pipes. Pipes should be present where a name makes
it more clear or is already required."

`f >> g` is the function that calls `f` and then `g` on what `f` gave
(`\x -> x |> f |> g`), and `g << f` is the same function written the other
way round (Std's `Function`, in the prelude). When a small function only
pipes its last argument through a few steps, leave the argument out and
compose the steps with `>>`, in the order the pipe had them.

Before:

```idris
vertices : {a : Type} -> Graph a -> List Int
vertices g = g |> size |> below |> arrayToList
```

After:

```idris
vertices : {a : Type} -> Graph a -> List Int
vertices = size >> below >> arrayToList
```

The arguments before the last stay named, as the steps use them:

```idris
sortVectorBy : {a : Type} -> (a -> a -> Ordering) -> Vector a -> Vector a
sortVectorBy cmp = V.toList >> sortBy cmp >> V.fromList
```

Keep the pipe, and the name, where the name is needed or says something:

- **The argument is used again**, in a step or after the chain.
- **The chain doesn't start with the argument**: `range 0 n |> ..` or
  `command "make" |> ..` starts with a value made from it.
- **The function isn't small**: a chain that needs a line for each step,
  or whose steps are lambdas with logic in them, reads better with the
  value named at its head.
- **A pattern takes the argument apart**: `f (Pair a b) = ..` has no
  argument left to drop.

Write `>>` rather than `<<`, so that the steps read in the order they run,
as a pipe's do, and don't mix the two in one expression.

### Attributes on their own line

As in section 1: `@pub` above the declaration, not in front of it on its
line, but for `@pub use`. The formatter moves it, but write it that way to
begin with.

## For agents

Before you write or change Idyll code in any idyll-org repository:

1. Read this file.
2. Write to section 2's rules. The formatter won't catch a chained `let`,
   an `if` that should be guards, a repeated full path, a prefixed
   constructor, a name a type never uses, a chain of `=>` that should be a
   list, a `[]` that says nothing, nested calls that should be a pipe or
   a small function's pipe that should be point-free.
   `idyll lint` finds some of these ([LINT.md](LINT.md)).
3. Run `idyll fmt` on every `.idl` file you changed, and
   `idyll fmt --check` on the repository, before every push.
4. When Chris decides a new style rule, add it to section 2 with the date,
   in the same PR as the code that follows it.

`IdyllBoot/` follows this guide too. Its changes belong to the bootstrap's own
work, so tell that work about a rule rather than rewriting `IdyllBoot/` from
somewhere else.
