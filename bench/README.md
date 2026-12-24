# Benchmarks

Small programs, in Idyll and in C, Rust, Go, Haskell, Python and
JavaScript. `./run.sh [RUNS]` builds what the machine has compilers for,
checks that every language prints the same answer, and reports the best and
median wall-clock time of `RUNS` runs (default 7), process start-up included.
`IDYLLIC` names the compiler to build Idyll's with (`idyllic -o`, which hands
the program's Cut to `silo` to build).

| program | what it does | what it stresses |
| --- | --- | --- |
| `fib` | `fib 35`, the naive doubly recursive one | function calls, and nothing else |
| `list` | builds a linked list of a million integers, sums it, drops it; 20 times | allocation and reclamation |
| `map` | the same, mapping a closure over the list in between | calls through a closure |
| `ask` | ten million operations through a handler whose clause resumes at once, `ask u k -> k 1` | performing, and resuming last |
| `state` | counting ten million down through a state handler that passes the state on as a function, as `Std.State` does | resuming once, but not last |
| `triples` | how many triples of falling numbers up to 300 add up to 300, choosing each with an operation resumed twice | `@many`: resuming more than once |
| `mixed` | `fib 32` beside a coin tossed with an operation resumed twice | code that cannot reach an `@many` effect in a program that has one |

Of these languages only Idyll has handlers, so the last four are written in
Idyll alone.

Every language uses a linked list (not an array), so that the work is the
same. `c_pool` is the C program with `malloc`/`free` replaced by a free list
over a bump arena.

`bytes/` is apart, with a `run.sh` of its own: FNV-1a over a million bytes,
fifty times, as C extracted from `Std.Low` (`idyllic --extract`, called once
through its binding), in ordinary Idyll, and in C by hand (see docs/LOW.md,
"Step 4, as built").

## Results

One Windows 11 x86-64 laptop, 2026-11-03; Silo as of 2026-11-02, clang
15.0.7 (`-O2`), rustc 1.98 (`-C opt-level=3`), Go 1.19.3, GHC 9.12.2
(`-O2`), CPython 3.14.7, Node 24.21. Median of 7 runs, milliseconds.

| | fib | list | map |
| --- | ---: | ---: | ---: |
| **Idyll** (Silo) | **68** | **190** | **252** |
| C | 42 | 722 | 1158 |
| C, pooled allocator | – | 74 | 99 |
| Rust | 40 | 750 | 1219 |
| Go | 55 | 456 | 850 |
| Haskell | 56 | 382 | 1043 |
| JavaScript (Node) | 110 | 296 | 533 |
| Python | 797 | 3315 | 4338 |

## What they mean

**Calls cost 1.6× what they cost in C.** `fib` is nothing but calls. Idyll's
own LLVM back end, retired on 2026-10-19 for Silo, ran it in C's time (40 ms,
below); what is left between them is Silo's.

**Allocation is the strong spot, with an asterisk.** On `list` and `map`
Idyll is 2–5× faster than C, Rust, Go and Haskell, and ahead of Node. Against
C and Rust the win is the allocator, not the language: they call the system
`malloc`, which on Windows is slow. Give C a free list (`c_pool`) and it is
2.6× faster than Idyll on `list` and 2.5× on `map`, which is the honest
measure of what Idyll's cells cost. Against the collected runtimes (Go,
Haskell, Node) the win is Silo's counting of references: a cell is freed as
`sum` takes it apart, and nothing is traced.

## Handlers

The same laptop, 2026-11-14; Silo as of 2026-11-10. Median of 7 runs,
milliseconds, on Silo. A continuation lives in a stack frame unless
`IDYLL_CUT_FRAMES=none` puts every one on the heap.

| | ask | state | triples | mixed |
| --- | ---: | ---: | ---: | ---: |
| **Idyll**, frames | **68** | 4545 | 379 | **58** |
| Idyll, all on the heap | 144 | **1022** | **375** | 154 |

**An operation costs about 4 ns.** A loop of ten million with no effect
takes about 30 ms, so each `ask` costs about 4 ns. Silo enters a clause that
resumes last, `ask u k -> k 1`, where `ask` is performed, without capturing
the rest, and the perform finds its handler without allocating. Before
those two, `ask` took 2153 ms in frames.

**`@many` keeps only what can reach it on the heap.** Every def and closure
method in Idyll's Cut says what it may perform (`def fib (n; k) ! {} =`).
Silo keeps on the heap only the code that can reach an `@many` effect. In
`mixed`, `fib` cannot, so it runs in frames, nearly three times faster than
on the heap. In `triples`, every def can perform `Choose`, so frames buy
nothing.

**`state` is slower in frames.** Its clause gives back a function and resumes
inside it, so its resumption isn't the last thing it does, and the fast
path doesn't apply. It waits on handlers that carry a parameter, which Silo
doesn't have yet.

## Before Silo

Measured with Idyll's own native back end (AxCut, LLVM and a C runtime,
retired 2026-10-19), on the same laptop with the same compilers but CPython
3.11.1 and Node 18.12.1:

| | fib | list | map |
| --- | ---: | ---: | ---: |
| Idyll (LLVM) | 40 | 174 | 254 |
| Idyll (LLVM), before inlining and call/ret | 157 | 161 | 329 |

There a continuation lived on the machine stack, calls were `call` and
`ret`, and known functions were inlined before LLVM saw them, which is why
`fib` ran in C's time.

## Caveats

* These are microbenchmarks on one machine, with start-up time included.
  They say where the design is fast and slow, not how a real program would
  fare.
* Idyll has 64-bit wrapping integers; the others' are as their
  languages define (Python's are unbounded). No answer here overflows.
* The Haskell `list` uses a strict list of its own, and every `list` builds
  `1000000 + r` elements in round `r`: with a constant length GHC computes
  the round once and reuses it, which is clever and not what is being
  measured.
* The C `map` allocates a new cell and frees the old one, like the others.
  A C programmer would overwrite the cell in place.

## The suite

`suite/` holds eight larger cross-language tasks, in Idyll (`fib`,
`binarytrees`, `matmul`, `rbtree`, `wordfreq`, `mandelbrot`, `pipeline`,
`contention`). Its `run.sh` builds each ahead of time for Glade and for
Silo, and times it. `docs/BENCHMARKS.md` gives the results, and what in
Idyll's Cut makes it slow where it is slow.

## The language server

`lsp/std.py` times `idyll lsp` on a file of Std, which is a package of 68
modules, analysed whole each time one changes:

    python3 bench/lsp/std.py target/release/idyll lib/Std/src/Collections/Vector.idl 140 11 3

The cloud's Linux machine (4 cores), 2026-12-23, compiled Std already kept
in `$IDYLL_HOME/cache`. Seconds.

| | first answers on opening | a hover after an edit |
| --- | ---: | ---: |
| before | 30.1 | 20.4 |
| after | 2.6 | 2.6 |

Nearly all of the time was the checker's: it is copied whole to try each
meaning of an overloaded name and each instance a search finds, and its
metas, the type of every node and its tables of the package's names were
copied with it, so that checking `N` definitions cost `N²`. They are shared
now until a copy changes them (`persistent::PVec`, `persistent::Shared`).
Checking Std whole went from 20 s to 2 s; compiling it, part by part, from 10
s to 7.

`lsp/typing.py` types a declaration at the end of a file a key at a time, 80
ms apart, as VS Code sends it (each key a change and a request for the
semantic tokens, the one before cancelled if not answered), and times the
hover on the new name and the semantic tokens after the last key; then one
edit alone and a hover:

    python3 bench/lsp/typing.py target/release/idyll lib/Std/src/Bool.idl "foo = True"

The cloud's Linux machine (4 cores), 2026-12-24, seconds. Before: every
request analysed the package whole, in turn, cancelled or not; after: an
answer is the edited module's part checked alone, against the parts it
imports as compiled before (`compiler/idyllic/src/editing.rs`), and a
request overtaken by a cancel or a later key is not analysed for.

| file | after the last key, before | after | one edit, before | after |
| --- | ---: | ---: | ---: | ---: |
| `lib/Std/src/Bool.idl` | 24.5 | 0.23 | 2.6 | 0.31 |
| `lib/Std/src/Collections/Vector.idl` | | 0.51 | | 0.56 |
| `boot/src/Parse.idl` | 90.9 | 0.91 | 44.8 | 0.93 |
| `boot/src/Elab.idl` | | 9.1 | | 9.0 |

`Elab.idl` is in the 14 modules of boot/'s checker, which import each other
in a circle and so are one part: what is left of its time is that part
checked (about 7 s). Checking only what of a part the edited module needs,
and reusing the rest from before, as Meadow's language server did with a
package's binding groups (`meadow_compiler::focus`), is what would bring
it down.

## Ordered maps

`ordmap/` times Std's `Map`, an AVL tree whose height is in its type
(`idyll.idl`), beside the unbalanced search tree it replaced, copied into
`unbalanced.idl`. Each inserts 2,999 keys, looks every one up and deletes
every one, first with the keys in order and then scattered
(`7919 * i % 2999`); both answer 8991002. `run.sh` builds each with
`idyllic -o` and times it.

    bench/ordmap/run.sh

The cloud's Linux machine (4 cores), 2026-12-24, on Silo; milliseconds,
start-up included.

| | best | median |
| --- | ---: | ---: |
| AVL (Std) | 21 | 23 |
| unbalanced (before) | 530 | 547 |

Keys in order made the old tree a list as long as the map, so each insert
and lookup took time linear in the size: that is nearly all of the 24-fold
difference, and it grows with the map (at 4,999 keys it was 53 ms against
1,648 ms). Timed a step at a time with `Std.Bench` on Glade at 4,999 keys,
scattered keys keep even the old tree fairly low, and there the AVL tree
was still 10 to 25% faster at inserting, looking up and deleting, being
lower; deleting sorted keys in the order they went in was the one step the
old tree won (1.2 ms against 5.8 ms), since its smallest key was always at
the root.
