# IdyllBoot: instances named by trait and type

What `IdyllBoot/` needs to match Idyll PR 288 (branch `shared-derive`). In
the Rust compiler it is `compiler/idyllic-typecheck/src/instance_names.rs`
and its use in `check_module_as` (`lib.rs`, "an instance with no name is
called after ..").

1. **What changes.** The symbol of an instance with no name, and its line in
   the checker's dump, is `#instance@Trait-Type` rather than
   `#instance@<byte>`. The parser's key stays `#instance@<byte>`, and so do
   the parsed and renamed dumps.
2. **Where.** `Check.idl`: `bindSymbols` (for the package's own instances and
   for the prelude's, `pcSymbols`) and `bindLines`. Both have a binding whose
   `bindId` text starts with `#instance@`. The name needs its checked type,
   which `dump` reads with `recordedWithoutAround`. A module's qualifier goes
   in front as before: `Shows.#instance@App/Shows.Describe-Int`.
3. **The name**, from the instance's `Core` type:
   - Go past the leading `Implicit` and `Auto` binders.
   - Take the applications apart: the trait, then each argument, those given
     as implicit ones too. Write `#instance@`, the trait, and `-` and the
     argument for each.
   - Print with `showCore`, never as in a linear module (`lin` is `False`).
   - A declared name (`Opaque u`) is printed as its symbol, the package, `/`
     and the path: `Prelude/List`, `Util@0.1.0/Shapes.Square`. If its last
     character isn't a letter, a digit, `_` or `'`, it goes in parentheses:
     `(Prelude/List.::)`. A builtin (`Int`) has no path.
   - A variable of one of the binders gone past is `_0`, `_1`, .., numbered
     as they come from left to right in what is printed.
   - An argument goes in parentheses unless it is a name, a variable, a
     literal, `Type`, or an application whose head is one of these:
     `#instance@App/Size-(Int -> Int)`, `#instance@App/Size-Prelude/List Int`.
4. **Nothing else.** Instance search, overlap and orphan checks, numbering and
   exports are as they were. `Elab.idl`'s `S.contains "#instance"` still holds.

`compiler/idyllic/tests/instance_names.rs` has a program for each rule.
