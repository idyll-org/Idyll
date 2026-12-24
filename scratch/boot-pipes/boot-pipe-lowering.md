# boot/: lowering `x |> f` and `f <| x` as the call `f x`

For the bootstrap session. Rust side: idyll-org/idyll branch `pipe-direct`
(PR "Lower `x |> f` and `f <| x` to the call `f x`"),
`compiler/idyllic-cut/src/lower/pipes.rs`, called from `lower_with` in
`compiler/idyllic-cut/src/lower.rs` right after `prune`.

## Why boot/ needs it

`compiler/idyllic/tests/boot.rs` compares boot/'s lowering with the Rust
one (`boot_lowers_as_this_compiler_does`, and `boot_holds_cut_as_this_compiler_does`,
which checks the Cut lowered). Two corpus programs use pipes and now lower
differently on the Rust side: `handwritten-0208` and the tutorial entry with
`3 |> (\(n : Int) -> n * 2) |> (\(n : Int) -> n + 1)`. Until boot/ does the
same, those two tests fail on CI for those two programs. Nothing else in the
corpus, the tutorial or boot/'s own sources changes (checked: 1962 programs
lowered before and after, only those 2 differ).

The link dump (`boot_links_as_this_compiler_does`) does NOT change: the Rust
side rewrites inside lowering only, after `prune`, and `linked_core` is
untouched. So `Link.prepared` must stay as it is.

## What the Rust side does (to mirror exactly)

After zonking and pruning (boot: after `Link.prepared`):

1. Find the levels of the prelude's `|>` and `<|`: their uniques' places in
   `ckToplevel` whose symbol is `("Prelude", "|>")` / `("Prelude", "<|")`,
   plus the base (25 in boot). If neither exists, change nothing.
2. Walk the pruned program (each top-level `let` rhs at depth `base + i`,
   seeing only levels `< base + i` as top-level; the body after them at
   `base + n`, seeing all of them) and each *live* recursive definition (at
   `rdLvl`, seeing levels `< min rdFrom rdLvl` as top-level).
   - Never go into what is not run: `Runtime Erased _`, `Pi`, `BoxTy`,
     `Comp`, `Row`. For `Runtime n a` go only into `a` (not a note's type).
   - At an `App` spine whose head is `Var i` with level `depth - i - 1` (below
     the top-level limit) equal to a pipe's level, and with at least 6
     arguments (`e a b r` erased, then the two values, then any more):
     rewrite the arguments first, then
     - `<|` (args `e a b r f x rest..`): `f x rest..`
     - `|>` (args `e a b r x f rest..`):
       - `f x rest..` if `x` is a pure value (`isPureValue`), or computing
         `f` only makes a value: `f` is a pure value, or its spine's head is a
         top-level definition (by level, `< top`) or a recursive definition
         (`Opaque u`) taking more leading lambdas (looking through
         `Runtime (Binds ..)`) than `f` has arguments, and all of `f`'s
         arguments are pure values;
       - otherwise `Let "x" x ((shifted f 1) (Var 0 "x") (shifted rest 1)..)`.
     (Rust also strips `Note::At` off `f`; boot has no `At`.)
3. Put the rewritten live recursive definitions back into `ckRecDefs`, and
   prune the rewritten program again (`Link.prune ck program`): the pipes'
   own definitions drop out when nothing calls them. `ckProgram` stays the
   zonked original (it is `whole` in `lowerOnce`).

Rust returns the first prune unchanged when nothing pipes; re-pruning a
pruned program gives the same result, so boot may always re-prune.

## The code (compiled and checked against boot/ on a scratch copy)

- New file `boot/src/Pipes.idl`: `/mnt/project-files/pipes/Pipes.idl`
  (builds with `idyll build` in boot/, formatted with `idyll fmt`).
- `boot/src/Lower.idl`: `/mnt/project-files/pipes/boot-Lower.idl.diff`
  (`use Pipes (direct)`, and `loweredMarked` calls `direct ck1 program1
  live1` on what `prepared` gives before lowering).

Parity result on a scratch copy of the PR branch with these two boot/
changes applied (boot/ built natively with silo, `CI=1`):
`cargo test -p idyllic --test boot -- boot_lowers boot_holds_cut_as` ->
`boot_lowers_as_this_compiler_does`, `boot_lowers_the_corners_as_this_compiler_does`
and `boot_holds_cut_as_this_compiler_does` all pass (1003 s).
