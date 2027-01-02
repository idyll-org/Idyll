# Choosing the dynamic semantics: operational or denotational

**Status: Decided by Chris on 2026-12-29: small-step operational semantics.**
Chapter 12 ([12-dynamic.md](12-dynamic.md)) is written in that style. The
rest of this file is the record of the proposal.

## What has to be described

Whatever style chapter 12 uses, it has to say what these do, because they
are in the language today:

1. **Call by value, left to right**, with types and grade-`0` terms erased
   and never computed (`idyll-eval/src/lib.rs`).
2. **Algebraic effects and handlers**, with continuations resumed at most
   once, or any number of times for a `@many` operation; effect rows; `Div`
   as the effect of maybe not finishing.
3. **The world**: `Console`, `Fs`, `Process`, `Random`, `Time`... handled by
   the runtime, not by the program.
4. **Threads, channels and transactions** (`Std.Thread`, `Std.Stm`):
   real concurrency, with more than one possible outcome.
5. **Linear values updated in place** (`Std.Collections.Mut`): a write
   makes a new array as far as the program can tell, but the runtime may
   reuse the old one because nobody else can see it.
6. **`Thunk` and codata**: suspended computations, forced at most once and
   cached, and destructors observed on demand.
7. **Bounded runs**: a macro or a derive runs at compile time within a
   budget counted in steps of the reference machine (`IdyllBoot/Machine.idl`
   ports those steps one for one), and the tests give the reference
   interpreter a budget of steps too.
8. **64-bit wrapping integers, IEEE floats**, and natives (`@native`) whose
   meaning is given one by one.

## The two styles

**Operational semantics** says how a program runs: a relation between
states, `e ⟶ e'` (small-step: one step at a time) or `e ⇓ v` (big-step: a
whole run at once). The meaning of a program is the sequence of steps it
takes and where they lead.

**Denotational semantics** says what a program is: a function `⟦e⟧` into a
mathematical domain, so that `⟦f a⟧` is built from `⟦f⟧` and `⟦a⟧`. The
meaning of a program is that object, and how it is reached does not count.

## How each fits Idyll

| What has to be said | Small-step operational | Big-step operational | Denotational |
| --- | --- | --- | --- |
| Evaluation order, erasure | Direct: evaluation contexts fix the order | Direct | Indirect: order is visible only through effects |
| Handlers, one-shot and `@many` | Standard and direct: a handler is a frame of the context, `op v` captures the context up to its handler (as in Koka's and Eff's papers) | Possible, but continuations are awkward to state | Well understood (free algebras and their handlers), but the model is heavy |
| `Div`, programs that never finish | A run with no end | Needs a separate coinductive judgment | Needs domains (least fixed points) |
| Threads, `Stm` | An interleaving of steps; more than one outcome falls out | Very awkward | Needs powerdomains or resumptions: hard, and hard to read |
| Linear arrays updated in place | Can state both the copy-meaning and that the copy is never observed | Same | States the copy-meaning cleanly; in-place reuse is invisible to it (both a strength and a gap) |
| Step budgets of macros and derives | Steps are the unit the budget counts | Not expressible | Not expressible |
| Checking Glade and Silo against it | A test runs a program and compares outcomes; the reference interpreter *is* a machine for these rules | Same, less directly | Needs an interpreter derived from it first |
| Equational reasoning ("these two programs mean the same") | Needs contextual equivalence, proved from the rules | Same | Its main strength: equal denotations, equal programs |
| Length and readability | Moderate: one rule per construct and step | Shortest | Long for the effectful parts |

## What exists already

The repository already has an operational semantics, unwritten as a
document: `idyll-eval` is a CEK machine for elaborated Core and calls
itself "the specification of what an Idyll program computes"; its tests
hold Glade, Cut and (through the corpora) Silo to it, and `IdyllBoot`'s
`Machine.idl` ports it step for step. A small-step semantics for Core can
be written so that this machine is shown to implement it, rule by rule.

## Recommendation

**Small-step operational semantics on Core as the normative definition**
(option 1), with evaluation contexts for order and handlers, and a
separate section stating that the CEK machine of `idyll-eval` implements
it. The reasons: effects and handlers, `Div`, threads, in-place linear
updates, `Thunk` caching and step budgets are all about *how* a program
runs, which this style states directly; it matches what the repository
already has; and the runtimes can be checked against it with ordinary
tests.

A denotational model of the pure, total fragment (no `Div`, no world, no
threads) could be added later as an informative appendix, for reasoning
about programs being equal. It would not be the definition.

## The options

1. **Small-step operational on Core** (recommended).
2. **Big-step operational on Core**: shorter, but `Div`, threads and step
   budgets need extra machinery.
3. **Denotational**: best for proving programs equal, heaviest for effects
   and threads, and furthest from how the runtimes are tested.
4. **Small-step now, plus a denotational appendix for the pure fragment**:
   option 1 with option 3's strength where it is cheap.
