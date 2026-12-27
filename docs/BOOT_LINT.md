# IdyllBoot and the linter

On 2026-12-27 Chris asked that CI fail on lint warnings, so that nothing the
linter finds merges. CI runs `idyll lint --deny warnings` over all of this
repository's Idyll code, IdyllBoot/ with it: it was left out at first,
while the bootstrap work swept it, and that is done.

How IdyllBoot got there, for whoever sweeps a package as large:

1. `idyll lint --fix` and `idyll fmt`, run until nothing changed. Every fix
   it makes is safe, shown to give the same program, and kept only if the
   package still checks. Over the whole package it is slow (it checks the
   package again for each file it fixes); naming the files that still have
   fixes to make is quicker.
2. A `let` chain or an `if` chain with a comment between its parts has no
   fix: the comments were moved (to the binding or the guard they spoke
   of), and `--fix` run again.
3. `src/LexMachine.idl` is written by Scythe, and `scripts/lexer.sh` writes
   a module-wide `@allow` of the lints Scythe's output breaks under its
   header, so that `lexer.sh --check` and the linter both pass.

IdyllBoot's parser now reads past `@allow` on any item, as the Rust parser
does, so Std says `@allow("ctor-prefix")` above `data Fin` rather than
turning the rule off in its `Idyll.toml`.
