# What IdyllBoot/ needs for the prelude in Std

(For the port only: this file goes before the branch merges.)

There is no `compiler/idyllic/src/prelude.idl` any more. What every module has
in scope with no `use` is what Std's module `Prelude`
(`lib/Std/src/Prelude.idl`) gives with `@pub use`; it defines nothing. Each
definition is in the module of Std it belongs to, seven of them new:
`Collections.Sequence`, `Debug`, `Display`, `Eff`, `Num`, `Num.Sized`, `Ops`.

`compiler/idyllic/tests/boot.rs` on this branch asks IdyllBoot/ for what follows,
and fails until it does it (`cargo test -p idyllic --test boot`).

## The commands

`--prelude FILE` is gone. Every pass that took it is given Std itself, and
reads the prelude from there:

- `rename`, `scc`, `types`, `link`, `lower`, `held`: `--with _Std.txt`, always.
  A program is no longer tried after the prelude alone first and with Std
  second; it is package `Main`, and Std is its dependency.
- `--with` may be given twice: `types --with _Std.txt --with _Util.txt`
  checks a program that depends on both.
- `package`: the package named `Std` depends on nothing. Any other is given
  `--with _Std.txt` too, and depends on it.
- `types --std --with _Std.txt`: a program that is a module of a package
  called `Std`, alone in it, and whose prelude is the one in `_Std.txt`.
- Std is read with the platform alone, as before
  (`boot_reads_std_with_the_platform_as_this_compiler_does`).

## The renamer (`idyllic-rename`: `rename_part`, `prelude_module`, `prelude_scope`)

- The scopes under a module's own are two: the builtins', and the prelude's.
  The second holds the public names of the module `Prelude` of the package
  `Std`: the package's own module, when it is Std that is renamed; one of the
  part's siblings; or the dependency called `Std`. With none, it is empty.
- When `Prelude` is among the modules renamed together, its `use`s are
  resolved first, once, quietly (errors and occurrences dropped), so that the
  scope is there for the rest. Then every module's `use`s are resolved twice,
  as before, the prelude's scope worked out again before each time.
- No declarations of a prelude come first in the module, and no group of its
  is put before the package's. `Module.prelude` is that scope's names.
- What `Pair` is of a tuple, and `display`, `debug`, `==`, `<`, `fromInt`,
  `fromFloat`, `fromList` and `Eff` are of what is desugared to them, is
  looked up in those two scopes alone, in Std's own modules as well.

## The parts (`idyllic/src/parts.rs`)

- In the package `Std`, every module imports `Prelude`, whether or not it
  says so. So `Prelude`, the modules it takes names from, and those that
  they import are one part: 46 of the 76.

## The order (`idyllic-scc`)

- `early`, what every group that does not lead to it comes after, takes in
  `fromInt`, `fromFloat` and `fromList` as the prelude's scope has them,
  besides the hints and the superclass projections.

## The checker and the linker (`idyllic-typecheck`)

- Linking moves a recursive definition's `from` as it does its `lvl`: the
  prelude's pipes are looked for among the definitions before it, and those
  are Std's now, after the package's base.
- A `@native` is refused in any package but `Std`: `@native is for Std`, with
  the help `Std declares every native there is; use its`.
- `prelude_lets` is gone, as is what linking did for the prelude's own
  definitions: a linked program's `let`s are its packages', in order.
- The symbols of what the prelude gives stay `idyll:Prelude/<name>`, with
  constructors and operations under their type or effect (`Prelude/List.Nil`,
  `Prelude/Console.putStr`), though a module of Std defines them. Anything
  else of Std's is `Std/<Module>.<name>`: so the instances, and the private
  helpers that were in the prelude, are now `Std/Num.Int.digitFuel` and the
  like.
- A program is linked with Std if it uses it, as before, and also if its
  answer is to be shown (it has an expression, and no `main` was run): the
  answer is shown with Std's `showInt`.

## The lowering (`idyllic-cut/src/lower.rs`, `Typer::define_unused`)

- For speed only, now that every program is linked with all of Std: the type
  of a top-level `let` that `prune` left out is taken from the package's
  constants rather than worked out again.

## The driver

- `StdSources.idl`: no `preludeSource`; `stdSources` has the seven new modules,
  where `MODULES` in `idyllic/src/stdlib.rs` has them.
- What says that a package called `Std` is the repository's own is
  `../../compiler/idyllic/src/stdlib.rs`, not `prelude.idl` (`Graph.idl`).
- A `.idl` file given on its own (or as a dependency's path) is refused if it
  is not named as a module is, before it is read (`idyllic/src/naming.rs`,
  `refused`): `<path> is a module, and a module's name is PascalCase: rename it
  to <Name>.idl`, labelled `not PascalCase`; `rename it to a name such as
  Main.idl` where no name can be made of it. `tests/support/driver.rs` has
  cases of both.

## IdyllBoot/'s own modules

The names in scope are those there were, with the types they had, but for
eleven helpers of the prelude's that were never meant for anyone else:
`debugElements`, `debugItems`, `escapedChars`, `escaped`, `backslashed`,
`DigitFuel`, `digitFuel`, `negativeDigits`, `digitString`, `boundsOf`,
`arrayGetIf`.
