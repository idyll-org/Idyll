# Trait lists: what IdyllBoot has to match

For the bootstrap work. `(C a, D b) => t` is read as `C a => D b => t`, and a
type that wants several traits is shown with their list. The Rust side is
done, in this branch; IdyllBoot needs the two changes below. This file goes
when they are in.

## 1. Reading a list (`src/Parse.idl`, `arrow`)

What is before a `=>` is read as any term is, so a list arrives as the tuple
`tupleTerm` makes. With `Auto`, make one `Pi Nothing Auto Nothing` for each
trait in it, in order, rather than one for the tuple. The Rust is
`constrained` in `compiler/idyllic-parser/src/lib.rs`:

- `(C a) => t` is `C a => t`.
- A list in a list is flattened, on either side: `((C a, D a), E a) => t` and
  `(C a, (D a, E a)) => t` are both three constraints.
- A tuple inside a trait stays one: `(C (a, b), D a) => t` is two.
- Only `=>`: `(C a, D a) -> t` still takes a tuple.
- A comma at the end is refused, as it is in any tuple. Nothing to do.

Instances (`Items.idl`) and a trait's superclasses read their heads as
terms, so they follow from this.

## 2. Showing a type (`src/Core.idl`, `go`, the `Pi name Auto ..` clause)

The clause for a constraint (`name == "_"` and the grade `G.any`) takes the
constraints that follow it straight after, each the same kind of binder.
One alone is as it is now, its domain at precedence 1. Two or more are
`(` their domains, each at precedence 0, with `, ` between `) => ` and what
is left, at precedence 0. A binder with a name, `{auto d : C a}`, or any
other between two constraints ends the list. The Rust is `constraint` and
the arm of `Display for Core` that uses it, in
`compiler/idyllic-typecheck/src/core.rs`.

A nameless auto binder of a tuple (`pairOf`) is not a constraint and ends
the list: it is shown as the named ones are, `{auto _ : (C a, D a)} -> t`,
since `(C a, D a) => t` would be read as two. Only a name for a tuple makes
one: `Both a = (C a, D a)`, then `Both a => t`.

## What tells

`compiler/idyllic/tests/boot.rs`: the first two lines of `TYPE_CORNERS` and the
three before `"trait 3 where` in `PARSE_CORNERS` are new. The prelude, Std,
the tour and the tutorial are written with lists in this branch, so nearly
every test there fails until part 1 is in.

## Not done here, for you to choose

docs/STYLE.md has the rule ("Several traits are a list"), and `src/` has no
chain to rewrite: only the comment at `src/Items.idl:426` shows one.
