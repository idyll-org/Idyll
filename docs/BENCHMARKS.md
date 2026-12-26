# Idyll on its benchmark suite

The suite in `bench/suite/` has eight cross-language tasks: `fib`,
`binarytrees`, `matmul`, `rbtree`, `wordfreq`, `mandelbrot`, `pipeline` and
`contention`. Each program prints one line, and each is built ahead of time
into a native executable for both of Idyll's runtimes and timed. Glade and
Silo share one back end, which reads the Cut, inlines and specializes it,
and lowers it to AxCut; so where Idyll is slow, the cause is the Cut Idyll
hands them. This document gives the times, says which parts of that
Cut were the cause, and what change to the lowering would remove each.

## Setup

- **Machine.** A 4-core Linux VM (`nproc` = 4), Intel Xeon @ 2.10GHz, 15GB,
  Linux 6.18 x86-64. Nothing else ran during the measurements.
- **Runtimes.** Glade and Silo, as installed on 2026-12-07.
- **Idyll.** `idyllic`, built `--release` from 7559f8d3
  (`claude/confident-pascal-n6o5o8`).
- **Method.** Each program is built ahead of time into a native executable
  for each of Idyll's two runtimes, and the whole process is timed by wall
  clock, start-up included.
  - **Glade** is the bytecode VM and JIT, which runs the REPL and debug
    builds. `idyllic --cut` gives the Cut, and `glade build --aot` builds an
    executable from it.
  - **Silo** compiles to native code through LLVM, for release builds.
    `idyllic -o` builds the executable.
- **Runs and answers.** Each executable runs 7 times. The tables give the
  median; `results.tsv` has the minimum too, and every run.
- **Reproducing it.** `bench/suite/run.sh` builds and times everything; see
  "Files" at the end.

**About noise.** This VM's absolute times move by up to about 30% between
runs of the whole suite: `binarytrees` on Glade took 3.1s in one run and
2.1s in the next, for the same program. The suite was run twice; the tables
give the quieter second run.

## Results

Median of 7 runs, in milliseconds.

| task | Glade | Silo |
| --- | ---: | ---: |
| fib | 38 | 23 |
| binarytrees | 2570 | 1526 |
| matmul | 2488 | 2326 |
| rbtree | 7869 | 3211 |
| wordfreq | 605 | 282 |
| mandelbrot, one thread | 10737 | 11105 |

`pipeline` and `contention` were measured later, once Idyll had threads;
see "Threads" below.

Answers: `fib` 2178309, `binarytrees` 733200515072, `matmul` 1045520,
`rbtree` 420000, `mandelbrot` 83969698. `wordfreq` prints
`w0x0:814 w1x7:662 … w9x63:519`.

**Build time, in seconds.** Measured once, for interest only.

| | Glade | Silo |
| --- | ---: | ---: |
| range over the tasks | 1.5–4.4 | 1.2–4.3 |

**`mandelbrot` on one thread.** When these tables were measured, Idyll had
no threads, so the program runs the eight bands one after another.

### Since: what has been fixed

- **Causes 1 and 2 below** were fixed together (PR #71). The prelude names
  each type's comparisons, so `specialize` resolves them, and the compiler
  lowers `intGe`, `intLe` and `intNe` to the runtime's prims.
  `mandelbrot` on one thread, on Silo, went from 12927ms to 298ms.
  `binarytrees` on Silo went from 2185ms to 1985ms. These are from a
  later, busier run than the tables.
- **Threads, channels and STM** are in Idyll (`Std.Thread`, `Std.Stm`),
  bound to the runtimes' natives. So `pipeline` and `contention` now have
  Idyll versions.

- **Causes 3 and 4 below**, for the most part (PR #74). `MArray.readOr`
  is one native read. A `case` on a call is the call's continuation. A
  lambda of several binders has a `def` of its own for its body. And a
  function a loop only ever applies to two values at once is passed as one
  object with a method that takes both. Medians of 7 runs, in ms, on an
  idle machine; "before" is master 957a7bd7:

  | | Silo before | Silo after | Glade before | Glade after |
  | --- | ---: | ---: | ---: | ---: |
  | matmul | 1991 | 159 | 2054 | 785 |
  | wordfreq | 225 | 158 | 489 | 422 |

  matmul on Glade still pays for two things: each step rebuilds the state
  tuple, and the bounds test leaves a join point. Boxes (`a []`)
  still cost an allocation each, and wordfreq still compares keys through
  the `Hash` dictionary's superclass.

### Threads

Medians and minimums of 7 runs, in ms. The 4-core VM was idle, just after a
restart. `pipeline` prints 19999900000, and `contention` prints the same
16 balances on both runtimes.

| task | runtime | median | min |
| --- | --- | ---: | ---: |
| pipeline | Glade | 98 | 91 |
| pipeline | Silo | 68 | 48 |
| contention | Glade | 171 | 151 |
| contention | Silo | 203 | 168 |

### What is already fast

- **`fib`**: its Cut is calls and prims.
- **`rbtree`**: its nested patterns lower to plain `case`s on known
  constructors, and Idyll compares integers with `<` and `>`. Those are
  `intLt` and `intGt`, which are the prim `lt` (see cause 2 below for why
  that matters).
- **`binarytrees` on Silo.** On Glade it pays for cause 2.

## What made Idyll slow, and what would fix it

Each cause is in the Cut Idyll emits. Each was checked by changing only
what it names and re-timing (`diagnose.sh`, Silo unless stated). Timings in
this section are medians of 5 interleaved runs, taken from a later run than
the tables.

| variant | ms |
| --- | ---: |
| mandelbrot on one thread, as written (`x*x + y*y > 4.0`, `i >= limit`) | 12408 |
| the same, with `4.0 < x*x + y*y` | 438 |
| the same, with every test written with `<` | 287 |
| matmul, as written (`St.forRange`, the arrays threaded as a tuple) | 2300 |
| matmul, as direct recursion, the arrays passed separately | 1860 |
| wordfreq, `lines` and `split` only | 95 |
| wordfreq, whole | 290 |
| binarytrees on Glade, as written (`d <= 0`, `d > top`) | 3651 |
| binarytrees on Glade, with the tests written with `<` | 2968 |

### 1. A trait's default method rebuilds the dictionary on every call (mandelbrot: 28×)

`x * x + y * y > 4.0` is `(>)` at `Float`. `instance PartialOrd Float`
gives only `(<) = floatLt`, so `(>)` is the trait's default, `(>) x y = y <
x`. `specialize` (`idyllic-typecheck/src/auto.rs`) turns a method of a known
instance into a direct call only when the instance's field is a primitive
or a named constant (`instance_fields`). A default method is neither, so the
call stays generic. Here is `escape`'s Cut:

```
def idyll:mandelbrot/escape (cx: f64, cy: f64, i: i64, x: f64, y: f64; k: ptr) ! {} =
  idyll:Prelude/intGe(i, idyll:mandelbrot/limit; μ̃ v: bool.
    prim if(v; μ̃ u.
      idyll:Prelude/"#instance@19688"(; μ̃ dict: ptr.              -- PartialOrd Float, built now
        idyll:Prelude/">"(desc(f64), dict; μ̃ r: ptr.
          prim mulF(x, x; ... prim addF(..; μ̃ s: f64.
            <r | apply(s; μ̃ g: ptr. <g | apply(4.0; μ̃ b: bool. ...
```

`#instance@19688` is a `def` with no parameters, so every call to it
builds the instance again:

- its `PartialEq Float` superclass (`#instance@19639`);
- a closure for `<`;
- the 5-field `PartialOrd` record;
- three closures for the default `>`, `<=` and `>=`.

Each of those default closures, when called, calls `#instance@19688` again
to get the dictionary that `PartialOrd."#>"` needs. So every loop iteration
builds two dictionaries and makes four indirect calls on boxed values.
The back end's inliner removes none of this. Writing the test as
`4.0 < x*x + y*y` makes it `prim ltF`, and the time falls from 12.4s to
0.44s.

**Fix, in the lowering.**
- `specialize` should resolve a default method at a known instance too. One
  way: when an instance is checked, give each method it leaves to the
  default a definition of its own, elaborated at that instance (for Float,
  `(>) x y = floatLt y x`). Then record those in `instance_fields` with the
  fields the instance gives itself.
- Separately, an instance with no parameters should be lowered as a Cut
  `val`, built once, as a top-level value is. It should not be
  a `def` that is called at every use. Code that does go through a
  dictionary, such as generic code or calls through `Ord a =>`, would then
  stop allocating it per call, and the default closures inside it would
  refer to the `val` and not rebuild it.

**A stop-gap in the prelude.** Give `instance PartialOrd Float` (and
`Float32`, `Char`, `String`) explicit `(>)`, `(<=)` and `(>=)`, as
`instance PartialOrd Int` has. That fixes the program here, and any other
that compares `Float`s with them, but not user-defined instances.

### 2. `>=`, `<=` and `!=` on `Int` leave a join point that the back end splits into a second function (mandelbrot 1.5×, binarytrees 1.2× on Glade)

The prelude defines `intGe x y = if intLt x y then False else True`, and
`intLe` and `intNe` the same way. After the back end inlines it, the bool
is still made and then tested. This is a `μ k. … <true|k> … <false|k> | μ̃
v. if(v; …)` that the inliner does not fold. Silo then compiles the join
point as a separate function, and the loop becomes two `noinline` tail
calls per iteration:

```llvm
define ... @mw.L..idyll_mandel_lt_escape.1(...) {      ; i < 100 ? ...
  %t2 = icmp slt i64 %a2, 100
  br i1 %t4, label %b1, label %b2
b1: tail call ghccc i64 @mw.F..idyll_mandel_lt_escape.1.1(..., i64 0)
b2: tail call ghccc i64 @mw.F..idyll_mandel_lt_escape.1.1(..., i64 1)
```

Lowered to `prim ge`, the same loop would be one function and one branch.
With every test in mandelbrot written with `<`, it runs in 287ms against
438ms. The same happens in binarytrees on Glade (`d <= 0` in `build`, 67
million times): written with `<`, it takes 2968ms against 3651ms. It also
happens in `St.forRange`, whose test is `lo >= hi`.

**Fix.** Lower `intGe`, `intLe`, `intGt` and `intNe` (and `Int`'s `>=`,
`<=`, `>`, `!=`) straight to Cut's `ge`, `le`, `gt` and `ne` prims in
`idyllic-cut/src/lower/natives.rs`, as `intLt` is lowered to `lt`. A more
general fix would be in the Cut that Idyll emits for `if c then False else
True`: emit the negated comparison, or swap the branches.

### 3. Linear arrays: every read allocates about six objects, and `forRange`'s step allocates a closure and a tuple (matmul: 12× on Silo, until PR #74)

`matmul`'s inner loop needs no more than one closure call with three prims
in its body: `stGetArray` ×2 and `stSetArray`, with unboxed `f64` and
nothing allocated.

In Idyll, `St.getOr 0.0 c i` returns `(a [], StArray a)`. After the back
end's inliner has specialized it to `f64`, it still does all of this:

- `tryRead_f64` is a call that is not inlined. In it, `marrayLen` builds
  `Pair(#tuple(n), m)` and cases on it at once.
- `marrayGet` builds `Pair(#tuple(e), m)`, and `tryRead` re-wraps that as
  `Pair(Just(b), m)`.
- Back in the caller, `readOr` cases on that and builds `Pair(b, m)`.
- The loop body cases on that again.

That makes about six allocations per read, and two reads per iteration.
Each constructor is bound by a `μ̃` and then cased on, so the inliner's
case-of-known-constructor does not fire. On top of the reads,
`St.forRange`'s step `\(j) (st) -> …` is curried. Each iteration
therefore allocates a closure for `apply(j)`, makes two indirect calls,
and rebuilds the state tuple `(b, c)`.

Writing the same loops as direct recursion, with the arrays passed apart,
removes the closures and the tuple: 2300ms becomes 1860ms. The reads are
most of what remains. (PR #74, under "Since" above, took matmul on Silo
from 1991ms to 159ms.)

**Fixes, largest first:**
- **Do not materialize what a linear native gives back.** `marrayGet` and
  `marrayLen` return their array unchanged, so `case marrayGet m i of (b,
  m2) -> body` can be lowered as `prim stGetArray(m, i; μ̃ x.` body with
  `b := x` and `m2 := m`, with no pair and no box. The lowering knows the
  natives' types, so it can do this for every native whose result is `(x
  [], <the linear argument>)`. Better still, give `MArray` a native
  `readOr` (a bounds-checked `stGetArray` with a default), so the read is
  not the `marrayLen`, then `Maybe`, then pair chain that `tryRead` and
  `readOr` make now.
- **Fold a constructor that is cased on at once.** In the Cut Idyll emits,
  `<C(xs) | μ̃ v. <v | case {C(ys) => …}>>` should be reduced
  (case-of-known-constructor through a `μ̃`), which the back end's inliner
  does not do today. This pattern comes from inlining the library's
  wrappers (`readOr` around `tryRead` around `marrayGet`), so either
  Idyll's lowering or the back end's inliner could do it.
- **Uncurry lambdas of several binders** that are passed where the callee
  applies all their arguments at once (`forRange`'s `f lo st`). Lower them
  to one method of two parameters instead of a closure returning a closure.

### 4. `wordfreq`: the hash table, not the strings (1.4× on Silo, until PR #74)

Cutting 3MB into lines and words takes 95ms of the whole 290ms. The table,
the sort and the output take the other 190ms or so. Most of that is
`Std.Collections.Mut.HashMap.insertWith`,
which is written in Idyll over a linear `MArray`. Its probe (`place`)
reads each slot with `M.readOr`, so it pays cause 3 at every probe. It
also compares keys with `k2 == key` through the `Hash` dictionary's
`PartialEq` superclass:

```
<hk | case { Hash(super0, hash) => <super0 | case { PartialEq(eq, ne) =>
  <eq | apply(k2; μ̃ g. <g | apply(key; μ̃ b. ...
```

That is two indirect calls and a closure for each comparison, where a
table specialized to `String` would call the string comparison. `place` returns
its answer as `#tuple(Pair(idx, found))` inside another `Pair`.

**Fixes.**
- Cause 3's fixes for the reads.
- Have `specialize` resolve methods reached through a superclass of a known
  instance, not only those of the instance itself. After the back end's
  inliner has made `insertWith_str_i64`, `hk` is a known constant, but by
  then it is too late for the checker. So either Idyll specializes Std's
  generic functions at their instances before lowering (as the back end's
  `specialize` does for types), or the dictionary must be a `val` (cause 1)
  so that the inliner can see through it.

## Summary

Where Idyll's Cut is calls, prims and known constructors (`fib`, `rbtree`,
`binarytrees` on Silo), it has none of these costs. It is slow where three
habits of its lowering meet a hot loop:

- trait methods it cannot resolve statically, mainly defaults, are paid
  for by building a dictionary per call;
- `>=`, `<=` and `!=` are a bool and a branch rather than a prim;
- linear arrays give back a pair and a box for every read.

The first two are small changes to the lowering (or, as a stop-gap, to the
prelude). Avoiding the first takes `mandelbrot` on Silo from 12.4s to
0.44s, and avoiding both, to 0.29s. The third is what `matmul` and, in
part, `wordfreq` need.

## Files

In `bench/suite/`:

- `idyll/*.idl`: the programs.
- `run.sh [RUNS] [TASK…]`: builds and times everything, and writes
  `work/results.tsv` (every run). `wordfreq` reads `work/corpus.txt`, a
  3MB text that is not kept here, and is skipped without it.

`diagnose.sh` and its variants, which the explanations above used, are not
kept.
