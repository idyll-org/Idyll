# Low-level Idyll: C's memory model as an effect

*Design note. Recorded 2026-10-18 from the discussion of 2026-10-17
(ROADMAP.md, Phase 7, "Low-level code"). Step 1 of the order of work is
built (2026-12-06): `Std.Low`, described under [Step 1, as
built](#step-1-as-built). Step 4, C made of it, is built too (2026-12-17):
[Step 4, as built](#step-4-as-built); and step 2's proofs, as far as tests
give them: [Step 2, as built](#step-2-as-built). The rest is not; names
and syntax there are sketches, and the open questions are at the end.*

## What it is for

Idyll is a high-level language: garbage-collected data, closures, effects,
grades. Sometimes a piece of a program needs control over memory, such as a
hash function, a parser over a byte buffer, or an inner loop. This note
describes how that piece could be written in Idyll, proved memory-safe, and
compiled to plain C with no runtime and no garbage collector. The rest of the
program stays as it is.

The model is F*'s **Low\***. Low\* code is F* code using a library that
models C's memory: stack frames, heap regions, buffers, machine integers.
The compiler KaRaMeL turns it into readable C. HACL\* and EverCrypt, crypto
libraries shipped in Firefox, the Linux kernel and Tezos, are written this
way. Idyll already has most of what Low\* rests on: effects, dependent types,
proofs erased at grade `0`, and linear grades.

It is a fenced-off part of the language, not a second way to write
everything. Rust-style borrowing in the core language (second-class
references, lifetimes, permission tokens; discussed 2026-09-30 and
2026-10-16) is shelved behind it.

## The idea

A module marked `@extract` may use only:

- a `Mem` effect, whose operations are C's: stack frames, `alloca`,
  `malloc`, `free`, reads and writes through buffers;
- machine integers of fixed widths (`U8`, `U32`, `U64`, ...);
- first-order functions: no closures, and nothing polymorphic once proofs
  and types are erased.

Such a module has two readings.

1. **For checking and proving**, `Mem` has a *model*: a heap as a pure data
   structure. Facts about memory are ordinary propositions over that model,
   such as that a buffer is live, an index in bounds, two buffers disjoint,
   or that a function changed only one buffer. They are checked, then
   erased at grade `0`.
2. **For compiling**, `Mem`'s operations are handled by no Idyll handler. A
   back end of their own translates them one for one into C or LLVM.

The effect is the interface, and the two readings are two interpretations of
it. This is the sense in which C's memory model is a monad.

## The vocabulary

```idris
-- Std.Low: what an @extract module may use
@native U8  : Type
@native U32 : Type
@native U64 : Type
@native Buffer : Type -> U32 -> Type        -- a pointer, its length in its type

effect Mem where
  pushFrame : () -> ()
  popFrame  : () -> ()
  alloca : {a : Type} -> (init : a) -> (len : U32) -> Buffer a len   -- until popFrame
  malloc : {a : Type} -> (init : a) -> (len : U32) -> Buffer a len
  free   : {a : Type} -> {len : U32} -> (b : [1] Buffer a len) -> ()
  index  : {a : Type} -> {len : U32} -> (b : Buffer a len) -> (i : U32) -> {ok : [0] i < len} -> a
  update : {a : Type} -> {len : U32} -> (b : Buffer a len) -> (i : U32) -> {ok : [0] i < len} -> (x : a) -> ()
```

The ghost vocabulary is grade `0` throughout and erased:

```idris
Heap      : Type                                   -- the model of memory
contents  : (h : Heap) -> Buffer a len -> List a
live      : (h : Heap) -> Buffer a len -> Bool
disjoint  : Buffer a n -> Buffer b m -> Bool
unchanged : (h0 : Heap) -> (h1 : Heap) -> Bool
modifies  : Buffer a len -> (h0 : Heap) -> (h1 : Heap) -> Bool
```

## Three layers of safety

**Lengths in types make bounds checks free.** `index` and `update` take a
proof that the index is in bounds, at grade `[0]`. It is needed to check the
call and erased before code is made, so the C does no check. Where the proof
is evident, such as a loop counter below its bound, the solver finds it.
Where it is not, `if i < len then .. else ..` gives the proof in its first
branch.

**Linear handles catch the cheap mistakes for nothing.** `free` takes a
buffer's handle at `[1]`, so freeing one twice is a usage error from the
grade checker Idyll already has, with nothing to prove.

**Everything else is a proof about the heap.** Grades alone cannot stop a
read after a free. A use at grade `[0]` does not count against a linear
handle, and buffers are passed around freely. So, as in Low\*, liveness is a
fact about the heap at a point (`live h b`), and every operation requires
it. After `free b`, `live b` is false in the heap that follows, so a later
`index b` has a precondition nobody can prove: a type error, found by the
solver rather than the grade checker.

## Specifications

Low\* types each memory computation with a precondition on the heap before,
and a postcondition relating the heaps before and after (its `Stack` and
`ST` effects). In Idyll it might read:

```idris
@extract
module Sum

use Std.Low

-- the pure specification, ordinary Idyll: a list's sum, modulo 2^32
spec : List U32 -> U32
spec Nil = 0
spec (x :: xs) = x +% spec xs

sum : {len : U32} -> (b : Buffer U32 len) -> U32
    ! Mem
      requires live b
      ensures  \h0 r h1 -> r == spec (contents h0 b) and unchanged h0 h1
sum b = go b 0 0

go : {len : U32} -> (b : Buffer U32 len) -> (i : U32) -> (acc : U32) -> U32
   ! Mem
     requires live b and i <= len
     ensures  \h0 r h1 -> r == acc +% spec (drop i (contents h0 b)) and unchanged h0 h1
     decreases len - i
go b i acc = if i < len then go b (i + 1) (acc +% index b i) else acc
```

`spec`, `contents`, `live` and `unchanged` exist for the checker only.

A function that allocates scratch space opens a frame, which the C makes a
block, so nothing outlives it:

```idris
reverseInto : {len : U32} -> (src : Buffer U8 len) -> (dst : Buffer U8 len) -> ()
            ! Mem
              requires live src and live dst and disjoint src dst
              ensures  \h0 _ h1 -> modifies dst h0 h1
                                   and contents h1 dst == reverse (contents h0 src)
reverseInto src dst =
  let u = pushFrame () in
  let tmp = alloca 0 len in
  ...
  popFrame ()
```

## Checking

1. **Type-check** as any Idyll code. Lengths, indices and grades are
   checked as they are today.
2. **Generate verification conditions.** Working backwards through each
   body (weakest preconditions), state what must hold: each operation's
   precondition at its point, each call's precondition at the call, each
   postcondition at the end, and each measure decreasing.
3. **Discharge them** with an SMT solver: written out in SMT-LIB and given
   to Z3 or cvc5, as a process, as F* does. What the solver cannot prove is
   reported at the term it came from. The answer is a lemma or a proof term
   written by hand.

The same solver would serve two things the roadmap needs anyway: the
arithmetic of termination measures (Phase 2, *Termination measures*), and
grade constraints that normal forms leave undecided.

## Compiling

The `@extract` back end erases every proof, type and grade-`0` argument,
keeps what computes, and maps `Mem` to C:

| Idyll | C |
| --- | --- |
| `Buffer a len` | `a *` (and `len`, where it is kept at run time) |
| `alloca x n` inside `pushFrame`/`popFrame` | an array local to a block |
| `malloc x n`, `free b` | `malloc`, `free` |
| `index b i`, `update b i x` | `b[i]`, `b[i] = x` |
| `U32`, `+%` | `uint32_t`, `+` |
| a function | a C function; tail calls loops |

For `Sum`:

```c
uint32_t Sum_go(uint32_t len, uint32_t *b, uint32_t i, uint32_t acc) {
  if (i < len) return Sum_go(len, b, i + 1U, acc + b[i]);
  return acc;
}

uint32_t Sum_sum(uint32_t len, uint32_t *b) { return Sum_go(len, b, 0U, 0U); }
```

The restrictions on `@extract` are what make this always possible. No
closures means no heap-allocated environments; monomorphic once erased means
no run-time descriptors; machine integers means no boxed numbers. The back
end is small, and the retired `idyllic-llvm` (in git history before
2026-10-19) already covered some of the same ground.

## How it meets the rest of Idyll

**Calling it.** High-level code calls an extracted function through a
foreign interface. It passes an `Array U32` (the runtime's array, pinned for
the call) as a `Buffer`, with its length, and gets plain values back. The
interface states the specification's precondition, so a call from outside
must establish it or check it at run time.

**Running it without C.** Because `Mem` is an effect, it can also have an
ordinary handler that runs the heap model in pure Idyll. The same `sum` then
runs on the CEK machine, in the REPL, or in tests, with no C compiler
involved, and its answers can be held to `spec` and to the compiled C in the
differential style the compiler's tests already use.

**Why this rather than borrowing.** Borrowing would put lifetimes and
permissions into the core language, where every Idyll user meets them. This
keeps all of that inside modules that ask for it, and builds on machinery
Idyll mostly has: effects, dependent types for lengths, erased grade-`0`
proofs, and linear grades. What is genuinely new is the
verification-condition generator, the solver interface, and a small back
end.

## A possible order of work

1. **`Std.Low` and the heap model** (done, 2026-12-06): the types, `Mem`,
   and a handler that runs the model in pure Idyll. Programs run,
   unverified, on the existing back ends. See [Step 1, as
   built](#step-1-as-built).
2. **Bounds by types** (in part, 2026-12-17: proofs from tests; see [Step
   2, as built](#step-2-as-built)): `index`/`update` with grade-`0` bound proofs,
   discharged by the checker where normal forms decide them. No solver yet.
   The proof's form is the one the prelude's arrays take already: see
   [Bounds proofs, as arrays have them](#bounds-proofs-as-arrays-have-them).
3. **The solver**: verification conditions, SMT-LIB, Z3/cvc5 as a process;
   liveness, disjointness and `modifies`; termination measures on the same
   footing.
4. **`@extract` and the C back end** (done, 2026-12-17, ahead of steps 2
   and 3): the fragment's checks, erasure, C output, and the foreign
   interface from high-level code. See [Step 4, as
   built](#step-4-as-built).
5. **A real library in it**: a hash (SHA-256, say) checked against its pure
   specification and against a known C implementation.
6. **What Meadow's runtime needs**, to be written in this fragment (Chris,
   2026-10-26; Meadow's `docs/MEADOW-IN-IDYLL.md`): words with tagged
   immediates, blocks typed by their headers, interior pointers, C function
   pointers, C-layout structs, globals and a thread-local, C11 atomics,
   trusted primitives (the stack switch, system calls, the instruction-cache
   flush), a static library with LTO, and 128-bit and overflow-checked
   arithmetic. ROADMAP.md lists them under *Low-level code*, in the order
   the runtime uses them.

## Step 1, as built

`lib/Std/src/Low.idl` is the vocabulary and its model. Nothing is proved
yet: the model catches what later steps will prove away, as the program
runs. `examples/buffers/` is the worked program: the sum above, held to
`spec`, a reverse through scratch space in a frame, and the faults caught.
It runs on the reference machine and on Glade, with no C compiler.

```idris
use Std.Low (Mem, Buffer, index, malloc, free, runMem)

sum : {len : [] UInt32} -> (b : Buffer UInt32 len) -> UInt32 ! Mem
sum b = go b 0 0

@terminating
go : {len : [] UInt32} -> (b : Buffer UInt32 len) -> (i : UInt32) -> (acc : UInt32) -> UInt32 ! Mem
go b i acc = if i < len then go b (i + 1) (acc + index b i) else acc

-- Ok 6
runMem (\(u : ()) -> let b = malloc (2 : UInt32) 3 in let s = sum b in let v = free b in s)
```

What it has:

- `Buffer a len`, with `alloca`, `malloc`, `free`, `index`, `update`,
  `length`, `toList`, and `withFrame` (a `pushFrame`, the body, a
  `popFrame`);
- the effect `Mem`, whose operations are at the level of the model:
  `pushFrame`, `popFrame`, `allocaWords`, `mallocWords`, `freeWords`,
  `readWord`, `writeWord`;
- the model: `Heap`, every block ever made by address, each with its
  `Origin` (`Stack` or `Malloc`), its `Status` (`Live`, `Freed` or
  `Popped`) and its words; and the frames pushed, each with the blocks
  `alloca` made in it. A block that has ended keeps its address but not
  its words. `live` and `contents` are the ghost vocabulary's first two,
  as ordinary functions of a `Heap`; `disjoint` needs none, as two
  buffers are apart exactly when their addresses differ (addresses are
  never reused, and there are no buffers within buffers yet); `leaked`
  lists what `malloc` made and nothing freed;
- `runMem`, the handler, from empty memory, and `runMemFrom`, from a heap
  given, which also gives back the heap left. A run stops at its first
  `Fault`: `Freed` (a use after a free, a second free among them),
  `Popped` (a use after the buffer's frame was popped), `OutOfBounds`,
  `NotMalloced` (a free of what `alloca` made), `NoFrame` (an `alloca` or
  `popFrame` with no frame pushed), `Wild` (an address no buffer was at),
  `TooBig` (a length past `maxWords`, 2^24: a length that wrapped, say,
  where C's `malloc` would give back NULL). `describe` says each in words.

The choices it made, in place of questions this note left open:

- **Integers.** The machine integers are Idyll's own `UInt8`, `UInt32` and
  `UInt64`, not new `U8`, `U32`, `U64`: they are already machine words,
  with natives on every back end. Their `+` wraps at their width, as every
  sized integer's does, so there is no `+%` yet. Why: a proof that `+` does
  not overflow needs the solver (step 3); until then, the arithmetic the
  rest of Idyll has is the one that runs. Whether `+` demands that proof
  once there is a solver, with wrapping spelled out, is still open.
- **The length in the type** is a `UInt32`, a value, not a `Nat`:
  `data Buffer (a : Type) (len : UInt32) = Buffer (Int [])`, the `Int`
  being the block's address in the model, boxed so that a handle held
  once (as `free` holds it) still gives its address to use as often as
  the model needs. A function that needs the length at
  run time takes it as `{len : [] UInt32}`, as `sum` does, and the C
  version gets it as an argument, as the C above shows. Why: it is the
  type C has for it, and what a loop counter is compared with. A `Nat`
  would make proofs by induction easy and every comparison a conversion;
  step 2 will say whether normal forms decide enough about `UInt32` for
  `i < len`, or a proof of it, to be found.
- **What a buffer holds.** Any type with an `Integer`, the prelude's trait
  of integer types. The model keeps every element as a word, an `Int`,
  and `Mem`'s operations are at that level: a handler written in Idyll
  cannot keep values of every type in one heap, while it can keep words.
  `alloca`, `malloc`, `index` and `update` give the operations their types,
  converting through `toInt` and `fromInt`. How a buffer of bytes is laid
  out in C is the C back end's to say (step 4).
- **Linear handles go only as far as `free`.** `free` takes its handle at
  `[1]`, which the grade checker supports today. `Buffer` is not a linear
  type, so a handle held once, by a binder of grade `1`, is freed at most
  once, while one held freely, as a `let` holds what it binds, may still
  be freed twice. The model catches that one as it runs, as `Freed`.
  A read counts as a use too, so a handle held at `[1]` can only be
  given to `free`: reading it and then freeing it is two uses.
  Threading a handle through every operation was left out: it would make
  every read give the buffer back, as `MArray`'s do, and step 3 proves
  liveness anyway.
- **Bounds** are checked by the model, against the length of the block it
  made, and `index` and `update` take no proof yet. Step 2 adds the
  grade-`0` proof argument this note sketches.
- **Frames.** `alloca` needs a frame pushed; `runMem` pushes none, and
  `withFrame` is the usual way to have one. An address is never used
  again, so a dangling pointer always finds the block it pointed to, and
  why it ended.
- **A leak is not a fault.** A run that ends with blocks still allocated
  ends normally; `runMemFrom` and `leaked` show them.
- **Frames and other effects.** A body that another effect, handled inside
  `runMem`, cuts short (an exception caught there) leaves its frame pushed:
  C has no such exit, and `withFrame` says so rather than make one up.

Left for step 2: `Buffer`'s constructor is public, as Std's constructors
are, so `Buffer.Buffer [p]` can claim any length. That is harmless while
the model checks every index against the block's own length, and unsound
once `i < len` is a proof: step 2 must hide the constructor, or check the
length against the block where a buffer is made. (Done: see [Step 2, as
built](#step-2-as-built).)

## Step 4, as built

`idyllic --extract DIR PACKAGE` makes C of the functions of a package
marked `@extract`, written against `Std.Low`, and of everything they call.
It writes four files into `DIR`: `<name>.c`, one translation unit with no
runtime (it includes only `stdbool.h`, `stdint.h`, `stdio.h` and
`stdlib.h`); `<name>.h`, the marked functions' prototypes; `lib<name>.so`,
built of it by `cc -O2` (or `$CC`); and `<Name>C.idl`, an Idyll module
binding the library at the functions' types. The crate is
`compiler/idyllic-extract`; the tests are `compiler/idyllic/tests/low.rs`.

```idris
@extract                       -- or @extract(c_name)
sum : {len : [] UInt32} -> (b : Buffer UInt32 len) -> UInt32 ! Mem
sum b = go b 0 0
```

(Here as it was before step 2, `go` reading with a check; with its index
proved, the check is gone.)

```c
uint32_t sum(uint32_t len, uint32_t *b) {
  uint32_t r_1;
  r_1 = idyll_go(len, b, ((uint32_t)0u), ((uint32_t)0u));
  return r_1;
}

static uint32_t idyll_go(uint32_t len, uint32_t *b, uint32_t i, uint32_t acc) {
  ...
  for (;;) {
    __1 = (i < len);
    if (__1) {
      if (!(i < len)) IDYLL_LOW_FAULT("index out of bounds", (int64_t)i, (int64_t)len);
      x_2 = b[i];
      ...
      i = i_3;
      acc = acc_4;
      continue;
    } else {
      return acc;
    }
  }
}
```

The choices it made:

- **Where it is.** The Rust compiler only, as a pass of its own after
  checking and linking, reading the elaborated program (`Core`) and working
  the types out again with the checker's `Typer`, as the lowering to Cut
  does. front/ reads `@extract`, checks it is on a function's signature, and
  compiles the program as it would without it: `@extract` changes nothing
  about what a program means, only what more can be made of it. Why: the
  back end is a consumer of the checked program, not a part of the
  language both compilers must agree on, and its design is not settled
  (step 2 changes what it is given, step 3 what it may assume); front/
  follows once it is.
- **What C gets.** Each argument there at run time, in order: a value of
  grade `0`, a type, a proof, a trait's dictionary and a `()` are not. So
  `{len : [] UInt32}` is an argument, as LOW.md's example has it, and
  `{len : UInt32}` is not. A `Buffer a len` is an `a *`; its length is
  wherever the program keeps one. `UInt8` .. `UInt64` and `Int8` .. `Int`
  are `uint8_t` .. `int64_t`, `Bool` is `bool`, `()` is `void`.
- **Arithmetic is Idyll's.** It wraps at each width: it is done in
  `uint32_t` or `uint64_t` and cast back, so that neither a signed overflow
  nor a small unsigned type promoted to `int` is undefined. A shift is
  taken modulo the width, a signed division of the least by `-1` wraps, and
  a division by zero stops the program. A trait's method at a machine
  integer type (`<`, `>`, `!=`, `+`, `toInt`, `bitXor`, `shl`, ...), and a
  conversion (`toUInt8`, ...), is its C operator; any other function it
  calls, the prelude's and Std's included, is extracted with it if it is in
  the fragment, and refused if not.
- **Calls and loops.** Each function is a C function, `static` unless
  marked. A call of itself in tail position is a loop (`for (;;)`, its
  parameters given their new values); other calls are C calls, which
  `clang -O2` makes tail calls where they are. A call, and each read or
  write of memory, is given a variable of its own, in the order Idyll
  evaluates them, since C leaves the order of a call's arguments open.
- **Frames are blocks.** `pushFrame ()` opens a C block and `popFrame ()`
  closes it, and `alloca x n` in it is an array local to the block (a C99
  variable-length array), so it ends with the frame, on every path,
  including the next round of a loop. `withFrame (\(u : ()) -> ..)` is the
  body in a block. A frame must be pushed and popped in one function, on
  every branch alike, and not be left pushed at a return or a loop: what
  does otherwise is refused.
- **What the model catches, the C checks, where it is cheap.** An index
  out of bounds through `read` or `write` (checked against the length the
  buffer's type names, which must be there at run time: the extraction says
  so if it is not; `index` and `update` take a proof instead, and are not
  checked, step 2), a length
  past `maxWords` (2^24, as the model has it), a `malloc` that gives
  nothing, and a division by zero each call `IDYLL_LOW_FAULT`, which by
  default writes `fault: index out of bounds (4, 4)` and aborts; a program
  may define its own. A use after `free` or after a frame is popped is not
  checked: step 3 proves those away. Until it does, they are what they are
  in C, which a sanitizer finds (`-fsanitize=address`, which the tests use).
- **What is refused**, each with why and where: a function made or taken
  as a value (a closure, or a function partly applied); data other than the
  types above (a pair, a list, a string); a `case` on anything but a
  `Bool`; an effect other than `Mem` (`Div` is allowed: a loop); a handler;
  a function generic in a type; floats, for now; `Mem`'s own operations
  (`readWord`, ...) and the model's functions (`toList`, `runMem`, `live`).

**Calling it.** The binding, `<Name>C.idl`, has a type `Library` of the
functions found, `load path` to open the library and find them, and a
function for each marked one, at its types, which calls the C through
`Std.Ffi`:

```idris
-- sum, in C: sum.
@pub
sum : (lib : Library) -> (b1 : CBuffer UInt32) -> Result String UInt32 ! Process
sum (Library.Library f0 _ _) b1 =
  let len0 = Host.length b1 in
  case Ffi.callInt f0 (Arg.Int (toInt len0) :: Arg.Ptr (Host.pointer b1) :: Nil) of
    Err why -> Err why
    Ok r -> Ok (fromInt r)
```

A buffer is a `CBuffer a` of `Std.Low.Host`: memory of C's, made by the
program (`Host.new`, `Host.fromList`) and read back (`Host.toList`), whose
length the binding checks against what the function's type says, before
the call. An implicit length a buffer's type names is not taken: the
buffer says it, and every other buffer of that length is checked against
it (`reverseInto`'s `src` and `dst`); an explicit one, or a constant
(`Buffer UInt32 64`), is checked. So the unchecked `Ffi.call..` is written
once, by the extraction, from the signature it checked. A call through
`Std.Ffi` costs more than a call in C, so an extracted function is best
one that does a whole loop a call.

**Measured** (`bench/bytes/`): FNV-1a over a million bytes, fifty times,
on a 4-core Linux machine shared with other builds; median of 5, start-up
included, milliseconds.

| | with bounds checks (step 4) | indices proved (step 2) |
| --- | ---: | ---: |
| extracted C, called once from Idyll on Silo | 177 | **82** |
| ordinary Idyll, an `Array UInt8`, on Silo | 29 682 | 19 895 |
| Meadow, on Silo | 18 437 | 13 694 |
| C written by hand | 116 | 82 |

(The two columns are two runs, the machine less loaded in the second.)
With its indices proved, the extracted C is the hand-written C's speed, and
some 240 times ordinary Idyll's. Ordinary Idyll's loop is slow for reasons
of its own, which this does not touch: a sized integer's arithmetic and
`arrayGetOr` go through the runtime, some 400 ns a byte here.

**Checked** (`tests/low.rs`): `tests/low/Kernels.idl` has a sum, a reverse
in place, FNV-1a and Adler-32 of bytes, SHA-256's message schedule, and
scratch space on the stack both ways (`withFrame`, and `pushFrame` and
`popFrame` by hand). An Idyll program runs each on lengths from 0 to 1000
by `runMem` and as C through the binding, and the 40 answers agree. The
worked example's `sum`, `reverseInto` and `squaresBelow` are extracted and
called from C. The faults stop the C as they stop the model; arithmetic at
every width agrees with the model's; and each refusal above says why.

## Step 2, as built

The proofs, in the form arrays have them (below), as far as tests give
them:

- **A buffer's length cannot be claimed.** `Buffer a len` holds an
  `Address a len`, a type private to `Std.Low` whose constructor only
  `malloc` and `alloca` use. `Buffer.Buffer` is still public, but it can
  only be given what a buffer of that very type holds: `Buffer.Buffer a :
  Buffer UInt32 100` for an `a` taken out of a `Buffer UInt32 2` is a type
  error, and so is making an `Address` outside `Std.Low`. (Idyll has no
  constructors private to a public type; this gives the same.)
- **`index` and `update` take `(ok : [0] So (i < len))`**, erased, and
  the extracted C checks nothing for them. The loop's own test gives the
  proof:

  ```idris
  go b i acc = case holds (i < len) of
    Just ok -> go b (i + 1) (acc + index b i ok)
    Nothing -> acc
  ```

  The extraction makes `case holds t of { Just ok -> ..; Nothing -> .. }`
  an `if (t)`, the proof nothing in C.
- **`read` and `write` check**: they take no proof, and the model stops at
  `OutOfBounds`, as the C does. An index the program has no test for, such
  as `len - 1 - i`, is read so, or tested with `holds` (a test the C makes,
  where it would have checked anyway).

Not yet: an index known when compiled (`index w 3` of a `Buffer UInt32
64`) still needs a test, as natives never compute in either checker, so
`So (uint32Lt 3 64)` is not `So True`. That is the rest of step 2, below:
the sized integers' natives computing on literals in types, in both
checkers, and `@hint oh : So True`.

## Bounds proofs, as arrays have them

Step 2's proofs have a form already, made for the prelude's arrays
(2026-12-10). A pure read that stopped past the end would be a term of any
type, and so a proof of anything (`arrayGet #[;] 0 : Void` checked), so
the pure read now takes a proof and the read that checks says it may
abort:

```idris
data So : Bool -> Type where              -- that a test came out True
  Oh : So True

holds : (b : [1] Bool) -> Maybe (So b)    -- the proof, where it did

data InBounds (i : Int) (n : Int) : Type where
  InBounds : (lo : [0] So (intLt (intSub 0 1) i)) -> (hi : [0] So (intLt i n)) -> InBounds i n

@native
arrayAt : {a : Type} -> (xs : [0..1] Array a) -> (i : Int) -> (ok : [0] InBounds i (arrayLen xs)) -> a

arrayIndex : {a : Type} -> (xs : [0..1] Array a) -> (i : [] Int) -> Maybe (InBounds i (arrayLen xs))
arrayGet : {a : Type} -> (xs : [] Array a) -> (i : [] Int) -> a ! Abort
```

A proposition is a `So` of a test the program can run, or a data type
of several; a proof is found by running the test (`holds`), and the
branch where it came out `True` has it. A native may take such proofs
after what it takes at run time, at grade `0`; both compilers erase them
(`Native::proofs`, front/'s `Decl.proofsOf`), so the runtime's primitive
is given what it always was. A constructor's field at grade `0` is not
there at run time either, so an `InBounds` holds nothing, and a check
makes one object, the `Just`. And a function with only a proof still to
come, `arrayAt xs i` or `\(ok : [0] So b) -> ..`, does nothing until it is
given it.

How `Std.Low` carries it over:

- **`index` and `update` take `(ok : [0] So (i < len))`.** A `UInt32` is
  never below `0`, so one `So` is the whole bound. The loop of the
  worked example gets it from the test it makes anyway:

  ```idris
  go b i acc = case holds (i < len) of
    Just ok -> go b (i + 1) (acc + index b i ok)
    Nothing -> acc
  ```

  `Mem`'s operations stay at the model's level, and the model still
  checks; with the proof, its `OutOfBounds` is never reached, and the C
  back end has no check to drop.
- **Normal forms decide too little yet.** A literal index into a buffer
  of literal length should need no test: `So (uint32Lt 3 5)` is `So True`,
  and `So.Oh` fits it. On `Int`, whose tests are primitives, it does:
  `InBounds.InBounds So.Oh So.Oh` is an `InBounds 1 3`, and half of one
  where half is known. But natives never compute in the checker (neither
  `arrayLen #[1; 2]` nor `uint32Lt 3 5` reduces), so a proof about an
  array's length or a `UInt32` always comes from a test. Step 2 should let the sized integers' natives
  compute on literals in types, in both checkers (the Rust checker's
  primitives do already, on `Int`; Strata's likewise), and check that
  `i < len` unfolds through `PartialOrd UInt32` to `uint32Lt i len`
  there. Then a hint, `@hint oh : So True`, can let auto search supply
  the proofs that normal forms decide, and the rest come from tests.
- **The constructor.** A proof about `len` means something only if the
  buffer is that long, which is the note above: `Buffer.Buffer` must be
  hidden, or checked where a buffer is made.

`Std.Collections.MArray` is where this did not reach: a mutable array's
length is not in its type, nor any term a proof could mention, so its
read checks every index (`tryRead`, `readOr`, and `read`, which aborts),
and the runtime's read is the module's own. `Buffer a len` has its length
in its type, and so is the case the proofs fit.

## Open questions

- **How specifications are written.** Either `Mem` becomes an effect indexed
  by pre- and postconditions, as Low\*'s `Stack` is (a Dijkstra monad), or
  specifications stay as erased proof arguments and results with an explicit
  ghost heap. The first reads better; the second needs less new machinery in
  the checker.
- **Trusting the solver.** Either trust its answers as F* trusts Z3's, or
  have it produce certificates (proofs, or unsat cores to replay) that the
  checker verifies.
- **How far linear handles go.** Grades could carry more of liveness (a
  handle returned from each operation, threaded through), at the price of
  verbose code; or carry only `free`'s, leaving the rest to heap proofs, as
  above. Step 1 carries only `free`'s.
- **Integers.** Whether `U32` arithmetic wraps by default (`+%`), or `+`
  demands a proof of no overflow, as Low\*'s does, with wrapping spelled out.
  Step 1 wraps, as Idyll's sized integers do; the question returns with the
  solver.
- **What crosses the interface.** Which high-level values may be passed in
  (arrays only, or also records laid out as C structs), and who checks the
  precondition at the boundary.

## Prior art

- F*'s Low\*, and KaRaMeL, its compiler to C: Protzenko et al.,
  *Verified Low-Level Programming Embedded in F\** (ICFP 2017).
- HACL\* and EverCrypt, crypto written in Low\*: Zinzindohoué et al. (CCS
  2017), Protzenko et al. (S&P 2020).
- Granule, for linear and graded types alongside effects; and Idris 2's
  QTT, for erasure by grades.
