# What IdyllBoot/ needs for `Std.Collections.Mut`

(For the port only: this file goes before the branch merges.)

This branch is on top of the prelude's (`docs/BOOT_PRELUDE.md`), so that list
comes first. It moves two of Std's modules and adds two. Nothing in the
language, the checker or the lowering changes, and no native is renamed.

## `src/StdSources.idl`

The one change that is needed. IdyllBoot/ does not build without it, since the
files it reads in have moved. These two lines go:

```idris
("Collections.HashTable", includeStr "../../lib/Std/src/Collections/HashTable.idl") ::
("Collections.MArray", includeStr "../../lib/Std/src/Collections/MArray.idl") ::
```

and these four come where `Collections.MArray` was, after `Collections.Map`,
which is their place in `MODULES`' order:

```idris
("Collections.Mut.Array", includeStr "../../lib/Std/src/Collections/Mut/Array.idl") ::
("Collections.Mut.HashMap", includeStr "../../lib/Std/src/Collections/Mut/HashMap.idl") ::
("Collections.Mut.UnionFind", includeStr "../../lib/Std/src/Collections/Mut/UnionFind.idl") ::
("Collections.Mut.Vector", includeStr "../../lib/Std/src/Collections/Mut/Vector.idl") ::
```

## What stays as it is

- The mutable array's natives keep their names, `MArray`, `marrayNew` and the
  rest, so `Natives.idl`, `Elab.idl` and `Lower.idl` need nothing.
  `Std.Collections.Mut.Array`'s `Array` is a synonym of `MArray`, as
  `Std.St`'s `StArray` is.
- That module declares an `Array` while the prelude gives another, and names
  the other `P.Array`, by a `use Std.Collections.Array as P`.

## Not needed for the comparisons

An error between two types of one name, both from one package, now gives
their full paths:

> `Vector` is two types here: the one expected is
> `Std.Collections.Vector.Vector`, this one `Std.Collections.Mut.Vector.Vector`

It was "from `Std`, this one from `Std`". It is a help line of `Mismatch` and
`BinderMismatch` (`homes_of` in `idyllic-typecheck/src/lib.rs`), which
IdyllBoot/ does not have in either form yet. The linter's `pipe` rule changed
too, and is not ported.
