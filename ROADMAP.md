# Roadmap

Where Idyll is going next, and in what order, and a record of what has
been done. Most of it is what makes a language pleasant to use (records,
traits, effects and handlers, a standard library, a full toolchain),
rethought for a dependently typed, graded language.

The phases are ordered by what depends on what, so each one only builds on
phases before it. Each ends with a **done when**: the programs or tests
that show the phase working, often an example package in `examples/`.

Progress is marked `[x]` done, `[~]` in progress, `[ ]` not started.

## Principles

**Syntax stays Haskell-ish.** Type ascription is `:` (never `::`, which is
the list constructor). The layout rule stays as it is. Top-level values and
functions are defined by equations with no keyword, with their signature on
a line of its own:

```idris
double : Int [2] -> Int
double [n] = n + n
```

Where a new construct needs syntax, it should look like Haskell (or
Agda, for anything dependent) before it looks like anything else.

**The REPL tour grows with the language.** Every feature that lands gets a
step in the tour (`:tour`, written in `idyll-driver/src/tour.rs`), in the
section it belongs to, with a new section for each phase that adds a new
kind of thing. The tour's tests
replay every example through the REPL's session, so the tour always matches the language; examples meant to be
rejected are pinned to their error. So each phase's *done when* includes:
and the tour has steps for it.

**Decisions already made**, which later work has to stay consistent with:

- **Effects are direct style with effect rows**, as in Koka:
  `(x : a) -> b ! e`. Types may depend only on terms whose row is empty.
  That rule is enforced where terms enter types (dependent application and
  `let`), not only in the evaluator: an effectful term must never be
  *substituted into* a type, even if conversion would never run it, because
  two occurrences of the same call can return different values at run time.
- **The continuation in a handler is graded**: `[0]` never resumed
  (exceptions), `[0..1]` at most once (checked statically rather than by
  a run-time flag), `[0..∞]` any number of times (backtracking). The grade
  chooses the implementation.
- **Divergence is an effect**, `Div`, backed by a termination checker. A
  signature with no row means *total*. Anything at grade `0` must have an
  empty row, because erased terms are never run, so a diverging erased proof
  would never be caught.
- **Pattern matching is dependent**: matching refines types.
- **A binder that says nothing is unrestricted, `[]`** (Chris, 2026-10-02).
  Linearity is asked for: by a grade, `[1]`, or for a whole module by
  `@linear` on a line of its own at its top, or for every module of a
  package by `idyllic --linear`, where a binder that says nothing is `1`.
  Types print as their module reads them. **A constructor's field is
  linear in every module** (Chris, 2026-10-17, as Granule has it): what
  goes into a value is used once by it, so a value can be built of
  anything, and what comes out of it has the value's own grade. Until
  then a field took its module's default, `[]` outside a linear module,
  which charged what went into it as used without limit. A constructor's
  type shows the `[1]` in a module that is not linear, as
  `Nat.S : (_ : [1] Nat) -> Nat`. The prelude is a linear module.
  **Std is unrestricted** (Chris,
  2026-10-17), as a module that says nothing is: its signatures say
  nothing about grades, and grade variables are kept for APIs that handle
  linear values (`MArray`, the one linear module of it). Std was linear
  until then, so that one library served linear callers too. That stopped
  being worth its signatures once resources became effects and low-level
  code got a fragment of its own (*Low-level code*, phase 7): grade
  polymorphism is a feature of the language still, used where it is
  needed. A function type whose parameter allows fewer uses fits
  one whose parameter allows more (`(x : [1] a) -> b` where `(x : [] a) ->
  b` is wanted); a match on a value with no fields (a `Bool`, an `Int`)
  looks at it once, whatever the default.
- **Traits are auto-implicit records**, as in Idris. Unnamed instances form a
  canonical, coherent set used by instance search; named instances are
  outside the search and are used only by being given explicitly.
- **Sequence literals start with `#[`**, since bare brackets are the grades'
  (`a [r]`, `[e]`, `let [x] = e`), and `[x]` could not be both a promotion and
  a one-element list.
  - `#[a, b, c]` is **type-directed**: it is built as whatever sequence type is
    expected. A cons-shaped type -- `List a`, `Vec n a`, anything declared with
    `@seq(nil = Nil, cons = (::))` -- gets its own constructors,
    `a :: b :: c :: Nil`, so an indexed family gets its length in its type for
    free, and the same form is a constructor pattern. A contiguous type, such
    as the RRB `Vector`, is built through a trait (`FromSeq`) from the elements
    laid down as an array. With nothing to say which, it is a `List`.
  - `#[a; b; c]` is **always an array**, so reading one says what it costs. A
    one-element array is `#[x;]` and the empty one `#[;]`; `#[x]` is the
    general literal. As a pattern, `#[x; y]` matches an array of exactly two.
  - Layout is suspended inside `#[ … ]`, so a `;` there is always the array's.
- **The back ends are Glade and Silo**, Idyll's runtimes (idyll-org/Glade
  and idyll-org/Silo), which Idyll compiles to through Cut; see *Back
  ends* below. Idyll's own `rts/` and `idyllic-llvm` stayed until Idyll's
  corpus ran on both (decided with Chris, 2026-10-02); they, and the AxCut
  machine, were retired on 2026-10-19 (step 5).
- **A constructor may share its type's name** (`Pair`, made by
  `Pair`), and the `Mk` prefix is gone from Idyll's code. The bare name is
  the type where a type is written (a signature, an annotation, a function
  type, a constructor's fields) and the constructor in a term or a
  pattern; a path is whichever it leads to, `Pair.Pair` the constructor and
  `Std.Tuple.Pair` the type. Decided with Chris, 2026-10-02.
- **Constructors are namespaced under their types, and not prefixed**:
  `data Term = Var Ident | App Term Term`, written `Term.Var`
  (or `Var`, after `use Term.*`), never `TermVar` or `MkTerm`. The type's
  name is the prefix the namespace already gives. Chris, 2026-10-16.
- **Attributes go on a line of their own**, above what they are on, as a
  matter of style (`@pub` then `data T ..`); the inline form still parses.
- **A long signature is set out an entry a line** (Chris, 2026-10-16), as
  Haskell sets out one led by `::`. The name is alone on its line. The
  first entry comes after a colon pushed in three spaces, and each one
  after it after an arrow pushed in two. So the colon stands under the
  `>` of the arrows, and every type starts in the same column. The result
  is on a line of its own, last, with its effects:

  ```
  compose
     : {a b c : Type}
    -> {r s : Grade}
    -> (f : (y : [s] b) -> c ! e)
    -> (g : [s] ((x : [r] a) -> b ! e))
    -> (x : [s * r] a)
    -> c ! e
  compose f g x = f (g x)
  ```

  A signature that fits on one line stays on one. The formatter (phase
  6) breaks one that does not this way, and strips trailing spaces.

## Phase 0: Groundwork

Not ports, but needed before later phases can promise anything.

- [x] **Universe levels**, replacing `Type : Type`. Numbered levels
  (`Type 1`), with `Type` meaning `Type 0`; a function type lives in the
  larger of its sides' universes; cumulative at the top only (a `Type` is
  accepted where a `Type 1` is wanted). A data type lives in `Type`, so its
  fields must be types in `Type`. Level variables come later: the standard
  library will need them as soon as it declares `List`.
- [x] **Typed metavariables.** A metavariable made for an implicit
  argument or a hole records its type, and a solution from too large a
  universe is rejected: with `id : {a : Type} -> a -> a`, `id Type` is an
  error. (Universes are the one way the two sides of an equation can differ
  in type, so that is as far as the check needs to go.) A polymorphic term
  passed where a meta is wanted is kept whole only if it fits; `id id`
  now instantiates the inner `id`.
- [x] **Strict positivity checking.** A data type that is not strictly
  positive, such as `data Bad = Bad (Bad -> Int)`, loops with no recursion
  at all, so "an empty row means it terminates" needs this as much as it
  needs universes. Checked one strongly connected group of declarations at
  a time, with nested occurrences (`Node a (List (Rose a))`) allowed where
  the outer type's parameter is itself strictly positive.

*Done when:* Hurkens' version of Girard's paradox no longer type-checks, and
neither does a negative data type. **Done** (`compiler/idyllic/tests/universes.rs`).

## Phase 1: Dependent pattern matching

- [x] **Indexed families**: constructors that fix indices, as in `Vec n a`,
  declared `data Vec : Nat -> Type -> Type where Nil : Vec Z a; ..`. A
  constructor's large implicit arguments must be forced (one of the
  indices). Signatures bind their free lower-case variables implicitly.
- [x] **Elaboration to case trees**, following Cockx & Abel, *Elaborating
  Dependent (Co)pattern Matching* (ICFP 2018). A match refines in two ways:
  the scrutinee is replaced by the pattern in the goal type, and the
  constructor's indices are unified with the scrutinee's (injectivity,
  disjointness, the occurs check), with the solutions substituted into the
  context.
- [x] **Dot patterns** for positions forced by unification, and **absurd
  patterns** for cases unification rules out, written Idris's way:
  `noFin i impossible`.
- [x] **Coverage checking** from case-tree splitting, indices included; a
  missing case is reported as a pattern (`missing: G R, G G, B _`).
- [x] **The everyday features**: definitions by several equations; nested,
  literal and wildcard patterns; `\_ ->`; guards; as-patterns. Also
  operator definitions (`Z + m = m`), `/` and `%`, and `(+)` as a value.
- [x] **Sequence literals for cons-shaped types**: `#[a, b, c]` checked
  against a type declared `@seq(nil = .., cons = ..)`, built from its
  constructors, and the same as a pattern; a `List` (the prelude's, which is
  declared `@seq`) when nothing says which. Layout is suspended inside the
  brackets. The contiguous half waits for traits (phase 4).
  (`compiler/idyllic/tests/sequences.rs`)
- [x] **Arrays**, `#[a; b]` (`#[x;]`, `#[;]`), and **natives**: `@native
  f : t` declares something every back end implements itself
  (`idyllic_builtins::Native`), checked against what it is
  (`idyllic-typecheck/src/natives.rs`). The prelude declares `Array` and
  `arrayLen`, `arrayGet`, `arrayGetOr`, `arraySet`, `arrayPush`,
  `arrayPop`, `arraySlice`, `arrayConcat`, `arrayFromList`,
  `arrayToList`; `Std.Collections.MArray` the mutable ones. Arrays are
  persistent and changed in place when unique: a native consumes its
  arguments (AxCut's `extern` otherwise does not), so a count of `0` makes
  it the native's. The AxCut machine, the C runtime (big arrays outside the
  size-classed free lists), the reference interpreter and Cut
  (`arrayGet` and the rest are the runtime's prims; a literal is a Cut
  array) all have them. An index outside an array stops the program. No
  array patterns yet. The world's `listDir` and `argv` answer arrays, and
  `readDir` and `args` are prelude functions over them.
- [x] **Reads that cannot fail, or say they may** (2026-12-10): a pure
  `arrayGet` that stopped past the end was a term of any type, so
  `arrayGet #[;] 0 : Void` checked. The pure read is now the native
  `arrayAt`, which takes an erased proof, `InBounds i (arrayLen xs)`
  (two `So`s of primitive tests), that `arrayIndex xs i` gives where the
  index is in range; `arrayGet` is Idyll, checks, and has `Abort`. A
  native's proofs come after what it takes at run time and are erased in
  both compilers (`Native::proofs`, `Decl.proofsOf`). `MArray`'s read is
  private to `Std.Collections.MArray`, whose `tryRead`, `readOr` and
  `read` (`Abort`) check; Std's arrays, vectors and maps read by proofs,
  and stay pure. An audit found what else a proof could lean on, fixed with it: a
  top-level definition with effects has them in its type, so that a pure
  one cannot be made of it; a function with only erased arguments to come
  waits for them (its body ran at once); and only the prelude and Std may
  declare a native, and no other package be called Std. A second audit:
  what is passed for an erased parameter goes by the function called, not
  by the type it is given at (a constructor generic in the erased
  parameter's type was passed one argument too few); an erased field is
  shown as `_`, where its type's every value went unshown; and an array of
  linear values is linear. TUTORIAL.md, *Arrays* and *Types are total*;
  `docs/LOW.md` for how `Std.Low` takes the same proofs.
- [x] **`@terminating`**, on a signature, vouches that a recursion ends that
  the checker cannot see ending (an index counting up to a length): it
  needs no `Div`, and stays opaque in types. The standard library's array
  and vector loops use it. Since 2026-11-06 both checkers take it at its
  word and do not check it, as the tutorial always said: checking
  normalised each body, which for `Std.Json`'s parsers was most of the time
  Std took to check.
- [x] **A definition by matching stays folded** until its case tree can
  choose, as Agda's and Idris's do, even one that never calls itself: it is
  checked as a recursive definition (if it has a signature), so a type
  mentioning `first p` says so rather than showing the `case` it would be.
- [x] **Termination checker**, running on the elaborated case trees, as
  Agda's does (size-change: structural, mutual and lexicographic
  recursion). Recursive definitions that pass become transparent at the
  type level, unfolding only when their case tree can choose a branch;
  those that do not stay opaque, as they are today.

Two decisions for this phase:

- **Axiom K** stays: it is simpler, and gives uniqueness of identity proofs.
  Dropping it only matters for homotopy type theory.
- **Matching and grades**: a grade-`0` value cannot be matched on, because it
  does not exist at run time, unless its constructor is forced by an index.
  The fields of a matched value inherit its grade. (Done. The forced
  exception landed with phase 2, since it is only sound once everything
  erased is total.)

*Done when:* `append : Vec n a -> Vec m a -> Vec (n + m) a` checks with a
user-defined `+`, `head : Vec (S n) a -> a` needs no `Nil` case, and
`examples/euler`, Project Euler's first ten problems, runs. **Done**
(`compiler/idyllic/tests/matching.rs`, `idyll-driver/tests/examples.rs`;
`head` takes its vector at `[0..1]`, since it drops the tail), and so are
sequence literals.

## Phase 2: Effects

- [x] **Rows on arrows**: `(x : a) -> b ! e`. Effects are terms of a builtin
  type `Effect`, the way grades are terms of type `Grade`. Rows get normal
  forms and a new unifier that solves tail variables
  (`{Ask | ?e} =? {Ask, Log}` gives `?e := {Log}`). A codomain with effects
  is a computation type `b ! e`; rows are sets; row variables are bound
  implicitly like any other free variable of a signature.
- [x] **`effect` declarations and deep handlers**:
  `handle … with { op x k -> …, return x -> … }`, written as a layout block
  after `with`. A handler handles all the operations of one effect;
  operations take one argument.
- [x] **The purity rule** at dependent application and `let`, and for types
  themselves: nothing with effects is computed in a type, passed where the
  result type depends on it, or passed at grade `0`. A type that would
  escape a `let` whose right-hand side is effectful is rejected until
  phase 4 gives us dependent pairs.
- [x] **Composing functions with different effects** (Chris, 2026-10-16).
  `compose`'s one row `e`, for `f` and `g` both, is right, as in Koka. Now
  `compose logged addAsk`, with `logged : Int -> Int ! Log` and
  `addAsk : Int -> Int ! Ask`, checks at `{Ask, Log}`: named, in lambdas,
  or with rows of their own. Three changes:
  - **A function with fewer effects fits where more are allowed**:
    `subtype` takes a function type to be covariant in its row, and a pure
    result fits any row. Grades that are not known outright are unified
    there, and no longer turn the whole comparison into one.
  - **A row variable is not fixed by the first thing it meets**: what it
    is solved with keeps a fresh row variable at its end
    (`?e := {Log | ?t}`). What nothing filled is closed to the empty row
    once the top-level definition is checked, before its type is
    recorded, so a definition's row is what it does and no more; a
    message leaves such variables out.
  - **Two open rows unify through a fresh tail**, as in Leijen's row
    unification (`{Log | ?a} =? {Ask | ?b}`), and several row variables
    still to be found on one side are made one first.

  (`compiler/idyllic/tests/effects.rs`, TUTORIAL.md's *Functions with
  different effects*, a tour step.) It costs nothing at run time, by
  `docs/CUT.md`'s *Evidence* (in Glade's repository). Evidence
  is one hidden list of the handlers in scope, searched by an operation's
  key, so a function lowered for `{Log}` runs under `{Ask, Log}` as it is.
  And the lowering, not Idyll, builds evidence. What Idyll must keep
  checking is kinds: a row variable of kind `Effect` takes no effect
  resumed more than once, however it comes to be filled. It is checked
  that way still, and said once.
- [~] **Graded continuations**. The grade of `k` is inferred from each clause
  (`0`, `1`, `0..1`, more), and every grade works: Idyll's AxCut machine
  keeps the handlers in force on a stack of its own, and a resumption is an
  ordinary heap consumer, so resuming twice is just invoking it twice
  (the machine, `idyllic-seq`, retired 2026-10-19: the reference
  interpreter `idyll-eval` agrees, and Glade and Silo run every grade
  through Cut). Native code compiled every grade too: a program
  with a handler is compiled with its continuations on the heap, as the
  AxCut paper has them, so every call is a tail call and a resumption can
  outlive the stack; the runtime keeps the handlers in force, a handler is
  a table of clauses keyed by operation, and `perform` captures the
  handlers above the one it finds into the resumption
  (`idyllic-llvm` and `rts/idyll_rt.c`, retired 2026-10-19). Programs without a handler
  keep stack continuations. An operation says how often its handlers may
  resume it: unmarked, at most once, and `@many` for more, which a clause is
  checked against (decided with Chris, for the back end, which needs
  it where the operation is performed). Left: using the grade natively,
  with evidence passing and a fast path for tail-resumptive
  clauses. `[0]` and `[0..1]` take the runtimes'
  one-shot paths; `[0..∞]` needs a continuation that can be resumed twice,
  which Silo's stack segments cannot be, so it is a heap-allocated consumer,
  as Idyll's AxCut machine has them. Under way in the runtimes (2026-11-07):
  every `def` and closure method says in its Cut what it may perform, a
  row (`! {Choose | e}`), worked out from its body's calls by both
  compilers (`Typer::performs`), so that the runtimes can keep on the heap only
  the continuations a `@many` operation may be performed under, and give
  everything else stack frames, where today one `@many` anywhere puts every
  continuation of the program on the heap. Emitted once the runtimes'
  reader for rows is in a nightly; their grading from them follows.
- [x] **`Div`**, wired to the termination checker: a recursive group it
  cannot prove must declare `! Div` on the arrow its recursion goes round.
  (A case on a stuck comparison used to evaluate to the error value, which
  also hid recursive calls from the checker; it is a proper neutral now.)
- [x] **Matching on erased values forced by their indices**, which needs
  every erased value to be total: `cast : (p : [0] Eq n m) -> Vec n a ->
  Vec m a` matches `Refl` with nothing looked at at run time.
- [x] **Effect aliases**: `effect App = {Log, Ask}`
  names a row, and may take parameters (`effect St s = {State s, Div}`). It
  is sugar for a definition of a term of type `Effect`; rows flatten the
  rows they contain.
- [x] **Operations of several arguments**: an operation takes as many
  arguments as its type has arrows (`writeString : String -> String ->
  Result String ()`), is performed once it has them all, and its clause
  names each (`writeString path text k -> ..`).
- [x] **`main`'s allowed effects** checked statically, so an unhandled effect
  is a compile-time error rather than a run-time one. The prelude
  declares the effects the runtime handles:
  `effect Eff = {Console, Fs, Process, Random, Time, Test, Div}`, with
  the runtimes' operations (less `readExact`, `readBytes`/`writeBytes`,
  `metadata`, `spawn`/`status`, `currentExe` and `nextFloat`, which need
  bytes, records, vectors or floats), and `Maybe` and `Result` for them to
  give back. A program's top level may have those effects and no others. A
  program with a `main` and no expression of its own runs `main ()`, and
  `main` must be `() -> () ! Eff` (or fewer effects), inferred or written.
  An operation of the world's that no handler of the program's own takes
  is done by the runtime, as the operation of its own the
  prelude's `native` table binds it to (and, for the reference
  interpreter, `compiler/idyllic-world/`). The REPL and `idyllic File.idl -- args` talk to
  the real world; tests to a captured one, whose output is kept, input
  empty and randomness seeded. `exit n` is the process's exit code. Giving
  up with a message is the prelude's `Abort` effect (`abort : {a : Type} ->
  String -> a`), in `Eff`: unhandled, its message goes to standard error
  (`Console.putErr`) and the exit status is 1 (decided with Chris: on
  Glade and Silo the runtime adds only `Console.writeError`, and Idyll's
  front end handles `Abort` itself over it and `exit`). `Mut`
  is not an effect here (see phase 5), and `Thread` waits for phase 7.

*Done when:* programs that declare and handle effects of their own run,
generators and streams among them, and a multi-shot backtracking example
runs. They do: `examples/effects` (a log kept, printed or thrown away,
backtracking with an `@many` operation, and Std's `State`, `Exn` and
`Yield`; `idyll-driver/tests/examples.rs`), `Std.Yield` and `Std.Stream`
(`compiler/idyllic/tests/std.rs`), and `compiler/idyllic/tests/effects.rs`.

## Phase 3: Modules, packages and the build system

- [x] **Modules in the language**: `module`, `use`, and visibility (`@pub`,
  `@pub(pkg)`, `@pub(super)`). **An interface must carry the
  bodies of transparent definitions**, not just their types, because
  importers may compute with them in types. Done within a package: a file
  is a module (`src/Main.idl` or `src/Lib.idl` the
  root, `src/Geometry/Shapes.idl` the module `Geometry.Shapes`), a package
  is checked as a whole so its modules may be mutually recursive, and each
  module is its own namespace. Every form of `use` (`use M`, `as`, lists,
  `use T.*`, `@pub use`), names written in full (`App.Math.double`), the
  three visibilities and the escape hatch for a package that never
  mentions any. Constructors live under their types, even in
  their own module (`Nat.Z`, or `use Nat.*`); the prelude's `use`s put
  `Nil`, `::`, `Nothing`, `Just`, `Err` and `Ok` in scope. Spans are global
  offsets into a `SourceMap` (`idyllic-span`), so diagnostics name their
  file. Packages compiled apart: a package is
  checked against the *compiled* packages it depends on (their interfaces:
  names for `use`, closed types, and the bodies of transparent definitions
  and case trees of terminating recursive ones, so another package's
  functions compute in types), each package names its things from a range
  of uniques of its own, and a program is linked by nesting every package's
  definitions in dependency order, as OCaml initialises modules. A module
  may be written inside another's file, `module M where` and an indented
  block (or braces): it is the module `M` under the file's, lifted out by
  the renamer, in front/ too (done
  2026-10-20). Two types of one name in an error say which package each is
  from: "`Shape` is two types here: the one expected is
  from `Shapes@0.1.0`, this one from `Figures@0.1.0`" (2026-10-20).
  (`compiler/idyllic/tests/modules.rs`, `packages.rs`)
- [x] **One name from several `use`s, chosen by type**, after Idris
  (Chris, 2026-10-16). Done 2026-10-20, in the Rust
  compiler (`idyllic-typecheck/src/overloads.rs`,
  `compiler/idyllic/tests/overloading.rs`): the renamer
  keeps every meaning of a name in a side table by node
  (`hir::Module::overloads`); a term headed by an overloaded name is
  elaborated once per meaning, as a trial on a copy of the checker, and
  the meanings whose trial made no error fit; one is elaborated for real,
  several put the term off behind a placeholder until the definition has
  been checked, when it is tried again against what its type has become
  and the placeholder is written over. A constructor in a pattern is
  chosen by its scrutinee's type. front/ does the same (2026-10-21). It used to be that a later `use` of a name silently
  replaced an earlier one. Instead, a module's own top-level
  names and what its `use`s bring in are one layer, where a clash is an
  *overload*: the renamer keeps every candidate, and the elaborator takes
  the one whose type fits where the name is used. The rules:
  - a value or a constructor is chosen by what is wanted where it is used,
    a pattern by its scrutinee's type, and names whose choices hang on
    each other are chosen together;
  - a local shadows rather than overloads, and so does the prelude:
    defining your own `map` should not make every `map` a question;
  - no candidate fitting, or more than one still fitting once the
    definition is checked, is an error that lists the candidates and
    where each is from;
  - two definitions of one name in one module are still an error.

  What dependent types add: elaboration is bidirectional, with
  metavariables, which is Idris's setting. So each candidate is elaborated
  against the type wanted, and the ones that fail are dropped. While the
  choice hangs on an unsolved metavariable, it is postponed, as a
  constraint is. A name in a type is chosen before that type is computed
  with, so conversion never meets an undecided name. The renamer in
  `front/` keeps candidates from the start.
- [~] **The build system in `idyll-driver/`**: `Idyll.toml` (packages,
  `[dependencies]`,
  `[profile.*]`, `[workspace]` with patterns, `exclude`, `default-members`,
  inherited versions and dependencies), `idyll init`, `build`, `run`, `add`,
  `update`, `clean`, `idyll.lock`, git dependencies by branch, tag, rev or
  semver requirement (one release shared by everything that can share it;
  two copies, and two types, only where requirements cannot meet), a fetch
  cache in `~/.idyll/git`, `--offline`/`--locked`, `-p`/`--workspace`/
  `--exclude`, compiled Std kept in `~/.idyll/cache` for each compiler
  binary (2026-11-06: a run no longer checks Std first, which took seconds),
  and incremental builds by fingerprint: each package that
  compiled cleanly is kept (serde + postcard) under
  `target/<profile>/incremental`, on a slot of uniques of its own so that
  one package growing changes no other; the program lowered to Cut is kept
  under `target/<profile>/cut`, by the fingerprint of the package it is
  of, and Glade keeps the bytecode it compiles it to beside it (2026-12-21:
  a second run of `IdyllBoot/` went from two minutes, nearly all of it lowering
  and Glade compiling, to a quarter of a second). Profiles choose the back end: debug
  runs on Glade, release builds an executable with Silo into
  `target/release/native/` (falling back to Glade where there is no
  executable to be had, unless Silo was asked for), and an executable is
  rebuilt only when its package's fingerprint changes. Idyll hands the
  program's Cut to `glade` or `silo`, each found by `IDYLL_GLADE` or
  `IDYLL_SILO`, beside `idyll`, or on the path, and Silo links the
  executable. The language server is there: `idyll lsp` (2026-12-21,
  docs/EDITOR.md); and the debugger, `idyll dap` (2026-12-22,
  docs/DEBUGGER.md).
  (`idyll-driver/tests/`)
  `includeStr "path"` (2026-12-21, from Meadow): a file's text, read by
  the renamer, beside the module's own file, into a string literal; a
  compiled package (and each part of one) records the files it embedded
  and a digest of each, a cache of it is read back only while they read
  the same, and its dependents' and its executable's fingerprints take
  them in, so that editing one rebuilds what it reaches
  (`compiler/idyllic/tests/embed.rs`, `idyll-driver/tests/incremental.rs`).

- [x] **Conditional compilation, `@cfg(..)`, and package features**
  (2026-12-21, Meadow's, ported): a declaration, a `module M where`, a
  record's field, a constructor or an operation is compiled only where its
  condition holds, and is gone in the parser, before anything else reads
  it (`idyllic-parser/src/cfg.rs`): `os`, `arch`, `family`/`unix`/
  `windows`, `profile`/`debug`/`release`, `backend`, `test`, flags and
  `feature = ".."`, with `all`, `any` and `not`. Flags by `--cfg` or a
  profile's `cfg = ".."`; `[features]` with `default`, features turning
  others on, `--features`, `--no-default-features`, `--all-features` and a
  dependency's `features`/`default-features`, a feature on wherever the
  build asks for it. A package's flags and features are part of its
  fingerprint, so a changed flag compiles it again; Std sees only the
  platform. (`compiler/idyllic/tests/cfg.rs`, `idyll-driver/tests/cfg.rs`)

- [x] **The standard library**, `lib/Std/`: a
  package embedded in the compiler (`compiler/idyllic/src/stdlib.rs`),
  compiled once a process and given to every package, lone file and REPL as
  an implicit dependency called `Std`, linked only into programs that use
  it. Nothing of it is in scope until a `use` brings it. Modules: Function,
  Bool, Ordering, Cmp, Num.{Int, Nat, Fin}, Eq, Void, Dec, Maybe, Result,
  Either, Tuple, Sigma, Collections.{List, Vec, Array, MArray, Vector}, Sort,
  String, Console, Fs, Process, Exn, State, Yield. `Collections.Vector` is
  an RRB vector (two-level buffers at
  each end, balanced and relaxed branches; `append` and `splitAt` rebuild),
  tested at 100,000 elements natively; `Collections.Array`
  indexes with a `Fin (size xs)` that `checkIndex` gives. Dependent types
  where they say more: vectors indexed by length (`zip` of
  equal lengths, `append` into `plus n m`, `splitAt`, `fromList` into the
  list's `size`), `Fin` indices (`Vec.index`, and `List.nth` on a
  `Fin (size xs)`), propositional equality with proofs about `Nat`
  (`plusComm`, `plusAssoc`, ...), `Dec` and `Nat.decEq`, dependent pairs. (Its signatures gave grades
  throughout until 2026-10-17, when Std became unrestricted: see the
  principles.) Its traits, records, maps and string
  operations came with those features (phases 4 and 5). Writing it found and fixed, in the
  checker: data types ordered by their kinds across modules; constraints on a
  meta applied to something postponed until the definition is checked (so
  `Sigma Z Nil` infers its family); rows and effect fitting pairing
  effects by head (`Throw String` against `Throw ?e`); unconstrained effect
  rows closed to the empty row; a row's effects ordered by number.
  (`compiler/idyllic/tests/std.rs`)
- [x] **The REPL**, in `idyll-driver/src/repl.rs`: Tab completion; an
  entry that submits itself once it is whole, with continuation lines
  indented; the `Ctrl-F` finder (ratatui), searching by name
  with nucleo and by type as Hoogle does (`find.rs`);
  `:t`, `:module`, `:time` and `:find`; entries run on Glade. Idyll's own:
  proof search (`:prove T`, and `?` in the finder), which proposes terms
  from the goal's shape and shows only what the checker accepts
  (`prove.rs`); and `:ir`, a pop-up with every stage of the compiler for a
  block of code: tokens, AST, HIR, Core, Cut, and what the runtimes make of
  the Cut, through `glade emit` and `silo emit llvm`: the Cut inlined, its
  AxCut, and Silo's LLVM IR (`compiler/idyllic/src/inspect.rs`).

- [x] **A package is checked a module SCC at a time** (2026-10-21).
  Packages are the unit of the build, with a batch compiler inside, for
  speed, that is parallel and incremental at module SCCs, so modules may be
  mutually recursive. Done
  2026-10-21 in Rust: `idyllic::parts` makes the graph of which module
  names which (a `use`, a qualified name, with or without the package's
  name; the package's name alone is the root), its SCCs are the parts, the
  root's last with whatever reaches it. Each part is renamed
  (`rename_part`, the earlier parts' names its own modules') and checked in
  one batch against the parts it imports as against packages, and
  `packages::merge` makes them one `CompiledPackage`. The driver keeps each
  part beside its package (`incremental::Parts`, `<pkg>.part-<id>.ipk`)
  under a fingerprint of its modules and the parts it imports, so an edit
  checks only the parts it reaches. An instance is seen where its module is
  imported. 2026-12-23: packages compile at once by default, a pool of
  threads (one per core) handed each package once its dependencies are
  compiled, and with `[build] parallel-parts = true` (or
  `IDYLL_PARALLEL_PARTS=1`) a package's parts are too (`idyll::jobs`). The
  checker's `Rc`s keep a value to one thread, so a thread is given what it
  checks against as bytes and reads them back once. Each package starts at
  a fixed slot (`idyllic::pipeline::PACKAGE_SLOT` uniques, by its place in
  the order), and each part, checked at once, at a window of its own
  (`PART_WINDOW`), so what is built does not depend on which finishes first.

*Done when:* a workspace with a git dependency builds, a second build reuses
what it can, and the lockfile pins the dependency. **Met:** a second build
of an unchanged workspace compiles nothing, and `--offline --locked` builds
from what `idyll.lock` pinned.

## Phase 4: Records and traits

- [~] **Records**, nominal at first. A field may depend on the fields before
  it, which is the machinery of dependent pairs, and that also removes phase
  2's escaping-`let` restriction. Record update. Row-polymorphic records can
  come later: combining rows with dependent fields is harder than it looks.
  - [x] Nominal records: `record Point = { x : Int,
    y : Int }`, built `Point { y = 2, x = 1 }` (fields in any order),
    read `p.x`, updated `{ p | x = 3 }`, matched `Point { x = a }` (a
    field not named matched by anything). A record is a data type of one
    constructor named for it, whose type is the telescope of its fields, so
    a field's type may mention the fields before it (`record Sized = {
    size : Nat, items : Vec size Int }`); each field is a projection living
    under the type as the constructor does, `Point.x : (self : [0..1]
    Point) -> Int`, a later field's mentioning the earlier ones as their
    projections of `self`. The parser and renamer desugar it all, so the
    checker and every back end see ordinary data and functions. A field is
    found by its name among the records in scope, or, if none of them has
    it, among every record the module may see (one of another module or
    package that it names only with a path, or not at all).
  - [x] Records that share a field name, and type-directed selection:
    built and matched through the constructor, which says which; read,
    `p.x`, as an overloaded name is, each record's projection a meaning
    the checker chooses by `p`'s type; updated, `{ p | x = v }`, by the
    record `p`'s type is where the update is written (the renamer leaves
    the update for each record, `hir::TermKind::Update`). A type not known
    is an error that asks for an annotation. (`compiler/idyllic/tests/records.rs`)
  - [ ] The escaping-`let` restriction lifted; anonymous, row-polymorphic
    records.
  - **Decided (Chris, 2026-10-02): braces before `->` are an implicit
    binder.** When anonymous records come, `{a : Type} -> T` stays the
    implicit binder; a function of a closed record of one field is written
    `({ a : Type }) -> T`. A record type that cannot be a binder needs no
    parentheses: `{ x : Int, y : Int } -> T`, or with a row variable
    `{ x : Int | r } -> T`. A named implicit argument will be written as
    Lean writes it, `f (a := Int)`, so that braces holding `=` are always a
    record.
- [x] **Auto-implicit binders**, `{auto x : t}`, filled by searching the auto
  binders in scope and the registered hints. Because this works for any
  type, proof search (`{auto p : LTE n m}`) comes with it, as in Idris.
  Done 2026-10-20 in the Rust compiler (`idyllic-typecheck/src/auto.rs`,
  `compiler/idyllic/tests/auto.rs`): `{auto d : t}`, and `t => ..` for one
  with no name; `@hint` on a signature offers a definition to the search.
  An auto argument is inserted where an implicit one would be: the auto
  binders in scope are tried innermost first, then the hints, each as a
  trial on a copy of the checker, a candidate's implicit arguments made
  metas and its own auto arguments searched for in turn (16 deep). The
  innermost auto binder that fits is taken; of the hints exactly one must
  fit. A search whose type still has a meta waits behind a placeholder
  until the definition has been checked, and is reported if it never
  becomes known. Hints are checked before everything that does not lead to
  them (scc), and a package's hints are in its interface. front/ does all
  of it too (2026-10-21).
- [x] **Traits as sugar**: a trait is a record, a constraint is an
  auto-implicit binder, an instance is a hint. Superclasses are fields;
  methods can have defaults. Done 2026-10-20 in the Rust compiler, the
  parser desugaring all of it (`compiler/idyllic/tests/traits.rs`): `trait
  C a => T (a : Type) where` and a block of signatures and default
  equations is a record of the superclasses (`#super0`) and methods, a
  function per method reading it off the record found for it (`describe :
  {a : Type} -> {auto self : Describe a} -> a -> String`), and a definition
  per default, `Describe.#twice`, of the method's type. `instance C a => T
  (List a) where` and equations is a `@hint` recursive definition (it
  finds itself, for recursion at its own type, and is judged to end as any
  other is, or vouched for by `@terminating`) whose body
  is the record with the trait's arguments given, so that its fields are
  checked against known types: each method's equations one lambda over a
  `case`, a method left out the default applied to the instance itself
  (under a lambda when the method is a function, so the
  instance is not needed to make itself), a superclass found by search.
  A search goes through an auto binder's superclasses too, and hints and
  superclass projections are checked before what does not lead to them.
  front/ does all of it too, and agrees on the corpus's trait programs
  pass by pass, its Cut running on Glade and Silo (2026-10-21).
- [x] **Grades on auto binders**: default `[]`, since a dictionary is used at
  run time (plain braced implicits default to `0`). `{auto p : [0] LTE n m}`
  is an erased proof, and so must be total.
  Done 2026-10-20: an auto binder's grade is `[]` unless it says
  otherwise, and a proof found by search, `{auto p : [0] LTE n m}`, is
  erased; one after the last argument given is found then
  (`compiler/idyllic/tests/auto.rs`).
- [x] **Instances.** Unnamed instances are the canonical set: used by search,
  at most one per trait and head (checked by whether heads unify), and
  subject to an orphan rule, as in Rust: an instance lives with its trait or
  with its head type. Without the orphan rule, two libraries could each
  define an unnamed `Show Int`. Named instances are not searched, have no
  coherence requirement, may live anywhere, and are used only as
  `f @{name}`: they are the escape hatch for exactly the orphan case.
  Done 2026-10-20: two instances of a trait whose heads unify (their
  implicit and auto binders metas) are an error; an instance whose trait
  and whose type (its first argument's head) are both another package's is
  an orphan; `instance name : ..` is not a hint, and `f @{name}` gives the
  next auto argument by hand, the implicit ones before it worked out.
- [x] **Giving implicit arguments by hand**: `f {Int}` for an ordinary
  implicit and `f @{name}` for an auto one. Both done (2026-10-20), `f
  {Int}` in front/ too: the argument in braces is the one the next
  implicit binder of `f`'s type takes, and what is not given is worked
  out (`compiler/idyllic/tests/decls.rs`, `traits.rs`).
- [~] **Instance-sensitive collections take the instance in their type**, so
  a `Map` built with the default `Ord` and used with a named one fails to
  unify instead of silently breaking its invariants.
  The way to say it done 2026-10-27, in both compilers: implicit and auto
  patterns, `{p}` and `@{p}`, name (or match) the implicit or auto
  argument a type binds next, so a type keeps the instance it was made
  with, `SortedBy a @{o} = Sorted a o`, and one shown in a type is shown by
  its name, or an unnamed one as `instance Ord Int`
  (`compiler/idyllic/tests/matching.rs`, `auto.rs`). Std's `Map` and `Set`
  done 2026-10-28, both compilers: `MapBy k o v` and `SetBy a o`, `Map k v`
  and `Set a` for the `Ord` a search finds. A map built with another order
  is used by its own (`lookup 1 d` takes `d`'s `Ord`), and what wants a
  `Map Int String` does not take it (`compiler/idyllic/tests/std.rs`). For
  that, an auto argument the rest of its function's type mentions is
  searched for at the end of the definition, once unification has had its
  say, rather than as soon as its type is known, so that which instance it
  is does not depend on the order things are checked in; and an auto
  binder of a signature is what a search later in it finds. `HashMap`
  done 2026-10-28 the same way, `HashMapBy k h v` keeping the `Hash k` it
  was built with: a map built with another hash is looked in with that
  one. For it, a metavariable unification solves takes the other side as
  it was given, an instance by its name, rather than what that unfolds to
  (`instance Hash Int` is passed, not a copy of its record); and a lambda
  read back from a value, which says no binder types, takes those of the
  parameter it is passed for, rather than `any`, which Silo cannot be
  given an unboxed value in (`compiler/idyllic/tests/cut.rs`).
- [x] **Associated types**: a trait's field may be a type, `Elem : Type`,
  since a trait is a record and a record's fields may be types; an
  instance gives it (`Elem = a`), and `Elem c` is the field of the
  instance found for `c`. A type a function of another is said that way,
  rather than with functional dependencies.
  Done 2026-10-28, both compilers (`compiler/idyllic/tests/traits.rs`). A
  record with a field that is a type lives in `Type 1` (a data type may
  live higher than `Type` when its kind says so). `Elem c @{self} =
  T.Elem self` is its accessor, and the methods' types read it off
  `self`. An instance that refers to itself (through a default) is no
  value the types may see, so it unfolds only where a `case` reads a
  field a type may compute with off it, an associated type or a
  superclass, and a dependency's instances the same; its methods stay
  calls. A goal blocked on a metavariable (`T.Elem ?p`, its instance still
  to be found) waits as one that is a metavariable does. At run time a
  record's field that is a type holds its descriptor, and a parameter that
  is such a record (a dictionary) brings a descriptor for each of those
  fields with it, so a value of `Elem c` in code generic over `c` has the
  representation that descriptor says, as a value of a type variable has
  its descriptor's (`compiler/idyllic/tests/reps.rs`); a closure, which
  binds no representation variable, is a `def` of its own from where a type
  is bound (see **Representations of dependent types**).
  Made to carry Std's parsers (2026-10-28, both compilers): a generic
  instance may give its own parameter, `Elem = a` (a type a constructor is
  given, or a record's field that is a type read off, counts as no use, a
  type having nothing at run time but its descriptor); a subtrait's
  methods, and a record's later fields, may name the associated type of a
  dictionary before them (a superclass field, and a projection's `self`,
  are what a search finds, and a trait or record holding a large record
  lives where it does); a type stuck on a metavariable inside it (`Elem ?c
  ?d -> Bool`), not only at its head, waits for it; and a literal whose
  type waits on a search is read after it. Left, as limitations: an
  instance's own methods, and the defaults it takes, see its associated
  types only through the instance being defined, which does not unfold
  yet (give such a method in the instance).
  On the way, two costs: a package's definitions are exported as their
  right-hand sides, closed over the definitions before them, not as their
  normal forms (Std's parsers had made Std 18 MB that way, and the test
  suites six times slower); and a top-level definition the checker found
  pure is left out of a program that does not use it, as a value is
  (Std's parsers had been linked into every program that used Std).
- [x] **Representations of dependent types** (2026-12-12, both compilers;
  `compiler/idyllic/tests/corpus/families.txt`, whose programs run on Glade
  and Silo as the reference interpreter runs them). How a value is held is
  said by its type, and a type may be told by a value. What says so is
  always a descriptor, so nothing is converted on the way:
  - a family, `b : a -> Type`, is passed as one, the descriptor of `b x`
    for every `x`, and is a parameter of a data type as a type is: a
    dependent pair's second field is at `'a1`. One that takes types, `f :
    Type -> Type`, is passed as two things: what it makes, or which of the
    types it is given what it makes is as (`\a -> a`); and `f a` has a
    descriptor of its own, worked out from those.
  - a type that computes, `Of b` with `Of True = Int`, is worked out when
    the program runs: the family is also a `def` from a `Bool` to a
    descriptor (`Of."#rep"`), asked where what needs it is reached, and no
    sooner.
  - a type that only a `case` or an operation's clause has (`MkSome a x`,
    `collect : {a : Type} -> a -> List a`) makes what is under it a `def`
    generic in it; so does a closure that takes a type, and a function given
    only some of its arguments with a type still to come.
  - `any` is one form everywhere, a pointer or a string as it is and a word
    in a box: a field whose type a field before it is, an operation's slot,
    and an argument whose type computes.
  - a function given where what it takes or gives is `any`, as any is to one
    told of a family that computes (`apply {Of} b x (get b)`), is made one of
    `any` by an object round it.
  - a local recursive function is lowered by what is known at every use of it
    (one used where `b` is `True` and where it is `False` knows neither).
  - a constructor's value holds the descriptor of each type it takes and its
    own type does not tell, `Sh : {a : Type} -> a -> (a -> String) -> Sh`, or
    an evaluator's `Ap : {a b : Type} -> Ex (a -> b) -> Ex a -> Ex b`. A list's
    or a pair's holds none.
  - what is known by a match is known of every type that mentions it, under a
    function or a projection too (`Of (f t)`, `Of s.flag`). So is what one
    says a type is: an `n : a` is an `Int` where a `Rep a` beside it is `RI`,
    the way well-typed evaluators, dynamic values, typed printf and stack
    machines are written (`corpus/idioms.txt`, 99 programs).
  - what is `any` as it is, a pointer or a string, is given so by a call that
    the runtimes see nothing through (`#any`): in the copy of a generic function
    for an `Int`, the alternative for a string has a number where the string
    was, and a word may not be given to `any`. The tests look at each copy
    (`copies.rs`).
  - a package keeps the types of the recursive functions inside its
    definitions, so a program linked of packages is the program it is as a
    file.
  Both compilers' Cut is checked by the tests: that every value is held as
  what takes it says it is, and what a function value is given and gives back
  as one that may be there says (`idyllic-cut`'s `check`, `flow` and `run`,
  which would have caught each wrong answer found on the way). A build of the
  Rust compiler asks only what can be wrong of no program that is right
  (`check::certain`): where functions go does not say which calls happen.
  What nothing tells is refused, never guessed, and the message says the type,
  the function, and what to write where there is something. Left, then:
  - a value whose type computes from an erased argument (`eval : {t : Ty} ->
    Expr t -> Val t`) kept, given to a function or an operation, or taken as
    a parameter: only giving back at once what a call gives is fine. Take `t`
    as `{t : [] Ty}`, which leaves what calls it as it is. (A type that is
    itself erased is no such argument: it is a descriptor.) A constructor
    cannot say that of an implicit argument yet (the patterns of both
    compilers take those to be erased), so one takes it as `(t : Ty)`, after
    its implicit ones. It is the same where the erased argument is a given
    function's own (`run {Of} make`, with `make : {b : Bool} -> Is b -> Of
    b`), and there the type of `run`'s parameter is what has to say it; and where an erased proof says what the type is (`cast : (p : [0] So
    b) -> Of b -> Of True`).
  - what a *type* given says is worked out where it is given, value or no
    value of it: `len {Of (10 / n == 5)} Nil` stops where `n` is `0`.
  - a family that computes (`Of` itself) given to a function that takes or
    gives what it makes inside something else, a `List (b x)` or a pair, or
    to a constructor that keeps such a thing.
  - a value whose type has a family given only some of its arguments, made
    where those aren't known (`g : (a : Bool) -> Sigma Bool (F a)` by `g a =
    Sigma True (mk a True)`): what `F a` makes is held one way where `a` is
    `True` and another where it is `False`. Made in an alternative of each, it
    is lowered.
  - an answer with a value in it whose type is computed from another (`Sigma
    True 3 : Sigma Bool Of`) is run, and only its type is printed. So is one
    of a type that holds itself at ever larger types (`data Nest a = Nl | Cs
    a (Nest (a, a))`).
- [x] **A data type may mention a definition**: done 2026-10-28, both
  compilers. A data type was declared before every definition, so a
  field could not name a type alias or a type family (`data T = T Span`
  with `Span = (Int, Int)`). Now the SCC pass puts each data type after
  the definitions it mentions, and what mentions it after that
  (`idyllic_scc::interleave`, front `Scc.interleave`); the rest come first,
  as before. (`compiler/idyllic/tests/data.rs`)
- [ ] **Associated data types** (later, beside associated types): a
  trait's field that is a type the instance *declares*, `data Elem =
  ListElem Int`, fresh for each instance, rather than one it names. No two
  instances share one, so it is injective: a value of `Elem (List Int)`
  says its instance, and `singleton (ListElem 3)` needs no annotation,
  where with an associated type (`Elem = Int`, which `IntSet` may say
  too) it does. The price is that elements are wrapped, `insert (ListElem
  1) xs`. For an instance that wants a representation of its own, as a
  map keyed by any type does (`data Map v = PairMap (Map a (Map b v))`
  for pairs). In record terms, a field whose value must be a data type
  declared in the instance.
- [x] **Integer types, floating point, `Show`/`Eq`/`Ord`, and string
  interpolation**, which all wait on traits. `Display` and `Debug`,
  and interpolation, done 2026-10-21 in both compilers: the
  prelude's two traits, with instances for its own types; `"a ${e} b"`
  joins its pieces and `display e` (`${e:?}` `debug e`), the prelude's
  whatever is in scope, a hole lexed as code (a
  string with a hole is read by hand, so a hole may hold strings).
  Comparisons done 2026-10-21 in both compilers: the prelude's `PartialEq`
  (`==`, `!=`) and `PartialOrd` (`<`, `>`, `<=`, `>=`, the last three
  defaults), Rust's names; `Int`'s instances are the primitives (and
  `intGt` and the like, which a call is made a direct call of), and the
  prelude's types have theirs. Their operands are unrestricted, as Rust's
  comparisons borrow, since comparing a pair looks at its second only if
  the first are equal; so a linear `Int` cannot be compared (say `[]`).
  There is no `Eq` trait, a promise with no methods: `Eq` is
  propositional equality. An instance's methods are now a match, as a
  definition's equations are (`Term::Equations`, a `Match` in the HIR),
  rather than a lambda over a `case` of a tuple, whose fields were linear
  in a linear module. `@derive(Display, Debug, PartialEq, PartialOrd)` on a
  data type done the same day, in both compilers' parsers: derived
  instances (`C(f1, f2)`; equal constructor and fields; by constructor,
  then fields), each type parameter constrained; the prelude's `Maybe` and
  `Result` are derived. (Superclass projections are now checked before
  hints, so that an instance early in a module can find a superclass
  through one.) `Ord` done the same day: Std's `Cmp` has it,
  `compare` a default from `<`, with `min`, `max` and `clamp`; `Int`,
  `Char` and `String` are `Ord`, and Std's `Nat` has `PartialEq`,
  `PartialOrd` and `Ord` of its own (`equal`, `lessThan`, `compare`).
  Integer types and floats done 2026-10-21 in both compilers:
  `Int8` to `UInt64` (`Int64` is `Int`), `Float` (`Float64`) and
  `Float32`, builtins after `Char`. A number literal is read at the type
  wanted (`Lit::Word`, `Lit::Float32`), an `Int` or a `Float` if nothing
  says, and one checked against a type still unknown waits behind a
  placeholder as an auto argument does (`literals.rs`, front/'s
  `Literals`), so `1 + x` at `Int8` checks; a literal too big for its
  type is an error. Each type's operations are natives, one a type
  (`int8Add`, `floatLt`, `uint64FromInt`: `Native::Num`), each a runtime
  primitive (`add` at the width, `addF`, `toUInt64`, `display`), and the
  prelude's instances of `Add` .. `Rem`, `PartialEq`, `PartialOrd`,
  `Display` and `Debug` are made of them; `Integer` (`toInt`, `toFloat`)
  and `Floating` (`toFloat64`, `toFloat32`, `floor`) are traits, and
  `toInt8` .. `toUInt64` and `toInt64` go through `toInt`. Cut writes a
  sized or `Float32` literal as an `Int` or `Float` converted; a number
  is shown by the runtime's `display`. The reference interpreter computes
  as the runtimes do (`idyllic_builtins::num`; front/'s `Num`). There is
  no `+.`: `+` is a trait's method, which a float has.
- [x] **Arithmetic is a trait, so it works on `Nat` in types** (Chris,
  2026-10-16). `+`, `*` and the rest become a trait's methods: `Int`'s
  instance is the primitives, and `Nat`'s is `plus` and `times`. This is
  Idris's `Num`. Then a length is written as it is said:

  ```idris
  append : {n m : Nat} -> {a : Type} -> Vec n a -> Vec m a -> Vec (n + m) a
  append Nil ys = ys
  append (Cons x xs) ys = Cons x (append xs ys)
  ```

  For that to check, the instance has to compute in types. `n + m` at
  `Nat` is the canonical instance's method, which unfolds to `plus n m`,
  so `Vec (Z + m) a` and `Vec m a` are the same type, and `plusComm` can
  be stated with `+`. Instance search is settled when the term is
  elaborated, never left to conversion, and an instance is transparent.
  The search is erased where the type is erased.

  Later, `n + 1` at `Nat` needs a literal to be read at the type wanted,
  through the trait as Idris's `fromInteger` does. A run-time `Nat`'s
  `+` is still `plus`: unary, and slow.

  This is a trait, not the overloading of one name across `use`s (phase
  3). The prelude is shadowed rather than overloaded, so a module's own
  `+` for `Nat` would hide `Int`'s.

  *Done when:* the `append` above checks, Std's `Nat` proofs are stated
  with `+`, and `Int` arithmetic costs what it does today.

  Done 2026-10-21, in both compilers. The prelude declares `Add`, `Sub`,
  `Mul`, `Divide` (not `Div`, which is the divergence
  effect) and `Rem`, with `Int`'s instances the primitives; Std gives `Nat`
  `Add`, `plus`. Each method takes its operands once, as the primitive it
  stands for, so grades still count `x + x` as two uses of `x`, and Int's
  instances fit exactly. That is why `Nat` had no `Mul` until 2026-12-26:
  `times` uses its second argument more than once, and an instance of an
  operand-linear method must use each once; its `*` and `-` are now given a
  copy of it (`copied`), and `timesIs` and `minusIs` prove them `times` and
  `minus`. Once a definition is checked, a method of a
  known instance is the instance's field (`specialize`), so the Cut of
  every program is what it was, and a search waiting for its type is
  tried again once an application's arguments are elaborated, as Lean
  synthesizes instances, so `2 + 2` and `Z + m` compute in types. Std
  checks in 311 ms, from 290. Grade arithmetic reads the methods as it
  read the primitives. Literals are read through the trait at `Nat` too
  (2026-11-04: below, "Literals in generic code"). Left: comparisons,
  which are still the primitives until `Cmp`.

*Done when:* traits, instances and user-defined operators work as
`compiler/idyllic/tests/traits.rs` and `operators.rs` check them, a named
instance works when given explicitly (`traits.rs`), and a `Map` built with
one `Ord` is rejected when used with another (`std.rs`).

## Phase 5: Standard library

- [~] **Port `lib/Std` in dependency order**: `Bool`, `Maybe`, `Either`,
  `Result`, `Tuple`, `Function`, `Ordering`, `Cmp` (done, without traits:
  comparisons are passed along); then `String` and `Char` (done, on the
  prelude's string natives and a builtin `Char`), `Bytes`
  (done, on the runtimes' four byte primitives as natives) and the parsers
  (`String.Parse`, megaparsec's combinators, with `String.Parse.Char` and
  `String.Parse.Lexer`, done, with megaparsec's messages, hints and spans;
  one `Stream` trait for what is parsed, its
  `Token` an associated type, and the character and lexeme parsers are for
  `String` streams, Idyll's traits saying no "token is a `Char`"); then collections (`List`, `Array`, `Vector`, `Map`, `Set` done;
  `Hash`, and `Num.Bits`, the bit operations at each
  width that it combines with, and `HashMap`, a hash array mapped
  trie, done); then the effect modules (`Exn`, `State`,
  `Yield`, `Fs`, `Process`, and `Stream`, `Random`, `Time`, `Test` done,
  giving the same numbers and text for the same seeds and
  times; a stream's producer gives back `()`, as `Yield`'s `collect`
  takes one, and `nextFloat` is a function of `nextInt`, as the runtimes
  compute it);
  then `Json` (done: a byte scanner first, a grammar
  where the scanner gives up; its constructors named
  as types are, `Json.Int`, are written qualified, a type and a
  constructor sharing Idyll's one namespace). (The prelude already
  declares `Maybe`, `Result` and the world's effects themselves; what is
  left of those modules is their functions, and the operations phase 2
  left out.)
  `Path`, paths as strings, is done too (2026-10-29), and `Log`
  (2026-10-29): the prelude declares the effect, `logAt`, which both
  lowerings map to the runtimes' `Log.logAt` (a line on standard error,
  with the time and level, as `IDYLL_LOG` lets it), and `Std.Log` has the
  levels and the handlers `captured`, `silenced` and `atLeast`.
  Secure randomness is done too (2026-12-21, from Meadow): the prelude's
  `Entropy`, its one operation `secureBytes`, which both lowerings map to
  the runtimes' `Entropy.secureBytes` (the operating system's generator,
  which Glade and Silo already had) and the reference interpreter answers
  the same way, in `Eff` and `Runtime`; and `Std.Random`'s `secureToken`,
  `secureInt` and `secureBetween` over it, which `withSeed` leaves alone.
  Meadow's check of a handler of `Entropy` outside a test (a warning in
  the package being built, an error in a dependency, `@handlesEntropy` to
  say it is meant) is not ported: it wants a new attribute, which IdyllBoot/'s
  parser and renamer would have to match, and a package's place in its
  workspace in the checker.
  The operator traits and `effect Eff` are the prelude's own, not Std
  modules (`Eff` has `Log`, `Thread` since
  phase 7's threads, and not yet `Net`, whose runtime's natives are not bound).
  `Num.Float`, `Collections.Tree`, `Test.Property` and `Test.Fuzz` are
  done as well (2026-10-29), each with tests of it (`std.rs`);
  of `Test.Fuzz`, `fuzz` only, since `fuzzGuided` steers by the runtime's
  `Process.covered`, which Idyll does not bind yet.
  So are `Bench` and `Collections.HashTable`, the table written in place:
  linear, as `St` is, each operation
  taking the table and giving it back.
  Std's other modules are not placed yet: `Terminal`, whose raw mode,
  keys and size are Console operations Cut does not offer yet, and those
  on the runtimes' larger natives (`Net`, `Http`, `Tls`, `Macro`; `Ffi`,
  `Thread` and `Stm` are placed since, the last two in phase 7).
- [x] **Adapt rather than copy**: `St` becomes linear mutable references
  and arrays (`MArray`, and a cell beside it) rather than an effect: a
  linear value is never shared, so changing it in place is never seen, and
  no `runSt` is needed to keep it from escaping. `Ref` and `Mut` stay as
  well (Chris, 2026-10-28), for cells that are shared:
  MiniML's type variables are `Ref`s held all over the type tree, a
  union-find, and its `let rec` ties the knot through a `Ref` closures
  hold, which no linear reference can be. `Ref` and `Mut` are done: the
  prelude's `Ref`, `newRef`, `getRef` and `setRef` are natives, the runtimes'
  primitives, the only ones whose types end in an effect, `Mut`, which has
  no operations and so no handler; `Std.Ref` has helpers over them.
  `Std.St` is done too, linear: an array (`StArray`, `MArray`) and a cell
  (`StRef`, a one-place mutable array at first; a box, and no longer
  linear, since 2026-12-10, so that reading one cannot fail), each
  operation giving it back, and `forRange` and `while` threading it through
  (`std.rs` holds it to what it should do). Compact regions are in Std
  too (2026-12-22), as pure functions rather than an effect:
  `Std.Compact`'s `make`, `get`, `add` and `size` over the natives
  `compact`, `getCompact`, `compactAdd` and `compactSize`, Glade's and
  Silo's primitives. What a region may not hold, anything that could reach
  a `Ref`, a mutable array, a thread, a channel, a `TVar` or a function, is
  refused by the checker wherever its type is known: a type parameter of a
  function that answers a `Compact` of values of it is checked where it is
  given, as one that may be linear is (`idyllic-typecheck/src/compact.rs`).
  Elsewhere the runtimes refuse it as they copy it, but Silo cannot tell a
  function that captures nothing from data. The reference interpreter
  copies nothing: it checks, and counts what Glade's region would hold.
- [x] **Linear types** (Chris, 2026-10-28): `MArray` was linear only on
  the binders of its own `@linear` module, so code elsewhere may alias one
  and see it written in place: `let m = new 2 0 in (freeze (write m 0
  1), freeze m)` is `(#[1; 0], #[1; 0])` on the runtimes, and the spec
  copies. A type is to be linear itself: `MArray`, and a data type that
  holds a linear one (`St`'s cell). A binder of one is at most `[1]` in
  every module, by default too; it is never boxed (`[e]`) or given to an
  unrestricted parameter; and it instantiates only a type parameter its
  callee uses at most once (`Pair`'s, whose fields are linear, but not
  that of a function taking `(x : [] a)`). Done
  (`idyllic-typecheck/src/linear.rs`, and front/'s `Elab.mw`): a binder
  of one that says no grade is `[1]`; a value of one is copied out of only
  for its fields of linear types; a program's top-level definition of one
  is used at most once, counted as a `let`'s are, and a library has none.

- [x] **Literals in generic code**: a number literal at a type variable is
  read through its `Integer` instance (`Floating`'s, for one with a
  point): `0` at `n` is `fromInt 0`, the instance searched for as any auto
  argument is, so `factorial : {n : Type} -> Integer n => .. -> n` says
  `0` and `1`. So it is at a type of a
  program's own with an `Integer` instance (2026-11-04, both compilers):
  Std's `Nat` has one, so `n + 1` at `Nat` says what it means, and `Vec
  (0 + 2) a` is `Vec (S (S Z)) a`, the literal computing as `fromInt`
  does; `fromInt` takes its `Int` unrestricted, `[]`, as counting one out
  uses it more than once. `5` where a `List Int` is wanted, a type with no
  instance, stays a mismatch.
- [x] **One trait for a number** (Chris, 2026-12-26): `Num` requires `Add`,
  `Sub` and `Mul` and has no method, literal or comparison of its own;
  `Integer` requires `Num` and `PartialOrd`, and `Floating` requires `Num`.
  So generic code over the integers asks for one thing, `factorial : {n :
  Type} -> Integer n => n -> n`. A type says it is a `Num` with an instance
  of its own, as it does an `Ord`. All of it is Std's (`lib/Std/src/Num.idl`):
  a trait of nothing but superclasses is an ordinary trait to the compiler.
  An `Integer`'s record now holds seven others, made wherever a function is
  given one, so a small function of a trait at a known instance is lowered
  as the calls it makes (`idyllic-cut/src/lower/wrappers.rs`): `toUInt8 k`
  is the primitive, and needs no record. Left: a larger generic function
  called again and again at a known instance has its record made each time.
- [x] **Sequence literals at a type without constructors** (2026-12-21):
  the prelude's `Sequence` trait (`Element`, and `fromList` of a list) is
  what `#[a, b, c]` is read through at a type with no `@seq`, as a number
  is through `Integer`; Std's `Vector` has an instance, so `#[1, 2] :
  Vector Int` is a vector, and a program's own type may have one. The
  instance is found by the type's head before the elements are checked, so
  `V.len #[1, 2]` works out its elements' type from them. Such a literal
  is no pattern. (`compiler/idyllic-typecheck/src/sequences.rs`,
  `compiler/idyllic/tests/sequences.rs`)
- [x] **What porting to Idyll found missing** (2026-12-21): `forEach` on
  `List`, `Maybe`, `Vec`, `Tree`, `Set`, `Map` and `HashMap` (`Array`,
  `Vector` and `Stream` had it), in each one's order, with any effects;
  `Num.Float`'s `min` and `max`, as IEEE 754-2019's `minimumNumber` and
  `maximumNumber`; `Fin`'s; and `Cmp`'s `Ord` for each integer width, so
  `min`, `max` and `clamp` work on an `Int8`.

*Done when:* `examples/tour`, `examples/miniml` and
`examples/rps` run, the last tested by feeding it input.
All three run (2026-10-28), in `examples/`; their tests, until `@test`,
are what `idyll-driver/tests/examples.rs` expects each to print:
- `tour`, its sieve written in a linear array, threaded through, rather
  than in a `runSt`; its `BigInt` line since `Std.Num.BigInt` (2026-12-21).
- `rps`, fed its moves both by `Std.Console.withInput` (`--demo`, the
  machine's moves seeded) and on its standard input.
- `miniml`, in four passes, type variables `Ref`s; two unbound
  variables are the same cell when their ids are, as Idyll's `Ref` has no
  `==`. Its `--demo` session gives every answer its tests expect.

On the way: `Std.Console` (`print`, `println`, `prompt`,
`promptUntil`, `readAll`, `withInput`, `withOutput`), whose handlers take
part of the console and pass the rest on, performing it again from inside
the function each clause gives back. That had been refused (`which
Console?`): such a clause makes resuming do what the function does, more
than the handler does, which is a sound claim, and a handler is now
accepted when what it does fits within what resuming was found to.

## Phase 6: Testing and tooling

- [x] **`@test` functions and `idyll test`**, with name filtering,
  built on the `Test` effect. A test is checked as `main` is, `() -> ()`
  with the runtime's effects; `idyll test [FILTER] [--exact]` builds the
  package whole (not in parts, so every module's tests are found, and not
  kept, its program being the tests) with `Std.Test`'s runner for its
  program: `testsStart`, then `testCase` over each test (its `Test`
  handled, a line said), then `testsDone`, which exits with status 1 if
  any failed. The examples carry tests of their own (MiniML's 23 among
  them). front/ reads `@test` and checks where it is; running tests is the
  Rust driver's. Each test runs in a process of its own
  (2026-11-03, `idyll-driver/src/testing.rs`): the program is asked
  for its tests' names, then run once a test with its number, several at a
  time, so a test stopped by an error of its own (dividing by zero) fails
  alone, and what a test printed is shown with its failure. With no
  argument the program still runs them all in turn.
- [~] **The formatter**, written with Lingua's `format!` over front/'s
  grammar (Chris, 2026-10-28: the build tools are Lingua's eDSLs, and so
  is this). `Idyll fmt [--check]
  files` (front/'s driver) sets files out in place, within 100 columns, a
  level two spaces. A block's items each start a line at its column, after
  what opens it or under it a level in. A body that does not fit after its
  `=` or `->` goes under it, and guards go a line each. Comments and one
  blank line are kept. A program with errors is left as it is. The trivia
  is in front/'s lossless tree for it, and a block's virtual close stands
  where its last token ends. Every corpus program comes out as the same
  program, and formatting it again changes nothing
  (`front_formats_every_program_as_the_same_program`). A long signature
  is broken as the principles above set it out (`format!`'s `indent N(..)`
  and `nogroup`, which Lingua added for it). `idyll fmt [--check] [--stdout]
  [paths]` is the same formatter in the Rust driver (`idyllic-format`: the
  grammar as a lossless tree, the `format!` rules and what lays them out, and
  Pretty's printer, each following what it is ported from): a directory is
  every `.idl` under it, and the two set every corpus program out alike,
  and `lib/` and `examples/` when run by hand. An attribute is a line of its
  own, and a sequence fits on a line or is an item a line. A file's opening
  comment keeps its column (Lingua f51cd9f, and the same in `idyllic-format`).
  A string with holes, a macro's call and a pattern macro's declaration are
  kept as they were written, and what is set out is read again: if its
  tokens, the layout's among them, are not the source's, the item where they
  first differ is kept as it was written (`format_keeping`; the corpus's
  tests ask that none is).
- [~] **The language server**, written with Lingua's `lsp!` over a
  `database!` of front/'s queries (front/README.md, "The editor"), as the
  formatter is written with `format!`. `Idyll lsp`:
  - publishes what is wrong with each open file, the renamer's and the
    checker's problems at the nodes they are about, in its package and
    against the packages that package depends on, by path or by a git
    repository already fetched;
  - says a term's type on hover;
  - goes to a name's definition, and finds every place it is named;
  - completes names, the variables in scope at the cursor and the
    program's and the prelude's, with their types, and after a module's
    alias or path and a `.`, what that module gives;
  - gives an outline of the program's own declarations;
  - colours a file from its tree, and formats it.

  Each answer is worked out again only when an edit changes what it read.
  For that, front/'s renamer, checker and lowering keep their state in `St`
  cells, since a query may perform nothing but asking other queries. Still
  to come:
  - hover, definitions and completion kept in the session, rather than
    the file checked again for each.
- [~] **The VS Code extension** (`editors/vscode`): a
  client that starts `idyll lsp`, with a TextMate grammar and
  indentation rules for `.idl` that work without it. `build.sh` packages
  it (`idyll-<version>.vsix`). It finds the server
  (`src/resolve.js`, 2026-11-03): `PATH`, then `$IDYLL_HOME/bin`
  and `~/.idyll/bin`, then a checkout's own
  build, each asked whether it serves before it is chosen (front/'s did,
  and the Rust driver's does, since 2026-12-21). Still to come: a
  release that ships the `.vsix`.
- [x] **Named holes, for type-driven development** (Chris, 2026-10-16), as
  Idris and Agda have them. Done, in both compilers (the differentials
  agree on the corpus's goals):
  - `?name` is a token and a term of its own;
  - the checker elaborates a goal to `Runtime(Note::Goal(name), Error)`, so
    to the checker it is anything, and its usage is unknown, so no grade
    is held over it;
  - each goal is a warning with its type and the variables of its
    definition, each with its type and grade;
  - reaching one at run time writes `reached the goal ?name` on standard
    error and exits 1, on the CEK machine and through Cut alike;
  - both REPLs have `:goals`, and front/'s server shows goals as warnings.

  Proof search on a goal (`:prove ?name`) and tactic mode (`:tactic
  ?name`) are done too, in front/'s REPL (below).
  `_` is a hole the checker fills in, as it does today. `?name` is a goal
  left for later:
  - it is reported with its type and its context: the variables in scope,
    each with its type and the grade still left of it;
  - it is a warning, not an error, so a program with goals in it still
    checks, and what is around them can be worked on;
  - it may be run up to, and stops the program if it is reached.

  The REPL lists the goals (`:goals`), proof search runs on one
  (`:prove ?name`), and tactic mode opens on one and puts what it builds
  in its place.
- [x] **A harness for agents** (Chris, 2026-10-16): an MCP server, or a
  harness like it, so that an agent does type-driven development and
  proofs as a person does at the REPL, but in structured form. It would:
  - check a file, and answer with structured diagnostics;
  - list the goals, each with its type and context;
  - give the type at a place;
  - run the finder's search by name or type;
  - run proof search on a goal;
  - drive tactic mode as a session: open a goal, apply a tactic, see the
    goals left, undo, finish;
  - fill a goal with a term, editing the source.

  It is the same functions the REPL and the language server use: one
  search, one proof search, one tactic engine in `front/`, three ways to
  reach them. Its natural home is beside Lingua's `repl!` and `lsp!`.

  **Done** (2026-10-30): `Idyll agent` is an `mcp!` (Lingua's, written for
  it, beside `repl!` and `lsp!`) over the same session. Its tools are
  `check`, `goals`, `typeAt`, `search`, `prove`, `tactic` and `fill`
  (`Harness.mw`), each answered as JSON. Each reads its file when called;
  `tactic` and `fill` answer the program with the step taken, and write
  the file only when asked, so an agent may try a step first and keep its
  own history to undo.
- [~] **front/'s REPL**, `Idyll repl`, a Lingua `repl!` over the language
  server's session. It works as the Rust REPL does:
  - the declarations entered so far are kept as source, and each entry is
    checked after them;
  - an entry of declarations alone extends them and says their types;
  - an expression runs on the CEK machine, and its value and type are
    said;
  - an entry that ends in a signature waits for its equations.

  Its commands are `:type`, `:reset` and `:declarations`, and, as the Rust
  REPL's say them (2026-11-04), `:module` (`:browse`), `:find` and `:time`;
  Tab completes names, and Ctrl-F finds what has been declared. Still to
  come of the Rust REPL's: the tour. `:ir` shows an entry at each stage,
  tokens, parse, rename, types and Cut, in a pane of a page a stage
  (Lingua's `Reply.Pages`, pinned 07cbed8, with Cut e2e4bd1). It runs
  expressions on Glade (2026-10-30), as a program runs, the CEK machine
  where Glade cannot be run.
  - [x] `:learn` (2026-12-10), a course on dependent types in twenty
    lessons (`Course.mw`). The tour shows what is there; the course has the
    learner work it out, from types as values to a well-typed
    little language. Each lesson asks one thing: a definition to write or
    fix, checked by the checker against the type wanted and then by tests,
    or a question answered with `:answer`, a type compared by the checker.
    `:hint`, `:solution`, `:check`, `:next` and `:back` go with it; a
    lesson declares what it uses, and the lessons done are kept in
    `~/.idyll/learn`. `Idyll replay` takes every lesson.
- [~] **Searching and proving in the REPL**, for the REPL `front/` gets
  from Lingua's `repl!` (Chris, 2026-10-16). The Rust REPL already has
  the first two, which carry over; the third is new. **The finder is
  done** in front/: `repl!`'s `search` (`Find.mw`, a port of `find.rs`)
  reads a query by name, with Lingua's ranking, or by type, as Hoogle
  does. It searches a `catalog` query of the session, kept until a
  declaration is entered. **Proof search is done** too: `:prove T`, and
  `?T` in the finder (`Prove.mw`, a port of `prove.rs`). It proposes terms
  from the goal's shape and verifies them with the checker, in batches.
  `:prove ?name` searches for the goal of that name: its definition's
  variables are in scope, and each term is checked in the goal's place.
  **Tactic mode is done** (`Tactic.mw`, 2026-10-29): `:tactic ?name`
  begins on a goal, `:by TACTIC` takes a step, `:qed` keeps what was
  built in the declarations. Each tactic writes source in the goal's place
  (`intro`, `intros`, `exact`, `refine`, `apply`, `cases`, `search`,
  `undo`), its new goals named after it, and the program is checked again:
  the step is taken only if the checker takes it, and the new goals are
  what the checker says of them. `induction` and `rewrite` (2026-10-30):
  a case on a variable, the recursive call on a field its hypothesis; and
  a case on a proof of an equality, whose `Refl` refines the goal.
  - **A finder like Hoogle**: Ctrl-F searches by name, fuzzily, or by type.
    A type query finds what fits it up to the order of arguments,
    instantiation, implicits and grades, the closest first. Today's
    `find.rs` is the model.
  - **Proof search**: `:prove T`, and `?` in the finder, proposing terms
    from the goal's shape and showing only what the checker accepts
    (today's `prove.rs`). It needs a time limit, and a way to stop it.
  - **A tactic mode**: `:tactic` (or a hole, `?name`) opens a goal. Tactics
    refine it until nothing is left, at which point the term built is
    checked and handed back to be put in the program. The goal is shown
    as its context and its type. Its tactics: `intro`, `exact`, `apply`,
    `refine` with holes, `cases` and `induction` (dependent matching, so
    the cases are the checker's), `rewrite` along `Eq`, `search` (proof
    search, above), and `undo`.

  What Lingua's `repl!` needs for these, as the Lingua session would build
  it (2026-10-16; none of it started then):
  - **`search`**: the finder calls `db -> Int -> String -> [Found]` on
    every keystroke, and shows what the language ranks. `Found` holds a
    name, a signature, where it is from, a doc, the text to put in, and
    an entry to run first (a `use`). Lingua exports its fuzzy ranker for
    name queries. The language says which queries are types, and searches
    a cached index of declarations in the database. **Written**: Lingua
    PR 19 (`finder-search`, a401c9e), open, waiting on Chris. Its hits
    are `Lingua.Repl.Hit name kind from doc insert before`, and
    `ranked`/`declared` are the fuzzy ranking for name queries.
  - **`Reply.Edit text`**: a command puts text on the line to edit. This
    needs LineEditor to start an entry from given text.
  - **`status`**: a pane redrawn after every entry, for the goal.
  - **Modes**: named sub-prompts with their own eval, grammar, completion
    and commands. `Reply.Mode` enters one, and `Reply.Back term` leaves it,
    handing the term back. Tactics are a small `syntax!` grammar. The goal
    stack is an input of the database.

  In place of a hook per feature (2026-10-16), Lingua is to have two
  separate things: **panes** and **modes**.
  - **A pane** is a pop-up a language declares: how it opens (a key or a
    `:` command), its state, a key function (go on, put text on the line,
    enter text, or close) and a Doodle drawing. The finder becomes Lingua's
    own pane, with `search` as its query. `:ir`, proof search's results
    and docs would be Idyll's panes, written in `front/`.
  - **A mode** is a whole REPL state, such as the tactic mode: a sub-prompt
    with `repl!`'s own features, its own panes and history. A command
    enters it, and leaving hands text back. Modes stack, and a mode's
    *standing* pane (the goal) stays on screen.

  Agreed with the Lingua session, which builds them in this order: panes,
  with the finder moved onto them; then modes; then standing panes. A
  pane's state is packed behind closures (`pane open key draw` gives an
  `Opened` with `key` and `draw`), so each pane keeps a state type of its
  own. `Put` carries an entry to run first, as `search`'s hits do. A pane
  opens from a key, or from a command with `Reply.Open`. `Reply.Edit` and
  `Reply.Back` need LineEditor to start an entry from given text. A
  standing pane is reprinted above the prompt until LineEditor draws a
  footer.

  **Panes are written**: Lingua PR 20, stacked on PR 19, with LineEditor
  PR 5 (`readEntryFrom`, 0.2.2) for putting text back on the line. PR 19
  is queued to merge and PR 20 follows; LineEditor PR 5 is not merged yet. `| panes = idyllPanes` takes `[(opening, pane)]`,
  where an opening is a key (`"ctrl-x"`) or a command (`":ir"`), and each
  pane is `Lingua.Repl.pane open key draw`. Until LineEditor 0.2.2, what a
  pane opened by a command puts on the line is entered instead. Modes are
  next.

  **Modes are written** too: Lingua PR 21. Search, panes and modes are all
  merged (Lingua 833e1a5, with LineEditor 0.2.2); `front/` moves to it
  when it grows a REPL, and once Cut has moved its Lingua there too. A mode is a `repl!` written `for Session mode`, with
  `repl!`'s own features plus `start` (set up the goal from the text) and
  `status` (written above every line: the context and the goal's type);
  modes nest. A command enters one with `Reply.Mode "tactic" goal`, and the
  mode's `:done` answers `Reply.Back term`, so the next entry below starts
  with the term, ready to edit. The goal stack is a database input. Left:
  a status drawn in a fixed place (a footer in LineEditor) and a standing
  pane, not only status text. `Reply.Edit` now puts text at the start of
  the next entry, and a pane opened by a command does the same with what
  it puts.

  Proof search is the `search` callback noticing `?`, and a `:prove`
  command. It checks a deadline (`Std.Time.monotonic`) between candidates
  until `repl!` can interrupt a running entry. One search function in
  `front/` serves the finder, `:prove`, and a code action on a hole in an
  editor, through `lsp!`'s `requests`.

*Done when:* `idyll test` runs a package's tests, and hovering in VS Code
shows a type.

## Phase 7: Later

- [ ] **Concurrency**: green threads, channels, STM, parallelism. The APIs
  are effects and handlers, and the runtimes already
  schedule green threads (Glade's per-thread heaps and work stealing, Silo's
  coroutines); what is left is the language's side of it.
  Threads, channels and STM are done (2026-12-17), in both compilers:
  `Std.Thread` (`spawn`, `await`, `send`, `receive`, `cancel`, `parMap`, ...)
  and `Std.Stm` (`atomically`, `retry`, `orElse`, `TVar`s), over the
  runtimes' primitives, which the prelude declares as natives (`Task`,
  `Channel`, `TVar`, `threadSpawn`, `stmRead`, ...) ending in `Thread`, an
  effect with no operations as `Mut` is, or `Stm`, whose two operations,
  never resumed, `atomically` and `orElse` handle. A spawned function has
  at most `Eff`, what the runtime answers (`Runtime`) and `abort`, and
  what crosses to a thread is unrestricted. `examples/threads` and
  `compiler/idyllic/tests/std.rs` run them on both. Glade and Silo only:
  the reference interpreter and front/'s CEK machine stop at a thread's
  first operation. A thread's releases, `race`, `timeout` and an `abort`
  in a thread are done too (2026-12-21): `bracket`, `finally` and `defer`
  over the runtimes' release stack (the natives `threadDefer` and
  `threadTake`), run newest first where their bracket ends or on the
  thread's way out, however it ends; `race` and `timeout` over them, as
  Meadow had them; and `spawn` takes `Eff`, handling `abort` in the thread
  by failing it (the native `threadFail`, the runtime's `abort`), so its
  releases run and `await` fails with the message. In the first thread, a
  program that uses releases stops by the runtime's `abort` too, after
  them. A thread may use its parent's handlers as a *guest*
  (2026-12-21): `Thread.spawnHosted` starts it, it asks its host with
  `Thread.remote` (or a handler that forwards, `Log.forward`,
  `State.forward`, `Yield.forward`), and the host performs what it asks
  while it waits in `awaitHosted`, under the handlers around it there; a
  guest takes `Eff` as `spawn`'s body does, and says it has ended with a
  release of its own, however it ends. A compact crosses to a thread as
  itself (2026-12-22): its region belongs to no thread. Not yet: forwarding
  an operation whose arguments its handler may use only once, as the
  prelude's are (`putStr`'s string), which would need a way to copy an
  immutable value out of a linear binding.
- [ ] **Macros**.
- [x] **A debugger**: Glade's `glade dap` debugging the Cut that Idyll
  writes with positions and names, started by `idyll dap` and VS Code's F5
  (design: `docs/DEBUGGER.md`; 2026-12-22). Breakpoints by line and by
  function, steps, the stack by Idyll's names, locals with their Idyll
  types, the handlers in force; one function debugged alone, from the
  "▶ Debug" link above it, with arguments typed as Idyll literals; a build
  error shown as the launch's. Not yet: a program that starts threads
  (Glade's debugger runs one machine), stepping backwards (Glade's
  `journal`), conditional breakpoints and watches beyond a name, and
  positions in Std and the prelude, whose functions are shown by name with
  no source. (`idyll-driver/tests/dap.rs`)
- [x] **An installer**, `idyllup` (idyll-org/idyllup): `idyllup install`
  (the stable build), `idyllup install nightly` or `edge`, `idyllup
  default` and `idyllup update`, each build a toolchain of its own, with
  the Glade and Silo it needs.
- [ ] **Low-level code: C's memory model as an effect, with its own
  compiler** (Chris, 2026-10-17), as F*'s Low\* has it, compiled to C by
  KaRaMeL, which HACL\* and EverCrypt are written in. Idyll stays high level:
  this is a fenced-off part of it, provably safe, not a second way to write
  everything. The design, with a worked example, the C it compiles to, an
  order of work and the open questions, is `docs/LOW.md`. Step 1 is done
  (2026-12-06): `Std.Low`, the effect and a model of memory that runs it,
  catching at run time what later steps prove away (`docs/LOW.md`, "Step 1,
  as built"; `examples/buffers`). Step 4 is done too (2026-12-17):
  `idyllic --extract` makes plain C of functions marked `@extract`, with a
  library of it and a typed binding the rest of a program calls it through
  ("Step 4, as built"); and step 2's bounds proofs as far as tests give
  them ("Step 2, as built"). Five pieces:
  - **A `Mem` effect**: stack frames and heap regions, `alloca`, `malloc`
    and `free`, buffers whose lengths are in their types, reads and writes
    through pointers, machine integers of fixed widths.
  - **Linear handles.** `free` takes a buffer's handle at `[1]`, so a
    handle held once is freed once. As built, `Buffer` is not a linear
    type: a handle held freely can still be freed twice, which the model
    catches as it runs, until handles are threaded or proofs take over.
  - **Proofs for the rest**, erased at grade `0`: that a buffer is live,
    that two are disjoint, that an index is in bounds, which regions a
    function modifies. They come as pre- and postconditions on `Mem`'s
    operations, as Low\*'s do.
  - **An SMT solver** discharges them, as Z3 does for F*: obligations
    written out in SMT-LIB and given to Z3 or cvc5, as a process, with a
    proof term by hand where the solver gives up. To decide: whether its
    answers are trusted, as F* trusts Z3's, or checked through a
    certificate. The same solver serves elsewhere: termination measures'
    arithmetic (step 2, *Termination measures*), and grade constraints that
    normal forms leave undecided.
  - **The fragment, and its compiler.** A module marked for it (say
    `@extract`) must be first-order, monomorphic once erased, closure-free,
    and use only `Mem`'s data and machine integers. A back end of its own
    lowers it to C or LLVM; the retired `idyllic-llvm` (in git history
    before 2026-10-19) is half of that already. Code in
    it is called from the rest through a foreign interface; everything else
    stays on Cut, Glade and Silo.

  **For Glade and Silo written in Idyll** (2026-10-26). Why: the runtimes
  are to be written in Idyll, so that they have the performance of
  low-level code and proofs of their safety beside it: in this fragment,
  compiled to C and proved memory-safe, then sound, replacing the Rust
  runtime a module at a time behind its C interface, the layout and the
  allocator first. Beyond `docs/LOW.md`'s steps 1 to 5 that needs these,
  in the order it uses them:

  - [ ] **Words**: a `Word` type with tagged immediates, and a pointer read
    as a word and back, with proofs.
  - [ ] **Blocks typed by their headers**: a word buffer with a ghost map
    from each field to what it holds.
  - [ ] **Interior pointers**: offsets within an allocation, with in-bounds
    proofs.
  - [ ] **C function pointers**, and calls through them.
  - [ ] **C-layout structs, globals**, and a thread-local for the running
    thread's context.
  - [ ] **C11 atomics**, trusted with simple specifications at first.
  - [ ] **Trusted primitives with specifications**, listed in one module:
    the stack switch, system calls, the instruction-cache flush.
  - [ ] **A static library as output**, with exported names, `inline` and
    `cold`, and LTO with the code LLVM emits.
  - [ ] **128-bit products and overflow-checked arithmetic**, for big
    integers and hashing.

  Rust-like borrowing in the core language (discussed 2026-09-30 and
  2026-10-16) was shelved behind this, as it stood then: lifetimes as terms,
  permission tokens. A smaller form with neither, for linear values and
  buffers only, is proposed in [Proposal: scoped
  borrows](#proposal-scoped-borrows), below.
- [ ] **Scoped borrows**: lending a linear value to a call, to look at
  (`&`) or to change in place (`&mut`), with no lifetimes. A proposal, with
  its syntax still to be chosen (Chris, 2026-12-25): [Proposal: scoped
  borrows](#proposal-scoped-borrows), below. After 0.1.0.

### Proposal: scoped borrows

*A design to decide on, not built: none of the syntax here is accepted
today. Asked for by Chris, 2026-12-25, after the discussions of 2026-09-30
and 2026-10-16. What it says of Idyll as it is was checked by running it on
that day's master. The questions for Chris are at the end.*

A mutable array is linear: it is used once, so whatever looks at it has to
give it back. Reading one is a `case`, a new name for the same array and a
box to open, and a function that only reads must return the array too. This
tallies some numbers and finds the greatest count:

```idris
tally : List Int -> MArray Int -> MArray Int
tally Nil m = m
tally (x :: xs) m =
  case readOr 0 m x of
    (b, m2) -> let [n] = b in tally xs (write m2 x (n + 1))

greatest : MArray Int -> (Int [], MArray Int)     -- a loop, much the same

counts : List Int -> (Int, Array Int)
counts xs =
  case greatest (tally xs (new 10 0)) of
    (b, m) -> let [top] = b in (top, freeze m)
```

With borrows, a function says that it only needs the array for the length
of the call, and the caller still has it afterwards:

```idris
tally : List Int -> &mut MArray Int -> ()
tally Nil m = ()
tally (x :: xs) m =
  let _ = write &mut m x (readOr 0 &m x + 1)
  in tally xs &mut m

greatest : &MArray Int -> Int

counts : List Int -> (Int, Array Int)
counts xs =
  let m = new 10 0
      _ = tally xs &mut m
      top = greatest &m
  in (top, freeze m)
```

It is for clearer code and for safety, not for speed: threading costs
little already (a hundred million threaded reads took about 0.3 s on Silo).

#### What a borrow is

**A borrow is a way of passing an argument, and it ends when the call
does.** It is said on a parameter, where a grade would be, and it is not a
type of its own. So there is no lifetime to write, and none to infer.

| The parameter | The caller writes | What the function may do | Afterwards |
| --- | --- | --- | --- |
| `MArray a`, as now | `f m` | anything, once: it is given away | `m` is gone |
| `&MArray a` | `f &m` | look at it, as often as it likes | `m` as it was |
| `&mut MArray a` | `f &mut m` | look at it, and change it in place | `m`, changed |

Neither kind adds anything to what a program means:

- `&m` is the value of `m`. Lending it is not a use of it.
- `&mut m` is the threading written by hand today. `f : &mut a -> b -> c`
  means `a -> b -> (c, a)`, and a `let` line with `f &mut m x` in it splits
  the block there, as a line that binds a pattern does. In the lines after
  it, `m` is the array that came back. So a function with a `&mut`
  parameter is as pure as one that threads.

**The rule that keeps a borrow in its scope.** Inside the function, what
was lent may be

- lent on, `g &m`;
- taken apart by a `case` or a pattern. What comes out is lent too, unless
  its type is known not to be linear (so an element of type `a` is lent);
- mentioned in a type or a proof.

It may not be returned, given away, put in a constructor or a box, or given
to an effect's operation. A function that uses it holds it, and is held to
the same rule (*Closures*, below).

**What the caller must keep to.** Today a linear variable's uses are only
counted, and a count can't tell `freeze` then `length` from `length` then
`freeze`. So the checker needs one new thing: to follow a function in the
order it runs (arguments left to right, then the call; a `let`'s lines
after those they depend on), and to know how long `m` is lent:

- **for a call,** `f &m`, from when it starts, its arguments worked out,
  until it returns;
- **for a name that holds it,** until that name's last use: a local
  function that uses `&m`, or the `x` of `let &x = m`;
- **for a handler,** until the whole `handle` ends, where its body uses
  `&m`.

While `m` is lent, it may be lent again as `&m`, and not given away or
changed. While it is lent as `&mut m`, it may not be mentioned at all. And
nothing may use it once it is given away. So `both &m (write m 0 9)` is
refused, `m` being gone when `both` starts, and
`write &mut m x (readOr 0 &m x + 1)` is fine, the read having returned
before the write starts.

Two rules keep that simple to check:

- A `&mut m` is written in a `let` line, in what a `case` or an `if` looks
  at, or in the function's answer, and never inside another argument. So
  the order of changes is the order of lines.
- A call that is lent something may not answer with a function, whether
  because an argument is missing or because a type variable stands for
  one. What is left would hold the borrow, and its type wouldn't say so.

**Putting a new value there.** A function lent `&mut t` can also replace
it, using up the old value: a line `t := e` in a `let`. It is how a hash
table that is full grows, and how a function that threads is used from one
that doesn't:

```idris
insert : {k v : Type} -> Hash k => k -> v -> &mut HashTable k v -> ()
insert key x t = let t := threadedInsert key x t in ()
```

**Only linear values.** Ordinary data is garbage-collected and shared
freely, and stays as it is: `first : (a, b) -> a` returns what it finds. At
a type that isn't linear, `&a` means what `a` at grade `[]` does, so a
generic function may say `&a` and be used at any type.

#### Syntax

Three ways to write it, on the same program.

**A. Marks on the type and at the call** (suggested). `&` and `&mut`, as in
Rust, before the parameter's type and before what is lent, as above. A
block that lends one value under another name opens it as `let [x] = b`
opens a box:

```idris
let &slots = table.slots in greatest &slots
```

A lambda's binder takes its mode from the function type wanted, as it takes
its grade.

**B. A mode where grades go, and nothing at the call.** The bracket already
says how a function uses its argument:

```idris
tally : List Int -> (m : [&mut] MArray Int) -> ()
greatest : (m : [&] MArray Int) -> Int

counts xs =
  let m = new 10 0
      _ = tally xs m
      top = greatest m
  in (top, freeze m)
```

**C. A block that lends, and gives the owner back.** Only the block lends;
a parameter says so with a word:

```idris
greatest : borrow MArray Int -> Int

counts xs =
  let (_, m) = borrow mut (new 10 0) as b in tally xs b
      (top, done) = borrow m as b in greatest b
  in (top, freeze done)
```

| | A: `&m` | B: `[&]` | C: `borrow .. as` |
| --- | --- | --- | --- |
| At a call, a reader sees | given, lent or changed | nothing | nothing, but the block says so |
| A signature | short: no name needed | names every lent parameter, since a bracket needs a binder | short |
| Fits with | Rust, Hylo | Idyll's grades | `handle .. with` |
| New in the grammar | a prefix `&` | `&` in a bracket | two words that are keywords only there |
| New in the checker | the scope rule, and the order of uses | the same | the scope rule: a block uses its owner once |
| New names for one array | none | none | one a block, as today |

A is suggested because the call is where a reader needs it: `tally xs m`
in B may give the array away, read it or change it. C asks least of the
checker, and keeps most of what makes today's code long.

**A in today's grammar.** `&` is an ordinary operator character, so `f &m`
reads today as `f & m`, and `(&m)` as a section. A `-` had the same trouble
and its rule serves: a `&` with its operand right after it, and not itself
right after an operand, is the prefix. `x & y` and `x&y` stay an operator
that a program may define, and `(& m)` a section. No Idyll file in this
repository uses `&` as an operator. `&` where a type or a term starts, and
`let &x = ..`, are parse errors today, as `t := e` is, so they are free.
The formatter must read the prefix as the parser does, as it does a
negative number. Four things to know:

- Before a whole type, `&` covers all of it, `&MArray Int`; before an
  argument, the next atom, as in `f &m i` and `f &p.items i`.
- `mut` stays a name, and is a keyword only right after `&`.
- An operator takes all the operator characters it can, so `m :&T`, `=&m`
  and `\&x` don't read as they look: write a space, and a lambda's binder
  as `\x` or `\(x : &T)`.
- `@&`, which Lean writes, would look like an attribute here.

#### How it meets the rest of the language

**Grades.** A parameter has a grade or is borrowed, not both. Lending is
not a use, so `counts` above uses `m` once, in `freeze`. A variable of
grade `0` can't be lent: there is nothing there when the program runs. A
function type with `&` fits where one that takes the value is wanted, as
one with a tighter grade does. The other way round is refused, and `&mut`
fits only `&mut`, since it answers with more.

**Dependent types.** Since `&m` is the value of `m`, a type may mention it.
That gives a mutable array what `docs/LOW.md` says it lacks, a length that
a proof can be about:

```idris
length : {a : Type} -> &MArray a -> Int

readAt
   : {a : Type}
  -> (m : &MArray a)
  -> (i : Int)
  -> (ok : [0] InBounds i (length &m))
  -> a
```

After a `&mut m`, `m` is a new value, and a proof about the old one is
still about the old one: it does not fit `readAt &m i` any more, though the
length is the same. So test again, or, better for loops, have an array
whose length is in its type, `SizedArray a n`. A `&mut SizedArray a n`
can't come back with another `n`, so proofs `i < n` last through any number
of writes, and `push` takes the array and returns a `SizedArray a (n + 1)`.
The type of a function's answer may mention what it was lent with `&`, but
not with `&mut`, where it could mean the array before or after.

**Effects and handlers.** This is where a borrow could get out, in a
continuation. Four cases:

- *The handler is outside the owner's scope, and resumes at most once.*
  Nothing to do. The continuation holds the owner as well as the borrow, so
  they move together, and however late it is resumed the owner is still
  there. If it never is, both are gone.
- *The same, for an `@many` operation.* Refused already, where the owner is:
  a linear value may not be held where the rest may run twice, and `m` is
  held for the whole of a call it is lent to. The function it is lent to
  may perform one.
- *The handler is inside the owner's scope, and the handled body looks at
  the array.* Allowed, for `@many` too: a search that backtracks over a
  board it only reads is safe. The array is lent until the `handle` ends, so
  no clause, `return` included, may change it or give it away. And `k` holds
  it, so a clause may only call `k`, not keep it, return it, or return a
  function that calls it. A handler that threads its state by returning a
  function, as `Std.State`'s does, is one of those, so a body given to
  `runState` can't use an array lent from outside it.
- *The same, and the body changes it.* Refused. If an operation is never
  resumed, there is no array to give back. Give the array to the body, and
  take it back from its answer, as now.

An operation takes no borrowed argument, since its clause may look at the
argument after resuming, when the owner may be gone.

**Closures.** A function that uses a borrow holds it. So it may be called,
or given directly to a parameter that is itself lent, `&(a -> b)`, which
means *called, not kept*. It may be called any number of times, so whatever
else it uses, it uses at grade `[]`.

```idris
forEach : &(a -> () ! e) -> List a -> () ! e
```

Marking every such parameter by hand would be a chore, so the mode of a
*function* parameter that says nothing could be worked out from the body,
as grades are: `map` only calls its function. No function may hold a `&mut`
from outside it: calling it twice would have to thread the array through
whoever calls it. `spawn` keeps its function, so nothing lent crosses to a
thread.

**`Std.Low`.** `docs/LOW.md` puts C's memory in a fragment of its own
rather than borrowing in the core language, because lifetimes and
permissions would be met by every user. This design has neither, and only
code that names a linear type ever sees it. It doesn't replace the
fragment. It removes a hole in it, and much of what its proofs were for.

The hole: nothing stops a buffer outliving its frame.

```idris
scratch : UInt32 -> Buffer UInt32 4 ! Mem
scratch x = withFrame (\(u : ()) -> alloca x 4)
```

This type-checks. The model stops at `Popped` when the buffer is read, but
`idyllic --extract` makes C that returns the address of a local array.
Instead, `Buffer` would be a linear type, and one on the stack would only
ever be lent:

```idris
withBuffer
   : {a b : Type}
  -> Integer a
  => a
  -> (len : UInt32)
  -> (&mut Buffer a len -> b ! {Mem | e})
  -> b ! {Mem | e}

peek : UInt32 -> UInt32 ! Mem
peek x = withBuffer x 4 (\b -> read &b 0)

scratch x = withBuffer x 4 (\b -> b)        -- refused: b is only lent
```

On the heap, `malloc` gives an owner, `free` takes it, `index` takes a
`&Buffer` and `update` a `&mut Buffer`. Then a use after a `free`
and a second `free` are refused by the checker, and two buffers given to
one call, one of them `&mut`, are known to be disjoint. LOW.md left the
handle unthreaded because every read would have to give it back, which is
what a borrow avoids. The solver is left with bounds and contents.

#### What it can't do, and what to write instead

| Not possible | Instead |
| --- | --- |
| Return a borrow: an element or a slice by reference | return an index or a copy, or take a function to run on it: `withRow m i (\row -> ..)` |
| Keep one in a data type: an iterator over a mutable array, a view with a cursor in it | give the owner to the data type; or a loop over an index beside `&m`, or a function like `forEach` |
| Change an array from inside a function given to `forEach` | a recursion, as `tally` is, or a fold that threads it |
| Two `&mut`s into one array | `swap m i j`; later, a `splitAt` that lends two halves to a function |
| Lend an array to a body that `runState` handles | read what is needed first, or make the array inside the body |
| Lend to a thread that is still running | `freeze` it, and share the `Array` |

The first two are what Rust has lifetimes for. They cost Idyll less than
they would cost Rust, since an ordinary `Array`, `Vector` or `Map` can be
returned and stored as it is.

#### Order of work

After 0.1.0. Each step is in the Rust compiler and in the compiler in Idyll,
with a step in the tour. Glade and Silo should need no change, but that is
to be checked first: that neither moves a read of a mutable array past the
next write, once the read no longer hands the array on.

1. [ ] **Close the ways round linear types.** Both let one array be changed
   through two names today, and a borrow rests on that being impossible.
   A function given some of its arguments can hold a linear value and be
   called twice (README, *Known gaps*). And a `handle` can use an array from
   outside it, in its body or its `return` clause, after an `@many`
   operation that one of its own clauses resumes twice: only the effects
   left over are looked at, and the handler has taken that one away.
2. [ ] **`&` on parameters**: the grammar, the scope rule, the order of
   uses. `Std.Collections.MArray`, `Std.Collections.HashTable` and `Std.St`
   read through it. *Done when* `examples/linear`'s sort reads without
   threading.
3. [ ] **Functions that are called, not kept**: `&(a -> b)`, local functions
   that use a borrow, `k` in a handler, `let &x = ..`.
4. [ ] **`&mut`** and `:=`, by threading, and `SizedArray`. *Done when* the
   sort is written with it and its indices are proved.
5. [ ] **`Std.Low`**: `withBuffer`, a linear `Buffer`, and the C it makes
   unchanged for `examples/buffers`.

Steps 2 and 3 are useful without 4: reads stop threading, and writes go on
as they are.

#### Questions for Chris

1. **Which syntax?** A is suggested.
2. **Should a read be marked at the call too?** With `&m` for reads and
   `&mut m` for changes, an unmarked `m` always means *given away*. Hylo
   marks only changes. Suggested: mark both.
3. **`&mut` as well, or only `&`?** Suggested: decide after step 3, when Std
   shows how much threading is left.
4. **Should `Buffer` become linear?** Without it `Std.Low` gains nothing
   from this. With it, `Std.Low`'s signatures and `examples/buffers` change.
   Suggested: yes, in step 5.
5. **Should Std's threading reads go, or stay beside the new ones?**
   Suggested: go. Two ways to read an array is one too many.
6. **Should a function parameter's mode be worked out where it says
   nothing?** Suggested: yes, for functions only. For a linear type it
   would change what a caller has to write without the signature saying so.

#### Prior art

- Wadler's `let!` (*Linear types can change the world!*, 1990) let a linear
  value be read inside a scope. Odersky's *Observers for Linear Types*
  (ESOP 1992) gave the reader a mode of its own, which may not leave that
  scope: the nearest thing to `&` here.
- **Hylo** passes a parameter as `let`, `inout` or `sink`, and marks what a
  call changes with `&`. Its `inout` is this design's `&mut`.
- **Granule** has borrowing with fractions of permission over graded types
  (Marshall and Orchard, *Functional Ownership through Fractional
  Uniqueness*, OOPSLA 2024). Its borrows are types, split and joined by
  hand; here they are not values, so there is nothing to join.
- **Linear Haskell** has a library of Rust-like borrows, with lifetimes in
  types (Matsushita and Ishii, *Pure Borrow*, PLDI 2026). There a
  borrow can be returned and stored, at the price of the lifetimes this
  leaves out.
- **OxCaml** gets borrowing from two modes, unique and local, and makes a
  closure that captures a borrow local too (Lorenzen et al., *Oxidizing
  OCaml with Modal Memory Management*, ICFP 2024).
- **Effekt** makes functions second-class so that effects stay in scope
  (Brachthäuser et al., *Effects as Capabilities*, OOPSLA 2020), with the
  consequence met above, that a handler can't return a function.
- Graydon Hoare has written that `&` in Rust was meant to be second-class,
  a way of passing a parameter (*The Rust I Wanted Had No Future*, 2023).

## Back ends: Glade and Silo

Not a phase, since it changes nothing in the language. Idyll compiles to
Cut, and its two runtimes run Cut, each a program of its own, written in
Rust: Glade (`glade`, a bytecode VM and JIT, for the REPL and debug
builds; idyll-org/Glade) and Silo (`silo`, native code through LLVM, for
release builds; idyll-org/Silo). **Decided 2026-10-01**, with Chris: the
back end is an API that Idyll (and later other languages) compiles to. In
short:

- **Two IRs, both typed by representations**, not source types: an upper
  typed sequent IR, which front ends target and the back end's reference
  interpreter defines, lowered to AxCut, which keeps only representations.
  Polymorphism is representation variables bound by descriptors, plus a
  boxed `Unknown` representation for types computed from erased data.
- **A textual, versioned IR is the contract** (Cut: `docs/CUT.md` in
  Glade's repository, and the Cut package, idyll-org/Cut), with a
  declaration table (which constructors play the
  runtime's roles, runtime-built records, native operations, which are also
  the ones allowed to go unhandled), symbols, and the evidence encoding.
- **Effects:** `handle`/`perform` in the upper IR, with each operation's
  declared multiplicity choosing the lowering: single resumption (the
  unannotated default) on the stack-segment path, `@many` on heap
  continuations. Analysis may tighten that, never decide it.
- **`Int`** is the runtime's untagged 64-bit integer, in registers.
- **Languages call each other** through exported symbols (public top-level
  declarations, module paths flattened into globally unique names) and the
  IR's runtime primitives; there are no shared data types.

Work split: Idyll's side and the runtimes' each change only their own
repository.

- [x] **The runtimes, step 1**: AxCut and runtime-interface crates with
  no front end in them, and code generation cut loose from any one
  language; the runtimes read the declaration table instead of names
  (2026-10-01).
- [x] **Idyll, step 1**:
  - [x] `Int` 64-bit and wrapping everywhere (see below);
  - [x] `@many` operations, with clauses checked against them;
  - [x] row variables bounded to single-resumption effects by default: a
    row variable's kind is `Effect`, an effect with an `@many` operation
    has kind `Effect []` (the IR's `ManyEffect`, by Chris's decision: grades
    are Idyll's spelling), `Effect` is accepted where `Effect []` is, and
    instantiating an `Effect` row variable with a multi-shot effect is an
    error; effect aliases take their row's kind;
  - [x] representations for Idyll Core's variables, and public names as
    symbols, to the spec's form (done with step 3: `typer.rs` reads a
    representation off any term's type, arrays included, and every name has
    a symbol, `idyll:Pkg/Mod.name`);
  - [x] Idyll's corpus as AxCut for the back end to test against
    (`axcut-corpus/`).
- [~] **Step 2**: the upper IR's text format spec,
  `docs/CUT.md` in Glade's repository: draft v0, revised with Idyll's
  review (data declarations, entry and answer, top-level `val`s, handler
  clauses binding `r` and `k`, a native table binding a language's
  operations to the runtime's, `/` ending the package in a symbol, quoted
  segments, `prim if`, the `i64` semantics). Frozen once the primitive and
  runtime-operation tables are generated from the runtimes' and the parser's
  concrete syntax is quoted.
- [x] **Step 3**: the upper IR; Idyll lowers to its text and runs
  its corpus through the reference interpreter, keeping `idyllic-llvm`.
  Idyll's side, so far: program lambdas carry their binder's type
  (`Note::Binds`), the checker is kept as a type oracle (`typer.rs`: the
  type of any term again, and the representation read off it), the checker
  records a symbol for every name (`idyll:Pkg/Mod.name`), and
  `compiler/idyllic-cut` holds Cut as data, its printer, and the lowering:
  `def`s, `val`s, data declarations with representation variables, roles,
  natives, effects with `@many`, `case`, `prim if`, handlers binding `r` and
  `k`, `perform`, partial applications as objects, and descriptor
  parameters for type parameters. Every corpus program lowers or says what
  is not lowered yet (`compiler/idyllic/tests/cut.rs`). `copy` answers the
  bytes copied, as `Fs.copy` does, and `listDir` and `argv` are the
  runtime's `Fs.readDir` and `Process.argv`. A program's answer is written
  out in Cut as the REPL writes it, and answered as a string
  (`idyllic-cut/src/lower/show.rs`: monomorphic show `def`s per type, the
  prelude's `showInt`, tuples, lists, arrays, boxes; strings quoted but
  not escaped). The back end's Cut parser and reference interpreter run
  Idyll's Cut (2026-10-02). Also done: effect variables
  on `def`s (`<e: Effect>`, `<e: ManyEffect>`); a package's version in its
  symbols (`idyll:Util@0.1.0/double`, from the manifest); the natives with
  no runtime primitive (`arrayToList`, `arrayFromList`, the mutable arrays)
  as generic `def`s of the program's own; and `abort`, which no runtime
  operation does, as a handler around the entry writing the message with
  `putErr` and exiting 1. `cut-corpus/` holds every program of the test
  corpora and the tutorial's sessions that runs (188 of them, every one
  lowering) as Cut, with what it prints, its answer and its exit status
  (`idyll-eval/examples/cut_corpus.rs`, the reference interpreter's
  answers). Run through the back end's reference interpreter, **all 188
  agree** (2026-10-02), once Idyll escaped strings in answers as its REPL
  does and marked programs using `Random` or the clock `nondeterministic`,
  and the back end let a resumption be applied as a function and added
  `stringByteAt`.
  - [x] Local recursion is lifted, since Cut has none: a recursive
    definition inside another becomes a `def` of its own, named under the
    one it was in (`Main/rev.go`), whose first parameters are what it uses
    of where it was defined: a value it computes with as a value, a type as
    its descriptor; every use passes them, and mutually recursive ones pass
    them on. The checker marks such a definition `local` (a level alone
    cannot tell it from a top-level one), and the lowering finds the
    top-level definition it is in from who uses it.
  - [x] The runtime prints only strings. `Console` is `putStr`, `putErr`
    and `readLine`. `putStrLn`, `printInt` and `showInt` are prelude
    functions over `putStr`, built on `++` (`concatStrings` in Cut). Every
    back end leaves out the top-level and recursive definitions a program
    never uses (`idyllic-typecheck/src/prune.rs`), so the prelude costs
    nothing when it isn't called.
- [x] **Step 4**: a shared corpus, on which the reference interpreter,
  Glade and Silo agree in CI. `cut-corpus/` is it (241 programs: 216 pure,
  6 with the world's effects, 19 with handlers), its answers the reference
  interpreter's (`idyll-eval/examples/cut_corpus.rs`). Glade and Silo agree
  with all 241 on each (2026-10-19; 221 of them
  since 2026-10-18, after the runtimes' lowering of Cut and its fix to
  handlers, and Idyll's own fixes to representation variables and array
  elements).
  `idyll-eval/tests/spec.rs` holds Glade to the interpreter on the whole
  test corpus and tutorial too. Both run in CI: the corpus in a job of its
  own on Glade and Silo, and `spec.rs` in the reference interpreter's.
- [x] **Step 5**: Idyll's build tool on Glade (debug) and Silo (release),
  done 2026-10-19. Every program is lowered to Cut and handed to a
  runtime (`compiler/idyllic/src/runtime.rs`; since 2026-12-21 `glade`
  and `silo` themselves): the REPL, `idyll run` and the
  compiler run on Glade, a release build is an executable Silo builds
  (`idyll-driver/src/native.rs`), and the profiles' backends are `glade`
  and `silo`. Idyll's own runtimes are gone: the AxCut machine and its
  inliner (`idyllic-seq`), the LLVM back end (`idyllic-llvm`), the C
  runtime (`rts/`) and `axcut-corpus/`. The reference interpreter stays as
  the specification, which `idyll-eval/tests/spec.rs` now holds Glade to.
  Found on the way, and fixed: a program linked from its compiled package
  alone lowered what its recursive definitions answer as `any`; a mutable
  array was Cut's persistent array, which a write copies, and is the
  runtimes' `st` array now, written in place; and, in the runtimes,
  `Process.argv` gave a vector to a program without vector roles, and a val that performs was
  never run unless read. The benchmarks, rerun on Silo (2026-11-03,
  `bench/README.md`): on Silo, `fib` runs in 1.6× C's time, where the LLVM back end had it in C's.
- [ ] **Step 6**: calling between languages.
- [~] **Arrays**: `Array a` and `#[a; b]` literals are done (see phase 1),
  natively and in Cut. Left: array patterns, and an `Array n a` sized in
  its type.
- [x] **One integer semantics.** Decided with Chris: `Int` is the runtime's
  primitive 64-bit integer, untagged, wrapping, in registers.
  Idyll's REPL, AxCut machine (since retired), reference interpreter and type checker all
  compute that way now (`Prim::on_ints` in `idyllic-builtins`); a literal
  that does not fit is a parse error. `BigInt` is a type of its own,
  `Std.Num.BigInt` (2026-12-21), written in Idyll over arrays of 31-bit
  limbs; Glade and Silo have big integers of their own, which it could be
  lowered to later, and Karatsuba's multiplication is for then too.

*Done when:* Idyll's corpus and tutorial run on Glade and on Silo with the
same answers as the back end's reference interpreter (`cut-corpus/`,
`idyll-eval/tests/spec.rs`).

## The earlier compiler: `front/`

**Removed 2026-12-21** (Chris): front/ is gone from
the repository, the Rust driver (`idyll-driver/`) is the `idyll` released
and installed, and the compiler written in Idyll (`IdyllBoot/`, below) takes
over from front/ as the second compiler held to the Rust one. What front/
had and the Rust compiler has not (the language server, the agent server,
tactic mode, the course, a few REPL commands) is listed in IdyllBoot/'s section,
to be ported there, from front/'s source, moved unbuilt to `IdyllBoot/port/front/`
(`IdyllBoot/port/README.md`). What follows is the record of front/ as it was.

**Decided 2026-10-15** (Chris): Idyll's compiler is written again, with
[Lingua](https://github.com/idyll-org/Lingua), as the package `front/`. It
lowers to Cut and emits it, so that Glade and Silo run what it makes. A
CEK machine on Idyll's Core is the reference the compiler is checked
against: what a program means is what it does there. The plan: a thin
slice end to end first, then wider.

Each pass is checked against the Rust compiler's on the same programs:
`front/` writes what a pass made as text, the Rust compiler the same, and
`compiler/idyllic/tests/front.rs` compares them on every program of the
corpora (`compiler/idyllic/tests/corpus/`), the prelude, every `.idl` file
of the repository, and every entry of the tutorial's REPL sessions: 1082
programs. The CEK machine is held to `idyll-eval` the same way, by
`idyll-eval/tests/front.rs`. A pass written in slices marks what it cannot
do yet `(unsupported)`, and the tests count those apart.

- [x] **Tokens and layout** (`Lex`, `Layout`): every program agrees, token
  for token.
- [x] **Parsing** (`Syntax`, a `syntax!` grammar; `Surface`, a `lang!`
  written from its tree by `pass!`es): every program agrees with
  `idyllic-parser`, the ones that parse and the 626 that do not. The grammar
  is LL, so where the Rust parser backtracks it reads one form for several,
  and the passes work out which it was from the tree's typed nodes.
- [x] Syntax errors as Lingua `Diagnostic`s at the nodes they are about,
  drawn with Nettle (`Idyll errors`).
- [~] Error messages compared with the Rust compiler's, not only whether
  there is one; the renamer's and the checker's at nodes too (HIR and Core
  would carry where they came from). Begun (2026-10-30): front/'s checker
  keeps what an error's words are made of (`Tc.errorOf`, a `Report`: its
  kind, its types as Core, its names), and `Messages` says it as the Rust
  checker does once checking is done, a mismatch's metavariables solved
  as `solved_in` solves them. `the_messages_agree` holds each headline and
  label to the Rust checker's, over the corpus, for the kinds ported:
  mismatches, applying what is no function, unsolved metavariables and
  holes, found holes, missing and unreachable cases, what may not
  terminate, the instance searches (none, more than one, unknown), given
  implicit and auto arguments, usage and linear usage, what is no
  constructor (of the type matched, or with that many fields), what cannot
  be matched on or unboxed, sequences of no sequence type, resuming too
  often, recursive bindings with no signature, type-level grades with
  nothing to check them, numbers too large for their type, effects (not
  allowed, unhandled, in a type, in an argument a type depends on), and
  handlers, natives and indexed data, overloaded names (with the candidates
  they list), and all the rest: every kind of the Rust checker's 77 but
  `TestType` and `NoTestRunner`, which are `idyll test`'s, and front/ has
  no such command yet. The renamer's errors are compared too, each headline as the Rust renamer's
  (a problem's text is its headline, and its label on a line after).
  `the_error_places_agree` holds each error to the same bytes of the
  program (2026-11-01). front/ had placed an error at the node being
  elaborated when it was found, and at no place at all in what runs outside
  an expression; now a declaration's, a definition's, a pattern's, a
  handler clause's and a renamed `use`'s errors are found at what they are
  about, and what is found late (a metavariable never solved, a hole, an
  auto argument, a literal, a postponed mismatch) where it was left. The
  comparison found two places the Rust compiler had wrong as well: an
  application stopped short of a closing parenthesis, and an instance ran
  on over the blank lines after it.
- [x] **Renaming** (`Rename`: `resolve`, a `pass!` from `Surface` to `Hir`,
  a `lang!`, under a driver for packages and `use`s), for a module after the prelude:
  every program agrees with `idyllic-rename`, binder for binder (the test
  renumbers both sides' uniques by first appearance), the prelude included.
  A name several `use`s bring in keeps each candidate for the checker to
  choose between (phase 3), where the Rust renamer lets the last win; no
  program of the corpus meets the difference yet. Left: packages of several
  modules, and dependencies.
- [x] **Dependency order** (`Scc`, `idyllic-scc`).
- [x] **Types** (`Elab`, `Matching`, `Termination`, `Handlers`,
  `Sequences`, `Decl`, `Positivity`, `Check`, on the machinery of `Grade`,
  `Core`, `Value`, `Eval`, `Unify`): `idyllic-typecheck` ported, normalisation
  by evaluation, pattern unification, grades as polynomials, effect rows
  with subsumption, dependent matching, size-change termination with
  transparent unfolding, handlers, strict positivity. The prelude is
  checked in full. Every program that reaches the checker (392) gets the
  same declarations, types and errors (by kind) as the Rust checker.
- [x] **The CEK machine** (`Cek`, with a captured `World`): `idyll-eval`
  ported. All 211 programs that run come to the same answer, in the same
  number of steps, printing the same.
- [x] **Cut** (`Lower`, with `Typer` and `Prune`; `CutAst`, built and written
  by `Emit` with the [Cut](https://github.com/idyll-org/Cut) package):
  `idyllic-cut` ported. All 212 programs
  that lower give the same Cut (canonical: whitespace, fresh names and
  declaration order aside). The Cut package grew what Idyll needs (roles,
  natives, effect variables, `@many`) in its PR 2.
- [x] Run front/'s Cut on Glade against the reference
  interpreter's answers, in a test (`idyll-eval/tests/front.rs`): all 200
  as the reference says, handlers included, once the runtimes had their
  fix to handlers. The Cut corpus passes on Glade likewise, all 221.
- [x] The same on Silo: front/'s Cut 200/200, the Cut corpus 221/221 (once
  an array's element is bound at its representation, not given to a
  continuation as if it were a pointer).
- [x] Packages: a package of modules, and a dependency (Std), in the
  renamer (module namespaces, visibility, `@pub use`, dependencies renamed
  in the same run) and the checker (a dependency checked alongside, as a
  compiled one is imported). The whole Std package agrees with the Rust
  checker, all 475 declarations, and so do the 39 corpus programs that use
  Std (types 431 programs in all).
- [x] Std's users through the CEK machine and Cut too (2026-10-21): front/'s
  `run` and `cut` take `--std`, Std checked and lowered alongside; the Rust
  side's reference is its pipeline's, which links compiled Std in. Their Cut
  agrees on every one of them, and runs on Glade and Silo as the reference
  says (239 programs).
- [x] Whole packages (2026-10-21): `Idyll build` makes a package's Cut, its
  `main` the entry. Every package in `examples/` (hello, euler, effects,
  vectors, linear, interpreter: modules, Std, effects and handlers,
  dependent types, linear arrays) builds to the Rust compiler's Cut, and
  runs to what that compiler's build prints
  (`the_example_packages_build_and_run_alike`).
- [x] Traits and instances (`trait`, `instance`, `@{..}`), read and
  desugared as the Rust parser does, so that the corpus can have them.
  Read, desugared, renamed and ordered (2026-10-20); the search for auto
  arguments, instances' checks and the specialising of a known instance's
  methods in the checker (`Auto.mw`, 2026-10-21): every pass agrees on the
  corpus's trait and auto-argument programs, and their Cut runs as the
  reference says.
- [x] Choosing an overloaded name by type, as the Rust checker does it
  (`overloads.rs`, ported as `Overloads.mw`, 2026-10-21): each meaning
  tried on the checker and undone (`Tc.save`/`restore` copy every table),
  several put off behind a placeholder until the definition is checked, a
  pattern's constructor chosen by its scrutinee's type. With it no program
  of the corpus is left out of the type or Cut comparisons.
- [x] front/'s own driver (2026-10-21): `Idyll build`, `run` (`--release`
  for Silo) and `check` on a package, a Lingua `cli!` over a `make!` with
  each package a unit (path dependencies; Std and the prelude embedded with
  `includeStr`, the prelude then one file that the Rust compiler included
  too; since 2026-12-26 it is a module of Std, `Prelude`, of re-exports). A unit is compiled
  again only when its sources or a dependency's changed; the link lowers the
  root to Cut and `run` hands it to Glade or Silo. Every example runs through
  it as the Rust driver runs it. Since 2026-10-21 a package is built a part
  at a time on Lingua's `make!` parts (Lingua 67ed9c3, Cut 8af8329): the
  module SCCs, the parts that do not import each other at once, each again
  only when it must. Since 2026-10-22 packages and parts are compiled
  apart, as the Rust compiler compiles them: renamed against the names
  what they depend on gives, checked against what it compiled to, and
  compiled to an interface (`Compiled`, `Reflect`), the program linked from
  them (`Link`); Std is a unit of its own. front/'s compiled Std, whole and
  part by part, agrees with Rust's line for line, and the corpus types,
  lowers and runs alike against it. Git dependencies and the lockfile done
  2026-10-24, on Lingua's resolver (`Lingua.Resolve`;
  Lingua d3b76b8, Cut 3d96fa0): `version`/`tag`/`branch`/`rev`,
  `idyll.lock` in the Rust driver's format (the Rust driver builds `--locked`
  from front/'s), `--offline`, `--locked`, `Idyll update [--dry-run]`; Std
  written under `~/.idyll/std/<hash>` (`front_builds_with_a_git_dependency`).
  A build draws what is wrong in the files it is in, the renamer's and the
  checker's errors alike (2026-11-02,
  `front_draws_what_is_wrong_in_the_file_it_is_in`).
  A build is made as a profile (2026-11-02, `front_builds_as_a_profile`):
  `--release`/`--debug`, `--backend`, `--silo`, `--glade` and
  `[profile.<name>]`, as the Rust driver takes them, on `make!`'s options and
  profiles, each under `target/<profile>`; release builds an executable into
  `link/bin`, which is the link's to redo when the runtime changes.
  A workspace builds as the Rust driver builds it (2026-11-02,
  `Workspace.mw`, `front_builds_a_workspace`,
  `front_keeps_one_lock_for_a_workspace`): `[workspace]` with patterns,
  `exclude`, `default-members`, inherited versions and dependencies, `-p`,
  `--workspace` and `--exclude`, on `make!`'s several roots in one home
  (Lingua e6b7864). (Lingua e15e7f9, Cut 071b64b: a part's room of uniques
  is its first module's place among the package's sources, `partUnitPaths`.)
- [x] front/'s own REPL, `Idyll repl`, a `repl!` (see phase 6), and its
  language server, `Idyll lsp`, an `lsp!`, over one `database!` of
  front/'s queries. For them the passes keep their state in `St`, not
  `Mut` (2026-10-29).
- [x] CI: front/'s own tests and its comparisons with the Rust compiler,
  each a job of its own.
- [x] **The rest of the passes on Lingua's eDSLs** (2026-10-18; Chris,
  2026-10-28: wherever they fit):
  - `Surface`, `Hir` and `Elaborated` are languages;
  - the parser's lowering, the renamer, `Scc`, the checker (`elab : Hir ->
    Elaborated`) and `Prune` are passes;
  - what collects from a tree is a `pass!` fold;
  - the command line is one `cli!`, the build a `make!`, the formatter a
    `format!`;
  - the lowering writes the Cut package's own `lang!` rows.

  The checker computes with Core as data inside, where normalisation by
  evaluation needs it. The lowering's continuation-passing core stays
  hand-written, as do the CEK machine, the layout rule and the dumps the
  differentials compare.
- [x] A file checked in its package, in the language server (2026-10-30).
  Lingua's `opened` gives the server a file's path; the server finds its
  package (an `Idyll.toml` above it) and reads the other modules. The
  package is checked whole, each module parsed after as many newlines as
  the modules before it have bytes, so that each has places of its own in
  one source map, as the Rust compiler's files do, and the open module's
  diagnostics are shifted back to its text. Hover, definitions,
  references, completion and the outline are answered in the package too
  (`Session.preparedFor`), each place moved by the module's base and back.
  Still to come: a package's path and git dependencies there (Std is
  linked), and a definition in another module of the package, which is in
  another file.

*Done when:* `front/` compiles the corpus and the tutorial to Cut that Glade
and Silo run with the answers the CEK machine gives. Done 2026-10-21, and
whole packages too, Std's users among them. What is left is front/'s own
driver (`idyll run` as front/), its REPL, and error messages compared.

## The compiler in Idyll: `IdyllBoot/`

**Begun 2026-12-16** (Chris: eventually Idyll and both runtimes
written in Idyll, the runtimes matching the Rust ones exactly in the
low-level fragment). Idyll's compiler written again in Idyll, so that Idyll
builds itself: the package `IdyllBoot/` (`IdyllBoot`), ported from the Rust
compiler pass by pass and held to it by `compiler/idyllic/tests/boot.rs`,
on the corpus front/ was held to, with IdyllBoot/ built by the Rust compiler as
native code. `IdyllBoot/README.md` has it pass by pass.

- [x] **Tokens and layout** (`Lex.idl`, `Layout.idl`): logos's longest
  match and priorities written out by hand, strings with holes as the Rust
  lexer reads them, and `idyllic-layout` as it is. Every program agrees,
  token for token: the corpus, IdyllBoot/'s own sources and the corners of the
  lexical grammar (1893).
- [x] **Parsing** (`Parse.idl`, `Items.idl`; 2026-12-19): chumsky's
  combinators written again with the same meaning (backtracking
  alternatives, `validate`'s errors counted and given up with the
  alternative they were found in), and the grammar and its desugarings
  rule for rule. Every program agrees with `idyllic-parser`, the 593 it
  refuses among them, and 78 corners of attributes, separators, traits,
  instances and `@derive`. Two of Std's floats (30 and 17 digits) are
  left `(unsupported)`, for want of arithmetic past 64 bits to read them.
- [ ] Lexing's and layout's errors, said as the Rust passes say them.
- [x] `@cfg(..)` (2026-12-21; in IdyllBoot/ 2026-12-22): read and evaluated
  as `idyllic-parser` does (`src/cfg.rs`, `Cfg.idl`), against a
  configuration given to IdyllBoot/ (`--cfg KEY`; the harness gives both sides
  a fixed one, not the machine's), with the attributes for a derive
  (#93's) on items and constructors. No corpus program and no REPL
  example of TUTORIAL.md has one (the tutorial's are file listings, which
  the harness does not read): 83 corners are compared under six
  configurations. What it waits on in the driver (features, `--target`,
  fingerprints) is IdyllBoot/port/README.md's.
- [x] **Renaming** (`Rename.idl`, `Hir.idl`; 2026-12-21): `rename_module`
  ported function for function, its tables a record of `Ref`s: the
  prelude's scopes under the program's, modules written inside a file with
  their `use`s, aliases and visibility, signatures paired and their free
  names bound, records, traits' defaults and sequences desugared, a name
  two `use`s give kept with both meanings. Every program agrees with
  `idyllic-rename`, the 805 it refuses among them, and 71 corners of
  overloads, records, modules and refusals; the one renamed program with a
  float the parser cannot yet print is left `(unsupported)`.
- [x] **`includeStr`** in the renamer (the Rust one's since 2026-12-21;
  IdyllBoot/'s since 2026-12-22, `--dir` naming the files' directory, 31
  corners and a package compared; what is recorded of the files embedded,
  for the cache, waits on the driver):
  `includeStr "path"`, with nothing of that name in scope, is the text of
  the file beside the module's own (an absolute path as it is), read
  while renaming, a string literal from then on; any other use of the
  bare name is an error (`includeStr takes a path written out in full`),
  and so is a file that cannot be read (`cannot embed <path>: ..`, `no
  such file`). No program of the corpora uses it.
- [x] **Dependency order** (`Scc.idl`; 2026-12-21): `scc_module` ported,
  Tarjan's components over free uniques in the Rust one's order, groups
  made non-recursive as it makes them, superclass projections and hints
  first, nested `let`s everywhere, and data types ordered by their kinds
  and placed among the groups by the definitions they mention, the
  prelude's (whose groups are found from the prelude renamed on its own)
  among them. Its dump shows each `let`'s and the program's groups and
  where each data type goes. Every program agrees with `idyllic-scc`, and
  93 corners (the renamer's, and 22 of grouping, hints, superclasses and
  data types among definitions).
- [x] **Views, `with` and `@match_pattern`** (the Rust compiler's since
  2026-12-22, #139; IdyllBoot/'s since 2026-12-22): every pass as
  docs/VIEWS.md's *For IdyllBoot/* lists it, the equation `with` in the layout
  to `abstract_over` and the unfolding of match patterns in the matcher,
  across packages too. No corpus program uses them yet: 13 corners of
  layout, 25 of parsing, 10 of renaming, 3 of dependency order, 35 checked
  and 6 checked with a package of match patterns agree.
- [ ] **Types**: the checker, ported in slices, a program a slice cannot
  check yet counted `(unsupported ..)`.
  - [x] The first slice (`Grades.idl` .. `Check.idl`; 2026-12-21): the
    core language, values and normalisation by evaluation, unification
    with pattern unification and pruning, grades and usage with grades
    worked out from uses, generalised signatures, literals at their types,
    implicit and auto arguments with instances, data types, strict
    positivity, dependent matching, termination by size change (local
    recursion too), unfolding in types, the prelude checked once as a
    program of its own (what it cannot check, its effects, left
    unavailable). Every program it checks agrees with
    `idyllic-typecheck`'s types and errors: 850 of the corpus (and the 815
    refused before it) and 17 corners; 246 left unsupported, nearly all
    for effects.
  - [ ] Effects and handlers, `main`; sized numbers and floats;
    sequences; overloaded names and modules; linear types; Std.
- [ ] **Cut**: the lowering, its output run on Glade and Silo.
- [ ] **The driver**: packages, dependencies, Std, `build` and `run`.
- [ ] **front/'s features** (2026-12-21, front/ removed): what front/ had
  and the Rust compiler has not, ported from front/'s source (moved to
  `IdyllBoot/port/front/`, `IdyllBoot/port/README.md`) once the passes they stand on
  are here; what stands on none, first:
  - [ ] the language server, `idyll lsp`, which the VS Code extension
    starts wherever an `idyll` serves it (it highlights until then): its
    protocol and the errors of the passes there are first, an error with
    no place of its own put on the name it is about (what idyll-org/Idyll's
    PR 77 was to do in front/);
  - [ ] the agent server, `idyll agent` (MCP);
  - [ ] the REPL's tactic mode (`:tactic`, `:by`, `:qed`) (the Rust
    driver has it now, in the notebook: docs/NOTEBOOK.md, without
    `rewrite`);
  - [ ] the course, `:learn`, with its check of what a proof rests on
    (the Rust driver has it now, as lesson notebooks: docs/NOTEBOOK.md;
    its check of what a proof rests on is goals and `@terminating` only);
  - [ ] `:prove ?goal`, `:declarations`, `:theme`, the session checked as
    one program, entries run on the CEK machine where no runtime is;
  - [ ] `check` and `replay`.
- [ ] **Self-hosting**: IdyllBoot/ built by the Rust compiler (stage 1) builds
  IdyllBoot/ (stage 2), and stage 2's Cut of IdyllBoot/ is stage 1's, byte for byte.
  The Rust compiler stays stage 0 until a release built without it has
  passed everything once.

Then Glade and Silo in the low-level fragment (*Low-level code* in
Phase 7).

## Left out

- **Hindley–Milner inference**: Idyll's bidirectional elaborator takes its
  place. Only its row unification was worth taking, for phase 2.
- **A run-time one-shot check** (a `Once` flag on a resumption): the grade
  on the continuation makes it static.
- **The `Mut`, `St` and `Compact` effects**.

## Alongside: Idyll's own work

They will come up along the way:

- **Termination measures** (Chris, 2026-10-16). The termination checker
  accepts a recursive call only when an argument is a piece matched out of
  the one before. So a loop that counts an index up to a bound cannot be
  shown to end: Std's 41 `@terminating`s are nearly all
  `mapFrom f xs (i + 1) ..` under `i < arrayLen xs`, and are promised, not
  proved. A *measure* is a quantity that shrinks at every recursive call,
  and cannot shrink forever: here `arrayLen xs - i`. In three steps:
  1. **The counting loop, recognised.** A call under a guard `i < b`, with
     `i + 1` for `i` and `b` unchanged, is accepted with nothing written.
     The guard also rules out `i + 1` wrapping. Std's `@terminating`s go,
     the ones this does not cover excepted.
  2. **A measure written down**, `@decreasing (arrayLen xs - i)` on the
     signature. At each recursive call, the measure must be smaller and
     must have been positive, given the guards in scope. A small decision
     procedure for linear integer arithmetic proves that: counting down,
     `hi - lo` in a binary search, two indices meeting.
  3. **A proof given by hand**, where arithmetic is not enough: an ordinary
     term, since types can say it, at grade `0`, so it costs nothing at
     run time.

  What none of these covers stays `@terminating`, or says `Div`.

- **Grades suggested, not demanded** (Chris, 2026-10-16). The checker
  checks the grades it is given and works none out. Writing an exact count
  means knowing the body, so most signatures say `[]` and give up what an
  exact one says. Instead, the checker works out the tightest grade each
  binder needs, which is TUTORIAL.md's *Working out grades* done
  mechanically: the given grades of what a function is handed, and the
  smallest solution of what each use demands. It offers that grade as a
  suggestion, a code action in an editor and `:grades` in the REPL:
  "`x` is used exactly once: this could be `[1]`". Nothing is required, and
  a signature changes only when it is taken up. The everyday grades stay
  `0`, `1`, `0..1` and `[]`. Exact counts come from types (a `Nat` as a
  grade, below) and from these suggestions, which also give proof search
  the precise goals that let grades prune it (Hughes and Orchard,
  synthesis from graded types, 2020).
- **A `Nat` as a grade** (Chris, 2026-10-16), as Granule has it, where a
  vector's length and a grade are both `Nat`s. Granule's `StdLib/Vec.gr`
  gives the function `map` takes the grade `[n]`, since it is called once
  for each element:

  ```idris
  map : {n : Nat} -> {a b : Type} -> (f : [n] (a -> b)) -> (v : [1] Vec n a) -> Vec n b
  ```

  Std's `map`, `foldr` and `foldl` say `[]` for it today, which is true
  but less than they know. That needs two things:
  - **A `Nat` read as a grade where a grade is wanted**, `n` as `n..n`:
    `Z` is `0`, `S m` is `m + 1`.
  - **The grade algebra to see through it**, which comes with the first.
    In `map`'s `Cons` case, `f` is used once and then `m` times by the
    recursive call, which must make `S m`. So `1 + m` and `S m` have to
    be the same grade. Grades are already normalised as polynomials, so
    a `Nat` variable becomes one more variable in them.

  A grade that is a `Nat` is exact. `[n]` says exactly `n` uses, so the
  grade checks of `map` and `foldr` count the recursion exactly, not up
  to `∞`.
- **Grade approximation**: accepting an `a [1]` where an `a [0..1]` is
  wanted. (A function's parameter is approximated already: `(x : [1] a) ->
  b` is accepted where `(x : [] a) -> b` is wanted.)
- **Matching through a grade variable counts the look.** A match uses its
  scrutinee once, so a function that matches on an argument of grade `r`
  needs `1 <= r`, as Granule says with a constraint. Idyll refuses to match
  a value of grade `0`, but not one whose grade is a variable later
  instantiated at `0`: `foldr` generic in `r`, given a function of a `[0]`
  element and a list of grade `0`, matches an erased list (found checking
  the folds of TUTORIAL.md's *Working out grades* in Granule, 2026-10-02).
  The fix is a requirement on each grade variable a definition matches
  through, checked where it is instantiated.
- **The grade `s*`**, the least `g` with `1 <= g` and `s * g <= g`: a fold's
  start, given an accumulator of grade `s` (TUTORIAL.md, *Working out
  grades*). With it, one `foldr` would serve a linear accumulator and an
  unrestricted one; today Std's takes `[]`. Granule says it with those two
  constraints and an SMT solver; Idyll would need either constraints on
  grade variables or `*` as a grade operator with its two laws.
- **Erasing arguments whose grade is only known to be `0`** once a variable
  is filled in; today only constant grades erase.
- **Counting the usage of what a hole or an implicit argument is filled
  with.**
- **Proof search that splits cases**, as Agda's `auto` does: a goal
  over a data type could be met by a `case` on an argument of it, and the
  checker would still decide.
- **Redefinition in the REPL.** A session is one growing program, so
  defining a name twice is an error, and retaking the tour needs `:reset`.
  GHCi's behaviour, where a new definition shadows the old one and earlier
  definitions keep referring to the old, needs each entry to be a scope of
  its own.
- **Rough edges the examples found** (2026-10-19), fixed the same day,
  each with a test and, where it is a program, a corpus entry front/ is
  held to:
  - a resumption handed to a row-polymorphic function ("which Search?"),
    a lambda inside a lambda handed to one `map` ("effects not allowed"),
    and `(\f -> f 1) (\n -> True)`: metavariables made inside a binder
    could not meet ones made outside. The unifier now *prunes* a
    metavariable of the variables a solution may not mention.
  - a `case` in parentheses with its alternatives on lines of their own:
    `(`, `[` and `,` close the layout blocks opened inside them.
  - a parse error in an equation's right-hand side was reported at its
    `=`: an `=`, `->` or `|` now commits to the right-hand side.
  - a type-level definition: `pairOf a = (a, a)` is now the pair type,
    and `Matrix r c = Vec r (Vec c Int)` may be written, upper case.
  - a constructor named `Div` no longer hides the effect `Div` in a row.
  - `\() -> e` is a lambda, as `f () = e` is an equation.
  - `use Matrix (Matrix, ..)` of a module and its type of one name: the
    second pass over the `use`s took the path for the type.
  - a package's `@native` types were not given to its dependents.
  - a string could not be looked inside: `Char`, the prelude's string
    natives, and `Std.String` and `Std.Char`.

  One is left, and is a question of design rather than a bug: in a module
  that says nothing about grades, a binder is unrestricted, so a Std
  function that uses its argument once (`Std.Tuple.mapSnd`) still takes it
  at `[]`, and `mapSnd f (k ())` in a handler counts the resumption `k` as
  used without limit, which an operation resumed at most once forbids.
  Inferring the tightest grade of each binder (*Grades suggested, not
  demanded*, above) would answer it.
- **Rough edges a course on dependent types found** (2026-12-12), fixed in
  both compilers, each with a test and a corpus entry:
  - a case no equation covers was missing even where the type of a later
    argument has no constructor for it.
  - an auto-bound variable whose type nothing says left a metavariable
    unsolved: its type is now bound in front of it, as `{a : Type}` (in the
    universe the signature wants it in), and so is what is left open inside
    a larger one, the `n` and the `a` of a `Vec n a`. Only the signature says
    what it is, never the body, which is told so where it would only do for
    one type. And nothing in such a signature is found out later: any other
    type it leaves open is bound too, and a value it hides is an error there,
    `the signature leaves something out`, since one metavariable for a `G a`
    at every `a` would prove anything. (A metavariable's solution is checked
    for its universe and its row's kind, not its type. Checking that as well
    would be a second line of defence, in `Strata.Unify` and `unify.rs`.)
  - a later declaration could settle what an earlier one left open, after it
    had been found strictly positive, or to end. An unknown no longer outlives
    its declaration, and what judges one does it once it is closed
    (`closing.rs`, `front/src/Closing.mw`). So a definition with no signature
    has to be settled by its own body.
  - equations with no signature that did nothing, `f () = 3`, were refused for
    "the effects of this function": they have none.
  - strict positivity did not look at effects, nor at indices, and the
    termination checker not at a recursion through a local definition. An effect
    is now judged with the data types, as the tree of its operations
    (`positivity.rs`).
  - a function nothing is known of was taken to do nothing where it was called,
    and a variable for a type could be `Int ! Abort`: either hid what a pure
    definition does.
  - a data type could be matched on in its own kind, as one with no values.
  - Rust's checker overflowed its stack on a recursion under what is given back,
    `f x = 1 + (case x of N a b -> f a; ..)`.
  - an equation that matches nothing was "unreachable", covered by the cases
    before it, though there were none.
  - `rewrite` took only a proof with a variable on one side (front/ only).
