# For the bootstrap compiler: three changes from open PRs

None of these holds up Idyll 0.1.0. Each is on its own, so push each as soon as its comparisons
pass. Line numbers are from Dec 24; every function named here was still on master at bae72292.

- PR 247, branch `erased-args-unit` (a draft, which needs master merged in first): list A.
- PR 234, branch `std/vector-height`: list B.
- PR 238, branch `otherwise-where` (a draft): list C.

## List A: erased arguments (PR 247)

The Rust compiler now binds an erased (grade-0) parameter as `unit` wherever a
function is a value, and wraps a `[0]`-function used where an ω-function is
wanted. For `boot_links_as_this_compiler_does` and
`boot_lowers_as_this_compiler_does` to agree again, IdyllBoot needs the same:

1. `IdyllBoot/src/Elab.idl` `fallback` (~line 2895): on subtype success, return
   `fitted t ctx.lvl core actual expected`, a port of `Checker::fitted`
   (compiler/idyllic-typecheck elab.rs):
   - Walk both Pi chains together. Stop at a non-Pi or an `icit` mismatch.
   - The variable for arrow `i` is `vvar (lvl+1+i) name`.
   - Stop after an arrow where either applied result forces to a `Comp`.
   - Find the last arrow whose actual grade is constant 0 and whose expected
     grade is not. If there is none, return `core` unchanged.
   - Otherwise the body is `Var n "f"` applied to each `Var (n-1-i) name`,
     wrapped in `Runtime Erased` where the actual grade erases.
   - Each lambda is `Runtime (Binds (constantOf expectedGrade) (Just (quote (lvl+1+i) dom))) (Lam name body)`.
   - The result is `Let "f" core body`; its dump looks like
     `(let "f" X (binds 0..∞ T (lam "x" (app (var 1 "f") (erased (var 0 "x"))))))`.
   - Fixes the links diffs: handwritten-0231, handwritten-0243, families-0260,
     families-0261, families-0278.
2. `IdyllBoot/src/Typer.idl` `opShapeLoop` (~2645–2650): when the Pi's grade `g` is
   constant zero, push `Unit` instead of `declaredAny (rep ty s dom)`.
3. `IdyllBoot/src/Lower.idl`:
   - `bindMethodParam` (~1733): an erased parameter's binder is always
     `Rep.Unit`, with no `repTold` call.
   - `convLoop` (~3297–3314): use `e2`; when it is true, `given = Rep.Unit`
     with no `settled`/`refuse`; the erased binder is `bnd x given`, without
     `erasedAs`.
   - `waitingSteps` (~5162–5175): when `former` is `Nothing` and the
     parameter is erased, the step is `(Rep.Unit, name l "a")`, with no
     `settled`/`notLowered`.
   - Delete `erasedAs` (321–325).
   - With item 2, fixes the lowers diffs: handwritten-0216, 0217, 0230, 0231,
     0237, 0243, 0269, tutorial-md-0819, tutorial-md-5131, and families-0079,
     0086, 0260, 0261, 0263–0267, 0269–0272.

Line numbers are from master at ea15ce1 era; check before editing.

## List B: vector height (PR 234)

IdyllBoot reads Std's Vector.idl through includeStr, so the vector itself needs nothing in IdyllBoot.
One compiler change needs an IdyllBoot twin, or `boot_lowers_as_this_compiler_does` differs on
corpus programs handwritten-0139 (parser combinators) and handwritten-0140 (JSON):
here `answer str`, boot `answer none`.

## Why

`VNode` is now indexed by its height, and `Vector.Full` holds the height as a field, so the
type of a `Branch`'s children, `Array (VNode a _)`, has a metavariable in it when an answer
is shown. A data type's show already names such a metavariable `_` (Typer `shownData`), but
an array's show looked its key up with `typeKey`, which gives `Nothing` for a type with a
`?` in it, so any answer holding a Vector (a `Json`, a lexer's tokens) showed nothing.

## The Rust change (compiler/)

- `idyllic-typecheck/src/typer.rs`: the key-writing part of `shown`'s data case moved into
  `pub fn shown_key(s, ty) -> String` (metas written `_`, or `_1`, `_2` when several);
  `shown` calls it.
- `idyllic-cut/src/lower/show.rs` `array_show`: `self.typer.shown_key(s, array)` in place of
  `self.typer.type_key(s, array)?`.

## The IdyllBoot twin

- IdyllBoot/src/Typer.idl: factor the key out of `shownData` (lines ~3202-3228: `quoted`, `met`,
  `times`, `alone`, `key`) into an `@pub shownKey : (ty : Typer) -> (s : Scope) -> (v : Value) -> String ! Checks`,
  and have `shownData` use it.
- IdyllBoot/src/Lower.idl `arrayShow` (~line 7859): use `Y.shownKey l.lwTy s array` (always a key)
  in place of `case Y.typeKey l.lwTy s array of Nothing -> Nothing; Just key0 -> ...`.

## List C: `otherwise` before a `where` (PR 238)

Rust change: compiler/idyllic-parser/src/lib.rs `guard_chain`.
Before: guards whose last one always holds (`True` or `otherwise`), under a `where`,
became an if chain `case g of True -> a; False -> ...`, ending in the last body,
so the last guard itself was dropped (an `otherwise` there was never renamed).
After: the same guards stay guards, as one term:
  Case (Lit Unit) [Alt (Pat.Lit Unit) (Guarded gs)]
with every node's span the merge of all the guards' and bodies' spans
(`gs.iter().map(|(g, e)| g.span.merge(e.span)).reduce(merge)`).
It is still wrapped by `let_lines(local, chain, span)` as before (span = chain.span).

IdyllBoot twin: IdyllBoot/src/Parse.idl `guardChain` (lines ~1178-1184), called at line ~1154:
  `then Plain (letLines Nil ls (guardChain gs))`
should build `Case (Term.Lit Lit.Unit) (Alt (Pat.Lit Lit.Unit) (Guarded gs) :: Nil)`
(names as IdyllBoot spells them), with the same spans if IdyllBoot's dump prints them.

Separately (PR 235, prelude now defines `otherwise`, renamer special case removed in Rust):
IdyllBoot/src/Rename.idl lines 1383-1385 (`otherwise` -> `True` when not in scope) and the
`x != "otherwise"` in `freeVars` (line ~1740) no longer fire; they can be dropped any time.
`alwaysHolds` in Parse.idl stays (the Rust parser's `always` stays).
