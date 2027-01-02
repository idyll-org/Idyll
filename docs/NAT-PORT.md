# Porting "Nat as big integers" to IdyllBoot/

*A list of work: what IdyllBoot/ needs so its Cut matches the Rust
compiler's after PR 353 ("Hold natural numbers as big integers, and count
them in one step"). This branch sits on that PR's branch, so the Rust side
to compare against is here. Spec: §6.6.4, §14.8.2, §14.9, D-6.4, D-6.5.
Once IdyllBoot agrees, PR 353 can merge and this file can go.*

The Rust compiler now holds every Nat-shaped type as a runtime big integer.
A type is Nat-shaped when it has no parameters, a zero with no fields, and a
successor whose one field is the type itself (`CtorInfo::nat`). That covers
Std's `Nat`, a user's own Peano type, and `Std.Num.Int`'s `DigitFuel`, which
every program that prints an `Int` uses, so most programs' Cut changes. The
types still see `Z` and `S`; only Cut, checking of big literals and readback
change.

Glade and Silo `main` already run this well (small big integers are one
word since Glade PR 12 and Silo PR 15).

## Where it stands

IdyllBoot/ now does all of the list below, and agrees with the Rust
compiler again (see *Tests to compare*):

| Item | Rust | IdyllBoot/ |
| --- | --- | --- |
| 1–4, 7 | `lower/nats.rs`'s `counted` and `recognised` | `Nats.idl` (`counted`, `recognised`), called from `Lower.idl` (`loweredMarked`, `entryOf`) before `certain` |
| 5 | `lower/show.rs`'s `nat_show` | `Lower.natShow` |
| 6 | `Typer::counted_literal` | `Typer.countedLiteral`, used by `Lower.application` |
| 7's shapes, 9 | `counting.rs`; `termination.rs`'s `unfold_counted` | `Counting.idl`; `Eval.unfoldCounted`, `Eval.countedShape` (kept in `State.Aside`'s `aCounted`) |
| 8 | `check.rs` | `Certain.prim` (the reference interpreter's `i128`s have no port: IdyllBoot/ runs Cut on Glade and Silo) |
| 10 | `nats.rs`'s `halves` | `Eval.halves`, through `Eval.natCore` |

Fresh names go on from the lowering's in the Rust order (each fast
definition's parameters, continuation and body, then every body, then the
zero's `z`), so the Cut is the same byte for byte.

One difference is left, beside the one IdyllBoot/ already had for natural
numbers in types (its number is an `Int`, Rust's a `u128`): where a
function that need not count would make a number past `2^63 - 1` in a
type, IdyllBoot/ says `(unsupported a natural number past Int)`, as it does
for any such number; Rust works it out up to `2^128`, and unfolds as
written past that. No test meets it.

## What failed

Before this was done, on PR 353's CI, the Cut comparisons of `compiler/idyllic/tests/boot.rs`:

- `boot_lowers_as_this_compiler_does`: 848 of 2047 programs differ
- `boot_lowers_the_corners_as_this_compiler_does`: 34 of 53 differ
- `boot_builds_as_the_driver_does`: 166 of 371 differ
- `boot_builds_with_lingua_as_the_driver_does`: 1 of 1 differs

The first difference is usually line 4, where the Rust compiler writes
`val idyll:<pkg>/"#nat.zero" : ptr = ...` and IdyllBoot writes
`data idyll:Std/Num.Int.DigitFuel { Spent; More(ptr) }`.

## Lowering (Rust: compiler/idyllic-cut/src/lower/nats.rs, lower.rs)

1. No `data` declaration for a Nat-shaped type.
2. A zero is `idyll:<pkg>/"#nat.zero"`, a `val` put first of all defs:
   `val idyll:<pkg>/"#nat.zero" : ptr = prim toBig(0; μ̃ z: ptr. <z | halt>)`.
3. A successor `S(x)` is `prim add(x, 1; μ̃ s: ptr. ...)`, computed before
   the statement it is in, innermost first. Arguments of a method consumer
   are hoisted the same way.
4. A `case` on one is
   `μ̃ n: ptr. prim eq(n, 0; μ̃ b: bool. prim if(b; μ̃ u: unit. <successor arm,
   its field bound by prim sub(n, 1; μ̃ field: ptr. ...)>, μ̃ u: unit. <zero arm>))`.
5. The answer of a Nat-shaped type is shown by `prim display(x; k)`
   (`lower/show.rs`, `nat_show`; the count def is gone).
6. A literal at a Nat-shaped type that checking computes to a number
   `k <= 1024` with nothing left unknown is `prim toBig(k; μ̃ n: ptr. ...)`
   (`Typer::counted_literal`, `COUNTED_LITERAL`).
7. A non-local recursive definition whose parameters are all Nat-shaped and
   not erased, and whose case tree has one of the shapes of
   `compiler/idyllic-typecheck/src/counting.rs`, becomes two defs: itself
   with a one-step body (with fresh parameter and continuation names), and
   `<symbol>."#counted"` with its body as written. The one-step bodies:
   - down one argument (`Fast::Down`): call the base with that argument 0,
     then `add(r, mul(n, c))` for `Succ c` (`c = 1` is `add(r, n)`),
     `add(r, mul(n, arg_j))` for `Plus j`, `toInt(n)`, `mul(t, c)`,
     `add(r, u)` in i64 for `Int c`, or the same inside `#tuple` for `Boxed c`;
   - down two at once (`Fast::Both`): `m = lt(a, b) ? a : b`,
     `a2 = sub(a, m)`, `b2 = sub(b, m)`, call the base on `a2, b2`, then
     `add(r, mul(m, w))` when it wraps `w` successors.
   The big operand always goes first in a prim, because Glade types a prim's
   answer by its first operand.

## Cut checks (Rust: compiler/idyllic-cut/src/check.rs, run.rs)

8. `add`, `sub`, `mul`, `eq`, `lt` take `(ptr, i64)` operands, and
   `toBig` takes an `i64` to a `ptr`. The reference interpreter holds big
   integers as `i128` and stops on overflow.

## Checking (Rust: compiler/idyllic-typecheck)

9. `counting.rs`'s shapes are computed in one step when their arguments are
   numbers (`termination.rs`, `unfold_counted`), so a big literal in a type
   checks fast.
10. A number above 64 reads back by halves, as a nested
    `let h = half in plus h h` (or `S (plus h h)` when odd), not a tower of
    `S` (`nats.rs`, `halves`, `SPELLED`).

## Tests to compare

`compiler/idyllic/tests/counted.rs` (new) has the programs that show each
shape: 2^100, matching `Z`/`S`, a user's own Peano type, a function outside
the shapes, 10^9 through the fast functions, the notebook's fib loop to
fib 90, and big numbers in types. `tests/cut.rs`'s data test now uses a
list type, since Nat is no longer data.

`compiler/idyllic/tests/boot.rs` holds IdyllBoot/ to them: `LOWER_CORNERS`
has a function of each shape, functions of none (an erased number, a local
function, an `Int` beside the number, one that adds the number it takes
apart, a type variable's), literals (`0`, `1024`, `1025`, a function of an
`Int`, one that prints, one that may not end), `case`s and successors in
every place the rewrite looks, answers shown, and a hole solved to `100`
kept to run; `RUN_CORNERS` has 2^100, fib 90 (by matching the successor:
the notebook's loop tests it against zero, which IdyllBoot/'s termination
check does not follow yet, D-7.9) and 10^9 through Std's functions, run on
Glade; `STD_VEC_CORNERS` has large numbers in types, one
that does not hold and a hole, each read back by halves, and the shapes
used while a group is judged; and `CUT_CORNERS` has `toBig` and the
big-integer operands held to `check.rs`.
