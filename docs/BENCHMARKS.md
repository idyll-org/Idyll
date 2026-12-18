# Idyll against Meadow, on Meadow's benchmark suite

Meadow's cross-language suite (`benchmarks/` on Meadow's `master`,
f3a5d88) has eight tasks. Seven of them are written here in Idyll: all but
`mandelbrot` on eight threads. Each is
the same algorithm at the same size, prints the same line, and is timed the
way that suite's README times it. Both languages lower to Meadow's back end,
so where Idyll is slower, the cause is the Cut Idyll hands it. This document
says which parts of that Cut are the cause, and what change to the lowering
would close each gap.

## Setup

- **Machine.** A 4-core Linux VM (`nproc` = 4), Intel Xeon @ 2.10GHz, 15GB,
  Linux 6.18 x86-64. Nothing else ran during the measurements.
- **Meadow.** The installed nightly, `meadow 0.5.0-nightly (2026-12-07
  739de6e)`. The programs are from `benchmarks/tasks/` on `master` (f3a5d88).
- **Idyll.** `idyllic`, built `--release` from 7559f8d3
  (`claude/confident-pascal-n6o5o8`). front/'s `idyll` lowers the same
  programs to the same Cut: `escape` below is identical in both.
- **Method, as Meadow's README gives it.** Each program is built ahead of
  time into a native executable for each of Meadow's two runtimes, and the
  whole process is timed by wall clock, start-up included.
  - **Glade** is Meadow's default runtime. Meadow builds it with
    `meadow build --release --emit exe`. For Idyll, `idyllic --cut` gives the
    Cut, and `meadow cut --aot --no-run --package` builds the same kind of
    executable from it.
  - **Silo** is the runtime of Meadow's own. Meadow builds it with
    `meadow build --release --emit exe --runtime silo`, and Idyll with
    `idyllic -o`.
- **Runs and answers.** Each executable runs 7 times. The tables give the
  median; Meadow's README reports the minimum, and `results.tsv` has both
  and every run. The script checks that both languages print the same
  answer, and on every task they agree.
- **Reproducing it.** `bench/meadow-suite/run.sh` builds and times
  everything; see "Files" at the end.

**About noise.** This VM's absolute times move by up to about 30% between
runs of the whole suite: `binarytrees` on Glade took 3.1s for Meadow in one
run and 2.1s in the next. The ratio between Meadow and Idyll on the same
task, in the same run, is much steadier, so read the ratios. The suite was
run twice; the tables give the quieter second run, and the first run's ratio
is beside it.

## Results

Median of 7 runs, in milliseconds. The ratio is Idyll's time over Meadow's,
so a ratio above 1 means Idyll is slower.

| task | Glade: Meadow | Glade: Idyll | Glade ratio (run 1) | Silo: Meadow | Silo: Idyll | Silo ratio (run 1) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| fib | 45 | 38 | 0.84 (0.91) | 22 | 23 | 1.05 (0.89) |
| binarytrees | 2123 | 2570 | **1.21** (1.23) | 1473 | 1526 | 1.04 (1.00) |
| matmul | 425 | 2488 | **5.9** (7.3) | 134 | 2326 | **17.4** (19.5) |
| rbtree | 9430 | 7869 | 0.83 (0.78) | 3789 | 3211 | 0.85 (0.85) |
| wordfreq | 564 | 605 | 1.07 (1.24) | 200 | 282 | **1.41** (1.49) |
| mandelbrot, one thread | 1298 | 10737 | **8.3** (7.9) | 296 | 11105 | **37.5** (40.2) |
| mandelbrot, 8 threads | 368 | – | | 92 | – | |
| pipeline | 168 | – | | 120 | – | |
| contention | 2463 | – | | 197 | – | |

The two rows without Idyll were measured before Idyll had threads; see
"Threads" below for both languages on them.

Answers: `fib` 2178309, `binarytrees` 733200515072, `matmul` 1045520,
`rbtree` 420000, `mandelbrot` 83969698. `wordfreq` prints
`w0x0:814 w1x7:662 … w9x63:519`.

**Build time, in seconds.** Measured once, for interest only: Meadow's README
does not time builds.

| | Meadow, Glade | Idyll, Glade | Meadow, Silo | Idyll, Silo |
| --- | ---: | ---: | ---: | ---: |
| range over the tasks | 2.4–3.0 | 1.5–4.4 | 2.4–6.6 | 1.2–4.3 |

**`mandelbrot` on one thread.** When these tables were measured, Idyll had
no threads, so the Idyll program runs the eight bands one after another. Meadow's program, changed in the same way
(`mandelbrot_seq.mw`: `Thread.parMap` becomes a loop over the bands, and
nothing else changes), is the row it is compared with. Meadow's parallel
time is shown for reference.

### Since: what has been fixed

- **Causes 1 and 2 below** were fixed together (PR #71). The prelude names
  each type's comparisons, so `specialize` resolves them, and both
  compilers lower `intGe`, `intLe` and `intNe` to the runtime's prims.
  `mandelbrot` on one thread, on Silo, went from 12927ms to 298ms, against
  Meadow's 252ms. `binarytrees` on Silo went from 2185ms to 1985ms, against
  Meadow's 2432ms. These are from a later, busier run than the tables.
- **Threads, channels and STM** are in Idyll (`Std.Thread`, `Std.Stm`),
  bound to the runtimes' natives as Meadow binds them. So `pipeline` and
  `contention` now have Idyll versions.

- **Causes 3 and 4 below**, for the most part (PR #74). `MArray.readOr`
  is one native read. A `case` on a call is the call's continuation. A
  lambda of several binders has a `def` of its own for its body. And a
  function a loop only ever applies to two values at once is passed as one
  object with a method that takes both. Medians of 7 runs, in ms, on an
  idle machine; "before" is master 957a7bd7:

  | | Meadow Silo | before | after | Meadow Glade | before | after |
  | --- | ---: | ---: | ---: | ---: | ---: | ---: |
  | matmul | 108 | 1991 | 159 | 376 | 2054 | 785 |
  | wordfreq | 158 | 225 | 158 | 466 | 489 | 422 |

  matmul on Glade is still about 2.1× Meadow's time: each step rebuilds
  the state tuple, and the bounds test leaves a join point. Boxes (`a []`)
  still cost an allocation each, and wordfreq still compares keys through
  the `Hash` dictionary's superclass.

### Threads

Medians and minimums of 7 runs, in ms. The 4-core VM was idle, just after a
restart. The answers agree: `pipeline` prints 19999900000, and `contention`
prints the same 16 balances.

| task | runtime | Meadow median | Idyll median | Meadow min | Idyll min |
| --- | --- | ---: | ---: | ---: | ---: |
| pipeline | Glade | 124 | 98 | 86 | 91 |
| pipeline | Silo | 59 | 68 | 46 | 48 |
| contention | Glade | 1245 | 171 | 1168 | 151 |
| contention | Silo | 204 | 203 | 173 | 168 |

They are even, except `contention` on Glade, where Idyll is about 7× faster.
An earlier run under load showed the same gap (192ms against 2122ms). Why is
not yet known.

### What is even, and what is ahead

- **`fib`** is even. Its Cut is calls and prims in both languages.
- **`rbtree`** is 15–20% faster in Idyll, on both runtimes. Its nested
  patterns lower to plain `case`s on known constructors, and Idyll
  compares integers with `<` and `>`. Those are `intLt` and `intGt`, which
  are the prim `lt` (see cause 2 below for why that matters).
- **`binarytrees` on Silo** is even. On Glade it is 1.2× slower, which is
  cause 2.

## Why Idyll is slower, and what would fix it

The cause of every gap is in the Cut. Each cause below was checked by
changing only what it names and re-timing (`diagnose.sh`, Silo unless
stated). Timings in this section are medians of 5 interleaved runs, taken
from a later run than the tables.

| variant | ms |
| --- | ---: |
| mandelbrot_seq, Idyll as written (`x*x + y*y > 4.0`, `i >= limit`) | 12408 |
| the same, with `4.0 < x*x + y*y` | 438 |
| the same, with every test written with `<` | 287 |
| mandelbrot_seq, Meadow | 282 |
| matmul, Idyll as written (`St.forRange`, the arrays threaded as a tuple) | 2300 |
| matmul, Idyll as direct recursion, the arrays passed separately | 1860 |
| matmul, Meadow | 170 |
| wordfreq, Idyll, `lines` and `split` only | 95 |
| wordfreq, Meadow, `lines` and `split` only | 130 |
| wordfreq, Idyll, whole | 290 |
| wordfreq, Meadow, whole | 200 |
| binarytrees on Glade, Idyll as written (`d <= 0`, `d > top`) | 3651 |
| binarytrees on Glade, Idyll with the tests written with `<` | 2968 |
| binarytrees on Glade, Meadow | 2912 |

### 1. A trait's default method rebuilds the dictionary on every call (mandelbrot: 38×)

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
Meadow's inliner removes none of this. Writing the test as
`4.0 < x*x + y*y` makes it `prim ltF`, and the time falls from 12.4s to
0.44s.

**Fix, in the lowering.**
- `specialize` should resolve a default method at a known instance too. One
  way: when an instance is checked, give each method it leaves to the
  default a definition of its own, elaborated at that instance (for Float,
  `(>) x y = floatLt y x`). Then record those in `instance_fields` with the
  fields the instance gives itself.
- Separately, an instance with no parameters should be lowered as a Cut
  `val`, built once, as Meadow lowers its top-level values. It should not be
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
`intLe` and `intNe` the same way. After `meadow cut` inlines it, the bool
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

For the same loop, Meadow's lowering emits `prim ge`, one function and one
branch. With every test in mandelbrot written with `<`, Idyll runs in
Meadow's time: 287ms against 282ms. The same happens in binarytrees on
Glade (`d <= 0` in `build`, 67 million times): written with `<`, it is
even with Meadow, 2968ms against 2912ms. It also happens in
`St.forRange`, whose test is `lo >= hi`.

**Fix.** Lower `intGe`, `intLe`, `intGt` and `intNe` (and `Int`'s `>=`,
`<=`, `>`, `!=`) straight to Cut's `ge`, `le`, `gt` and `ne` prims in
`idyllic-cut/src/lower/natives.rs`, as `intLt` is lowered to `lt`. A more
general fix would be in the Cut that Idyll emits for `if c then False else
True`: emit the negated comparison, or swap the branches.

### 3. Linear arrays: every read allocates about six objects, and `forRange`'s step allocates a closure and a tuple (matmul: 17×)

Meadow's `matmul` inner loop is one closure call with three prims in its
body: `stGetArray` ×2 and `stSetArray`, with unboxed `f64` and nothing
allocated.

In Idyll, `St.getOr 0.0 c i` returns `(a [], StArray a)`. After Meadow's
inliner has specialized it to `f64`, it still does all of this:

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
the remaining roughly 1.7s of the gap.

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
  (case-of-known-constructor through a `μ̃`), which Meadow's inliner does
  not do today. This pattern comes from inlining the library's wrappers (`readOr` around
  `tryRead` around `marrayGet`), so either Idyll or `meadow cut`'s inliner
  could do it.
- **Uncurry lambdas of several binders** that are passed where the callee
  applies all their arguments at once (`forRange`'s `f lo st`). Lower them
  to one method of two parameters instead of a closure returning a closure.

### 4. `wordfreq`: the hash table, not the strings (1.4× on Silo)

Cutting 3MB into lines and words is faster in Idyll: 95ms against 130ms.
The table, the sort and the output take about 190ms in Idyll against about
70ms in Meadow. Most of that is `Std.Collections.HashTable.insertWith`,
which is written in Idyll over a linear `MArray`. Its probe (`place`)
reads each slot with `M.readOr`, so it pays cause 3 at every probe. It
also compares keys with `k2 == key` through the `Hash` dictionary's
`PartialEq` superclass:

```
<hk | case { Hash(super0, hash) => <super0 | case { PartialEq(eq, ne) =>
  <eq | apply(k2; μ̃ g. <g | apply(key; μ̃ b. ...
```

That is two indirect calls and a closure for each comparison, where
Meadow's table, specialized, calls the string comparison. `place` returns
its answer as `#tuple(Pair(idx, found))` inside another `Pair`.

**Fixes.**
- Cause 3's fixes for the reads.
- Have `specialize` resolve methods reached through a superclass of a known
  instance, not only those of the instance itself. After Meadow's inliner
  has made `insertWith_str_i64`, `hk` is a known constant, but by then it
  is too late for the checker. So either Idyll specializes Std's generic
  functions at their instances before lowering (as `meadow cut`'s
  `specialize` does for types), or the dictionary must be a `val` (cause 1)
  so that the inliner can see through it.

## Summary

Where Idyll's Cut is calls, prims and known constructors (`fib`, `rbtree`,
`binarytrees` on Silo), Idyll runs as fast as Meadow or faster. It is
slower where three habits of its lowering meet a hot loop:

- trait methods it cannot resolve statically, mainly defaults, are paid
  for by building a dictionary per call;
- `>=`, `<=` and `!=` are a bool and a branch rather than a prim;
- linear arrays give back a pair and a box for every read.

The first two are small changes to the lowering (or, as a stop-gap, to the
prelude), and either one alone brings `mandelbrot` from 38× to 1.5× or to
even. The third is what `matmul` and, in part, `wordfreq` need.

## Files

In `bench/meadow-suite/`:

- `idyll/*.idl`: the Idyll programs.
- `meadow-extra/mandelbrot_seq.mw`: Meadow's mandelbrot on one thread.
- `run.sh [RUNS] [TASK…]`: builds and times everything, and writes
  `work/results.tsv` (every run). It needs `MEADOW_WT`, a checkout of
  Meadow, for the Meadow programs.

`diagnose.sh` and its variants, which the explanations below used, are not
kept.
