# Codata and copatterns

A `codata` type is declared by its *destructors*, what can be observed of a
value, where a `data` type is declared by its constructors. A value says
what each observation gives, by a `cocase` or by copattern equations.

*Built, in the Rust compiler and the reference interpreter
(`compiler/idyllic/tests/codata.rs`, `idyll-eval/tests/codata.rs`), but for
what [Not built](#not-built) lists. IdyllBoot/ has none of it yet:
[CODATA-PORT.md](CODATA-PORT.md) says what it needs, file by file. The code's
comments call the Core form and copatterns Phase B, and productivity Phase
C.*

## What is built

The example the design started from, a tree known only by how it is walked:

```idris
codata TreeVisitor (a : Type) where
  VisitLeaf : TreeVisitor a -> Int -> a
  VisitBranch : TreeVisitor a -> a -> a -> a

codata Tree : Type 1 where
  Walk : Tree -> {a : Type} -> TreeVisitor a -> a

leaf : Int -> Tree
(leaf x).Walk v = v.VisitLeaf x

branch : Tree -> Tree -> Tree
(branch l r).Walk v = v.VisitBranch (l.Walk v) (r.Walk v)

summing : TreeVisitor Int
summing =
  cocase
    VisitLeaf n -> n
    VisitBranch a b -> a + b

(branch (leaf 1) (branch (leaf 2) (leaf 3))).Walk summing
```

which is `6`. And streams, which need nothing said of their recursion:

```idris
codata Stream (a : Type) where
  Head : Stream a -> a
  Tail : Stream a -> Stream a

nats : Int -> Stream Int
(nats n).Head = n
(nats n).Tail = nats (n + 1)

ones : Stream Int
ones =
  cocase
    Head -> 1
    Tail -> ones
```

The surface:

- **Destructors are upper case**, as constructors are, and live under
  their type: `Tree.Walk`, `use Tree.*`. A projection takes an upper-case
  name after the `.`, `t.Walk v`. A destructor is a function too:
  `Stream.Head s`, or `Stream.Head` passed on.
- **`cocase`** is a keyword with a layout block of alternatives, `D x ->
  e`. `codata` and `cocase` are reserved words.
- **Copattern equations** project after a closing parenthesis,
  `(f p).D x = e`, nesting `((f p).D x).E y = e` or chaining
  `(f p).D.E y = e`; and a definition of no arguments projects its own
  name, `ones.Head = 1`. A dot pattern, `.e`, can't be confused with one: a
  copattern's `.` follows `)` or starts the equation's name.
- **The value observed is the first explicit argument** of each
  destructor's type, used at most once (`[0..1]`) unless it says
  otherwise, `(self : [g] T a) -> ..`; a later destructor's type may
  observe an earlier one, `Snd : (p : Sigma a b) -> b p.Fst`. What follows
  it may have effects, `Next : Gen a -> a ! Console`, which are whoever
  observes it's.
- **A destructor that binds a type makes its codata type large**
  (`Type 1`), inferred when no kind is given, so a `Tree` can't go in a
  `List`. There is no impredicativity: `tests/universes.rs` holds codata to
  what it holds data to.

## How it works

- **Core**: `Cocase` (a method for each destructor) and `Proj` (a
  destructor applied), with `Elim::Proj` on neutral values. Conversion
  compares two `cocase`s method by method, and a `cocase` with anything
  else by observing the other side (lazy eta, never by type). A
  definition by copatterns unfolds only under a projection it has a
  method for, so `(nats n).Tail` and `nats (n + 1)` are convertible and
  `nats n` is never unfolded on its own.
- **Matching**: copatterns are a *result split* in the case-tree
  elaborator: one method per destructor, each checked against the
  destructor's type at the value built so far; the methods' usages are
  joined as a `case`'s branches are, so a linear variable is used once in
  each. A missing destructor is "not every destructor is defined" and names
  it; a codata type with no destructors has one value, the empty `cocase`.
- **Positivity**: a codata type must occur strictly positively in its
  destructors' types after the value.
- **Productivity** (Phase C): each definition has one more slot in the
  size-change test, `Obs`, how many more times what it gives is observed.
  The walk of a body keeps a *credit* where what a term gives is what the
  definition gives: 0 at the top, one more inside a `cocase`'s method,
  one less under a projection, kept through a `case`'s alternatives, a
  `let`'s body, a lambda and a constructor's fields, and none in an
  argument to anything else or a `case`'s scrutinee. A call made at a
  credit above 0 has `Obs` smaller, at 0 the same, else unknown. So
  `(nats n).Tail = nats (n + 1)` and `ones = cocase { Head -> 1; Tail ->
  ones }` are accepted with nothing said; `bad.Head = bad.Head`, `box.Unbox
  = box.Unbox` and `(skip n).Tail = (skip (n + 1)).Tail` are refused, "no
  round calls it under more destructors than observe what it gives"; and
  `Tail -> smap f nats` is unknown, as `smap` may observe it as often as it
  likes. Rounds that observe mix with rounds that make an argument
  smaller (`zigzag`). A group seen to end this way is transparent, and,
  its case tree being a result split, unfolds only under a projection it
  has a method for (Agda's rule): `(nats 0).Tail` is `nats 1` in a type,
  `ones.Tail` is `ones`, and `nats 0` is never unfolded, so conversion
  stays decidable; two definitions of one stream are not convertible.
- **`Div` and `@terminating`** stay the way out for what is not
  productive. A method whose destructor's type says `! Div` where the
  method's own lambdas get to runs only where `Div` is allowed, as a
  lambda whose own type says so does: a group not seen to end is seen again
  with what such methods and lambdas do left out, and is accepted, opaque,
  if it ends then (`(spin n).Tail = (spin (n + 1)).Tail` at `Tail : Lazy a
  -> Lazy a ! Div`); the head is still a value. A definition vouched for by
  `@terminating` is opaque too.
- **Lowering**: a codata value is one Cut `cocase` with a method per
  destructor in declaration order; a projection is a method call. A
  method takes no parameters and one continuation; a destructor that takes
  arguments has a method that returns a closure, and a type-binding one a
  generic closure (the `#genericN` scheme lambdas over types use). The
  reference interpreter (`idyll-eval`) runs codata too.
- **Tooling**: the formatter, the VS Code grammar and keyword completion
  know the new forms. TUTORIAL.md has a section, "Codata and copatterns".

## Not built

- **Productivity through a function**: a call given to a function that
  is not a constructor, `Tail -> smap f nats` or `1 + (down n).Head`, is a
  round with nothing known of its observations. Sized types would see
  more; they are not planned.
- **A copattern definition with `with`**, `(f n).Head with e`, is a parse
  error. Equations for *different* cases may be plain or copatterns, `f 0 =
  ones` and then `(f n).Head = n`; mixing the two for one case is an error,
  "an argument where a destructor is observed".
- **A type variable generalised before the value** in a destructor's
  signature: it must be bound after it, `{b : Type}`.
- **Indexed codata**, `codata V : Int -> Type`: a codata type takes
  parameters only.
- **Extraction** refuses a codata value.
- **IdyllBoot/**: see [CODATA-PORT.md](CODATA-PORT.md). Until it is ported, no
  codata program is in the shared corpus or in TUTORIAL.md's sessions.

## Why it is a Core form

A tree given by its walk can be written with no codata at all, as a `data`
type or a record of one function field. Codata could have been sugar for
that. It is a form of its own for three things the encoding can't give:

1. **Productive corecursion.** A record's fields are values, worked out
   when it is made, so `nats` has to put its tail behind a `() -> ..`, and
   the termination checker, which knows nothing of who calls a function put
   in a constructor, refuses it.
2. **Linear variables shared between observations.** Only one method of
   a codata value runs, so its methods are counted as a `case`'s branches
   are. A record of functions is counted as a constructor's fields, all of
   them used:

   ```idris
   codata Choice where
     Left : Choice -> () -> Int
     Right : Choice -> () -> Int

   pick : (x : [1] Int) -> Choice
   pick x =
     cocase
       Left _ -> x
       Right _ -> x + 1
   ```

   is accepted, and the record `Choice { left = \_ -> x, right = \_ -> x +
   1 }` is "x has grade 1, but is used 2 times".
3. **One object for each value.** Glade and Silo hold an object as a
   method table and what it captured, so a value with four destructors is
   one allocation, where a record of four functions is the record and four
   closures.

Encoding a codata type as a function from an enumeration of its
destructors, `(d : TD) -> F d`, would have given it eta and the counting
for nothing. It breaks on a destructor whose type observes an earlier one,
where `F` would have to mention the value itself.

## What stands beside it

- **Records** are data: they are built from values, and `p.x` reads one
  back. A record of functions is close to an object, but each function is a
  closure of its own.
- **Traits** are records, so an instance builds a dictionary of values. A
  dictionary could be codata, which would spare instances the lambdas that
  keep them from needing themselves; nothing does this yet.
- **`Std.Stream`** is push-based: a producer `yield`s, and its consumers
  are handlers. A codata `Stream` is the pull-based dual, asked for what is
  next. It suits proofs about infinite objects, and is no replacement.
- **Handlers and closures** are codata in Cut already: a function is an
  object with one method, `apply`, and a resumption one with `resume` as
  well. That is why the runtimes needed nothing new.
- **Equality.** Two definitions of one stream are not convertible. That
  they agree on every observation is a proof, and the type of such proofs
  is codata too:

  ```idris
  data Eq (a : Type) (x : a) : a -> Type where
    Refl : Eq a x x

  codata Bisim (a : Type) (s : Stream a) (t : Stream a) where
    Heads : Bisim a s t -> Eq a s.Head t.Head
    Tails : Bisim a s t -> Bisim a s.Tail t.Tail

  ones2 : Stream Int
  ones2.Head = 1
  ones2.Tail = ones2

  same : Bisim Int ones ones2
  same.Heads = Eq.Refl
  same.Tails = same
  ```
