# Codata and copatterns in Idyll: a feasibility report

*Written 2026-12-16 as a proposal. **Phases B and C are now built in the
Rust compiler** (2026-12-23; see [What is built](#what-is-built) just
below): codata is a Core form, copatterns are a result split, a codata
value lowers to one Cut `cocase`, and productive corecursion is seen to be
so by an observation slot in the size-change termination check. Phase A
was skipped. IdyllBoot/ has none of it yet:
[CODATA-PORT.md](CODATA-PORT.md) lists what it needs, file by file. The
rest of this report is the proposal as written, before the decisions
below; where they differ, the decisions win.*

*Claims marked **[ran]** were checked by running programs with
`target/debug/idyllic` or by running their Cut on Glade and Silo. The
programs are in `/tmp/claude-0/s/911750812195/scratchpad/codata/`
(`tN_*.idl`, `pN_*.idl`, `tree.cut`). Claims marked **[read]** come from reading the code, and the
others are inference or proposal.*

## What is built

The user's example, as it is written now and checked and run by
`compiler/idyllic/tests/codata.rs`:

```idris
codata TreeVisitor (a : Type) where
  VisitLeaf : TreeVisitor a -> Int -> a
  VisitBranch : TreeVisitor a -> a -> a -> a

codata Tree : Type 1 where
  Walk : Tree -> {a : Type} -> TreeVisitor a -> a

leaf : Int -> Tree
(leaf x).Walk v = v.VisitLeaf x

branch : Tree -> Tree -> Tree
(branch l r).Walk v = v.VisitBranch (l.Walk v) (r.Walk v)

summing : TreeVisitor Int
summing = cocase
  VisitLeaf n -> n
  VisitBranch a b -> a + b

(branch (leaf 1) (branch (leaf 2) (leaf 3))).Walk summing
```

Decided, where the proposal below said otherwise or left it open:

- **Destructors are upper case**, as constructors are, and live under
  their type: `Tree.Walk`, `use Tree.*`. A projection takes an upper-case
  name after the `.`, `t.Walk v`, and `Tree.Walk` (one `QualUpper` token)
  is the destructor wherever that name means it. A destructor is a
  function too: `Stream.Head s`, or `Stream.Head` passed on.
- **`cocase`**, a keyword with a layout block, alternatives `D x -> e`.
  `codata` and `cocase` are reserved words.
- **Copattern equations** project after a closing parenthesis,
  `(f p).D x = e`, nesting `((f p).D x).E y = e` or chaining
  `(f p).D.E y = e`; and a definition of no arguments projects its own
  name, `ones.Head = 1`. The dot-pattern hazard is avoided because a
  copattern's `.` follows `)` or starts the equation's name.
- **The value observed is the first explicit argument** of each
  destructor's type, used at most once (`[0..1]`) unless it says
  otherwise, `(self : [g] T a) -> ..`; a later destructor's type may
  observe an earlier one, `Snd : (p : Sigma a b) -> b p.Fst`.
- **A destructor that binds a type makes its codata type large**
  (`Type 1`), inferred when no kind is given. There is no impredicativity:
  `tests/universes.rs` is unchanged.

How it works:

- **Core**: `Cocase` (a method for each destructor) and `Proj` (a
  destructor applied), with `Elim::Proj` on neutral values. Conversion
  compares two `cocase`s method by method, and a `cocase` with anything
  else by observing the other side (lazy eta, never by type). A
  definition by copatterns unfolds only under a projection it has a
  method for, so `(nats n).Tail` and `nats (n + 1)` are convertible and
  `nats n` is never unfolded on its own.
- **Matching**: copatterns are a *result split* in the case-tree
  elaborator: one method per destructor, each checked against the
  destructor's type at the value built so far; the methods' usages are
  joined as a `case`'s branches are, so a linear variable is used once in
  each (the t13/t14 example). A missing destructor is "not every
  destructor is defined" and names it; a codata type with no destructors
  has one value, the empty `cocase`.
- **Positivity**: a codata type must occur strictly positively in its
  destructors' types after the value.
- **Productivity** (Phase C): each definition has one more slot in the
  size-change test, `Obs`, how many more times what it gives is observed.
  The walk of a body keeps a *credit* where what a term gives is what the
  definition gives: 0 at the top, one more inside a `cocase`'s method,
  one less under a projection, kept through a `case`'s alternatives, a
  `let`'s body, a lambda and a constructor's fields, and none in an
  argument to anything else or a `case`'s scrutinee. A call made at a
  credit above 0 has `Obs` smaller, at 0 the same, else unknown. So
  `(nats n).Tail = nats (n + 1)` and `ones = cocase { Head -> 1; Tail ->
  ones }` are accepted with nothing said; `bad.Head = bad.Head`, `box.Unbox
  = box.Unbox` and `(skip n).Tail = (skip (n + 1)).Tail` are refused, "no
  round calls it under more destructors than observe what it gives"; and
  `Tail -> smap f nats` is unknown, as `smap` may observe it as often as it
  likes. Rounds that observe mix with rounds that make an argument
  smaller (`zigzag`). A group seen to end this way is transparent, and,
  its case tree being a result split, unfolds only under a projection it
  has a method for (Agda's rule): `(nats 0).Tail` is `nats 1` in a type,
  `ones.Tail` is `ones`, and `nats 0` is never unfolded, so conversion
  stays decidable; two definitions of one stream are not convertible.
- **`Div` and `@terminating`** stay the way out for what is not
  productive. A method whose destructor's type says `! Div` where the
  method's own lambdas get to runs only where `Div` is allowed, as a
  lambda whose own type says so does (phase 0, #170): a group not seen to
  end is seen again with what such methods and lambdas do left out, and is
  accepted, opaque, if it ends then (`(spin n).Tail = (spin (n + 1)).Tail`
  at `Tail : Lazy a -> Lazy a ! Div`); the head is still a value. A
  definition vouched for by `@terminating` is opaque too.
- **Lowering**: a codata value is one Cut `cocase` with a method per
  destructor in declaration order; a projection is a method call. A
  method takes no parameters and one continuation; a destructor that takes
  arguments has a method that returns a closure, and a type-binding one a
  generic closure (the `#genericN` scheme lambdas over types use). The
  reference interpreter (`idyll-eval`) runs codata too.
- **Tooling**: the formatter, the VS Code grammar and keyword completion
  know the new forms. TUTORIAL.md has a section, "Codata and copatterns".

Not built, or not yet:

- **Productivity through a function**: a call given to a function that
  is not a constructor, `Tail -> smap f nats` or `1 + (down n).Head`, is a
  round with nothing known of its observations. Sized types would see
  more; they are not planned.
- **A copattern definition with `with`**, and one that mixes plain and
  copattern equations (an error, "an argument where a destructor is
  observed").
- **A type variable generalised before the value** in a destructor's
  signature: it must be bound after it, `{b : Type}`.
- **Extraction** refuses a codata value.
- **IdyllBoot/**: see [CODATA-PORT.md](CODATA-PORT.md). Until it is ported, no
  codata program is in the shared corpus or in TUTORIAL.md's sessions.

## Summary

- **The user's example works today, encoded.** It is not recursive (`leaf`
  and `branch` only observe their arguments), and Idyll already has the
  pieces it needs: higher-rank arguments, records with projections, and
  closures. Written as a `data` type of one function field in `Type 1`, it
  checks and runs in both forms, with `forall a.` given implicitly or
  explicitly **[ran: t4, t6, t15]**.
- **Three things stand in the way of writing it as given:**
  1. The syntax clashes with what exists.
  2. A `record` cannot hold a polymorphic field, which is a gap in how
     record levels are computed.
  3. A codata type with `forall a.` in a destructor is large (`Type 1`),
     so it cannot go in a `List`. This is the real constraint, and the
     author has to decide on it.
- **First-class codata pays off in three places**, and none of them shows
  up in the user's example:
  1. **Productive corecursion.** The termination checker rejects it today
     (`nats n = Stream { head = n, tail = \u -> nats (n + 1) }` is refused,
     even when the tail's type says `Div`) **[ran: t8, t9]**.
  2. **Additive (`&`) sharing of linear variables between destructors.** A
     record of closures counts them multiplicatively **[ran: t13 vs t14]**.
  3. **One Cut object per value.** Cut already has multi-method `cocase`,
     and Glade and Silo run it **[ran: tree.cut]**.
- **The recommendation is three phases:**
  - **(A)** codata as surface sugar over records, in a few hundred lines a
    compiler;
  - **(B)** codata as a Core form, with copattern matching and lowering to
    multi-method `cocase`;
  - **(C)** productivity through an observation-depth slot in the
    size-change termination checker that already exists.

  Phase C is the part that matters for soundness. Phase B is the largest.

## 1. Feasibility in each compiler

### 1.1 Syntax

Each of the user's three surface forms clashes with something Idyll
already has.

**`.D` projection.** The parser reads `e.f` only when `f` is lower case.
`atom.foldl(Period.then(lower()))` is at `idyllic-parser/src/lib.rs:2029-2034`
**[read]**. Both `v.VisitLeaf` and `r.Walk` fail with "found 'VisitLeaf'
expected identifier" **[ran: p1, p2]**. The lexer makes `Tree.Walk` a single
`QualUpper` token, meaning a constructor under its type
(`idyllic-lexer/src/token.rs:36-43`) **[read]**. So upper-case destructors
would collide with the one-token qualified-constructor rule wherever the
left side is upper case. They would also go against convention: upper case
introduces (constructors), and record fields, which eliminate, are lower
case.

*Proposal:* destructors are lower case and read exactly as record fields
are, `t.walk v`, `Tree.walk t v`. The renamer already resolves `p.x` by
field name among the records in scope, leaving the choice to the checker,
by type, where several share the name (`idyllic-rename/src/lib.rs`, `projection`;
`front/src/Rename.mw:1000`) **[read]**, and codata destructors can join
that table. The example becomes:

```idris
codata TreeVisitor (a : Type) where
  visitLeaf   : TreeVisitor a -> Int -> a
  visitBranch : TreeVisitor a -> a -> a -> a

codata Tree : Type 1 where
  walk : Tree -> {a : Type} -> TreeVisitor a -> a
```

**`{D x -> e}` comatch.** Braces already have five meanings:

- an implicit binder;
- an implicit argument given by hand, `f {Int}`;
- a record update, `{ p | x = 3 }`;
- an effect row, `{Log | e}`;
- explicit layout.

front/'s grammar reads `{ … }` in a term as one form and sorts it out
afterwards (`front/src/Syntax.mw:24-25`) **[read]**. The roadmap fixed
"braces before `->` are an implicit binder" (ROADMAP.md:594). Today
`{ walk v -> x }` is parsed as the start of a binder and fails at `}`
**[ran: p4]**. In argument position it is genuinely ambiguous: `f {Walk v
-> e}` already means "give `f` the implicit argument `Walk v -> e`", which
is a function type. *Proposal:* use a keyword with a layout block, as
`case … of` has, and name it for Cut's form:

```idris
leaf x = cocase
  walk v -> v.visitLeaf x
```

**Copattern equations.** `(leaf x).walk v = …` fails in the Rust parser at
`=` **[ran: p3]**. The term parses (projection, then application). What is
missing is a declaration form whose left side is a head applied to
patterns, then a spine of `.d` and patterns. front/ reads an item as a term
followed by `= e` and decides afterwards what it was (`Syntax.mw:10-14`), so
it needs only a new case in `View` **[read]**. Two hazards:

- `.e` is already a dot pattern (`idyllic-parser/src/lib.rs:1639`). A
  copattern projection therefore has to follow a closing parenthesis with
  no space, or the head has to be parenthesised. Agda's `f x .tail` form
  would be ambiguous.
- Every corpus program goes through both formatters, so
  `idyllic-format` and `Format.mw` need the new forms.

*Cost:* small in both parsers. The risk is mostly in front/'s LL automaton:
one more keyword, one more item shape.

### 1.2 Higher rank and `forall`: verified

`forall a. T` is `{a : Type} -> T`, or `(a : Type) -> T` given explicitly.
**[ran]** results:

- A rank-2 argument works with an implicit binder (`both : (f : {a : Type}
  -> a -> a) -> (Int, String)`, t1) and with an explicit one (t2).
- A constructor field of type `{a : Type} -> Visitor a -> a` works when the
  type is declared `data Tree : Type 1` (t6 prints `(6, "(1 (2 3))")`). So
  does a plain alias, `Tree : Type 1; Tree = {a : Type} -> Visitor a -> a`
  (t15). The implicit `a` is inferred at each `walk l v`.
- The `record` form of the same thing is rejected: "field too large for its
  data type … lives in Type 1, but Tree lives in Type" (t3). A record's
  level comes from `large = fields.iter().any(|(_, ty)| ends_in_type(ty))`
  (`idyllic-parser/src/lib.rs:1190`), which notices a field that *is* a
  type but not one that *quantifies over* types. `record T : Type 1 = …`
  does not parse either (t5). This is a small, separate fix.
- A large codata type cannot be an element of a `List`. `List Tree` fails
  with "expected Type, but this has type Type 1" (t7), because levels are
  numbers and `List` takes a `Type` (TUTORIAL "Universe polymorphism"). The
  example is the final, Böhm–Berarducci-style encoding of a tree, and in a
  predicative, cumulative hierarchy that encoding is large. The paradox
  tests forbid exactly this shape, `data Poly = Poly ((a : Type) -> a -> a)`
  (`compiler/idyllic/tests/universes.rs:90-100`). Making codata impredicative
  would undo the reason those tests exist, and it is not recommended.
  Universe polymorphism is the remedy.

### 1.3 Elaboration and the checker's representation

Core (`idyllic-typecheck/src/core.rs:40-97`) has `Pi`, `Lam`, `App`, `Case`
and `Opaque` (constructors and recursive definitions), but nothing for
codata. Records are not a Core form either. The parser desugars a record
into a data type of one constructor and one projection function a field,
whose `self` is taken at `[0..1]` (`record_parts`, `lib.rs:1179-1251`;
TUTORIAL "Records") **[read]**. There are two ways to bring codata in.

**(A) Sugar over records.** This is what traits already are (ROADMAP.md:618).

- `codata T where d : T -> A` becomes `record T = { d : A' }`, where `A'`
  is `A` with each destructor that has no arguments turned into a thunk,
  `() -> A`. Otherwise a comatch would compute `head` when the object is
  built, which is wrong for an effect or `Div`.
- `cocase` becomes a record literal of lambdas.
- A copattern equation becomes one equation that builds the record, its
  copatterns grouped by destructor.
- `e.d` becomes the projection, followed by `()` for a thunk.

The checker, termination, Cut and both back ends see nothing new. The cost
is that the three benefits listed in the summary are lost.

**(B) Codata in Core.**

- Add `Core::Cocase(Vec<Method>)` and `Value::Cocase(Env, …)`, a closure for
  each method or one shared environment.
- Add `Core::Proj(e, d)` and an `Elim::Proj(d)` beside `App`, `Unbox` and
  `Case` (`value.rs:22-31`), so that an observation of a neutral term is
  stuck on its spine, as in Agda.
- In `unify` (`unify.rs:98-200`), compare `Proj` spines structurally, and
  use *lazy* eta for codata: a `cocase` against a neutral `n` is compared
  destructor by destructor against `n.d`. This copies the existing
  Lam-against-anything eta rule (`unify.rs:115-125`) **[read]**. Eta
  expansion is never type-directed, so recursive codata cannot unfold
  forever in the unifier.
- In the evaluator, `vproj` on a `Value::Cocase` picks the method.

A tempting middle way encodes a codata type as a Pi over an enumeration of
its destructors, `T ≅ (d : TD) -> F d`, with a `case` over `d`. It gets eta,
additivity and unfolding control from what exists. It breaks on dependent
destructors, though, where `snd : (s : S) -> B (s.fst)` makes `F` mention
the value itself. It also gives every observation the representation `any`
in Cut. The Core form is cleaner.

**Elaboration.**

- A codata declaration elaborates like a data declaration: a type former,
  plus each destructor as a declared signature whose first explicit
  argument is the value itself. Keeping that `self` explicit, as the user's
  example does, is useful, because it is where a grade goes:
  `walk : (self : [0..1] Tree) -> …`.
- Checking `cocase` against `T params` checks each method against the
  destructor's type, with `self` instantiated to the object being defined.
  That is how a record's later field reads earlier ones off `self` today.
- Copattern equations reuse the case-tree compiler (`matching.rs`,
  `front/src/Matching.mw`). A problem whose next element is a projection
  makes a *result split*, as Agda does: a `cocase` node whose methods are
  the subproblems. Coverage checks that every destructor appears. The
  existing `split`/`intro`/`leaf` structure (`matching.rs:371-862`) has the
  right shape for this, but it is the most intricate code that changes.

### 1.4 front/

front/ mirrors every one of these passes: `Surface.mw` (3,001 lines),
`Rename.mw` (2,204), `Elab.mw` (3,255), `Check.mw` (683), `Matching.mw`
(1,464), `Termination.mw` and `Calls.mw`, and `Lower.mw` (4,996)
**[read]**. Every pass is compared with the Rust compiler's, dump by dump
(`compiler/idyllic/tests/front.rs`: tokens, parse, renames, types,
messages, error places, Cut, packages). Anything new is therefore written
twice and printed identically twice. Phase A changes only `Surface.mw`,
`Syntax.mw`, `Rename.mw` and the formatter. Phase B changes everything down
to `Lower.mw`.

## 2. How codata relates to what Idyll already has

- **Records are half of codata already.** A projection is an observation,
  `p.x` is `Point.x p`, and a record of functions is an object. What makes
  records data is that they are built from *values*: every field is
  computed when the record is made, and every field closure is a separate
  heap object inside a constructor. The Cut of t6 shows exactly that,
  `Tree.MkTree(cocase { apply … })` **[ran]**. Codata reverses that. Each
  destructor is code that runs when it is observed, and there is one object.
- **Traits are records, so they are codata in spirit.** A dictionary is a
  record of methods, and an instance is a recursive definition building it
  (ROADMAP.md:618-640). Instances already need a special case for being
  "made" versus a method being "run": a method that is no function,
  `zero : a`, is computed when the instance is made (TUTORIAL "Traits"),
  and calls.rs has `Counted::Made`. With codata, a dictionary could be a
  `cocase` and an instance a comatch, which would remove the need to wrap
  methods in lambdas so that an instance "is not needed to make itself".
  This is a possible later simplification, not a requirement.
- **Effects and handlers are codata in Cut.** A resumption is an object
  with `apply` and `resume` methods (`idyllic-cut/src/lower.rs:2660-2673`).
  In the runtimes, handlers, closures and continuations are the same kind
  of heap object: codata with a method table and captured values.
  Codata in the language does not interact with handlers semantically. A
  destructor's type may carry a row like any arrow's.
- **Streams.** `Std.Stream` is push-based. A producer `yield`s, and the
  consumers are deep handlers. `take` stops by not resuming
  (`lib/Std/src/Stream.idl:1-18`). A codata `Stream` would be the pull-based
  dual, a lazy list. It is useful for proofs about infinite objects, and is
  not a replacement. Today the pull form needs `@terminating` or `Div`
  (t8-t10).
- **Cut is ready.** It has `cocase { m(x; k) => s; … }` and method calls
  `m(p; c)` with arbitrary names (Glade's `docs/CUT.md`, "Cut: the upper
  IR"). Idyll's Cut AST has `Producer::Cocase(Vec<Method>)`
  (`idyllic-cut/src/lib.rs:166-180`).
  Its checker, flow analysis, copy checker and reference interpreter are
  agnostic about method names: no `"apply"` appears outside `lower.rs`
  **[read]**. A hand-written Cut program with the example's two codata
  types prints `60` on Glade and on Silo **[ran: tree.cut]**. Its
  `TreeVisitor` has two methods, and `Tree`'s `walk` takes a descriptor
  for `a`.

## 3. Interaction with other features

### 3.1 Dependent types: conversion and normalisation

What keeps unification terminating is that recursive definitions are
opaque. A group the termination checker passes becomes *transparent*, and
it unfolds only when its case tree can choose a branch
(`idyllic-typecheck/src/lib.rs:84-91`; `termination.rs:44-58`;
`eval.rs:91-99`). A group marked `@terminating` is "taken at its word, and
not checked: it stays opaque" (`elab.rs:1705-1714`). **[ran: t11, t12]** confirm
this: with `@terminating nats`, `(nats 0).tail ()` does not reduce to
`nats 1` in a type.

That design fits copatterns well. A definition by copatterns has a case
tree whose root is a *result split*, so "unfold only when the tree can
choose" becomes "unfold only under enough projections". This is Agda's
rule, which is what makes definitional equality decidable for coinductive
definitions. Concretely:

- `nats n` stays a constant.
- `(nats n).tail` unfolds to `nats (n + 1)`.
- Two different definitions of the same stream are *not* convertible.
  Bisimilarity is a proposition, written as its own codata type, not
  judgmental equality.
- Eta for codata is lazy, as in §1.3. It is safe because a neutral is only
  ever compared against a `cocase` that is already present.

**Dependent copatterns** come almost for free from the "`self` is an
explicit argument" convention:

```idris
codata Sigma (a : Type) (b : a -> Type) where
  fst : Sigma a b -> a
  snd : (s : Sigma a b) -> b s.fst
```

Records already do the same for later fields (`Sized.items : (self : …) ->
Vec (size self) Int`). **Indexed** codata (`codata Vec' : Nat -> Type`) can
wait.

### 3.2 Termination and productivity

**Is unproductive corecursion a soundness hole? Yes, if it is allowed to
be pure.** Idyll relies on "only total code can make" a value of grade `0`.
An erased `Eq n m` is trusted to be `Refl` (TUTORIAL "Types are total").
Suppose this definition were pure:

```idris
box.unbox = box.unbox     -- box : Box, unbox : Box -> Void
```

Then `box.unbox` would be a proof of `Void`. Observing it would also make
the type checker loop if the definition unfolded.

Today Idyll is sound here and conservative. Both the unproductive `bad`
(t17) and the productive `nats` (t8) are rejected with "may not terminate",
because a call inside a lambda that escapes into a constructor is treated
as a call with nothing known (`calls.rs:24-37`, `Walk::escape`) **[read,
ran]**. The rejection holds even when the field's own type says `! Div`
(t9). `declares_div` looks only at the types of the group's own members
(`closing.rs:219`). Crediting a `Div` written on the arrow the recursion
goes round would be a small, independent improvement.

**What productivity needs.** The size-change machinery already has
synthetic parameters, the `Slot`s `Param`, `Down` and `Up` for `Int`
measures (`termination.rs:136-170`). Add one more slot, *observation
depth*:

- A copattern clause `(f ps).d1 … .dn` has depth `n`.
- A recursive call `f es` reached in its right-hand side, then observed
  `m` times there, is *Smaller* in that slot when `m < n`, and *Same* when
  `m = n`.

`(nats n).tail = nats (n + 1)` has `0 < 1` and is accepted.
`box.unbox = box.unbox` has `1 = 1` and is rejected. Calls from inside a
`cocase` method are run only when that method is observed, so `trace.rs`
and `calls.rs` (and `Trace.mw` and `Calls.mw`) treat a `cocase` built in
the result as a set of nodes reached at depth plus one. They do not use
the escape rule for it. A recursive call passed to a function that isn't a
constructor or a comatch (`map nats xs`) stays unknown, as now. That
covers guarded corecursion and size-change-style mixed induction and
coinduction. Sized types are not needed at first. They would be a far
larger change (size variables in types and in unification). The existing
`Div` effect and `@terminating` stay as the way out. A non-productive
definition can put `! Div` on its destructor's arrow, which is where the
loop goes round.

The front/ version, `Termination.mw` (321 lines) and `Calls.mw` (872),
needs the same change, with matching messages.

### 3.3 Grades and linearity

- A projection takes `self` at `[0..1]`: reading one field drops the
  others. That is the additive product `&` of linear logic, which is what
  codata is. Codata should keep that default, with `[]` for observing many
  times and `[1]` for a protocol-like object that must be observed exactly
  once.
- The difference from records is inside a comatch. Only one method of a
  linear object ever runs, so the methods should be counted like a
  `case`'s branches (join), not like a constructor's fields (sum).
  **[ran]**: the record `Choice { left = \u -> x, right = \u -> x + 1 }`
  with `x : [1] Int` is rejected, "x has grade 1, but is used 2 times"
  (t13). The same choice written as a `case` on a `Side` is accepted (t14).
- Phase A therefore cannot give linear codata. Phase B gets it by checking
  `Cocase` the way `Case` is checked.
- A shared object with `[]` methods that close over a linear variable must
  still be refused. The rule is the one that already applies to promoting
  a closure (`[e]`).

### 3.4 Effects

A destructor's type may carry a row, `next : Gen a -> a ! {Yield a | e}`,
exactly as a field's function type may today. Cut methods carry rows
already (`Method::row`, `idyllic-cut/src/lib.rs:172-180`). The open
question is effect polymorphism over a codata *type*, `codata Gen (e :
Effect) a`. That should work, as data types take rows today. A nullary
destructor with effects needs to be a method, not a computed field, which
is a further reason against Phase A's eager fields.

### 3.5 Coverage

Copattern coverage is "every destructor is defined, once, for every
combination of the ordinary patterns". It nests with ordinary splitting:
`(f Z).head = …; (f (S n)).head = …; (f n).tail = …` is a split on `n`
under `head` only. The coverage and `impossible` machinery in `matching.rs`
already reports missing constructors. Missing destructors are a new kind
of message. Absurd copatterns (a codata type with no destructors) give the
unit-like object, `cocase {}`.

### 3.6 Lowering to Cut, and the runtimes

- A codata value is one `Producer::Cocase` with a method for each
  destructor. A projection is `<e | d(args; k)>`.
- A destructor that quantifies over a type (`walk`) runs into "a method
  binds no representation variable". The existing generic-closure scheme
  (`lower.rs:1828-1850`, `Lower.mw:2154-2172`) already solves that: the
  method passes the descriptor on to a lifted generic `def`. t6's Cut shows
  `leaf."#generic1" <'a = d_a>` **[ran]**.
- Glade and Silo represent an object as a method table plus captures, so a
  four-method codata value costs one allocation where the record encoding
  costs five.
- Representation questions: is the answer of a method that is `any` a
  pointer or a word? A codata value as a program's answer is shown as
  `<value>`, as closures are.

## 4. Design sketch and phased plan

**Surface (proposed).**

```idris
codata Stream (a : Type) where
  head : Stream a -> a
  tail : Stream a -> Stream a

nats : Int -> Stream Int
(nats n).head = n
(nats n).tail = nats (n + 1)

ones : Stream Int
ones = cocase
  head -> 1
  tail -> ones

takeS : Nat -> Stream a -> List a
takeS Z s = Nil
takeS (S k) s = s.head :: takeS k s.tail
```

The pieces:

- **Declarations.** `codata T params [: k] where d : (self : [g] T params)
  -> …`, with the `self` grade defaulting to `[0..1]`.
- **Comatch.** `cocase` followed by a layout block of `d pats -> e`
  alternatives.
- **Copattern equations.** `(f pats).d pats = e`, nesting as
  `((f p).d1).d2`. Projection syntax is unchanged, `e.d` and `T.d e`.

**Phases** (rough sizes, for each compiler unless noted):

| phase | what | Rust | front/ | tests |
|---|---|---|---|---|
| 0 | `record` levels from fields that quantify over `Type` (or `record T : Type 1 = …`); credit `Div` written on a field's arrow | ~50 | ~50 | `records.rs`, `universes.rs` |
| A | `codata`, `cocase`, copattern equations as sugar over records in the parser and renamer: thunked nullary destructors, coverage of destructors in the renamer | 600-900 | 600-900 (+ `View`, formatter) | new `tests/codata.rs`; corpus `codata.txt` |
| B | Core `Cocase`/`Proj`/`Elim::Proj`; eval, quote, unify (lazy eta); additive usage; result splitting in `matching.rs`; positivity of destructor types; lowering to multi-method `cocase` | 2,500-4,000 | 2,500-4,000 | corpus programs run on Glade and Silo; `cut.rs`, `reps.rs`, `copies.rs` |
| C | observation-depth slot in `termination.rs`/`calls.rs`/`trace.rs`; copattern definitions transparent under projections | 400-800 | 400-800 | `soundness.rs` (unproductive definitions rejected), `recursions.txt` |
| D | dependent and indexed codata, linear protocols, `Std.Colist`/`Stream` pull types, dictionaries as `cocase` | open | open | |

Phase A is useful alone for non-recursive objects like the user's example.
For anything corecursive it needs B and C. B and C could be built together,
skipping A, if the syntax is settled first.

**Comparison tests.** `compiler/idyllic/tests/support/front.rs:61-69` lists
the corpora. A new `corpus/codata.txt` added there is picked up by every
agreement test: tokens, parse, format, renames, types, messages, error
places, Cut, packages. The dump printers need new nodes on both sides, in
`front.rs:2026`'s `sx` for the Rust AST and `Surface.mw:2853` for front/.
The Cut agreement test needs both lowerings to emit the same method names
and order. The simplest rule is declaration order, with destructor names
as written. `tutorial.txt` should gain a TUTORIAL section and the syntax
reference row. Termination messages must agree word for word
(`the_messages_agree`).

**Other places to update:**

- editors' grammars;
- `idyll-eval` and front/'s `Cek.mw`, which evaluate for the REPL;
- `idyllic-cut/src/run.rs`, which already runs objects (`V::Object`, line
  261) **[read]**.

## 5. Open questions for the author

1. **Is codata a Core form, or sugar over records?** Sugar is cheap but
   gives up linear `&`, productivity and single-object lowering. Phase B
   costs about what records and traits together cost.
2. **Large codata.** The example's `Tree` is in `Type 1` and cannot be put
   in a `List` (t7). Is universe polymorphism planned soon enough, or is
   the example to be written with `a` as a parameter (`Tree a`, `Fold a`)?
   Impredicativity is not recommended, given `universes.rs`.
3. **Destructor names.** Lower case, consistent with record fields and the
   lexer's `QualUpper` rule, or upper case as the example writes them? Upper
   case needs projection to accept `UpperIdent` after `.`, and leaves `T.D`
   meaning a constructor in one place and a destructor in another.
4. **Comatch syntax.** A `cocase` keyword, or a braces form that front/'s
   one-reading-of-braces grammar and the 2026-10-02 decision on braces would
   have to accommodate?
5. **Productivity.** Is the observation-depth extension of the existing
   size-change checker enough, or are sized types wanted, for mixed
   inductive and coinductive definitions through higher-order functions
   such as `map`?
6. **Default grade of `self`.** `[0..1]` (additive, as records have it)?
   Should linear modules (`@linear`) make it `[1]`?
7. **Records and traits.** Should a `record` of only functions, or a
   trait's dictionary, eventually *become* codata, so that instances stop
   needing their lambda wrapping? Should records keep eta and codata get
   only lazy eta?
8. **Bisimilarity.** Is a library notion enough (a codata `Bisim`), or is
   it wanted in conversion (it can't be decided, so no)?

## Appendix: what was run

| file | shows | result |
|---|---|---|
| t1, t2 | rank-2 arguments, implicit and explicit `forall` | `(1, "x")` |
| t3 | `record` with a polymorphic field | rejected: field too large |
| t4, t6 | `data Tree : Type 1` with a polymorphic field | `6`; `(6, "(1 (2 3))")` |
| t5 | `record Tree : Type 1 = …` | parse error |
| t7 | `List Tree` with `Tree : Type 1` | rejected: universe |
| t8, t9 | productive stream as a record of a thunk (`Div` on the field in t9) | rejected: may not terminate |
| t10 | the same with `@terminating` | `0 :: 1 :: 2 :: 3 :: 4 :: Nil` |
| t11, t12 | `@terminating` definitions do not unfold in types | mismatch, as expected |
| t13, t14 | linear variable shared by two fields vs two `case` branches | rejected vs `3` |
| t15 | final encoding as a type alias | `6` |
| t16 | negative record | rejected: not strictly positive |
| t17 | unproductive pure object | rejected: may not terminate |
| p1-p4 | proposed syntax under today's parser | parse errors |
| tree.cut | the example as multi-method `cocase` in Cut | `60` on Glade and on Silo |
